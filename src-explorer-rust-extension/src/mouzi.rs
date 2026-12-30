//! Resolve the running Mouzi installation and call its CLI. The rule list is
//! fetched when Explorer builds a menu. File processing starts after a click.

mod profile;

use crate::progress::{ProgressWindow, show_error};
use crate::strings::Strings;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString, c_void};
use std::io::{self, Read, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, mpsc};
use std::thread;
use std::time::Duration;
use windows::Win32::Foundation::{
    ERROR_INVALID_PARAMETER, ERROR_NO_MORE_FILES, HANDLE, RECT, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Globalization::{CSTR_EQUAL, CompareStringOrdinal};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, TerminateJobObject,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW,
    WaitForSingleObject,
};
use windows::core::{PCWSTR, PWSTR, w};

pub(crate) use profile::read_language;

// Two waits share this limit. Explorer waits for a lookup result, and the worker
// separately limits how long the CLI process can run after launch.
const RULE_LIST_TIMEOUT_MS: u32 = 1000;
const MINIMUM_MOUZI_VERSION: (u32, u32, u32) = (0, 3, 0);
static HELPER_PROCESSES: LazyLock<Mutex<HashSet<u32>>> = LazyLock::new(Mutex::default);
static NEXT_LOOKUP: AtomicU64 = AtomicU64::new(0);
static RULE_CACHE: Mutex<Vec<CachedRules>> = Mutex::new(Vec::new());

type Rules = Arc<[String]>;

struct CachedRules {
    executable: PathBuf,
    lookup: u64,
    rules: Rules,
}

fn same_path(left: &Path, right: &Path) -> bool {
    let left: Vec<_> = left.as_os_str().encode_wide().collect();
    let right: Vec<_> = right.as_os_str().encode_wide().collect();
    unsafe { CompareStringOrdinal(&left, &right, true) == CSTR_EQUAL }
}

fn session_id(pid: u32) -> windows::core::Result<u32> {
    let mut session = 0;
    unsafe { ProcessIdToSessionId(pid, &mut session)? };
    Ok(session)
}

/// A menu is available when exactly one compatible executable path is running
/// in Explorer's Windows session. Multiple processes at that path count once.
/// If another installation might be running, leave the menu out.
pub(crate) fn find_unique_executable() -> Option<PathBuf> {
    let session = session_id(unsafe { GetCurrentProcessId() }).ok()?;
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()? };
    // SAFETY: The successful snapshot call returned a new handle owned by this function.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot.0) };
    let handle = HANDLE(snapshot.as_raw_handle());
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    unsafe { Process32FirstW(handle, &mut entry).ok()? };
    let mut selected: Option<PathBuf> = None;
    loop {
        let name = &entry.szExeFile[..entry.szExeFile.iter().position(|&ch| ch == 0)?];
        if String::from_utf16_lossy(name).eq_ignore_ascii_case("mouzi.exe") {
            let path = compatible_process(entry.th32ProcessID, session).ok()?;
            if let Some(path) = path {
                if selected
                    .as_ref()
                    .is_some_and(|other| !same_path(other, &path))
                {
                    return None;
                }
                selected = Some(path);
            }
        }
        if let Err(error) = unsafe { Process32NextW(handle, &mut entry) } {
            return (error.code() == ERROR_NO_MORE_FILES.to_hresult())
                .then_some(selected)
                .flatten();
        }
    }
}

