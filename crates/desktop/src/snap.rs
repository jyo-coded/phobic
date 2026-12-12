//! Windows 11's snap layouts for our own title bar.
//!
//! Windows offers them when the mouse is over something that answers "this is the maximize button" to its hit test.
//! The web view covers the whole window and never gives that answer, so a small invisible native window lies over our
//! maximize button and does. It passes hover and clicks back to the interface, which draws the button.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use tauri::{Emitter, WebviewWindow, WindowEvent};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Must match the title bar in the interface (src/style/base.css): button width and height in CSS pixels, and the one
/// button to its right.
const WIDTH: i32 = 46;
const HEIGHT: i32 = 40;

static PARENT: AtomicIsize = AtomicIsize::new(0);
static HOVER: AtomicBool = AtomicBool::new(false);
static WINDOW: std::sync::OnceLock<WebviewWindow> = std::sync::OnceLock::new();

fn hover(on: bool) {
    if HOVER.swap(on, Ordering::Relaxed) != on {
        if let Some(w) = WINDOW.get() {
            let _ = w.emit("maximize-hover", on);
        }
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => HTMAXBUTTON as LRESULT,
        WM_NCMOUSEMOVE => {
            let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE | TME_NONCLIENT, hwndTrack: h, dwHoverTime: 0 };
            TrackMouseEvent(&mut t);
            hover(true);
            DefWindowProcW(h, msg, wp, lp)
        }
        WM_NCMOUSELEAVE | WM_MOUSELEAVE => {
            hover(false);
            DefWindowProcW(h, msg, wp, lp)
        }
        WM_NCLBUTTONDOWN => 0,
        WM_NCLBUTTONUP => {
            let parent = PARENT.load(Ordering::Relaxed) as HWND;
            ShowWindow(parent, if IsZoomed(parent) != 0 { SW_RESTORE } else { SW_MAXIMIZE });
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

unsafe fn place(overlay: HWND) {
    let parent = PARENT.load(Ordering::Relaxed) as HWND;
    let mut r: RECT = std::mem::zeroed();
    GetClientRect(parent, &mut r);
    let scale = GetDpiForWindow(parent) as i32;
    let (w, h) = (WIDTH * scale / 96, HEIGHT * scale / 96);
    SetWindowPos(overlay, HWND_TOP, r.right - 2 * w, 0, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
}

pub fn install(window: &WebviewWindow) {
    let Ok(handle) = window.hwnd() else { return };
    let _ = WINDOW.set(window.clone());
    PARENT.store(handle.0 as isize, Ordering::Relaxed);
    unsafe {
        let class: Vec<u16> = "AgentSnapButton\0".encode_utf16().collect();
        let instance = GetModuleHandleW(std::ptr::null());
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(proc);
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        // no background brush: it never paints, so the button below stays visible
        let overlay = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS, 0, 0, 1, 1, handle.0 as HWND, std::ptr::null_mut(), instance, std::ptr::null());
        if overlay.is_null() {
            return;
        }
        place(overlay);
        let raw = overlay as isize;
        window.on_window_event(move |e| {
            if matches!(e, WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. }) {
                place(raw as HWND);
            }
        });
    }
}
