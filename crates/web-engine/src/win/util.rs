//! Small helpers for the WebView2 files: strings from the engine, one-shot timers and keys.
use crate::{Failure, Shortcut};
use std::{cell::RefCell, collections::HashMap, time::Duration};
use url::{Host, Url};
use webview2_com::{take_pwstr, Microsoft::Web::WebView2::Win32::*};
use windows::{
    core::{BOOL, PWSTR},
    Win32::{
        Foundation::HWND,
        UI::{
            Input::KeyboardAndMouse::{
                GetKeyState, VK_ADD, VK_CONTROL, VK_F5, VK_MENU, VK_NUMPAD0, VK_NUMPAD9, VK_OEM_MINUS, VK_OEM_PLUS,
                VK_SHIFT, VK_SUBTRACT, VK_TAB,
            },
            WindowsAndMessaging::{KillTimer, SetTimer},
        },
    },
};

/// Reads a string that the engine allocated and frees it. An error gives an empty string.
pub(super) fn text(read: impl FnOnce(*mut PWSTR) -> windows::core::Result<()>) -> String {
    let mut value = PWSTR::null();
    match read(&mut value) {
        // The engine hands over ownership of the string; `take_pwstr` frees it once.
        Ok(()) => take_pwstr(value),
        Err(_) => String::new(),
    }
}

/// Reads a yes or no from the engine. An error counts as no.
pub(super) fn flag(read: impl FnOnce(*mut BOOL) -> windows::core::Result<()>) -> bool {
    let mut value = BOOL::default();
    read(&mut value).is_ok() && value.as_bool()
}

/// The site that asks something, as the person would recognise it.
pub(super) fn site(uri: &str) -> String {
    match Url::parse(uri) {
        Ok(url) if url.host().is_some() => url.origin().ascii_serialization(),
        _ => uri.chars().take(200).collect(),
    }
}

/// True only for a challenge from our own guard on this computer. For a proxy the engine gives the proxy's
/// address, which may come without a scheme.
pub(super) fn from_guard(uri: &str, port: u16) -> bool {
    let url = Url::parse(uri)
        .ok()
        .filter(|url| url.host().is_some())
        .or_else(|| Url::parse(&format!("http://{uri}")).ok());
    url.is_some_and(|url| {
        url.scheme() == "http"
            && url.host() == Some(Host::Ipv4([127, 0, 0, 1].into()))
            && url.port_or_known_default() == Some(port)
    })
}

/// The realm of a `Basic realm="..."` challenge, or nothing.
pub(super) fn realm(challenge: &str) -> String {
    let lower = challenge.to_ascii_lowercase();
    let Some(start) = lower.find("realm=") else {
        return String::new();
    };
    let rest = challenge[start + 6..].trim_start_matches('"');
    rest.split('"').next().unwrap_or_default().chars().take(200).collect()
}

/// What a failed main page means for the person.
pub(super) fn failure(status: COREWEBVIEW2_WEB_ERROR_STATUS) -> Failure {
    match status {
        COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_COMMON_NAME_IS_INCORRECT
        | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_EXPIRED
        | COREWEBVIEW2_WEB_ERROR_STATUS_CLIENT_CERTIFICATE_CONTAINS_ERRORS
        | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_REVOKED
        | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_IS_INVALID => Failure::Certificate,
        COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED => Failure::NotFound,
        COREWEBVIEW2_WEB_ERROR_STATUS_DISCONNECTED | COREWEBVIEW2_WEB_ERROR_STATUS_SERVER_UNREACHABLE => {
            Failure::Offline
        }
        COREWEBVIEW2_WEB_ERROR_STATUS_REDIRECT_FAILED => Failure::TooManyRedirects,
        _ => Failure::Other,
    }
}

pub(super) fn is_certificate(status: COREWEBVIEW2_WEB_ERROR_STATUS) -> bool {
    failure(status) == Failure::Certificate
}