fn compatible_process(pid: u32, session: u32) -> windows::core::Result<Option<PathBuf>> {
    let still_exists =
        |error: &windows::core::Error| error.code() != ERROR_INVALID_PARAMETER.to_hresult();
    if HELPER_PROCESSES.lock().unwrap().contains(&pid) {
        return Ok(None);
    }
    match session_id(pid) {
        Ok(other) if other != session => return Ok(None),
        Err(error) if !still_exists(&error) => return Ok(None),
        result => {
            result?;
        }
    }

    let process = match unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            false,
            pid,
        )
    } {
        Err(error) if !still_exists(&error) => return Ok(None),
        result => result?,
    };
    // SAFETY: OpenProcess returned an owned handle. OwnedHandle closes it on return.
    let process = unsafe { OwnedHandle::from_raw_handle(process.0) };
    let handle = HANDLE(process.as_raw_handle());
    if unsafe { WaitForSingleObject(handle, 0) } == WAIT_OBJECT_0 {
        return Ok(None);
    }
    let mut buffer = vec![0; 32768];
    let mut length = buffer.len() as u32;
    // SAFETY: The process handle is open and length describes the writable UTF-16 buffer.
    if let Err(error) = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        )
    } {
        return if unsafe { WaitForSingleObject(handle, 0) } == WAIT_OBJECT_0 {
            Ok(None)
        } else {
            Err(error)
        };
    }
    let path = PathBuf::from(OsString::from_wide(&buffer[..length as usize]));
    if !path.is_file() {
        return Err(windows::Win32::Foundation::E_FAIL.into());
    }
    let version = VersionInfo::read(&path).and_then(|version| version.product_numbers());
    Ok((version >= Some(MINIMUM_MOUZI_VERSION)
        && unsafe { WaitForSingleObject(handle, 0) } == WAIT_TIMEOUT
        && !HELPER_PROCESSES.lock().unwrap().contains(&pid))
    .then_some(path))
}

pub(crate) fn is_unique_executable(expected: &Path) -> bool {
    find_unique_executable().is_some_and(|path| same_path(&path, expected))
}

struct VersionInfo(Vec<u32>);

impl VersionInfo {
    fn read(path: &Path) -> Option<Self> {
        let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        let name = PCWSTR(wide.as_ptr());
        let bytes = unsafe { GetFileVersionInfoSizeW(name, None) };
        if bytes == 0 {
            return None;
        }
        let mut data = vec![0; (bytes as usize).div_ceil(size_of::<u32>())];
        unsafe { GetFileVersionInfoW(name, None, bytes, data.as_mut_ptr().cast()).ok()? };
        Some(Self(data))
    }

    fn query(&self, key: PCWSTR) -> Option<(*const c_void, usize)> {
        let mut value = std::ptr::null_mut();
        let mut len = 0;
        // SAFETY: The caller supplies a terminated query key. The returned pointer
        // borrows the version resource retained in self.
        let found = unsafe { VerQueryValueW(self.0.as_ptr().cast(), key, &mut value, &mut len) };
        (found.as_bool() && !value.is_null()).then_some((value, len as usize))
    }

    fn product_numbers(&self) -> Option<(u32, u32, u32)> {
        let (value, len) = self.query(w!("\\"))?;
        if len < size_of::<VS_FIXEDFILEINFO>() {
            return None;
        }
        let info = unsafe { value.cast::<VS_FIXEDFILEINFO>().read_unaligned() };
        Some((
            info.dwProductVersionMS >> 16,
            info.dwProductVersionMS & 0xffff,
            info.dwProductVersionLS >> 16,
        ))
    }

    fn product_string(&self) -> Option<String> {
        let translation = self
            .query(w!("\\VarFileInfo\\Translation"))
            .and_then(|(ptr, len)| {
                (len >= 4).then(|| unsafe { ptr.cast::<[u16; 2]>().read_unaligned() })
            });
        for [language, codepage] in
            translation
                .into_iter()
                .chain([[0x409, 0x04b0], [0x409, 0x04e4], [0x409, 0]])
        {
            let key = crate::wide(&format!(
                "\\StringFileInfo\\{language:04x}{codepage:04x}\\ProductVersion"
            ));
            if let Some((ptr, len)) = self.query(PCWSTR(key.as_ptr())) {
                let value = unsafe { std::slice::from_raw_parts(ptr.cast::<u16>(), len) };
                let value = String::from_utf16_lossy(value.split(|&ch| ch == 0).next()?);
                if !value.is_empty() {
                    return Some(value);
                }
            }
        }
        None
    }
}

// A CLI helper can outlive the Mouzi window. Exclude it from instance detection
// so the submenu disappears when the actual running installation closes.
struct HelperProcess(u32);

