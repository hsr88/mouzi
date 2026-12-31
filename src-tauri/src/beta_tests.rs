use crate::{db, operations as op, rules};
use once_cell::sync::Lazy;
use std::{
    fs,
    path::PathBuf,
    sync::{Mutex, MutexGuard},
};

static DATABASE: Lazy<Mutex<()>> = Lazy::new(|| {
    let path = std::env::temp_dir().join(format!("mouzi-beta-tests-db-{}", op::new_run_id()));
    fs::create_dir_all(&path).unwrap();
    db::init_db(path).unwrap();
    #[cfg(feature = "msix-test")]
    {
        let settings = db::get_settings().unwrap();
        assert!(!settings.autostart);
        assert!(!settings.auto_update_enabled);
        assert!(db::get_watched_folders().unwrap().is_empty());
    }
    Mutex::new(())
});
struct Fixture {
    root: PathBuf,
    _guard: MutexGuard<'static, ()>,
}

#[cfg(feature = "msix-test")]
#[test]
fn msix_test_rejects_updates_autostart_and_explorer_registration() {
    let _fixture = Fixture::new();
    let mut settings = db::get_settings().unwrap();
    settings.autostart = true;
    settings.auto_update_enabled = true;
    crate::commands::update_settings_cmd(settings).unwrap();
    let saved = db::get_settings().unwrap();
    assert!(!saved.autostart);
    assert!(!saved.auto_update_enabled);
    assert_eq!(
        crate::commands::explorer_integration_status_cmd(),
        (false, false)
    );
    assert!(crate::commands::explorer_integration_cmd(true).is_err());
    assert!(crate::commands::explorer_integration_cmd(false).is_err());
}
impl Fixture {
    fn new() -> Self {
        let guard = DATABASE.lock().unwrap_or_else(|p| p.into_inner());
        db::get_db().lock().unwrap().execute_batch("DELETE FROM rules; DELETE FROM watched_folders; DELETE FROM folder_baseline; DELETE FROM action_logs; DELETE FROM processed_files;").unwrap();
        let root = std::env::temp_dir().join(format!("mouzi-beta-fixture-{}", op::new_run_id()));
        fs::create_dir_all(&root).unwrap();
        db::add_watched_folder(root.to_str().unwrap(), "manual").unwrap();
        Self {
            root,
            _guard: guard,
        }
    }
    fn write(&self, name: &str, contents: &str) -> PathBuf {
        let path = self.root.join(name);
        fs::write(&path, contents).unwrap();
        path
    }
    fn rule(&self) -> db::Rule {
        serde_json::from_value(serde_json::json!({"id":null,"name":"Documents","priority":0,"enabled":true,"extensions":["txt"],"pattern":null,"destination":"Sorted","action":"move","folder_id":0})).unwrap()
    }
    fn apply_all(&self) -> Vec<op::OperationResult> {
        let p = op::preview(None).unwrap();
        op::apply(
            &p.id,
            &p.entries
                .iter()
                .filter(|e| e.error.is_none())
                .map(|e| e.id.clone())
                .collect::<Vec<_>>(),
        )
        .unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn gui_operations_wait_for_a_busy_profile_and_timeout_after_two_seconds() {
    let _fixture = Fixture::new();
    let held = op::lock_operations().unwrap();
    let started = std::time::Instant::now();
    assert_eq!(
        op::lock_operations_for_gui().unwrap_err(),
        "operations.busy"
    );
    assert!(started.elapsed() >= std::time::Duration::from_secs(2));
    drop(held);

    let held = op::lock_operations().unwrap();
    let waiter = std::thread::spawn(op::lock_operations_for_gui);
    std::thread::sleep(std::time::Duration::from_millis(350));
    drop(held);
    assert!(waiter.join().unwrap().is_ok());
}

#[test]
fn force_rule_bypasses_regex_and_file_type_but_still_checks_size() {
    let f = Fixture::new();
    let outside = tempfile::tempdir().unwrap();
    let write = |name, body| {
        let path = outside.path().join(name);
        fs::write(&path, body).unwrap();
        path
    };
    let selected = write("Sondername.txt", "valid");
    let wrong_type = write("Invoice_photo.jpg", "image");
    let too_small = write("tiny.txt", "x");
    let mut rule = f.rule();
    rule.pattern = Some("^Invoice_".into());
    rule.options.min_size = Some(3);
    db::add_rule(&rule).unwrap();
    assert!(!rules::matches_rule(
        &rules::scan_file(&selected).unwrap(),
        &rule
    ));
    assert!(!rules::matches_rule(
        &rules::scan_file(&wrong_type).unwrap(),
        &rule
    ));
    let mut competing = f.rule();
    competing.name = "Other rule".into();
    competing.priority = -1;
    competing.destination = "Other".into();
    db::add_rule(&competing).unwrap();
    let failures = op::force_rule(
        &rule.name,
        vec![
            selected.clone(),
            wrong_type.clone(),
            too_small.clone(),
            selected.clone(),
        ],
    )
    .unwrap();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].0, too_small);
    assert!(failures[0].1.contains("file size"));
    assert!(!selected.exists());
    assert_eq!(
        fs::read(outside.path().join("Sorted/Sondername.txt")).unwrap(),
        b"valid"
    );
    assert!(!outside.path().join("Other").exists());
    assert!(!wrong_type.exists());
    assert_eq!(
        fs::read(outside.path().join("Sorted/Invoice_photo.jpg")).unwrap(),
        b"image"
    );
    assert!(too_small.exists());
    let logs = db::get_recent_logs(-1).unwrap();
    assert_eq!(logs.len(), 2);
    assert!(logs.iter().all(|log| log.file_type == rule.name
        && log.trigger == "force-rule"
        && log.fingerprint.is_some()));
}

