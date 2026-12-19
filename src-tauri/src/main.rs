// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    if let Some(exit_code) = mouzi_lib::cli::run_if_requested() {
        return exit_code;
    }

    // Work around WebKitGTK DMABuf renderer bug on Wayland.
    // Without this, GTK window creation fails with:
    //   "Error 71 (Protocol error) dispatching to Wayland display."
    // Upstream: https://bugs.webkit.org/show_bug.cgi?id=280210
    //           https://github.com/tauri-apps/tauri/issues/10702
    #[cfg(target_os = "linux")]
    if std::env::var("WEBKIT_DISABLE_DMABUF_RENDERER").is_err() {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
    #[cfg(all(windows, feature = "msix-store"))]
    if !mouzi_lib::store::require_webview() {
        return std::process::ExitCode::FAILURE;
    }
    mouzi_lib::run();
    std::process::ExitCode::SUCCESS
}