impl HelperProcess {
    fn track(child: &Child) -> Self {
        let pid = child.id();
        HELPER_PROCESSES.lock().unwrap().insert(pid);
        Self(pid)
    }
}

impl Drop for HelperProcess {
    fn drop(&mut self) {
        HELPER_PROCESSES.lock().unwrap().remove(&self.0);
    }
}

fn command(executable: &Path) -> Command {
    let mut command = Command::new(executable);
    command
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdin(Stdio::null());
    if let Some(directory) = executable.parent() {
        command.current_dir(directory);
    }
    command
}

/// Returns the rule list for the menu, including an empty list for the disabled
/// "No active rules available" item. `None` means Explorer should omit the submenu.
pub(crate) fn load_rule_names(executable: &Path) -> Option<Rules> {
    let (sender, receiver) = mpsc::sync_channel(1);
    let path = executable.to_owned();
    let lookup = NEXT_LOOKUP.fetch_add(1, Ordering::Relaxed);
    let worker = thread::Builder::new()
        .name("Mouzi rule lookup".into())
        .spawn(move || {
            match run_rule_list(&path) {
                Ok(Some(rules)) => {
                    let rules = Arc::from(rules);
                    // Store successful results before sending. Explorer can stop
                    // waiting while launch or output collection is still in progress.
                    // A late success is then available for the next right-click.
                    remember_rules(path, lookup, &rules);
                    let _ = sender.send(rules);
                }
                Ok(None) => {} // A timed-out process uses the cache.
                Err(_) => {
                    // A failure reported in time shows the disabled item and leaves
                    // the last successful result available for a future timeout.
                    let _ = sender.send(Arc::from([]));
                }
            }
        });

    if worker.is_ok()
        && let Ok(result) =
            receiver.recv_timeout(Duration::from_millis(u64::from(RULE_LIST_TIMEOUT_MS)))
    {
        return Some(result);
    }
    // On timeout use the last success for this executable path. A cached empty
    // list still shows the disabled item. A cache miss hides the submenu.
    RULE_CACHE
        .lock()
        .unwrap()
        .iter()
        .find(|entry| same_path(executable, &entry.executable))
        .map(|entry| Arc::clone(&entry.rules))
}

fn remember_rules(executable: PathBuf, lookup: u64, rules: &Rules) {
    let mut cache = RULE_CACHE.lock().unwrap();
    if let Some(entry) = cache
        .iter_mut()
        .find(|entry| same_path(&entry.executable, &executable))
    {
        // Keep the result of the newest successful lookup. An older worker can
        // finish later. A new success with zero rules also replaces the old list.
        if lookup > entry.lookup {
            entry.lookup = lookup;
            entry.rules = Arc::clone(rules);
        }
    } else {
        cache.push(CachedRules {
            executable,
            lookup,
            rules: Arc::clone(rules),
        });
    }
}

