use crate::wide;
use std::io;
use std::sync::{OnceLock, mpsc};
use std::thread::{self, JoinHandle};
use windows::Win32::Foundation::{HINSTANCE, HMODULE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    COLOR_BTNFACE, DEFAULT_GUI_FONT, GetMonitorInfoW, GetStockObject, HBRUSH,
    MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromPoint,
    MonitorFromWindow,
};
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleHandleExW,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Controls::{
    ICC_PROGRESS_CLASS, INITCOMMONCONTROLSEX, InitCommonControlsEx, PBM_SETMARQUEE, PBM_SETSTEP,
    PBM_STEPIT, PBS_MARQUEE, PROGRESS_CLASSW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

const WINDOW_CLASS: PCWSTR = w!("MouziRustRuleProgress");
const FINISH: u32 = WM_APP + 1;
const PROGRESS_ID: usize = 1;
const SS_NOPREFIX: WINDOW_STYLE = WINDOW_STYLE(0x0080);
static WINDOW_CLASS_REGISTERED: OnceLock<()> = OnceLock::new();
static REGISTER_WINDOW: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Capture the monitor before the rule is handed to the worker. The invocation
/// point also identifies the correct monitor when the window spans displays.
pub(crate) fn invocation_work_area(owner: HWND, point: Option<POINT>) -> Option<RECT> {
    let mut monitor = unsafe {
        match point {
            Some(point) => MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST),
            None => MonitorFromWindow(owner, MONITOR_DEFAULTTONULL),
        }
    };
    if monitor.is_invalid() {
        let mut cursor = POINT::default();
        unsafe { GetCursorPos(&mut cursor).ok()? };
        monitor = unsafe { MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST) };
    }
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetMonitorInfoW(monitor, &mut info) }
        .as_bool()
        .then_some(info.rcWork)
}

/// An indeterminate progress window for one rule invocation. Its UI thread
/// keeps it responsive while the rule worker waits for Mouzi to finish.
pub(crate) struct ProgressWindow {
    window: usize,
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl ProgressWindow {
    pub(crate) fn show(message: String, work_area: Option<RECT>) -> io::Result<Self> {
        // Wait for the UI thread to report window creation before starting Mouzi,
        // so an operation that finishes quickly can still close its own window.
        let (ready, shown) = mpsc::sync_channel(0);
        let thread = thread::Builder::new()
            .name("Mouzi rule progress".into())
            .spawn(move || {
                let window = create_window(&message, work_area);
                match window {
                    Ok(window) => {
                        let _ = unsafe { ShowWindow(window, SW_SHOWNOACTIVATE) };
                        let thread_id = unsafe { GetCurrentThreadId() };
                        if ready.send(Ok((window.0 as usize, thread_id))).is_ok() {
                            let mut msg = MSG::default();
                            while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
                                unsafe {
                                    let _ = TranslateMessage(&msg);
                                    DispatchMessageW(&msg);
                                }
                            }
                        }
                        if unsafe { IsWindow(Some(window)) }.as_bool() {
                            let _ = unsafe { DestroyWindow(window) };
                        }
                    }
                    Err(error) => {
                        let _ = ready.send(Err(error));
                    }
                }
            })?;
        match shown.recv() {
            Ok(Ok((window, thread_id))) => Ok(Self {
                window,
                thread_id,
                thread: Some(thread),
            }),
            Ok(Err(error)) => {
                let _ = thread.join();
                Err(io::Error::other(error.to_string()))
            }
            Err(error) => {
                let _ = thread.join();
                Err(io::Error::other(error))
            }
        }
    }
}

impl Drop for ProgressWindow {
    fn drop(&mut self) {
        let window = HWND(self.window as _);
        // Send the close request to the owning thread. The window is destroyed
        // there, and the worker waits for its message loop to finish.
        let closed = unsafe {
            PostMessageW(Some(window), FINISH, WPARAM(0), LPARAM(0)).is_ok()
                || PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)).is_ok()
        };
        if let Some(thread) = self.thread.take()
            && (closed || thread.is_finished())
        {
            let _ = thread.join();
        }
    }
}