/// A shortcut of the Browser, or nothing when the page should have the key. Only what the toolbar handles goes there,
/// so Ctrl+A, Ctrl+S, Ctrl+Y, PageUp and PageDown stay with the page.
pub(super) fn shortcut(key: u32) -> Option<Shortcut> {
    // SAFETY: GetKeyState only reads the keyboard state of this thread's current message.
    let (ctrl, alt, shift) = unsafe {
        (
            GetKeyState(i32::from(VK_CONTROL.0)) < 0,
            GetKeyState(i32::from(VK_MENU.0)) < 0,
            GetKeyState(i32::from(VK_SHIFT.0)) < 0,
        )
    };
    let code = u16::try_from(key).ok()?;
    // Ctrl with Alt is AltGr on many keyboards, which types letters into the page.
    if alt {
        return None;
    }
    // F5 reloads as in every browser. Taken here, so that WebView2 does not reload a second time by itself.
    if !ctrl {
        return (code == VK_F5.0).then(|| Shortcut {
            key: "r".into(),
            shift: false,
            alt: false,
        });
    }
    // Letters and digits have the code of their capital character.
    let (name, shift) = match (u8::try_from(code).map(char::from), shift) {
        (Ok(c @ ('D' | 'F' | 'G' | 'H' | 'J' | 'L' | 'N' | 'P' | 'R' | 'T' | 'W')), false)
        | (Ok(c @ ('A' | 'G' | 'N' | 'P' | 'R' | 'S' | 'T')), true) => (c.to_ascii_lowercase().to_string(), shift),
        (Ok(c @ '0'..='9'), false) => (c.to_string(), false),
        _ => named(code, shift)?,
    };
    Some(Shortcut {
        key: name,
        shift,
        alt: false,
    })
}

fn named(code: u16, shift: bool) -> Option<(String, bool)> {
    let name = match (code, shift) {
        (c, _) if c == VK_TAB.0 => return Some(("Tab".into(), shift)),
        (c, false) if (VK_NUMPAD0.0..=VK_NUMPAD9.0).contains(&c) => (c - VK_NUMPAD0.0).to_string(),
        (c, false) if c == VK_OEM_PLUS.0 => "=".into(),
        // Shift is part of the sign on many keyboards, so it is not named.
        (c, true) if c == VK_OEM_PLUS.0 => "+".into(),
        (c, _) if c == VK_ADD.0 => "+".into(),
        (c, false) if c == VK_OEM_MINUS.0 || c == VK_SUBTRACT.0 => "-".into(),
        _ => return None,
    };
    Some((name, false))
}

thread_local! {
    /// Work waiting for a one-shot timer of this thread, by the timer's number.
    static LATER: RefCell<HashMap<usize, Box<dyn FnOnce()>>> = RefCell::new(HashMap::new());
}

/// Runs `work` once on this thread after `after`, from the window loop. Nothing repeats: the timer ends
/// before the work runs. Used for the limit of pop-ups, for the ten `Changed` a second, and to leave an
/// engine callback before acting on the same view.
pub(super) fn later(after: Duration, work: impl FnOnce() + 'static) {
    let millis = u32::try_from(after.as_millis()).unwrap_or(u32::MAX);
    // SAFETY: a timer without a window calls `fire` on this thread, and `fire` is a plain function that lives
    // as long as the program.
    let id = unsafe { SetTimer(None, 0, millis, Some(fire)) };
    if id == 0 {
        // No timer could be made. Doing the work now is better than never.
        work();
        return;
    }
    LATER.with(|later| later.borrow_mut().insert(id, Box::new(work)));
}

unsafe extern "system" fn fire(_: HWND, _: u32, id: usize, _: u32) {
    // SAFETY: the timer was made by `later` on this thread without a window, so this number is ours to end.
    let _ = unsafe { KillTimer(None, id) };
    let work = LATER.with(|later| later.borrow_mut().remove(&id));
    if let Some(work) = work {
        work();
    }
}