#[test]
fn force_rule_respects_scope_dates_and_rule_selection() {
    let f = Fixture::new();
    let outside = tempfile::tempdir().unwrap();
    let wrong_folder = outside.path().join("outside.txt");
    fs::write(&wrong_folder, b"outside").unwrap();
    let wrong_date = f.write("old.txt", "old");
    let mut rule = f.rule();
    rule.folder_id = db::get_watched_folders().unwrap()[0].id.unwrap();
    rule.options.modified_after = Some("9999-12-31".into());
    let id = db::add_rule(&rule).unwrap();
    rule.id = Some(id);
    let paths = vec![wrong_folder.clone(), wrong_date.clone()];
    let failures = op::force_rule(&rule.name, paths.clone()).unwrap();
    assert!(failures[0].1.contains("outside"));
    assert!(failures[1].1.contains("date"));
    rule.enabled = false;
    db::update_rule(&rule).unwrap();
    assert!(op::force_rule(&rule.name, paths.clone())
        .unwrap_err()
        .contains("disabled"));
    db::add_rule(&rule).unwrap();
    assert!(op::force_rule(&rule.name, paths.clone())
        .unwrap_err()
        .contains("disabled"));
    assert!(op::force_rule("Missing", paths)
        .unwrap_err()
        .contains("No rule"));
    assert!(wrong_folder.exists() && wrong_date.exists());
    assert!(db::get_recent_logs(-1).unwrap().is_empty());
}

#[test]
fn force_rule_uses_first_enabled_name_by_priority_then_id() {
    let f = Fixture::new();
    let mut lower_priority = f.rule();
    lower_priority.priority = 10;
    lower_priority.destination = "LowerPriority".into();
    db::add_rule(&lower_priority).unwrap();

    let mut disabled = f.rule();
    disabled.priority = -2;
    disabled.enabled = false;
    disabled.destination = "Disabled".into();
    db::add_rule(&disabled).unwrap();

    let mut first = f.rule();
    first.priority = -1;
    first.destination = "First".into();
    db::add_rule(&first).unwrap();

    let mut tied = first.clone();
    tied.destination = "LaterId".into();
    db::add_rule(&tied).unwrap();

    let source = f.write("selected.txt", "chosen");
    assert!(op::force_rule(&first.name, vec![source.clone()])
        .unwrap()
        .is_empty());
    assert!(!source.exists());
    assert_eq!(fs::read(f.root.join("First/selected.txt")).unwrap(), b"chosen");
    assert!(!f.root.join("Disabled").exists());
    assert!(!f.root.join("LowerPriority").exists());
    assert!(!f.root.join("LaterId").exists());
}

