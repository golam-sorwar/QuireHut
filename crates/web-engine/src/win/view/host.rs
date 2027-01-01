//! The window of the engine's view inside the Browser's window. WebView2 does not name the window it makes, so each
//! view gets one of its own to hold it, which can be kept below the toolbar and every other view of the Browser.
use crate::Bounds;
use std::sync::Once;
use windows::{
    core::w,
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SetWindowPos, ShowWindow, HWND_BOTTOM,
            SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNA, WINDOW_EX_STYLE, WNDCLASSW, WS_CHILD,
            WS_CLIPCHILDREN, WS_CLIPSIBLINGS,
        },
    },
};

const CLASS: windows::core::PCWSTR = w!("QuireHutPageHost");

unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: the arguments of this call, handed on unchanged.
    unsafe { DefWindowProcW(window, message, w, l) }
}

/// A hidden child of `parent` at the bottom of its siblings, or nothing when Windows cannot make one.
pub(super) fn make(parent: HWND) -> Option<HWND> {
    static CLASS_ONCE: Once = Once::new();
    // SAFETY: a null name asks for the program itself, which holds `procedure`; the handle is not freed.
    let instance = unsafe { GetModuleHandleW(None) }.ok()?.into();
    CLASS_ONCE.call_once(|| {
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            lpszClassName: CLASS,
            ..Default::default()
        };
        // SAFETY: the class has no menu, brush or icon, and its name is a constant, so nothing must outlive the call.
        // When it fails, `CreateWindowExW` below fails too and the view reports that.
        unsafe { RegisterClassW(&class) };
    });
    // SAFETY: a call on the UI thread; `parent` is the Browser's window, which outlives its views. Clipping keeps the
    // view from drawing over its siblings and its own child.
    let host = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            CLASS,
            None,
            WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
            0,
            0,
            0,
            0,
            Some(parent),
            None,
            Some(instance),
            None,
        )
    }
    .ok()?;
    to_bottom(host);
    Some(host)
}

/// Below every sibling, without taking the keyboard from any window.
fn to_bottom(host: HWND) {
    // SAFETY: a call on the UI thread on a window of this view.
    let _ = unsafe {
        SetWindowPos(
            host,
            Some(HWND_BOTTOM),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    };
}

/// `bounds` are logical pixels; the window needs pixels of the screen.
pub(super) fn place(host: HWND, bounds: Bounds, scale: f64) {
    let (x, y) = ((bounds.x * scale).round() as i32, (bounds.y * scale).round() as i32);
    let right = ((bounds.x + bounds.width.max(0.0)) * scale).round() as i32;
    let bottom = ((bounds.y + bounds.height.max(0.0)) * scale).round() as i32;
    // SAFETY: a call on the UI thread on a window of this view.
    let _ = unsafe { SetWindowPos(host, Some(HWND_BOTTOM), x, y, right - x, bottom - y, SWP_NOACTIVATE) };
}

pub(super) fn show(host: HWND, visible: bool) {
    // SAFETY: a call on the UI thread on a window of this view. Showing does not activate it.
    let _ = unsafe { ShowWindow(host, if visible { SW_SHOWNA } else { SW_HIDE }) };
    if visible {
        to_bottom(host);
    }
}

pub(super) fn destroy(host: HWND) {
    // SAFETY: a call on the UI thread on a window that only this view made, after its controller has closed.
    let _ = unsafe { DestroyWindow(host) };
}
