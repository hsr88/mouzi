pub mod archive;
#[cfg(test)]
mod beta_tests;
pub mod cli;
pub mod commands;
pub mod db;
pub mod i18n;
pub mod ignore;
pub mod integration;
pub mod operations;
pub mod rule_tools;
pub mod rules;
pub mod scheduler;
#[cfg(all(windows, feature = "msix-store"))]
pub mod store;
pub mod tray;
pub mod watcher;

use commands::*;
use db::{init_db, FOLDER_MODE_SILENT};
use directories::ProjectDirs;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;
#[cfg(target_os = "macos")]
use tauri::ActivationPolicy;
use tauri::Manager;
#[cfg(not(feature = "msix-store"))]
use tauri_plugin_autostart::ManagerExt;
use watcher::FolderWatcher;

pub struct AppState {
    pub watcher: Arc<Mutex<FolderWatcher>>,
    pub ignored_files: Arc<Mutex<HashMap<String, Instant>>>,
    /// Last destination folder waiting to be opened when app is activated by notification click
    pub pending_open_folder: Arc<Mutex<Option<String>>>,
    pub scheduler: scheduler::Scheduler,
    pub review_request: Mutex<Option<Vec<String>>>,
    pub add_folder_request: Mutex<Option<String>>,
}

pub(crate) fn app_data_dir() -> Option<PathBuf> {
    let app_name = if cfg!(feature = "download-test") {
        "mouzi-download-test"
    } else if cfg!(feature = "msix-test") {
        "mouzi-msix-test"
    } else if cfg!(feature = "msix-store") {
        "mouzi-store"
    } else if env!("CARGO_PKG_VERSION").contains("beta") {
        "mouzi-beta"
    } else {
        "mouzi"
    };
    ProjectDirs::from("cc", "mouzi", app_name).map(|dirs| dirs.data_dir().to_path_buf())
}

