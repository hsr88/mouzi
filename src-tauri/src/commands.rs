use crate::db::*;
use crate::ignore::{load_mouziignore, save_mouziignore};
use crate::rules::{process_file_locked, scan_folder_locked};
use crate::AppState;
use serde::Serialize;
use std::path::Path;
use std::time::Instant;
use tauri::{AppHandle, Manager};
#[cfg(not(all(windows, feature = "msix-store")))]
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_notification::NotificationExt;

async fn with_gui_operations_lock<T: Send + 'static>(
    operation: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = crate::operations::lock_operations_for_gui()?;
        operation()
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn preview_cmd(paths: Option<Vec<String>>) -> Result<crate::operations::Preview, String> {
    tauri::async_runtime::spawn_blocking(move || crate::operations::preview(paths))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn apply_preview_cmd(
    id: String,
    selected: Vec<String>,
) -> Result<Vec<crate::operations::OperationResult>, String> {
    tauri::async_runtime::spawn_blocking(move || crate::operations::apply(&id, &selected))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn discard_preview_cmd(id: String) {
    crate::operations::discard(&id);
}

#[tauri::command]
pub fn history_cmd(filter: crate::operations::HistoryFilter) -> Result<Vec<ActionLog>, String> {
    crate::operations::history(&filter)
}

#[tauri::command]
pub async fn undo_selected_cmd(
    ids: Vec<i64>,
    app: AppHandle,
) -> Result<Vec<crate::operations::OperationResult>, String> {
    with_gui_operations_lock(move || Ok(undo_selected(ids, &app.state::<AppState>()))).await
}

fn undo_selected(mut ids: Vec<i64>, state: &AppState) -> Vec<crate::operations::OperationResult> {
    ids.sort_unstable_by(|a, b| b.cmp(a));
    ids.dedup();
    let mut results = Vec::new();
    for id in ids {
        let source: String = get_db()
            .lock()
            .unwrap()
            .query_row(
                "SELECT source_path FROM action_logs WHERE id=?1",
                [id],
                |r| r.get(0),
            )
            .unwrap_or_default();
        state
            .ignored_files
            .lock()
            .unwrap()
            .insert(source.clone(), Instant::now());
        let result = crate::operations::undo_one(id);
        results.push(crate::operations::OperationResult {
            id: id.to_string(),
            source,
            success: result.is_ok(),
            error: result.err(),
        });
    }
    results
}

#[tauri::command]
pub async fn set_only_new_cmd(app: AppHandle, id: i64, enabled: bool) -> Result<(), String> {
    with_gui_operations_lock(move || {
        set_only_new(id, enabled)?;
        app.state::<AppState>()
            .watcher
            .lock()
            .unwrap()
            .refresh(app.clone())
    })
    .await
}

#[tauri::command]
pub fn show_review_cmd(app: tauri::AppHandle, paths: Vec<String>) {
    *app.state::<AppState>().review_request.lock().unwrap() = Some(paths);
    crate::tray::show_settings_window(&app);
    use tauri::Emitter;
    let _ = app.emit("open-review", ());
}

#[tauri::command]
pub fn take_review_request_cmd(state: tauri::State<AppState>) -> Option<Vec<String>> {
    state.review_request.lock().unwrap().take()
}

#[tauri::command]
pub fn take_add_folder_request_cmd(state: tauri::State<AppState>) -> Option<String> {
    state.add_folder_request.lock().unwrap().take()
}

#[tauri::command]
pub fn explorer_integration_cmd(enabled: bool) -> Result<(), String> {
    if cfg!(feature = "msix-store") {
        return Err("Explorer integration is unavailable in the Microsoft Store edition".into());
    }
    crate::integration::set_enabled(enabled)
}

#[tauri::command]
pub fn explorer_integration_status_cmd() -> (bool, bool) {
    if cfg!(feature = "msix-store") {
        return (false, false);
    }
    (cfg!(target_os = "windows"), crate::integration::enabled())
}

#[tauri::command]
pub fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

#[tauri::command]
pub fn get_system_language() -> String {
    let locale = sys_locale::get_locale().unwrap_or_else(|| "en".to_string());
    map_system_locale(&locale).to_string()
}

fn map_system_locale(locale: &str) -> &'static str {
    let normalized = locale.replace('_', "-").to_lowercase();
    let mut parts = normalized.split('-');
    let language = parts.next().unwrap_or("en");

    if language == "zh" {
        let variants: Vec<&str> = parts.collect();

        if variants.contains(&"hant") {
            return "en";
        }
        if variants.contains(&"hans") {
            return "zh-CN";
        }
        if variants
            .iter()
            .any(|part| matches!(*part, "tw" | "hk" | "mo"))
        {
            return "en";
        }
        if variants.iter().any(|part| matches!(*part, "cn" | "sg")) {
            return "zh-CN";
        }

        return "en";
    }

    match language {
        "pl" => "pl",
        "it" => "it",
        "de" => "de",
        "fr" => "fr",
        "ru" => "ru",
        "ja" => "ja",
        "es" => "es",
        "uk" => "uk",
        "vi" => "vi",
        _ => "en",
    }
}

#[cfg(test)]
mod locale_tests {
    use super::map_system_locale;

    #[test]
    fn maps_simplified_chinese_variants_to_zh_cn() {
        for locale in ["zh-CN", "zh-SG", "zh-Hans", "zh-Hans-CN", "zh_CN"] {
            assert_eq!(map_system_locale(locale), "zh-CN", "locale: {locale}");
        }
    }

    #[test]
    fn falls_back_for_traditional_and_ambiguous_chinese_locales() {
        for locale in ["zh-TW", "zh-HK", "zh-MO", "zh-Hant", "zh-Hant-TW", "zh"] {
            assert_eq!(map_system_locale(locale), "en", "locale: {locale}");
        }
    }

    #[test]
    fn preserves_existing_supported_language_mapping() {
        assert_eq!(map_system_locale("pl-PL"), "pl");
        assert_eq!(map_system_locale("ja_JP"), "ja");
        assert_eq!(map_system_locale("en-US"), "en");
    }
}

#[tauri::command]
pub async fn test_rule_cmd(
    rule: Rule,
    path: String,
) -> Result<crate::rule_tools::TestResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::rule_tools::test_rule(rule, Path::new(&path))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub fn get_rules_cmd() -> Result<Vec<Rule>, String> {
    get_rules().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn add_rule_cmd(rule: Rule) -> Result<i64, String> {
    with_gui_operations_lock(move || add_rule(&rule).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn update_rule_cmd(rule: Rule) -> Result<(), String> {
    with_gui_operations_lock(move || update_rule(&rule).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn delete_rule_cmd(id: i64) -> Result<(), String> {
    with_gui_operations_lock(move || delete_rule(id).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub fn get_folders_cmd() -> Result<Vec<WatchedFolder>, String> {
    get_watched_folders().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn add_folder_cmd(
    app: AppHandle,
    path: String,
    mode: String,
    only_new: Option<bool>,
) -> Result<i64, String> {
    if !is_valid_folder_mode(&mode) {
        return Err("Invalid folder mode".into());
    }
    with_gui_operations_lock(move || add_folder_locked(app, path, &mode, only_new.unwrap_or(false)))
        .await
}

fn add_folder_locked(
    app: AppHandle,
    path: String,
    mode: &str,
    only_new: bool,
) -> Result<i64, String> {
    let path = std::fs::canonicalize(&path).map_err(|e| e.to_string())?;
    if !path.is_dir() {
        return Err("Select an existing folder".into());
    }
    if get_watched_folders()
        .map_err(|e| e.to_string())?
        .iter()
        .any(|f| std::fs::canonicalize(&f.path).ok().as_ref() == Some(&path))
    {
        return Err("This folder is already watched".into());
    }
    let path = path.to_string_lossy();
    let path = if let Some(unc) = path.strip_prefix("\\\\?\\UNC\\") {
        format!("\\\\{unc}")
    } else {
        path.strip_prefix("\\\\?\\").unwrap_or(&path).to_string()
    };
    let initial_mode = if only_new { FOLDER_MODE_PAUSED } else { mode };
    let id = add_watched_folder(&path, initial_mode).map_err(|e| e.to_string())?;
    if only_new {
        set_only_new(id, true)?;
        update_folder_mode(id, mode).map_err(|e| e.to_string())?;
    }
    if let Some(state) = app.try_state::<crate::AppState>() {
        let mut watcher = state.watcher.lock().unwrap();
        let _ = watcher.refresh(app.clone());
    }
    Ok(id)
}

#[tauri::command]
pub async fn remove_folder_cmd(app: AppHandle, id: i64) -> Result<(), String> {
    with_gui_operations_lock(move || {
        remove_watched_folder(id).map_err(|e| e.to_string())?;
        if let Some(state) = app.try_state::<crate::AppState>() {
            let mut watcher = state.watcher.lock().unwrap();
            let _ = watcher.refresh(app.clone());
        }
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn update_folder_mode_cmd(app: AppHandle, id: i64, mode: String) -> Result<(), String> {
    if !is_valid_folder_mode(&mode) {
        return Err(format!("Invalid folder mode: {}", mode));
    }
    with_gui_operations_lock(move || update_folder_mode_and_watcher(app, id, mode)).await
}

fn update_folder_mode_and_watcher(app: AppHandle, id: i64, mode: String) -> Result<(), String> {
    let old_mode = get_watched_folders()
        .ok()
        .and_then(|folders| folders.into_iter().find(|f| f.id == Some(id)))
        .map(|f| f.mode);

    update_folder_mode(id, &mode).map_err(|e| e.to_string())?;

    if let Some(state) = app.try_state::<crate::AppState>() {
        let mut watcher = state.watcher.lock().unwrap();

        // If switching from manual to silent, flush collected files into the auto queue.
        if is_folder_auto_mode(&mode) {
            if let Some(ref old) = old_mode {
                if is_folder_manual_mode(old) {
                    if let Some(folder) = get_watched_folders()
                        .ok()
                        .and_then(|folders| folders.into_iter().find(|f| f.id == Some(id)))
                    {
                        watcher.flush_manual_to_pending(&folder.path);
                    }
                }
            }
        }

        let _ = watcher.refresh(app.clone());
    }
    Ok(())
}

#[tauri::command]
pub fn get_logs_cmd(limit: i64) -> Result<Vec<ActionLog>, String> {
    get_recent_logs(limit).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_stats_cmd() -> Result<Vec<(String, i64)>, String> {
    get_weekly_stats().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn undo_action_cmd(id: i64, app: AppHandle) -> Result<bool, String> {
    with_gui_operations_lock(move || {
        let source: String = get_db()
            .lock()
            .unwrap()
            .query_row(
                "SELECT source_path FROM action_logs WHERE id=?1",
                [id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        app.state::<AppState>()
            .ignored_files
            .lock()
            .unwrap()
            .insert(source, Instant::now());
        crate::operations::undo_one(id)
    })
    .await
}

#[tauri::command]
pub async fn undo_all_cmd(app: AppHandle) -> Result<i32, String> {
    with_gui_operations_lock(move || {
        let ids = get_recent_logs(-1)
            .map_err(|e| e.to_string())?
            .into_iter()
            .filter(|l| !l.undone && ["move", "rename"].contains(&l.action.as_str()))
            .filter_map(|l| l.id)
            .collect();
        let results = undo_selected(ids, &app.state::<AppState>());
        if results.iter().any(|r| !r.success) {
            return Err(serde_json::to_string(&results).unwrap());
        }
        Ok(results.len() as i32)
    })
    .await
}

/// Return the current app version and release date.
#[tauri::command]
pub fn get_version_cmd(app: AppHandle) -> Result<(String, String), String> {
    let version = app.package_info().version.to_string();
    if cfg!(feature = "msix-test") {
        return Ok((format!("{version} (MSIX test)"), "2026-10-17".into()));
    }
    let release_date = "2026-12-19".to_string();
    Ok((version, release_date))
}

#[tauri::command]
pub async fn get_settings_cmd() -> Result<AppSettings, String> {
    #[allow(unused_mut)]
    let mut settings = get_settings().map_err(|e| e.to_string())?;
    #[cfg(all(windows, feature = "msix-store", not(feature = "msix-test"), not(test)))]
    {
        settings.autostart = crate::store::autostart_enabled()?;
    }
    Ok(settings)
}

#[tauri::command]
pub fn update_settings_cmd(mut settings: AppSettings) -> Result<(), String> {
    if cfg!(feature = "msix-test") {
        settings.autostart = false;
        settings.auto_update_enabled = false;
    }
    #[cfg(all(windows, feature = "msix-store", not(feature = "msix-test"), not(test)))]
    {
        settings.auto_update_enabled = false;
        settings.autostart = crate::store::autostart_enabled()?;
    }
    update_settings(&settings).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn clear_logs_cmd() -> Result<(), String> {
    clear_logs().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn scan_folder_cmd(path: String) -> Result<Vec<(String, String, String)>, String> {
    with_gui_operations_lock(move || {
        let folders = get_watched_folders().map_err(|e| e.to_string())?;
        if folders
            .iter()
            .find(|f| f.path == path)
            .map(|f| is_folder_paused_mode(&f.mode))
            .unwrap_or(false)
        {
            return Ok(vec![]);
        }
        scan_folder_locked(&path, &crate::operations::new_run_id(), "manual")
    })
    .await
}

#[tauri::command]
pub async fn scan_selected_files_cmd(
    paths: Vec<String>,
) -> Result<Vec<(String, String, String)>, String> {
    with_gui_operations_lock(move || scan_selected_files_locked(paths)).await
}

fn scan_selected_files_locked(paths: Vec<String>) -> Result<Vec<(String, String, String)>, String> {
    let manual_folders: Vec<String> = get_watched_folders()
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|folder| folder.enabled && is_folder_manual_mode(&folder.mode))
        .map(|folder| folder.path)
        .collect();

    let mut results = Vec::new();
    for path in paths {
        let path = std::path::PathBuf::from(path);
        let parent = path
            .parent()
            .map(|value| value.to_string_lossy().to_string())
            .unwrap_or_default();
        if !manual_folders.iter().any(|folder| folder == &parent) || !path.is_file() {
            continue;
        }

        if let Some((rule, destination)) = process_file_locked(&path, true)? {
            let file_name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            results.push((file_name, rule.name, destination.unwrap_or_default()));
        }
    }
    Ok(results)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveImportSummary {
    pub extracted_count: usize,
    pub sorted_count: usize,
    pub staging_path: String,
    pub results: Vec<(String, String, String)>,
}

#[tauri::command]
pub async fn import_archive_cmd(path: String) -> Result<ArchiveImportSummary, String> {
    with_gui_operations_lock(move || {
        let extraction = crate::archive::extract_archive(Path::new(&path))?;
        let staging_path = extraction.staging_dir.to_string_lossy().to_string();
        let results =
            scan_folder_locked(&staging_path, &crate::operations::new_run_id(), "archive")?;

        Ok(ArchiveImportSummary {
            extracted_count: extraction.extracted_files,
            sorted_count: results.len(),
            staging_path,
            results,
        })
    })
    .await
}

#[tauri::command]
pub fn open_folder_cmd(path: String) -> Result<(), String> {
    if path.is_empty() {
        return Err("Path is empty".to_string());
    }
    eprintln!("[open_folder_cmd] opening: {}", path);
    #[cfg(target_os = "windows")]
    {
        if path.starts_with("http://") || path.starts_with("https://") {
            tauri_plugin_opener::open_url(&path, None::<&str>).map_err(|e| e.to_string())?;
        } else {
            // Normalize to backslashes - Windows Explorer requires them
            let win_path = path.replace('/', "\\");
            std::process::Command::new("explorer.exe")
                .arg(win_path)
                .spawn()
                .map_err(|e| e.to_string())?;
        }
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&path)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(&path)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub fn get_downloads_folder() -> String {
    directories::UserDirs::new()
        .and_then(|d| d.download_dir().map(|p| p.to_string_lossy().to_string()))
        .unwrap_or_else(|| {
            if cfg!(target_os = "windows") {
                "C:/Users".to_string()
            } else {
                std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string())
            }
        })
}

#[tauri::command]
pub fn initialize_defaults_cmd() -> Result<(), String> {
    let downloads = get_downloads_folder();
    add_watched_folder(&downloads, FOLDER_MODE_SILENT).map_err(|e| e.to_string())?;
    insert_default_rules(&downloads).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn close_popup(app: AppHandle) {
    if let Some(window) = app.get_webview_window("popup") {
        if cfg!(windows) {
            // The tray recreates the popup on demand, with fresh database state.
            let _ = window.close();
        } else {
            let _ = window.hide();
        }
    }
}

#[tauri::command]
pub fn close_settings(app: AppHandle) {
    if let Some(window) = app.get_webview_window("settings") {
        let _ = window.close();
    }
}

#[tauri::command]
pub fn show_notification(app: AppHandle, title: String, body: String) {
    let _ = app.notification().builder().title(title).body(body).show();
}

#[tauri::command]
pub async fn enable_autostart_cmd(app: AppHandle) -> Result<(), String> {
    if cfg!(feature = "msix-test") {
        return Err("Autostart is unavailable in the MSIX test package".into());
    }
    #[cfg(all(windows, feature = "msix-store"))]
    {
        let _ = app;
        crate::store::set_autostart(true)
    }
    #[cfg(not(all(windows, feature = "msix-store")))]
    {
        app.autolaunch().enable().map_err(|e| e.to_string())
    }
}

#[tauri::command]
pub async fn disable_autostart_cmd(app: AppHandle) -> Result<(), String> {
    if cfg!(feature = "msix-test") {
        return Ok(());
    }
    #[cfg(all(windows, feature = "msix-store"))]
    {
        let _ = app;
        crate::store::set_autostart(false)
    }
    #[cfg(not(all(windows, feature = "msix-store")))]
    {
        app.autolaunch().disable().map_err(|e| e.to_string())
    }
}

#[tauri::command]
pub async fn is_autostart_enabled_cmd(app: AppHandle) -> Result<bool, String> {
    if cfg!(feature = "msix-test") {
        return Ok(false);
    }
    #[cfg(all(windows, feature = "msix-store"))]
    {
        let _ = app;
        crate::store::autostart_enabled()
    }
    #[cfg(not(all(windows, feature = "msix-store")))]
    {
        app.autolaunch().is_enabled().map_err(|e| e.to_string())
    }
}

#[tauri::command]
pub fn load_mouziignore_cmd(folder_path: String) -> Result<Vec<String>, String> {
    Ok(load_mouziignore(&folder_path))
}

#[tauri::command]
pub fn save_mouziignore_cmd(folder_path: String, patterns: Vec<String>) -> Result<(), String> {
    save_mouziignore(&folder_path, &patterns)
}

/// Returns and clears the pending folder path that should be opened after a notification click.
/// The frontend calls this when the popup is shown/focused to handle the in-app flow as a backup.
#[tauri::command]
pub fn get_pending_open_folder_cmd(state: tauri::State<AppState>) -> Option<String> {
    state.pending_open_folder.lock().unwrap().take()
}

#[tauri::command]
pub fn show_popup_cmd(app: AppHandle) {
    crate::tray::show_popup_window(&app);
}

/// Return files detected in manual-mode folders that are waiting for Organize Now.
#[tauri::command]
pub fn get_pending_files_cmd(
    state: tauri::State<AppState>,
) -> Result<Vec<(String, String)>, String> {
    let watcher = state.watcher.lock().unwrap();
    Ok(watcher.get_pending_files())
}

/// Refresh all folder watchers. Useful after changing folder modes.
#[tauri::command]
pub fn refresh_watcher_cmd(app: AppHandle) -> Result<(), String> {
    if let Some(state) = app.try_state::<crate::AppState>() {
        let mut watcher = state.watcher.lock().unwrap();
        watcher.refresh(app.clone()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Get the current scheduled-clean settings.
#[tauri::command]
pub fn get_schedule_cmd() -> Result<ScheduleSettings, String> {
    let settings = get_settings().map_err(|e| e.to_string())?;
    Ok(ScheduleSettings {
        schedule_enabled: settings.schedule_enabled,
        schedule_times_per_day: settings.schedule_times_per_day,
        schedule_time_1: settings.schedule_time_1,
        schedule_time_2: settings.schedule_time_2,
        schedule_time_3: settings.schedule_time_3,
        schedule_time_4: settings.schedule_time_4,
    })
}

/// Update scheduled-clean settings.
#[tauri::command]
pub fn update_schedule_cmd(schedule: ScheduleSettings) -> Result<(), String> {
    let mut settings = get_settings().map_err(|e| e.to_string())?;
    settings.schedule_enabled = schedule.schedule_enabled;
    settings.schedule_times_per_day = schedule.schedule_times_per_day.clamp(1, 4);
    settings.schedule_time_1 = schedule.schedule_time_1;
    settings.schedule_time_2 = schedule.schedule_time_2;
    settings.schedule_time_3 = schedule.schedule_time_3;
    settings.schedule_time_4 = schedule.schedule_time_4;
    #[cfg(all(windows, feature = "msix-store", not(feature = "msix-test"), not(test)))]
    {
        settings.auto_update_enabled = false;
        settings.autostart = crate::store::autostart_enabled()?;
    }
    update_settings(&settings).map_err(|e| e.to_string())
}

/// Export all rules to a JSON file at the given path.
#[tauri::command]
pub fn export_rules_cmd(path: String) -> Result<(), String> {
    let rules = get_rules().map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(&rules).map_err(|e| e.to_string())?;
    std::fs::write(&path, json).map_err(|e| e.to_string())?;
    Ok(())
}

/// Import rules from a JSON file at the given path.
/// If `replace` is true, all existing rules are removed before inserting.
/// Each imported rule is inserted with `id` set to None to avoid collisions.
#[tauri::command]
pub async fn import_rules_cmd(path: String, replace: bool) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let data = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let rules: Vec<Rule> = serde_json::from_str(&data).map_err(|e| e.to_string())?;
        let _guard = crate::operations::lock_operations_for_gui()?;
        import_rules(&rules, replace)
    })
    .await
    .map_err(|error| error.to_string())?
}