#[test]
fn scheduled_scan_respects_twelve_hour_grace_but_manual_scan_can_proceed() {
    let f = Fixture::new();
    let mut settings = db::get_settings().unwrap();
    let previous_grace = settings.grace_period_seconds;
    settings.grace_period_seconds = 12 * 60 * 60;
    db::update_settings(&settings).unwrap();
    let folder = db::get_watched_folders().unwrap()[0].id.unwrap();
    db::update_folder_mode(folder, "silent").unwrap();
    let mut rule = f.rule();
    rule.extensions = vec!["exe".into()];
    db::add_rule(&rule).unwrap();
    let source = f.write("installer.exe", "test download, not an executable");

    let results =
        rules::scan_folder_in_run(f.root.to_str().unwrap(), "grace-test", "scheduled").unwrap();
    settings.grace_period_seconds = previous_grace;
    db::update_settings(&settings).unwrap();
    assert!(
        results.is_empty(),
        "scheduled organization must wait for the grace period"
    );
    assert!(source.exists());
    assert!(db::get_recent_logs(-1).unwrap().is_empty());

    let results =
        rules::scan_folder_in_run(f.root.to_str().unwrap(), "manual-test", "manual").unwrap();
    assert_eq!(results.len(), 1);
    assert!(!source.exists());
    assert!(f.root.join("Sorted/installer.exe").exists());
}

#[test]
fn background_calls_cannot_bypass_grace_and_expired_files_still_move() {
    let f = Fixture::new();
    let mut settings = db::get_settings().unwrap();
    let previous_grace = settings.grace_period_seconds;
    settings.grace_period_seconds = 12 * 60 * 60;
    db::update_settings(&settings).unwrap();
    let folder = db::get_watched_folders().unwrap()[0].id.unwrap();
    db::update_folder_mode(folder, "silent").unwrap();
    db::add_rule(&f.rule()).unwrap();
    let source = f.write("fresh.txt", "still downloading");
    let auto = rules::process_file_in_run(&source, true, "grace", "automatic").unwrap();
    let scheduled = rules::process_file_in_run(&source, true, "grace", "scheduled").unwrap();
    let source_still_present = source.exists();
    let old = f.write("old.txt", "completed download");
    let old_time = std::time::SystemTime::now() - std::time::Duration::from_secs(13 * 60 * 60);
    fs::File::options()
        .write(true)
        .open(&old)
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(old_time))
        .unwrap();
    let moved = rules::scan_folder_in_run(f.root.to_str().unwrap(), "grace", "scheduled").unwrap();
    settings.grace_period_seconds = previous_grace;
    db::update_settings(&settings).unwrap();

    assert!(auto.is_none());
    assert!(scheduled.is_none());
    assert!(source_still_present && source.exists());
    assert_eq!(moved.len(), 1);
    assert!(f.root.join("Sorted/old.txt").exists());
}

#[cfg(windows)]
#[test]
fn file_read_by_another_process_is_deferred_until_handle_closes() {
    use std::os::windows::fs::OpenOptionsExt;
    let f = Fixture::new();
    let source = f.write("scanner.txt", "download");
    // Simulate a scanner that allows writes and renames while retaining a read handle.
    let reader = fs::File::options()
        .read(true)
        .share_mode(7)
        .open(&source)
        .unwrap();
    assert!(rules::is_file_locked(&source));
    drop(reader);
    assert!(!rules::is_file_locked(&source));
    assert_eq!(fs::read_to_string(source).unwrap(), "download");
}