fn app_context() -> tauri::Context<tauri::Wry> {
    let mut context = tauri::generate_context!();
    if cfg!(windows) {
        // The native tray owns the application lifetime. A hidden main window
        // would keep WebView2 alive even after the last visible window closes.
        let windows = &mut context.config_mut().app.windows;
        windows.retain(|window| window.label != "main");
    }
    context
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let ignored_files = Arc::new(Mutex::new(HashMap::new()));
    let pending_open_folder: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let builder = tauri::Builder::default();
    #[cfg(not(feature = "msix-store"))]
    let builder = builder
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--autostart"]),
        ));
    builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if integration::settings_requested(&args) {
                tray::show_settings_window(app);
                return;
            }
            if integration::handle_folder_args(app, &args) {
                return;
            }
            // When Windows activates the app (e.g. user clicked a notification),
            // open any pending folder first, then show the popup.
            if let Some(state) = app.try_state::<AppState>() {
                let folder = state.pending_open_folder.lock().unwrap().take();
                if let Some(path) = folder {
                    // Open the destination folder in Explorer robustly
                    #[cfg(target_os = "windows")]
                    {
                        let _ = std::process::Command::new("explorer.exe")
                            .arg(&path)
                            .spawn();
                    }
                    #[cfg(target_os = "macos")]
                    {
                        let _ = std::process::Command::new("open").arg(&path).spawn();
                    }
                    #[cfg(target_os = "linux")]
                    {
                        let _ = std::process::Command::new("xdg-open").arg(&path).spawn();
                    }
                }
            }
            #[cfg(feature = "msix-store")]
            if !args.iter().any(|arg| arg == "--autostart") {
                tray::show_settings_window(app);
                return;
            }
            tray::focus_existing_window(app);
        }))
        .manage(AppState {
            watcher: Arc::new(Mutex::new(FolderWatcher::new(
                ignored_files.clone(),
                pending_open_folder.clone(),
            ))),
            ignored_files,
            pending_open_folder,
            scheduler: scheduler::Scheduler::new(),
            review_request: Mutex::new(None),
            add_folder_request: Mutex::new(None),
        })
        .setup(|app| {
            // Hid app from dock on macOS
            #[cfg(target_os = "macos")]
            app.set_activation_policy(ActivationPolicy::Accessory);

            let app_handle = app.handle().clone();

            // Initialize database
            let msix_store = cfg!(feature = "msix-store");
            let beta = env!("CARGO_PKG_VERSION").contains("beta");
            if let Some(data_dir) = app_data_dir() {
                std::fs::create_dir_all(&data_dir).ok();
                init_db(data_dir.clone()).expect("Failed to initialize database");
            }

            // Initialize default rules on first run
            let is_first_run = if let Ok(settings) = db::get_settings() {
                let first = settings.first_run;
                if first {
                    let downloads = commands::get_downloads_folder();
                    if !beta && !msix_store {
                        let _ = db::add_watched_folder(&downloads, FOLDER_MODE_SILENT);
                    }
                    let _ = db::insert_default_rules(&downloads);
                    let mut new_settings = settings;
                    new_settings.first_run = false;
                    let _ = db::update_settings(&new_settings);
                }
                first
            } else {
                false
            };

            let args: Vec<String> = std::env::args().collect();
            let settings_requested = integration::settings_requested(&args);
            let autostart = args.iter().skip(1).any(|arg| arg == "--autostart");
            let tray_lang = db::get_settings()
                .map(|s| s.language)
                .unwrap_or_else(|_| "en".to_string());

            #[cfg(target_os = "linux")]
            let tray_unavailable = if settings_requested {
                true
            } else {
                use std::panic::{catch_unwind, AssertUnwindSafe};

                // The AppIndicator loader panics if neither shared library is installed.
                let setup = || tray::setup_tray(&app_handle, &tray_lang);
                catch_unwind(AssertUnwindSafe(setup))
                    .unwrap_or_else(|_| Err("tray initialization panicked".into()))
                    .inspect_err(|err| eprintln!("Failed to set up system tray: {err}"))
                    .is_err()
            };
            #[cfg(not(target_os = "linux"))]
            let tray_unavailable = {
                tray::setup_tray(&app_handle, &tray_lang)?;
                false
            };

            if settings_requested
                || ((tray_unavailable || is_first_run || beta || msix_store) && !autostart)
            {
                tray::show_settings_window(&app_handle);
            }
            integration::handle_folder_args(&app_handle, &args);

            // Sync autostart with user settings
            #[cfg(not(feature = "msix-store"))]
            if let Ok(settings) = db::get_settings() {
                let auto_manager = app.autolaunch();
                if settings.autostart {
                    let _ = auto_manager.enable();
                } else {
                    let _ = auto_manager.disable();
                }
            }

            // Start folder watcher
            let state = app.state::<AppState>();
            {
                let mut watcher = state.watcher.lock().unwrap();
                let _ = watcher.watch_folders(app_handle.clone());
            }

            // Start scheduled-clean background thread
            state.scheduler.start(app_handle.clone());

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            greet,
            get_system_language,
            get_rules_cmd,
            test_rule_cmd,
            add_rule_cmd,
            update_rule_cmd,
            delete_rule_cmd,
            get_folders_cmd,
            add_folder_cmd,
            remove_folder_cmd,
            update_folder_mode_cmd,
            get_logs_cmd,
            get_stats_cmd,
            undo_action_cmd,
            undo_all_cmd,
            get_settings_cmd,
            update_settings_cmd,
            enable_autostart_cmd,
            disable_autostart_cmd,
            is_autostart_enabled_cmd,
            clear_logs_cmd,
            scan_folder_cmd,
            scan_selected_files_cmd,
            import_archive_cmd,
            open_folder_cmd,
            get_downloads_folder,
            initialize_defaults_cmd,
            close_popup,
            close_settings,
            show_notification,
            load_mouziignore_cmd,
            save_mouziignore_cmd,
            get_pending_open_folder_cmd,
            show_popup_cmd,
            get_pending_files_cmd,
            refresh_watcher_cmd,
            get_schedule_cmd,
            update_schedule_cmd,
            get_version_cmd,
            export_rules_cmd,
            import_rules_cmd,
            preview_cmd,
            apply_preview_cmd,
            discard_preview_cmd,
            history_cmd,
            undo_selected_cmd,
            set_only_new_cmd,
            show_review_cmd,
            take_review_request_cmd,
            take_add_folder_request_cmd,
            explorer_integration_cmd,
            explorer_integration_status_cmd,
        ])
        .build(app_context())
        .expect("error while building tauri application")
        .run(|_, event| {
            // Closing the last window has no exit code. Quit and restart do.
            if let tauri::RunEvent::ExitRequested { code, api, .. } = event {
                if cfg!(windows) && code.is_none() {
                    api.prevent_exit();
                }
            }
        });
}

#[cfg(all(test, windows))]
#[test]
fn windows_tray_starts_without_a_webview() {
    let context = app_context();
    assert!(!context.config().app.windows.iter().any(|w| w.create));
}
