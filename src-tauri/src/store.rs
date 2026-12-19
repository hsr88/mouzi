use store_windows as windows;
use windows::ApplicationModel::{StartupTask, StartupTaskState};

fn task() -> windows::core::Result<StartupTask> {
    StartupTask::GetAsync(&"MouziStartup".into())?.get()
}

pub fn autostart_enabled() -> Result<bool, String> {
    task()
        .and_then(|task| task.State())
        .map(|state| {
            state == StartupTaskState::Enabled || state == StartupTaskState::EnabledByPolicy
        })
        .map_err(|error| error.to_string())
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let task = task().map_err(|error| error.to_string())?;
    if enabled {
        let state = task
            .RequestEnableAsync()
            .and_then(|operation| operation.get())
            .map_err(|error| error.to_string())?;
        if state != StartupTaskState::Enabled && state != StartupTaskState::EnabledByPolicy {
            return Err("Windows has disabled startup for Mouzi. You can change it in Windows Settings > Apps > Startup.".into());
        }
    } else {
        task.Disable().map_err(|error| error.to_string())?;
        if autostart_enabled()? {
            return Err("Startup is controlled by a Windows policy.".into());
        }
    }
    Ok(())
}

/// Check before Tauri creates its first webview, so missing runtimes do not crash silently.
pub fn require_webview() -> bool {
    if tauri::webview_version().is_ok() {
        return true;
    }
    use windows::core::w;
    use windows::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, IDOK, MB_ICONINFORMATION, MB_OKCANCEL,
    };
    let answer = unsafe {
        MessageBoxW(None,
            w!("Mouzi needs Microsoft Edge WebView2 Runtime. Install the Evergreen Runtime from Microsoft, then open Mouzi again.\n\nOpen the Microsoft download page?"),
            w!("Mouzi — WebView2 Runtime required"), MB_OKCANCEL | MB_ICONINFORMATION)
    };
    if answer == IDOK {
        let _ = tauri_plugin_opener::open_url(
            "https://developer.microsoft.com/microsoft-edge/webview2/",
            None::<&str>,
        );
    }
    false
}