#[test]
fn extension_normalization_storage_matching_and_import_atomicity() {
    let f = Fixture::new();
    let mut rule = f.rule();
    rule.extensions = vec![" exe, msi, ,".into()];
    let id = db::add_rule(&rule).unwrap();
    let stored: String = db::get_db()
        .lock()
        .unwrap()
        .query_row("SELECT extensions FROM rules WHERE id=?1", [id], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(stored, "exe,msi");
    let path = f.write("readme", "a genuinely extensionless text file");
    assert!(!rules::matches_rule(
        &rules::scan_file(&path).unwrap(),
        &rule
    ));
    db::get_db()
        .lock()
        .unwrap()
        .execute("UPDATE rules SET extensions='exe, msi,' WHERE id=?1", [id])
        .unwrap();
    assert_eq!(db::get_rules().unwrap()[0].extensions, vec!["exe", "msi"]);
    assert!(rules::find_matching_rule(&rules::scan_file(&path).unwrap()).is_none());
    rule.extensions = vec!["".into()];
    assert!(db::add_rule(&rule).is_err());
    assert!(db::import_rules(&[f.rule(), rule], true).is_err());
    assert_eq!(db::get_rules().unwrap().len(), 1);
    let mut wildcard = f.rule();
    wildcard.extensions = vec!["*".into()];
    assert!(rules::matches_rule(
        &rules::scan_file(&path).unwrap(),
        &wildcard
    ));
}

#[test]
fn draft_and_real_execution_share_dates_cleanup_collisions_and_undo() {
    use crate::rule_tools::{test_rule, TestResult};
    use std::time::{Duration, SystemTime};
    let f = Fixture::new();
    let source = f.write("  NOTES!   A.txt", "original");
    let file = fs::File::options().write(true).open(&source).unwrap();
    file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(946684800))
        .unwrap();
    drop(file);
    let mut rule = f.rule();
    assert!(
        rule.options.age.is_none()
            && rule.options.cleanup.is_none()
            && !rule.options.use_modified_date
    );
    rule.enabled = false;
    rule.destination = "Archive/{year}-Q{quarter}/{month}".into();
    rule.options = serde_json::from_value(serde_json::json!({
        "use_modified_date":true,
        "cleanup":{"case":"lower","separator":"hyphen","remove":"!"},
        "age":{"comparison":"older","amount":30,"unit":"days"}
    }))
    .unwrap();
    let folder = f.root.join("Archive/2000-Q1/01");
    assert!(matches!(
        test_rule(rule.clone(), &source).unwrap(),
        TestResult::Matched(_)
    ));
    assert!(!folder.exists());
    fs::create_dir_all(&folder).unwrap();
    let existing = folder.join("notes-a.txt");
    fs::write(&existing, "keep").unwrap();
    let expected = folder.join("notes-a (1).txt");
    let TestResult::Matched(proposed) = test_rule(rule.clone(), &source).unwrap() else {
        panic!()
    };
    assert_eq!(PathBuf::from(proposed), expected);
    assert!(source.exists() && !expected.exists());
    assert!(db::get_rules().unwrap().is_empty() && db::get_recent_logs(-1).unwrap().is_empty());
    rule.enabled = true;
    db::import_rules(&[rule.clone()], false).unwrap();
    let stored = db::get_rules().unwrap().pop().unwrap();
    assert_eq!(
        serde_json::to_value(stored.options).unwrap(),
        serde_json::to_value(&rule.options).unwrap()
    );
    assert!(f.apply_all()[0].success);
    assert_eq!(fs::read_to_string(&expected).unwrap(), "original");
    assert_eq!(fs::read_to_string(existing).unwrap(), "keep");
    assert!(op::undo_one(db::get_recent_logs(1).unwrap()[0].id.unwrap()).unwrap());
    assert!(source.exists() && !expected.exists());
}

#[test]
fn testing_never_executes_trash_and_force_rule_respects_age() {
    use crate::rule_tools::{test_rule, Comparison, FileAge, TestResult, Unit};
    let f = Fixture::new();
    let path = f.write("notes.txt", "do not change");
    let mut rule = f.rule();
    rule.action = "delete".into();
    assert!(matches!(
        test_rule(rule.clone(), &path).unwrap(),
        TestResult::Trash
    ));
    rule.action = "move".into();
    rule.options.age = Some(FileAge {
        comparison: Comparison::Older,
        amount: 1,
        unit: Unit::Months,
    });
    assert!(matches!(
        test_rule(rule.clone(), &path).unwrap(),
        TestResult::NoMatch
    ));
    db::add_rule(&rule).unwrap();
    assert!(!op::force_rule(&rule.name, vec![path.clone()])
        .unwrap()
        .is_empty());
    rule.options.age.as_mut().unwrap().amount = 0;
    assert!(db::import_rules(&[rule], true).is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), "do not change");
    assert!(db::get_recent_logs(-1).unwrap().is_empty());
}

