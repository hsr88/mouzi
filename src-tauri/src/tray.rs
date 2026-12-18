use crate::db::get_settings;
use crate::i18n::TrayI18n;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

pub fn setup_tray(app: &AppHandle, lang: &str) -> Result<(), Box<dyn std::error::Error>> {
    let i18n = TrayI18n::new(lang);

    let quit_i = MenuItem::with_id(app, "quit", i18n.get("quit"), true, None::<&str>)?;
    let settings_i = MenuItem::with_id(app, "settings", i18n.get("settings"), true, None::<&str>)?;
    let clean_i = MenuItem::with_id(app, "clean", i18n.get("clean_now"), true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;

    let menu = Menu::with_items(app, &[&clean_i, &settings_i, &separator, &quit_i])?;

    let mut builder = TrayIconBuilder::with_id("tray")
        .tooltip(i18n.get("tooltip"))
        .show_menu_on_left_click(false)
        .menu(&menu)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "quit" => {
                app.exit(0);
            }
            "settings" => {
                show_settings_window(app);
            }
            "clean" => {
                crate::commands::show_review_cmd(app.clone(), Vec::new());
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button,
                button_state,
                ..
            } = event
            {
                if button == MouseButton::Left && button_state == tauri::tray::MouseButtonState::Up
                {
                    show_popup_window(tray.app_handle());
                }
            }
        });

    #[cfg(target_os = "macos")]
    {
        let mut pixels = vec![0u8; 22 * 22 * 4];
        for y in 0..22i32 {
            for x in 0..22i32 {
                let body = (x - 11) * (x - 11) + (y - 12) * (y - 12) <= 49;
                let ears = (x - 5) * (x - 5) + (y - 5) * (y - 5) <= 12
                    || (x - 17) * (x - 17) + (y - 5) * (y - 5) <= 12;
                if body || ears {
                    pixels[((y * 22 + x) * 4 + 3) as usize] = 255;
                }
            }
        }
        builder = builder
            .icon(tauri::image::Image::new_owned(pixels, 22, 22))
            .icon_as_template(true);
    }
    #[cfg(not(target_os = "macos"))]
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    let _tray = builder.build(app)?;

    Ok(())
}

fn tray_lang(_app: &AppHandle) -> String {
    get_settings()
        .map(|s| s.language)
        .unwrap_or_else(|_| "en".to_string())
}

// WebView2 can deadlock if build() runs in a synchronous IPC or tray callback.
// Claim the label before dispatch and keep lookup and creation on the same worker.
struct Opening(&'static AtomicBool);

impl Opening {
    fn claim(flag: &'static AtomicBool) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .ok()
            .map(|_| Self(flag))
    }
}

impl Drop for Opening {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

fn show_window(
    app: &AppHandle,
    label: &'static str,
    opening: &'static AtomicBool,
    create: fn(&AppHandle) -> tauri::Result<tauri::WebviewWindow>,
) {
    let Some(claim) = Opening::claim(opening) else {
        return;
    };
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _claim = claim;
        let window = match app.get_webview_window(label) {
            Some(window) => window,
            None => match create(&app) {
                Ok(window) => window,
                Err(error) => {
                    eprintln!("[tray] failed to create {label} window: {error}");
                    return;
                }
            },
        };
        present_window(&window);
    });
}

// Plain second-instance activation should never create a new window.
pub fn focus_existing_window(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(window) = app
            .get_webview_window("popup")
            .or_else(|| app.get_webview_window("settings"))
        {
            present_window(&window);
        }
    });
}

fn present_window(window: &tauri::WebviewWindow) {
    let label = window.label();
    #[cfg(target_os = "macos")]
    if label == "popup" {
        position_popup(window.app_handle(), window);
    }
    if let Err(error) = window.show().and_then(|_| {
        if window.is_minimized()? {
            window.unminimize()?;
        }
        window.set_focus()
    }) {
        eprintln!("[tray] failed to present {label} window: {error}");
    }
}

pub fn show_popup_window(app: &AppHandle) {
    static OPENING: AtomicBool = AtomicBool::new(false);
    show_window(app, "popup", &OPENING, |app| {
        let i18n = TrayI18n::new(&tray_lang(app));
        let builder = tauri::WebviewWindowBuilder::new(
            app,
            "popup",
            tauri::WebviewUrl::App("/#/popup".into()),
        )
        .title(i18n.get("popup_title"))
        .inner_size(300.0, 420.0)
        .decorations(false)
        .always_on_top(true)
        .shadow(false);
        #[cfg(not(target_os = "macos"))]
        let builder = builder.skip_taskbar(true);

        let window = builder.build()?;
        #[cfg(target_os = "macos")]
        {
            let popup = window.clone();
            window.on_window_event(move |event| {
                if matches!(event, tauri::WindowEvent::Focused(false)) {
                    let _ = popup.hide();
                }
            });
        }
        Ok(window)
    });
}

#[cfg(target_os = "macos")]
fn position_popup(app: &AppHandle, window: &tauri::WebviewWindow) {
    if let Some(tray) = app.tray_by_id("tray") {
        if let Ok(Some(rect)) = tray.rect() {
            let scale = window.scale_factor().unwrap_or(1.0);
            let physical = rect.position.to_physical::<f64>(scale);
            let monitor = window
                .monitor_from_point(physical.x, physical.y)
                .ok()
                .flatten();
            let scale = monitor.as_ref().map(|m| m.scale_factor()).unwrap_or(scale);
            let position = rect.position.to_logical::<f64>(scale);
            let size = rect.size.to_logical::<f64>(scale);
            let mut x = position.x + size.width / 2.0 - 150.0;
            if let Some(monitor) = monitor {
                let left = monitor.position().to_logical::<f64>(scale).x;
                let width = monitor.size().to_logical::<f64>(scale).width;
                x = x.clamp(left + 4.0, (left + width - 304.0).max(left + 4.0));
            }
            let _ = window.set_position(tauri::LogicalPosition::new(
                x,
                position.y + size.height + 4.0,
            ));
        }
    }
}

pub fn update_tray_tooltip(app: &AppHandle, count: usize) {
    let i18n = TrayI18n::new(&tray_lang(app));
    let tooltip = if count == 0 {
        i18n.get("tooltip").to_string()
    } else if count == 1 {
        i18n.get("tooltip_one_pending").replace("{}", "1")
    } else {
        i18n.get("tooltip_many_pending")
            .replace("{}", &count.to_string())
    };
    if let Some(tray) = app.tray_by_id("tray") {
        let _ = tray.set_tooltip(Some(&tooltip));
    }
}

pub fn show_settings_window(app: &AppHandle) {
    static OPENING: AtomicBool = AtomicBool::new(false);
    show_window(app, "settings", &OPENING, |app| {
        let i18n = TrayI18n::new(&tray_lang(app));
        tauri::WebviewWindowBuilder::new(
            app,
            "settings",
            tauri::WebviewUrl::App("/#/settings".into()),
        )
        .title(i18n.get("settings_title"))
        .inner_size(900.0, 650.0)
        .min_inner_size(700.0, 500.0)
        .build()
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_opens_are_coalesced_until_the_worker_returns() {
        static SETTINGS: AtomicBool = AtomicBool::new(false);
        static POPUP: AtomicBool = AtomicBool::new(false);
        let opening = Opening::claim(&SETTINGS).unwrap();
        std::thread::spawn(|| {
            assert!(Opening::claim(&SETTINGS).is_none());
            assert!(Opening::claim(&POPUP).is_some());
        })
        .join()
        .unwrap();
        drop(opening);
        assert!(Opening::claim(&SETTINGS).is_some());
    }
}