pub(crate) fn run_rule_list(executable: &Path) -> io::Result<Option<Vec<String>>> {
    let mut child = command(executable)
        .args(["--list-rules", "--json"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let _tracking = HelperProcess::track(&child);
    // Child owns this handle until the worker has finished with the process.
    let handle = HANDLE(child.as_raw_handle());
    // A job object lets the worker terminate the CLI and its descendants. If
    // assignment fails or the job is unavailable, the worker can still kill the CLI.
    let job = unsafe { CreateJobObjectW(None, PCWSTR::null()) }
        .ok()
        .and_then(|job| {
            let job = unsafe { OwnedHandle::from_raw_handle(job.0) };
            unsafe { AssignProcessToJobObject(HANDLE(job.as_raw_handle()), handle) }.ok()?;
            Some(job)
        });
    let mut stdout = child.stdout.take().expect("piped CLI stdout");
    // Drain stdout while the CLI runs so a large rule list cannot fill the pipe
    // and prevent the process from exiting.
    let output = thread::Builder::new()
        .name("Mouzi rule output".into())
        .spawn(move || {
            let mut output = Vec::new();
            stdout.read_to_end(&mut output).map(|_| output)
        });
    let wait = if output.is_ok() {
        // This wait starts after launch. Explorer's menu deadline also covers
        // startup and can elapse first.
        unsafe { WaitForSingleObject(handle, RULE_LIST_TIMEOUT_MS) }
    } else {
        WAIT_TIMEOUT
    };
    if wait != WAIT_OBJECT_0 {
        let wait_error = io::Error::last_os_error();
        if let Some(job) = job {
            let _ = unsafe { TerminateJobObject(HANDLE(job.as_raw_handle()), 1) };
        }
        let _ = child.kill();
        let _ = child.wait();
        output?;
        return if wait == WAIT_TIMEOUT {
            Ok(None)
        } else {
            Err(wait_error)
        };
    }
    let status = child.wait()?;
    let output = output?
        .join()
        .map_err(|_| io::Error::other("could not read Mouzi output"))??;
    if !status.success() {
        return Err(io::Error::other("Mouzi could not list rules"));
    }
    parse_enabled_rule_names(&output).map(Some)
}

/// Selects enabled, unambiguous rule names for the submenu in CLI order.
fn parse_enabled_rule_names(output: &[u8]) -> io::Result<Vec<String>> {
    let output: Value =
        serde_json::from_slice(output.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(output))?;
    let array = output
        .as_array()
        .ok_or_else(|| io::Error::other("expected a rule array"))?;
    let mut names = Vec::new();
    let mut counts = HashMap::new();
    for rule in array {
        let rule = rule
            .as_object()
            .ok_or_else(|| io::Error::other("expected a rule object"))?;
        let Some(name) = rule
            .get("name")
            .and_then(Value::as_str)
            .filter(|name| !name.trim().is_empty())
        else {
            continue;
        };
        if rule.get("enabled").and_then(Value::as_bool) == Some(true) {
            // Count all enabled rules by their exact, case-sensitive name. A hidden
            // Recycle Bin rule can still make --force-rule ambiguous because that
            // command receives a name. Disabled rules leave the count unchanged.
            *counts.entry(name).or_insert(0_u32) += 1;
            // The Mouzi submenu leaves selection-wide Recycle Bin actions out
            // of the available commands.
            if rule.get("action").and_then(Value::as_str) != Some("delete") {
                names.push(name);
            }
        }
    }
    // Hide every occurrence of an ambiguous name. For example, an enabled move
    // rule and an enabled Recycle Bin rule both called "Receipts" hide that entry.
    Ok(names
        .into_iter()
        .filter(|name| counts[name] == 1)
        .map(str::to_owned)
        .collect())
}

pub(crate) fn apply_rule(
    executable: &Path,
    rule: &str,
    paths: &[String],
    strings: Strings,
    work_area: Option<RECT>,
) {
    // Mouzi can close or a second installation can start before this worker runs.
    if paths.is_empty() || !is_unique_executable(executable) {
        return;
    }
    let selected = paths.len().to_string();
    let progress = ProgressWindow::show(
        strings.format("applyingRule", &[rule, &selected]),
        work_area,
    );
    let result = progress
        .as_ref()
        .map_err(|err| io::Error::other(err.to_string()))
        .and_then(|_| run_rule(executable, rule, paths));
    drop(progress);
    let fallback = || strings.format("ruleFailed", &[rule]);
    match result {
        Ok(output) if output.status.success() => {}
        Ok(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            // Mouzi prefixes each per-file error this way. Show the failed-file
            // count when available and CLI details for other errors.
            let failed = stderr
                .split(['\r', '\n'])
                .filter(|line| line.starts_with("mouzi: \""))
                .count();
            if failed > 0 {
                show_error(&strings.format("filesFailed", &[rule, &failed.to_string(), &selected]));
            } else {
                show_error(&with_details(fallback(), &stderr));
            }
        }
        Err(error) => show_error(&with_details(fallback(), &error.to_string())),
    }
}

fn run_rule(executable: &Path, rule: &str, paths: &[String]) -> io::Result<Output> {
    // One UTF-8 file carries the full selection, including selections that would
    // exceed the Windows command-line length limit.
    let mut list = tempfile::Builder::new()
        .prefix("mouzi-selection-")
        .suffix(".json")
        .tempfile()?;
    serde_json::to_writer(list.as_file_mut(), paths)?;
    list.as_file_mut().flush()?;
    // Close the writer so Mouzi can read the file. The temporary path keeps the
    // file available until the command exits and handles cleanup on return.
    let list = list.into_temp_path();
    let child = command(executable)
        .args([
            OsStr::new("--force-rule"),
            OsStr::new(rule),
            OsStr::new("--files-from"),
            list.as_os_str(),
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let _tracking = HelperProcess::track(&child);
    // A rule application waits for completion. The one-second limit applies to
    // listing rules for the menu.
    child.wait_with_output()
}

fn with_details(message: String, details: &str) -> String {
    let details = details.trim();
    if details.is_empty() {
        message
    } else {
        format!("{message}\n\n{details}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_filter_counts_hidden_enabled_duplicates_and_preserves_cli_order() {
        let output = br#"[
            {"name":"Z & A","enabled":true,"action":"move"},
            {"name":"Hidden conflict","enabled":true,"action":"move"},
            {"name":"Hidden conflict","enabled":true,"action":"delete"},
            {"name":"Same","enabled":true},
            {"name":"Same","enabled":true},
            {"name":"case","enabled":true},
            {"name":"Case","enabled":true},
            {"name":"Keep","enabled":false},
            {"name":"Keep","enabled":true},
            {"name":"Trash","enabled":true,"action":"delete"},
            {"name":" ","enabled":true}
        ]"#;
        assert_eq!(
            parse_enabled_rule_names(output).unwrap(),
            ["Z & A", "case", "Case", "Keep"]
        );
        assert!(parse_enabled_rule_names(b"{}").is_err());
        assert!(parse_enabled_rule_names(b"[null]").is_err());
        assert!(parse_enabled_rule_names(b"[]").unwrap().is_empty());
    }

    #[test]
    fn a_late_older_lookup_cannot_replace_a_successful_empty_list() {
        let path = PathBuf::from(r"C:\Mouzi Cache Test\mouzi.exe");
        remember_rules(path.clone(), 42, &Arc::from([]));
        remember_rules(
            PathBuf::from(r"c:\mouzi cache test\MOUZI.EXE"),
            41,
            &Arc::from(["old".to_owned()]),
        );
        let cache = RULE_CACHE.lock().unwrap();
        let entry = cache
            .iter()
            .find(|entry| same_path(&path, &entry.executable))
            .unwrap();
        assert!(entry.rules.is_empty());
        assert_eq!(entry.lookup, 42);
    }

    #[test]
    fn cli_can_open_the_complete_selection_and_the_file_is_removed_after_exit() {
        let directory = tempfile::tempdir().unwrap();
        let fixture = directory.path().join("test cli.cmd");
        std::fs::write(
            &fixture,
            concat!(
                "@echo off\r\n",
                "if not \"%~1\"==\"--force-rule\" exit /b 3\r\n",
                "if not \"%~2\"==\"Rule Name\" exit /b 4\r\n",
                "if not \"%~3\"==\"--files-from\" exit /b 5\r\n",
                "echo %~4\r\n",
                "type \"%~4\"\r\n",
            ),
        )
        .unwrap();
        let paths = [
            r"C:\Selected Folder\Rechnung 1.pdf".to_owned(),
            r"C:\Selected Folder\旅行.txt".to_owned(),
        ];
        let output = run_rule(&fixture, "Rule Name", &paths).unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let end_of_path = output
            .stdout
            .iter()
            .position(|&byte| byte == b'\n')
            .unwrap();
        let selection_file = String::from_utf8_lossy(&output.stdout[..end_of_path]);
        assert!(!Path::new(selection_file.trim_end()).exists());
        let received: Vec<String> =
            serde_json::from_slice(&output.stdout[end_of_path + 1..]).unwrap();
        assert_eq!(received, paths);
    }
}
