use super::VersionInfo;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::UI::Shell::{FOLDERID_RoamingAppData, KNOWN_FOLDER_FLAG, SHGetKnownFolderPath};
use windows::core::{s, w};

/// Reads the language from the selected installation's stable or beta profile.
/// A missing or unreadable setting lets the caller use English.
pub(crate) fn read_language(executable: &Path) -> Option<String> {
    let version = VersionInfo::read(executable)?.product_string()?;
    let profile = if version.contains("beta") {
        "mouzi-beta"
    } else {
        "mouzi"
    };
    let roaming =
        unsafe { SHGetKnownFolderPath(&FOLDERID_RoamingAppData, KNOWN_FOLDER_FLAG(0), None).ok()? };
    // SAFETY: The shell returns an allocated, terminated path. Copy it before
    // releasing the shell allocation with CoTaskMemFree.
    let roaming_path = unsafe {
        let path = std::ffi::OsString::from_wide(roaming.as_wide());
        CoTaskMemFree(Some(roaming.0.cast()));
        path
    };
    read_database(
        &PathBuf::from(roaming_path)
            .join("mouzi")
            .join(profile)
            .join("data/mouzi.db"),
    )
}

struct SqliteModule(HMODULE);

impl Drop for SqliteModule {
    fn drop(&mut self) {
        // SAFETY: This releases the reference acquired by LoadLibraryExW.
        let _ = unsafe { FreeLibrary(self.0) };
    }
}

fn read_database(path: &Path) -> Option<String> {
    let path = CString::new(path.to_string_lossy().as_bytes()).ok()?;
    // Use the SQLite DLL supplied by Windows and load it from System32.
    let library = SqliteModule(unsafe {
        LoadLibraryExW(w!("winsqlite3.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?
    });
    type Open =
        unsafe extern "C" fn(*const c_char, *mut *mut c_void, c_int, *const c_char) -> c_int;
    type Prepare = unsafe extern "C" fn(
        *mut c_void,
        *const c_char,
        c_int,
        *mut *mut c_void,
        *mut *const c_char,
    ) -> c_int;
    type Step = unsafe extern "C" fn(*mut c_void) -> c_int;
    type Column = unsafe extern "C" fn(*mut c_void, c_int) -> *const c_char;
    type Procedure = unsafe extern "system" fn() -> isize;
    // SAFETY: Each export is cast to its SQLite C signature. The loaded module
    // stays alive while those function pointers are in use.
    let (open, close, prepare, step, column, finalize) = unsafe {
        (
            std::mem::transmute::<Procedure, Open>(GetProcAddress(
                library.0,
                s!("sqlite3_open_v2"),
            )?),
            std::mem::transmute::<Procedure, Step>(GetProcAddress(library.0, s!("sqlite3_close"))?),
            std::mem::transmute::<Procedure, Prepare>(GetProcAddress(
                library.0,
                s!("sqlite3_prepare_v2"),
            )?),
            std::mem::transmute::<Procedure, Step>(GetProcAddress(library.0, s!("sqlite3_step"))?),
            std::mem::transmute::<Procedure, Column>(GetProcAddress(
                library.0,
                s!("sqlite3_column_text"),
            )?),
            std::mem::transmute::<Procedure, Step>(GetProcAddress(
                library.0,
                s!("sqlite3_finalize"),
            )?),
        )
    };
    const SQLITE_OK: c_int = 0;
    const SQLITE_ROW: c_int = 100;
    const SQLITE_OPEN_READONLY: c_int = 1;

    let mut db = std::ptr::null_mut();
    let mut statement = std::ptr::null_mut();
    let mut language = None;
    // Open read-only. SQLite's default busy timeout is zero, so a locked profile
    // can fall back to English without waiting for the database to unlock.
    // SAFETY: Check the result of each SQLite call before using its output. Copy
    // the column text before finalizing the statement, then close the connection.
    unsafe {
        if open(
            path.as_ptr(),
            &mut db,
            SQLITE_OPEN_READONLY,
            std::ptr::null(),
        ) == SQLITE_OK
            && prepare(
                db,
                c"SELECT language FROM settings LIMIT 1".as_ptr(),
                -1,
                &mut statement,
                std::ptr::null_mut(),
            ) == SQLITE_OK
            && step(statement) == SQLITE_ROW
        {
            let value = column(statement, 0);
            if !value.is_null() {
                language = Some(CStr::from_ptr(value).to_string_lossy().into_owned());
            }
        }
        if !statement.is_null() {
            finalize(statement);
        }
        if !db.is_null() {
            close(db);
        }
    }
    language
}