fn create_window(message: &str, work_area: Option<RECT>) -> windows::core::Result<HWND> {
    let mut module = HMODULE::default();
    // SAFETY: FROM_ADDRESS interprets this parameter as the address of the
    // window procedure inside our module. The call borrows the module handle.
    unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(window_proc as *const u16),
            &mut module,
        )?;
    }
    let instance = HINSTANCE(module.0);
    {
        let _registration = REGISTER_WINDOW.lock().unwrap();
        if WINDOW_CLASS_REGISTERED.get().is_none() {
            let class = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance,
                hCursor: unsafe { LoadCursorW(None, IDC_ARROW)? },
                hbrBackground: HBRUSH((COLOR_BTNFACE.0 as usize + 1) as _),
                lpszClassName: WINDOW_CLASS,
                ..Default::default()
            };
            if unsafe { RegisterClassW(&class) } == 0 {
                return Err(windows::core::Error::from_win32());
            }
            let _ = WINDOW_CLASS_REGISTERED.set(());
        }
    }

    let controls = INITCOMMONCONTROLSEX {
        dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
        dwICC: ICC_PROGRESS_CLASS,
    };
    unsafe { InitCommonControlsEx(&controls).ok()? };
    let style = WS_CAPTION | WS_DLGFRAME;
    let extended = WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
    let mut bounds = RECT {
        right: 480,
        bottom: 108,
        ..Default::default()
    };
    unsafe { AdjustWindowRectEx(&mut bounds, style, false, extended)? };
    let work_area = match work_area {
        Some(area) => area,
        None => {
            let mut primary = RECT::default();
            unsafe {
                SystemParametersInfoW(
                    SPI_GETWORKAREA,
                    0,
                    Some((&mut primary as *mut RECT).cast()),
                    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
                )?;
            }
            primary
        }
    };
    let width = bounds.right - bounds.left;
    let height = bounds.bottom - bounds.top;
    let window = unsafe {
        CreateWindowExW(
            extended,
            WINDOW_CLASS,
            w!("Mouzi"),
            style,
            work_area.left + (work_area.right - work_area.left - width).max(0) / 2,
            work_area.top + (work_area.bottom - work_area.top - height).max(0) / 2,
            width,
            height,
            None,
            None,
            Some(instance),
            None,
        )?
    };

    match populate_window(window, instance, message) {
        Ok(()) => Ok(window),
        Err(error) => {
            let _ = unsafe { DestroyWindow(window) };
            Err(error)
        }
    }
}

fn populate_window(window: HWND, instance: HINSTANCE, message: &str) -> windows::core::Result<()> {
    let message = wide(message);
    const SS_ENDELLIPSIS: WINDOW_STYLE = WINDOW_STYLE(0x4000);
    unsafe {
        let label = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            PCWSTR(message.as_ptr()),
            WS_CHILD | WS_VISIBLE | SS_ENDELLIPSIS | SS_NOPREFIX,
            18,
            22,
            444,
            28,
            Some(window),
            None,
            Some(instance),
            None,
        )?;
        let font = GetStockObject(DEFAULT_GUI_FONT);
        SendMessageW(
            label,
            WM_SETFONT,
            Some(WPARAM(font.0 as usize)),
            Some(LPARAM(1)),
        );
        let progress = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PROGRESS_CLASSW,
            PCWSTR::null(),
            WS_CHILD | WS_VISIBLE | WINDOW_STYLE(PBS_MARQUEE),
            18,
            61,
            444,
            18,
            Some(window),
            Some(HMENU(PROGRESS_ID as _)),
            Some(instance),
            None,
        )?;
        if SendMessageW(progress, PBM_SETMARQUEE, Some(WPARAM(1)), Some(LPARAM(30))).0 == 0 {
            // Older common controls cycle their position with a timer instead.
            SendMessageW(progress, PBM_SETSTEP, Some(WPARAM(4)), None);
            SetTimer(Some(window), 1, 30, None);
        }
    }
    Ok(())
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        // Closing the window cannot cancel a file operation. The rule worker
        // sends FINISH once the operation returns.
        WM_CLOSE => LRESULT(0),
        FINISH => {
            let _ = unsafe { DestroyWindow(window) };
            LRESULT(0)
        }
        WM_TIMER => {
            if let Ok(progress) = unsafe { GetDlgItem(Some(window), PROGRESS_ID as i32) } {
                unsafe { SendMessageW(progress, PBM_STEPIT, None, None) };
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

pub(crate) fn show_error(message: &str) {
    let message = wide(message);
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(message.as_ptr()),
            w!("Mouzi"),
            MB_ICONERROR | MB_SETFOREGROUND,
        )
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win32_progress_window_can_be_created_and_closed() {
        let area = invocation_work_area(HWND::default(), Some(POINT { x: 0, y: 0 })).unwrap();
        let window = create_window("Applying Photos & Videos…", Some(area)).unwrap();
        let label =
            unsafe { FindWindowExW(Some(window), None, w!("STATIC"), PCWSTR::null()) }.unwrap();
        assert_ne!(
            unsafe { GetWindowLongW(label, GWL_STYLE) } as u32 & SS_NOPREFIX.0,
            0
        );
        let mut bounds = RECT::default();
        unsafe { GetWindowRect(window, &mut bounds).unwrap() };
        assert_eq!(
            bounds.left,
            area.left + (area.right - area.left - (bounds.right - bounds.left)).max(0) / 2
        );
        assert_eq!(
            bounds.top,
            area.top + (area.bottom - area.top - (bounds.bottom - bounds.top)).max(0) / 2
        );
        assert!(unsafe { GetDlgItem(Some(window), PROGRESS_ID as i32) }.is_ok());
        assert!(!unsafe { IsWindowVisible(window) }.as_bool());
        unsafe { DestroyWindow(window).unwrap() };
        assert!(!unsafe { IsWindow(Some(window)) }.as_bool());
    }
}