#[test]
fn combined_conditions_validation_and_folder_scope() {
    let f = Fixture::new();
    let path = f.write("invoice.txt", "12345");
    let file = rules::scan_file(&path).unwrap();
    let mut rule = f.rule();
    rule.pattern = Some("^invoice".into());
    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
    rule.options.min_size = Some(5);
    rule.options.max_size = Some(5);
    rule.options.modified_after = Some(today.clone());
    rule.options.modified_before = Some(today);
    assert!(rules::matches_rule(&file, &rule));
    rule.options.min_size = Some(6);
    assert!(!rules::matches_rule(&file, &rule));
    assert!(rules::validate_rule(&rule).is_err());
    rule.options.min_size = Some(0);
    rule.pattern = Some("[".into());
    assert!(rules::validate_rule(&rule).is_err());
    rule.pattern = None;
    rule.options.modified_after = Some("invalid".into());
    assert!(rules::validate_rule(&rule).is_err());
    rule.options = Default::default();
    rule.folder_id = 99999;
    db::add_rule(&rule).unwrap();
    assert!(rules::find_matching_rule(&file).is_none());
}

#[test]
fn preview_selective_apply_changed_files_rules_and_conflicts() {
    let f = Fixture::new();
    let mut rule = f.rule();
    rule.id = Some(db::add_rule(&rule).unwrap());
    let a = f.write("a.txt", "alpha");
    let b = f.write("b.txt", "beta");
    let p = op::preview(None).unwrap();
    assert_eq!(p.entries.len(), 2);
    assert!(a.exists() && b.exists());
    assert!(!f.root.join("Sorted").exists());
    assert!(op::apply(&p.id, &[p.entries[0].id.clone()]).unwrap()[0].success);
    assert!(!a.exists());
    assert!(b.exists());
    assert!(op::apply(&p.id, &[]).is_err());
    let p = op::preview(None).unwrap();
    fs::write(&b, "changed").unwrap();
    assert!(!op::apply(&p.id, &[p.entries[0].id.clone()]).unwrap()[0].success);
    assert!(b.exists());
    let p = op::preview(None).unwrap();
    let dest = PathBuf::from(p.entries[0].destination.as_ref().unwrap());
    fs::write(&dest, "existing content").unwrap();
    assert!(!op::apply(&p.id, &[p.entries[0].id.clone()]).unwrap()[0].success);
    assert_eq!(fs::read_to_string(&dest).unwrap(), "existing content");
    assert!(b.exists());
    let p = op::preview(None).unwrap();
    assert!(p.entries[0]
        .destination
        .as_ref()
        .unwrap()
        .ends_with("b (1).txt"));
    rule.destination = "Elsewhere".into();
    db::update_rule(&rule).unwrap();
    assert!(!op::apply(&p.id, &[p.entries[0].id.clone()]).unwrap()[0].success);
    assert!(b.exists());
}

#[test]
fn runs_filters_safe_partial_undo_and_no_automatic_redo() {
    let f = Fixture::new();
    db::add_rule(&f.rule()).unwrap();
    let a = f.write("a.txt", "alpha");
    let b = f.write("b.txt", "beta");
    assert!(f.apply_all().iter().all(|r| r.success));
    let logs = db::get_recent_logs(-1).unwrap();
    assert_eq!(logs.len(), 2);
    assert_eq!(logs[0].run_id, logs[1].run_id);
    let a_log = logs.iter().find(|l| l.file_name == "a.txt").unwrap();
    let b_log = logs.iter().find(|l| l.file_name == "b.txt").unwrap();
    fs::write(&a, "new unrelated file").unwrap();
    assert_eq!(
        op::undo_one(a_log.id.unwrap()).unwrap_err(),
        "history.conflict"
    );
    assert!(op::undo_one(b_log.id.unwrap()).unwrap());
    assert!(b.exists());
    assert!(op::already_processed(&b).unwrap());
    let mut filter = op::HistoryFilter::default();
    filter.query = "b.".into();
    filter.rule = "documents".into();
    filter.extension = ".TXT".into();
    assert_eq!(op::history(&filter).unwrap().len(), 1);
    filter.from = "2099-01-01T00:00:00Z".into();
    assert!(op::history(&filter).unwrap().is_empty());
    fs::remove_file(&a).unwrap();
    fs::write(
        a_log.destination_path.as_ref().unwrap(),
        "modified after move",
    )
    .unwrap();
    assert_eq!(
        op::undo_one(a_log.id.unwrap()).unwrap_err(),
        "history.changed"
    );
    assert!(
        !db::get_recent_logs(-1)
            .unwrap()
            .iter()
            .find(|l| l.id == a_log.id)
            .unwrap()
            .undone
    );
    let folder = db::get_watched_folders().unwrap()[0].id.unwrap();
    db::update_folder_mode(folder, "silent").unwrap();
    assert!(rules::process_file_in_run(&b, true, "test", "automatic")
        .unwrap()
        .is_none());
    assert!(b.exists());
    db::clear_logs().unwrap();
    assert!(op::already_processed(&b).unwrap());
}

