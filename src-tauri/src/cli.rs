use crate::db::{self, Rule};
use std::collections::HashSet;
use std::error::Error;
use std::ffi::OsString;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const LIST_USAGE: &str = "mouzi --list-rules [--json]";
const FORCE_USAGE: &str =
    "mouzi --force-rule <name> (-- <paths> | --json <array-or-file> | --files-from <file>)";

/// Handle commands that do not start Tauri or its single-instance plugin.
pub fn run_if_requested() -> Option<ExitCode> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "--help") {
        #[cfg(target_os = "windows")]
        attach_parent_console();
        return Some(match write_help(&mut io::stdout().lock()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("mouzi: failed to write help: {error}");
                ExitCode::FAILURE
            }
        });
    }

    if let Some((_, args)) = args.split_first().filter(|(arg, _)| *arg == "--force-rule") {
        #[cfg(target_os = "windows")]
        attach_parent_console();
        return Some(run_force_rule(args));
    }

    let options = match parse_args(&args) {
        Ok(None) => return None,
        result => result,
    };

    #[cfg(target_os = "windows")]
    attach_parent_console();

    let json = match options {
        Ok(Some(json)) => json,
        Err(error) => {
            eprintln!("mouzi: {error}\nUsage: {LIST_USAGE}");
            return Some(ExitCode::from(2));
        }
        Ok(None) => unreachable!(),
    };

    let result = (|| -> Result<(), Box<dyn Error>> {
        let data_dir =
            crate::app_data_dir().ok_or("Could not locate the application data directory")?;
        let rules = load_rules(&db::database_path(&data_dir))?;
        write_rules(&mut io::stdout().lock(), rules, json)
    })();

    Some(match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("mouzi: failed to list rules: {error}");
            ExitCode::FAILURE
        }
    })
}

