use crate::db::{self, Rule};
use std::error::Error;
use std::ffi::OsString;
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

/// Handle read-only CLI commands before starting Tauri or its single-instance plugin.
pub fn run_if_requested() -> Option<ExitCode> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let options = match parse_args(&args) {
        Ok(None) => return None,
        result => result,
    };

    #[cfg(target_os = "windows")]
    attach_parent_console();

    let json = match options {
        Ok(Some(json)) => json,
        Err(error) => {
            eprintln!("mouzi: {error}\nUsage: mouzi --list-rules [--json]");
            return Some(ExitCode::from(2));
        }
        Ok(None) => unreachable!(),
    };

    let result = (|| -> Result<(), Box<dyn Error>> {
        let data_dir =
            crate::app_data_dir().ok_or("Could not locate the application data directory")?;
        let rules = load_rules(&db::database_path(&data_dir))?;
        write_rules(&mut io::stdout().lock(), &rules, json)
    })();

    Some(match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("mouzi: failed to list rules: {error}");
            ExitCode::FAILURE
        }
    })
}

fn parse_args(args: &[OsString]) -> Result<Option<bool>, String> {
    if !args
        .first()
        .is_some_and(|arg| arg == "--list-rules" || arg == "--json")
    {
        return Ok(None);
    }
    for arg in args {
        if arg != "--list-rules" && arg != "--json" {
            return Err(format!("unexpected argument: {}", arg.to_string_lossy()));
        }
    }
    if !args.iter().any(|arg| arg == "--list-rules") {
        return Err("--json requires --list-rules".into());
    }
    Ok(Some(args.iter().any(|arg| arg == "--json")))
}

fn load_rules(path: &Path) -> Result<Vec<Rule>, Box<dyn Error>> {
    if !path.try_exists()? {
        return Ok(Vec::new());
    }
    Ok(db::get_rules_read_only(path)?)
}

fn write_rules(output: &mut impl Write, rules: &[Rule], json: bool) -> Result<(), Box<dyn Error>> {
    if json {
        serde_json::to_writer_pretty(&mut *output, rules)?;
        writeln!(output)?;
    } else {
        writeln!(output, "ID\tENABLED\tACTION\tNAME")?;
        for rule in rules {
            let id = rule
                .id
                .map(|id| id.to_string())
                .unwrap_or_else(|| "-".into());
            writeln!(
                output,
                "{}\t{}\t{}\t{}",
                id,
                rule.enabled,
                rule.action,
                rule.name.escape_debug()
            )?;
        }
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn attach_parent_console() {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Console::{
        AttachConsole, GetStdHandle, SetStdHandle, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE,
        STD_OUTPUT_HANDLE,
    };

    // Release builds use the GUI subsystem. Attach to the caller's console while
    // preserving any inherited stdout/stderr pipes or file redirections.
    unsafe {
        let handles = [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE].map(|kind| (kind, GetStdHandle(kind)));
        if AttachConsole(ATTACH_PARENT_PROCESS) != 0 {
            for (kind, handle) in handles {
                if !handle.is_null() && handle != INVALID_HANDLE_VALUE {
                    SetStdHandle(kind, handle);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    #[test]
    fn leaves_gui_arguments_to_the_existing_startup() {
        for values in [
            &[][..],
            &["--autostart"][..],
            &["--add-folder", "Downloads"][..],
            &["--add-folder", "--list-rules"][..],
            &["--add-folder", "--json"][..],
        ] {
            assert_eq!(parse_args(&args(values)).unwrap(), None);
        }
    }

    #[test]
    fn accepts_text_and_json_and_rejects_invalid_combinations() {
        assert_eq!(parse_args(&args(&["--list-rules"])).unwrap(), Some(false));
        assert_eq!(
            parse_args(&args(&["--list-rules", "--json"])).unwrap(),
            Some(true)
        );
        assert_eq!(
            parse_args(&args(&["--json", "--list-rules"])).unwrap(),
            Some(true)
        );
        assert!(parse_args(&args(&["--json"])).is_err());
        assert!(parse_args(&args(&["--list-rules", "--unknown"])).is_err());
        assert!(parse_args(&args(&["--list-rules", "--autostart"])).is_err());
    }

    #[test]
    fn missing_profile_is_empty_and_is_not_created() {
        let directory = tempfile::tempdir().unwrap();
        let path = db::database_path(&directory.path().join("not-created"));
        assert!(load_rules(&path).unwrap().is_empty());
        assert!(!path.parent().unwrap().exists());
    }

    #[test]
    fn invalid_database_is_reported_without_changing_it() {
        let directory = tempfile::tempdir().unwrap();
        let path = db::database_path(directory.path());
        std::fs::write(&path, b"not a SQLite database").unwrap();
        assert!(load_rules(&path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"not a SQLite database");
    }

    fn example_rule() -> Rule {
        serde_json::from_value(serde_json::json!({
            "id": 12, "name": "Rechnungen \"privat\"\nGröße", "priority": 3,
            "enabled": false, "extensions": ["pdf"], "pattern": "^Rechnung",
            "destination": "Invoices", "action": "move", "folder_id": 0
        }))
        .unwrap()
    }

    #[test]
    fn json_is_valid_and_preserves_rule_fields_and_unicode() {
        let mut output = Vec::new();
        write_rules(&mut output, &[example_rule()], true).unwrap();
        let value: serde_json::Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(value[0]["id"], 12);
        assert_eq!(value[0]["enabled"], false);
        assert_eq!(value[0]["name"], "Rechnungen \"privat\"\nGröße");
        assert_eq!(value[0]["extensions"][0], "pdf");
        assert_eq!(value[0]["pattern"], "^Rechnung");
        assert_eq!(value[0]["options"]["rename_template"], "{stem}.{extension}");
        assert_eq!(output.last(), Some(&b'\n'));
    }

    #[test]
    fn text_keeps_one_line_per_rule_and_empty_json_is_an_array() {
        let mut output = Vec::new();
        write_rules(&mut output, &[example_rule()], false).unwrap();
        let text = String::from_utf8(output).unwrap();
        assert_eq!(text.lines().count(), 2);
        assert!(text.contains("12\tfalse\tmove\t"));
        assert!(text.contains("\\nGröße"));

        let mut output = Vec::new();
        write_rules(&mut output, &[], true).unwrap();
        assert_eq!(String::from_utf8(output).unwrap(), "[]\n");
    }
}