#[test]
fn rename_templates_collisions_no_loops_and_undo() {
    let f = Fixture::new();
    let mut rule = f.rule();
    rule.action = "rename".into();
    rule.options.rename_template = "renamed-{stem}.{extension}".into();
    db::add_rule(&rule).unwrap();
    let source = f.write("note.txt", "original");
    f.write("renamed-note.txt", "do not overwrite");
    let p = op::preview(Some(vec![source.to_string_lossy().into()])).unwrap();
    let dest = PathBuf::from(p.entries[0].destination.as_ref().unwrap());
    assert!(dest.ends_with("renamed-note (1).txt"));
    assert!(op::apply(&p.id, &[p.entries[0].id.clone()]).unwrap()[0].success);
    assert_eq!(dest.parent(), source.parent());
    assert!(op::already_processed(&dest).unwrap());
    assert!(op::preview(Some(vec![dest.to_string_lossy().into()]))
        .unwrap()
        .entries
        .is_empty());
    let log = db::get_recent_logs(-1).unwrap().remove(0);
    assert!(op::undo_one(log.id.unwrap()).unwrap());
    assert_eq!(fs::read_to_string(&source).unwrap(), "original");
    for template in ["../{stem}", "CON.txt", "{unknown}", "a:b", "foo."] {
        assert!(op::validate_template(template).is_err(), "{template}");
    }
}

#[test]
fn only_new_baseline_modes_suggest_and_suspicious_queue() {
    let f = Fixture::new();
    let mut rule = f.rule();
    rule.extensions = vec!["*".into()];
    db::add_rule(&rule).unwrap();
    let old = f.write("old.txt", "old");
    let id = db::get_watched_folders().unwrap()[0].id.unwrap();
    db::set_only_new(id, true).unwrap();
    let new = f.write("new.txt", "new");
    assert!(db::is_baseline_file(&old));
    assert!(!db::is_baseline_file(&new));
    db::update_folder_mode(id, "suggest").unwrap();
    assert!(db::get_watched_folders().unwrap()[0].only_new);
    assert!(rules::process_file_in_run(&new, true, "test", "scheduled")
        .unwrap()
        .is_none());
    let p = op::preview(None).unwrap();
    assert_eq!(p.entries.len(), 1);
    assert!(p.entries[0].source.ends_with("new.txt"));
    let suspicious = f.write("invoice.pdf.exe", "not an actual executable");
    assert!(op::suspicious_name(&suspicious));
    let p = op::preview(None).unwrap();
    assert!(
        p.entries
            .iter()
            .find(|e| e.source.ends_with("invoice.pdf.exe"))
            .unwrap()
            .warning
    );
    db::update_folder_mode(id, "silent").unwrap();
    assert!(
        rules::process_file_in_run(&suspicious, true, "test", "automatic")
            .unwrap()
            .is_none()
    );
    assert!(suspicious.exists());
    db::set_only_new(id, false).unwrap();
    assert!(!db::is_baseline_file(&old));
    db::set_only_new(id, true).unwrap();
    assert!(db::is_baseline_file(&new));
    assert!(db::add_watched_folder(f.root.to_str().unwrap(), "manual").is_err());
}

#[cfg(windows)]
#[test]
fn moving_preserves_mark_of_the_web_and_never_overwrites() {
    let f = Fixture::new();
    let source = f.write("download.txt", "content");
    let destination = f.root.join("moved.txt");
    let mark = "[ZoneTransfer]\r\nZoneId=3\r\n";
    fs::write(format!("{}:Zone.Identifier", source.display()), mark).unwrap();
    op::move_without_overwrite(&source, &destination).unwrap();
    assert_eq!(
        fs::read_to_string(format!("{}:Zone.Identifier", destination.display())).unwrap(),
        mark
    );
    let source = f.write("download.txt", "another");
    assert!(op::move_without_overwrite(&source, &destination).is_err());
    assert!(source.exists());
}