fn write_help(output: &mut impl Write) -> io::Result<()> {
    writeln!(
        output,
        "Usage:
  mouzi
      Start the graphical application.
  mouzi --help
      Show this help and exit.
  {LIST_USAGE}
      List saved rules. --json writes every rule as JSON, including duplicate names.
      The text list shows each name once, preferring the first enabled rule by priority and ID.
  {FORCE_USAGE}
      Apply one named rule directly, skipping its filename regex and file type filter.
      If names are duplicated, the first enabled rule by priority and ID is used.
      For this command, JSON is input: a UTF-8 array of absolute file paths.
      --files-from reads that array from a file.
  mouzi --add-folder <path>
      Open the settings with the folder path filled in."
    )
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

fn retain_first_rule_per_name(rules: &mut Vec<Rule>) {
    let enabled_names: HashSet<_> = rules
        .iter()
        .filter(|rule| rule.enabled)
        .map(|rule| rule.name.clone())
        .collect();
    let mut seen_names = HashSet::new();
    rules.retain(|rule| {
        (rule.enabled || !enabled_names.contains(&rule.name))
            && seen_names.insert(rule.name.clone())
    });
}

fn run_force_rule(args: &[OsString]) -> ExitCode {
    let (name, paths) = match parse_force_rule(args) {
        Ok(request) => request,
        Err(error) => {
            eprintln!("mouzi: {error}\nUsage: {FORCE_USAGE}");
            return ExitCode::from(2);
        }
    };
    let result = (|| -> Result<_, Box<dyn Error>> {
        let data_dir =
            crate::app_data_dir().ok_or("Could not locate the application data directory")?;
        db::open_database_for_force_rule(&db::database_path(&data_dir))?;
        Ok(crate::operations::force_rule(name, paths)?)
    })();

    match result {
        Ok(failures) if failures.is_empty() => ExitCode::SUCCESS,
        Ok(failures) => {
            for (file, error) in failures {
                eprintln!("mouzi: {:?}: {error}", file);
            }
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("mouzi: --force-rule: {error}");
            ExitCode::FAILURE
        }
    }
}

fn parse_force_rule(args: &[OsString]) -> Result<(&str, Vec<PathBuf>), Box<dyn Error>> {
    let Some((name, input)) = args.split_first() else {
        return Err("Missing rule name".into());
    };
    let name = name
        .to_str()
        .filter(|name| !name.trim().is_empty())
        .ok_or("The rule name must be nonempty UTF-8")?;
    let (paths, require_absolute) = match input {
        [separator, files @ ..] if separator == "--" => (
            files
                .iter()
                .map(|file| file.to_str().ok_or("File paths must be UTF-8"))
                .collect::<Result<Vec<_>, _>>()?
                .into_iter()
                .map(str::to_owned)
                .collect(),
            false,
        ),
        [flag, value] if flag == "--json" || flag == "--files-from" => {
            let json = match value.to_str() {
                Some(array) if flag == "--json" && array.trim_start().starts_with('[') => {
                    array.to_owned()
                }
                _ => std::fs::read_to_string(value)
                    .map_err(|error| format!("Could not read file list {value:?}: {error}"))?,
            };
            let json = json.strip_prefix('\u{feff}').unwrap_or(&json);
            (serde_json::from_str::<Vec<String>>(json)?, true)
        }
        _ => return Err("Specify files after -- or provide one JSON file list".into()),
    };
    if paths.is_empty() {
        return Err("Select at least one file".into());
    }
    let cwd = std::env::current_dir()?;
    let paths = paths
        .into_iter()
        .map(|path| {
            if path.is_empty() || path.contains('\0') {
                return Err("File paths must be nonempty and cannot contain NUL");
            }
            let path = PathBuf::from(path);
            if path.is_absolute() {
                Ok(path)
            } else if require_absolute
                || path.has_root()
                || path
                    .components()
                    .next()
                    .is_some_and(|part| matches!(part, std::path::Component::Prefix(_)))
            {
                Err("Use absolute file paths in JSON lists and for drive-qualified paths")
            } else {
                Ok(cwd.join(path))
            }
        })
        .collect::<Result<_, _>>()?;
    Ok((name, paths))
}

fn write_rules(
    output: &mut impl Write,
    mut rules: Vec<Rule>,
    json: bool,
) -> Result<(), Box<dyn Error>> {
    if json {
        serde_json::to_writer_pretty(&mut *output, &rules)?;
        writeln!(output)?;
    } else {
        retain_first_rule_per_name(&mut rules);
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
    fn force_rule_accepts_direct_paths_and_json_input_but_rejects_empty_or_relative_json() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("Rechnung Größe.txt");
        let json = serde_json::to_string(&[&file]).unwrap();
        let list = directory.path().join("selected files.json");
        std::fs::write(&list, format!("\u{feff}{json}")).unwrap();
        for input in [
            args(&["Rechnungen", "--", file.to_str().unwrap()]),
            args(&["Rechnungen", "--json", &json]),
            args(&["Rechnungen", "--json", list.to_str().unwrap()]),
            args(&["Rechnungen", "--files-from", list.to_str().unwrap()]),
        ] {
            assert_eq!(
                parse_force_rule(&input).unwrap(),
                ("Rechnungen", vec![file.clone()])
            );
        }
        assert!(list.exists());
        assert!(parse_force_rule(&args(&["Rechnungen", "--"])).is_err());
        assert!(parse_force_rule(&args(&["Rechnungen", "--json", "[]"])).is_err());
        assert!(parse_force_rule(&args(&["Rechnungen", "--json", r#"["relative.txt"]"#])).is_err());
        assert!(
            parse_force_rule(&args(&["Rechnungen", "--json", &json, "--", "extra.txt"])).is_err()
        );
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
    fn list_preserves_duplicate_names_in_json_and_deduplicates_text() {
        let mut disabled = example_rule();
        disabled.name = "Invoices".into();
        let mut first = disabled.clone();
        first.id = Some(13);
        first.enabled = true;
        let mut duplicate = first.clone();
        duplicate.id = Some(14);
        let mut differently_cased = first.clone();
        differently_cased.id = Some(15);
        differently_cased.name = "invoices".into();
        let mut disabled_only = example_rule();
        disabled_only.id = Some(16);
        disabled_only.name = "Disabled only".into();
        let mut disabled_duplicate = disabled_only.clone();
        disabled_duplicate.id = Some(17);
        let rules = vec![
            disabled,
            first,
            duplicate,
            differently_cased,
            disabled_only,
            disabled_duplicate,
        ];
        let mut output = Vec::new();
        write_rules(&mut output, rules.clone(), true).unwrap();
        let json_rules: Vec<Rule> = serde_json::from_slice(&output).unwrap();
        assert_eq!(
            json_rules.iter().map(|rule| rule.id).collect::<Vec<_>>(),
            vec![Some(12), Some(13), Some(14), Some(15), Some(16), Some(17)]
        );

        output.clear();
        write_rules(&mut output, rules, false).unwrap();
        let text = String::from_utf8(output).unwrap();
        assert_eq!(
            text.lines().skip(1).collect::<Vec<_>>(),
            [
                "13\ttrue\tmove\tInvoices",
                "15\ttrue\tmove\tinvoices",
                "16\tfalse\tmove\tDisabled only",
            ]
        );
    }

    #[test]
    fn json_is_valid_and_preserves_rule_fields_and_unicode() {
        let mut output = Vec::new();
        write_rules(&mut output, vec![example_rule()], true).unwrap();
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
        write_rules(&mut output, vec![example_rule()], false).unwrap();
        let text = String::from_utf8(output).unwrap();
        assert_eq!(text.lines().count(), 2);
        assert!(text.contains("12\tfalse\tmove\t"));
        assert!(text.contains("\\nGröße"));

        let mut output = Vec::new();
        write_rules(&mut output, Vec::new(), true).unwrap();
        assert_eq!(String::from_utf8(output).unwrap(), "[]\n");
    }
}
