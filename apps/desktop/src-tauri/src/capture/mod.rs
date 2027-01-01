//! Native screen picture commands, monitor discovery, floating recording controller and shared session state.
pub mod card;
pub mod engine;
#[cfg(debug_assertions)]
mod fake;
pub mod keys;
#[cfg(any(all(not(target_os = "macos"), not(target_os = "windows")), test))]
mod linux;
#[cfg(target_os = "macos")]
mod mac;
pub mod overlay;
pub mod pins;
mod session;
#[cfg(any(target_os = "windows", test))]
mod windows;
use ff_broker::{Broker, Command, Reply};
use ff_core::capture::{CaptureSettings, CaptureState, NativeCapture};
use ff_core::{Area, FfError};
use serde::{Deserialize, Serialize};
pub use session::{CaptureSession, CaptureSessionState};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorInfo {
    pub index: usize,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale_factor: f64,
    pub primary: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeCapabilities {
    pub os: &'static str,
    pub native_screenshot: bool,
    pub native_area_screenshot: bool,
    pub native_window_screenshot: bool,
    pub native_display_screenshot: bool,
    pub native_pointer_option: bool,
    pub native_shadow_option: bool,
    pub floating_controller: bool,
    pub controller_exclusion_guaranteed: bool,
    pub clipboard_image: bool,
    pub clipboard_file: bool,
    pub native_screen_recorder: bool,
    pub system_audio_native: bool,
    /// Whether the screen overlay is on here unless a person chose otherwise.
    pub overlay_by_itself: bool,
    pub global_shortcuts: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShotRect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeShotRequest {
    pub mode: String,
    #[serde(default)]
    pub display: Option<usize>,
    #[serde(default)]
    pub rect: Option<ShotRect>,
    #[serde(default)]
    pub include_pointer: bool,
    #[serde(default = "yes")]
    pub include_shadow: bool,
    #[serde(default = "yes")]
    pub hide_window: bool,
    #[serde(default)]
    pub delay_seconds: u32,
    #[serde(default)]
    pub label: Option<String>,
}

fn yes() -> bool {
    true
}

/// Reads every decoded choice. Both platforms use this so a request is checked the same way,
/// including where the system screenshot tool is absent.
fn shot_summary(request: &NativeShotRequest) -> Result<String, FfError> {
    let mode = match request.mode.as_str() {
        "area" | "window" | "display" => request.mode.as_str(),
        _ => return Err(FfError::invalid("choose area, window or display")),
    };
    if request.delay_seconds > 10 {
        return Err(FfError::invalid("the delay can be at most 10 seconds"));
    }
    let area = match &request.rect {
        Some(rect) if rect.w == 0 || rect.h == 0 => return Err(FfError::invalid("the selected area is empty")),
        Some(rect) => format!(" {},{} {}×{}", rect.x, rect.y, rect.w, rect.h),
        None => String::new(),
    };
    if mode == "display" && request.display.is_some_and(|index| index > 32) {
        return Err(FfError::invalid("that display is not available"));
    }
    let display = request
        .display
        .map(|index| format!(" display {index}"))
        .unwrap_or_default();
    let pointer = if request.include_pointer {
        "pointer on"
    } else {
        "pointer off"
    };
    let shadow = if request.include_shadow {
        "shadow on"
    } else {
        "shadow off"
    };
    let window = if request.hide_window {
        "hide this window"
    } else {
        "keep this window"
    };
    let name = request.label.as_deref().unwrap_or("screenshot");
    if name.chars().count() > 120 {
        return Err(FfError::invalid("the name is too long"));
    }
    Ok(format!(
        "{name}: {mode}{area}{display}, {pointer}, {shadow}, {window}, delay {}s",
        request.delay_seconds
    ))
}

#[cfg(any(test, not(target_os = "macos")))]
fn unsupported_native_shot(summary: &str) -> FfError {
    FfError::invalid(format!("native screenshot is not available on this system ({summary})"))
}

pub fn allowed_control_action(action: &str) -> bool {
    matches!(
        action,
        "pause"
            | "resume"
            | "toggle-pause"
            | "stop"
            | "discard"
            | "toggle-mic"
            | "toggle-camera"
            | "toggle-draw"
            | "bookmark"
            | "show-main"
            | "hide-controller"
            | "focus-card"
            | "take-screenshot"
            | "capture-area"
            | "capture-window"
            | "capture-screen"
            | "capture-text"
            | "start-recording"
            | "toggle-recording"
    )
}

pub fn resolve_toggle_action(phase: &str, action: &str) -> Option<&'static str> {
    match action {
        "toggle-pause" => match phase {
            "recording" => Some("pause"),
            "paused" => Some("resume"),
            _ => None,
        },
        "pause" if phase == "recording" => Some("pause"),
        "resume" if phase == "paused" => Some("resume"),
        "pause" | "resume" => None,
        "stop" => Some("stop"),
        "discard" => Some("discard"),
        "toggle-mic" => Some("toggle-mic"),
        "toggle-camera" => Some("toggle-camera"),
        "toggle-draw" => Some("toggle-draw"),
        "bookmark" => Some("bookmark"),
        "take-screenshot" => Some("take-screenshot"),
        "capture-area" => Some("capture-area"),
        "capture-window" => Some("capture-window"),
        "capture-screen" => Some("capture-screen"),
        "capture-text" => Some("capture-text"),
        "start-recording" => Some("start-recording"),
        "toggle-recording" => match phase {
            "idle" | "done" => Some("start-recording"),
            "recording" | "paused" => Some("stop"),
            "countdown" => Some("discard"),
            _ => None,
        },
        _ => None,
    }
}

pub fn detect_capabilities_with(global_shortcuts: bool) -> NativeCapabilities {
    let has_macos_screencapture =
        cfg!(target_os = "macos") && std::path::Path::new("/usr/sbin/screencapture").is_file();
    NativeCapabilities {
        os: std::env::consts::OS,
        native_screenshot: has_macos_screencapture,
        native_area_screenshot: has_macos_screencapture,
        native_window_screenshot: has_macos_screencapture,
        native_display_screenshot: has_macos_screencapture,
        native_pointer_option: has_macos_screencapture,
        native_shadow_option: has_macos_screencapture,
        floating_controller: true,
        // Never promise exclusion solely from an OS build flag; real visibility depends on the backend and source.
        controller_exclusion_guaranteed: false,
        clipboard_image: true,
        clipboard_file: true,
        native_screen_recorder: false,
        system_audio_native: false,
        overlay_by_itself: NativeCapture::Auto.overlay(cfg!(target_os = "macos")),
        global_shortcuts,
    }
}

#[tauri::command]
pub fn capture_capabilities(app: AppHandle) -> NativeCapabilities {
    detect_capabilities_with(keys::available(&app))
}

#[tauri::command]
pub fn capture_monitors(window: WebviewWindow) -> Result<Vec<MonitorInfo>, FfError> {
    let primary = window.primary_monitor().ok().flatten();
    let list = window.available_monitors().map_err(|_| FfError::invalid("monitors"))?;
    Ok(list
        .into_iter()
        .enumerate()
        .map(|(i, m)| {
            let pos = m.position();
            let sz = m.size();
            let is_primary = primary
                .as_ref()
                .is_some_and(|p| p.position().x == pos.x && p.position().y == pos.y && p.size() == sz);
            MonitorInfo {
                index: i + 1,
                name: m
                    .name()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| format!("Display {}", i + 1)),
                x: pos.x,
                y: pos.y,
                width: sz.width,
                height: sz.height,
                scale_factor: m.scale_factor(),
                primary: is_primary,
            }
        })
        .collect())
}

#[tauri::command]
pub fn capture_state(session: State<'_, CaptureSession>) -> CaptureSessionState {
    session.snapshot()
}

#[tauri::command]
pub fn capture_sync_state(
    app: AppHandle,
    session: State<'_, CaptureSession>,
    mut state: CaptureSessionState,
) -> Result<(), FfError> {
    let mut guard = session.state.lock().unwrap_or_else(|e| e.into_inner());
    state.controller_open = app.get_webview_window("capture-controller").is_some();
    state.protection_applied = guard.protection_applied && state.controller_open;
    state.excluded_from_capture = false;
    *guard = state.clone();
    drop(guard);
    if let Some(ctrl) = app.get_webview_window("capture-controller") {
        let _ = ctrl.emit("capture-state", &state);
    }
    Ok(())
}

#[tauri::command]
pub fn capture_control(
    app: AppHandle,
    session: State<'_, CaptureSession>,
    action: String,
    session_id: Option<String>,
) -> Result<(), FfError> {
    if !allowed_control_action(&action) {
        return Err(FfError::invalid("capture action"));
    }
    handle_control(&app, &session, &action, session_id.as_deref())
}

/// Menu, shortcut, tray and bar all reach this one owner for a capture action.
pub fn dispatch_action(app: &AppHandle, action: &str) -> Result<(), FfError> {
    if !allowed_control_action(action) {
        return Err(FfError::invalid("capture action"));
    }
    let session = app
        .try_state::<CaptureSession>()
        .ok_or_else(|| FfError::invalid("capture session"))?;
    handle_control(app, &session, action, None)
}

fn handle_control(
    app: &AppHandle,
    session: &CaptureSession,
    action: &str,
    session_id: Option<&str>,
) -> Result<(), FfError> {
    if action == "show-main" {
        show_main(app);
        return Ok(());
    }
    if action == "hide-controller" {
        if let Some(ctrl) = app.get_webview_window("capture-controller") {
            let _ = ctrl.close();
        }
        return Ok(());
    }
    if action == "focus-card" {
        if let Some(cards) = app.try_state::<card::CardState>() {
            cards.focus_latest(app);
        }
        return Ok(());
    }
    let snapshot = session.snapshot();
    if let Some(sid) = session_id {
        if !sid.is_empty() && !snapshot.session_id.is_empty() && sid != snapshot.session_id {
            return Err(FfError::invalid("stale capture session"));
        }
    }
    let Some(resolved) = resolve_toggle_action(&snapshot.phase, action) else {
        return Ok(());
    };
    if matches!(
        resolved,
        "capture-area" | "capture-window" | "capture-screen" | "capture-text"
    ) {
        // Taking and coding every screen takes a moment, and a window can't be made from its own event.
        let (app, action) = (app.clone(), resolved);
        std::thread::spawn(move || {
            let mode = match action {
                "capture-area" => "area",
                "capture-screen" => "screen",
                _ => return to_page(&app, action),
            };
            if let Err(reason) = try_overlay(&app, mode) {
                if reason != "off" {
                    let _ = app.emit_to("main", "capture-overlay-refused", reason);
                }
                to_page(&app, if mode == "area" { "pick-area" } else { "pick-screen" });
            }
        });
        return Ok(());
    }
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.emit("capture-action", resolved.to_owned());
    }
    Ok(())
}

/// The picture whose marks this step changes, if it changes any.
pub fn marked_take(ask: &str) -> Option<String> {
    let ask: serde_json::Value = serde_json::from_str(ask).ok()?;
    let changes = match ask["step"].as_str()? {
        "note" => matches!(ask["kind"].as_str(), Some("marks" | "marks.json")),
        "flatten" => true,
        _ => false,
    };
    changes.then(|| ask["take"].as_str().map(str::to_owned)).flatten()
}

/// Pins and cards that are open drop their picture and load it again, so none goes on showing what was just covered.
pub fn tell_marked(app: &AppHandle, take: &str) {
    let _ = app.emit("capture-marks", take);
}

fn show_main(app: &AppHandle) {
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.show();
        let _ = main.unminimize();
        let _ = main.set_focus();
    }
}

/// The page takes this picture with the present picker, so its window has to be there for the result.
fn to_page(app: &AppHandle, action: &str) {
    show_main(app);
    let _ = app.emit_to("main", "capture-action", action.to_owned());
}

fn capture_settings(broker: &Broker) -> CaptureSettings {
    match broker.run(Command::Settings) {
        Ok(Reply::Json(all)) => serde_json::from_value(all["capture"].clone()).unwrap_or_default(),
        _ => CaptureSettings::default(),
    }
}

/// Why the overlay can't start, in one word that the page explains.
fn overlay_refusal(wanted: bool, state: CaptureState, reason: &str) -> Option<&'static str> {
    if !wanted {
        return Some("off");
    }
    match (state, reason) {
        (CaptureState::Ask, "permission") => Some("permission"),
        (CaptureState::No, _) => Some("system"),
        _ => None,
    }
}

/// Opens the screen overlay, or says why the present picker has to be used.
fn try_overlay(app: &AppHandle, mode: &str) -> Result<(), &'static str> {
    let (Some(broker), Some(session), Some(stills), Some(state)) = (
        app.try_state::<Arc<Broker>>(),
        app.try_state::<CaptureSession>(),
        app.try_state::<crate::preview::Stills>(),
        app.try_state::<overlay::OverlayState>(),
    ) else {
        return Err("failed");
    };
    let wanted = capture_settings(&broker).native.overlay(cfg!(target_os = "macos"));
    let ability = || session.engine().ability();
    let now = ability();
    if let Some(reason) = overlay_refusal(wanted, now.state, &now.reason) {
        return Err(reason);
    }
    let ask = OverlayOpenAsk { mode: mode.into() };
    overlay::open(app, &session, &stills, &state, ask).map_err(|_| {
        // A permission can be taken back between the question and the picture.
        let now = ability();
        overlay_refusal(true, now.state, &now.reason).unwrap_or("failed")
    })
}

#[tauri::command]
pub fn capture_controller(app: AppHandle, session: State<'_, CaptureSession>, open: bool) -> Result<bool, FfError> {
    if !open {
        if let Some(ctrl) = app.get_webview_window("capture-controller") {
            let _ = ctrl.close();
        }
        let mut guard = session.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.controller_open = false;
        guard.protection_applied = false;
        return Ok(false);
    }
    if let Some(ctrl) = app.get_webview_window("capture-controller") {
        let _ = ctrl.show();
        return Ok(true);
    }
    let url = WebviewUrl::App("index.html?window=capture-controller".into());
    let win = WebviewWindowBuilder::new(&app, "capture-controller", url)
        .title("QuireHut Recording")
        .inner_size(560.0, 56.0)
        .resizable(false)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .visible(true)
        .build()
        .map_err(|_| FfError::invalid("controller window"))?;
    let protected = win.set_content_protected(true).is_ok();
    let handle = app.clone();
    win.on_window_event(move |event| {
        if let WindowEvent::Destroyed = event {
            if let Some(s) = handle.try_state::<CaptureSession>() {
                let mut guard = s.state.lock().unwrap_or_else(|e| e.into_inner());
                guard.controller_open = false;
                guard.protection_applied = false;
                let active = matches!(guard.phase.as_str(), "recording" | "paused");
                drop(guard);
                // Keep a reachable stop control when the floating bar closes mid-recording.
                if active {
                    if let Some(main) = handle.get_webview_window("main") {
                        let _ = main.show();
                        let _ = main.unminimize();
                    }
                }
            }
        }
    });
    let mut guard = session.state.lock().unwrap_or_else(|e| e.into_inner());
    guard.controller_open = true;
    guard.protection_applied = protected;
    Ok(true)
}

#[tauri::command]
pub fn capture_window_visibility(
    app: AppHandle,
    session: State<'_, CaptureSession>,
    visible: bool,
) -> Result<bool, FfError> {
    if let Some(main) = app.get_webview_window("main") {
        if visible {
            let _ = main.show();
            let _ = main.unminimize();
            let _ = main.set_focus();
            return Ok(true);
        }
        // Only minimize when the floating controller is confirmed open so a stop control stays reachable.
        let guard = session.state.lock().unwrap_or_else(|e| e.into_inner());
        let has_controller = guard.controller_open && app.get_webview_window("capture-controller").is_some();
        drop(guard);
        if !has_controller {
            return Ok(false);
        }
        let _ = main.minimize();
        return Ok(true);
    }
    Ok(false)
}

#[cfg(not(target_os = "macos"))]
#[tauri::command]
pub async fn capture_native_shot(
    _app: AppHandle,
    _broker: State<'_, Arc<Broker>>,
    request: NativeShotRequest,
) -> Result<serde_json::Value, FfError> {
    let summary = shot_summary(&request)?;
    Err(unsupported_native_shot(&summary))
}

#[cfg(target_os = "macos")]
#[tauri::command]
pub async fn capture_native_shot(
    app: AppHandle,
    broker: State<'_, Arc<Broker>>,
    request: NativeShotRequest,
) -> Result<serde_json::Value, FfError> {
    shot_summary(&request)?;
    // Without the permission the system still lets a person draw an area and then hands over nothing.
    if !mac::still::application_authorized() {
        mac::still::ask_for_access();
        return Err(FfError::PermissionDenied);
    }
    let was_visible = app
        .get_webview_window("main")
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(true);
    if request.hide_window {
        if let Some(main) = app.get_webview_window("main") {
            let _ = main.hide();
        }
        tokio::time::sleep(std::time::Duration::from_millis(220)).await;
    }
    let b = broker.inner().clone();
    let req = request.clone();
    let result = tauri::async_runtime::spawn_blocking(move || mac::still::run_macos_screencapture(&b, &req))
        .await
        .map_err(|_| FfError::WorkerCrashed)?;
    if request.hide_window && was_visible {
        if let Some(main) = app.get_webview_window("main") {
            let _ = main.show();
            let _ = main.unminimize();
            let _ = main.set_focus();
        }
    }
    result
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct OverlayOpenAsk {
    pub mode: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct OverlayDoneAsk {
    pub token: String,
    pub area: Option<Area>,
    pub cancel: bool,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct CardActAsk {
    pub action: String,
    pub take: Option<String>,
}

pub use pins::{PinActAsk, PinOpenAsk};

/// Opens the overlay and gives nothing, or gives the reason why the present picker has to be used.
#[tauri::command(async)]
pub fn overlay_open(app: AppHandle, ask: OverlayOpenAsk) -> Option<&'static str> {
    try_overlay(&app, &ask.mode).err()
}

#[tauri::command(async)]
pub fn overlay_done(
    app: AppHandle,
    broker: State<'_, Arc<Broker>>,
    stills: State<'_, crate::preview::Stills>,
    state: State<'_, overlay::OverlayState>,
    cards: State<'_, card::CardState>,
    ask: OverlayDoneAsk,
) -> Result<(), FfError> {
    let done = overlay::done(&app, &broker, &stills, &state, ask).inspect_err(|_| {
        // The overlay has gone, so only the main window can say that nothing was kept.
        show_main(&app);
        let _ = app.emit_to("main", "capture-overlay-refused", "not-kept");
    });
    let Some(take) = done?.and_then(|saved| saved["take"].as_str().map(str::to_owned)) else {
        return Ok(());
    };
    card::tell_library(&app);
    let settings = capture_settings(&broker);
    if settings.card && cards.open(&app, &broker, &take, &settings).is_ok() {
        spawn_card_ticker(app);
    } else {
        // Without a card the picture opens in the application, so it is never out of sight.
        card::open_in_page(&app, "open", &take);
    }
    Ok(())
}

fn spawn_card_ticker(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            let Some(cards) = app.try_state::<card::CardState>() else {
                break;
            };
            let now = cards.monotonic_ms();
            let _ = cards.tick(&app, now);
            if cards.snapshot().is_empty() {
                break;
            }
        }
    });
}

#[tauri::command(async)]
pub fn card_act(
    app: AppHandle,
    broker: State<'_, Arc<Broker>>,
    state: State<'_, card::CardState>,
    pins: State<'_, pins::PinState>,
    ask: CardActAsk,
) -> Result<(), FfError> {
    state.act(&app, &broker, &pins, &ask)
}

#[tauri::command(async)]
pub fn pin_open(
    app: AppHandle,
    broker: State<'_, Arc<Broker>>,
    state: State<'_, pins::PinState>,
    ask: PinOpenAsk,
) -> Result<bool, FfError> {
    state.open(&app, &broker, ask)
}

#[tauri::command]
pub fn pin_act(app: AppHandle, state: State<'_, pins::PinState>, ask: PinActAsk) -> Result<(), FfError> {
    state.act(&app, ask)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controller_only_accepts_minimal_capture_actions() {
        for ok in [
            "pause",
            "resume",
            "stop",
            "discard",
            "toggle-mic",
            "toggle-camera",
            "toggle-draw",
            "bookmark",
            "show-main",
            "hide-controller",
            "focus-card",
            "capture-area",
            "capture-window",
            "capture-screen",
            "capture-text",
        ] {
            assert!(allowed_control_action(ok), "{ok}");
        }
        for bad in ["delete-file", "exec", "open-url", "", "quit", "capture-same-area"] {
            assert!(!allowed_control_action(bad), "{bad}");
        }
        assert_eq!(resolve_toggle_action("recording", "toggle-pause"), Some("pause"));
        assert_eq!(resolve_toggle_action("paused", "toggle-pause"), Some("resume"));
        assert_eq!(resolve_toggle_action("idle", "toggle-pause"), None);
        assert_eq!(resolve_toggle_action("paused", "pause"), None);
        assert_eq!(resolve_toggle_action("recording", "resume"), None);
        assert!(allowed_control_action("toggle-recording"));
        for (phase, does) in [
            ("idle", Some("start-recording")),
            ("recording", Some("stop")),
            ("paused", Some("stop")),
            ("countdown", Some("discard")),
            ("saving", None),
        ] {
            assert_eq!(resolve_toggle_action(phase, "toggle-recording"), does, "{phase}");
        }
        assert!(!detect_capabilities_with(false).controller_exclusion_guaranteed);
    }

    #[test]
    fn a_native_shot_request_names_every_choice_and_rejects_an_empty_area() {
        let request = NativeShotRequest {
            mode: "area".into(),
            display: Some(2),
            rect: Some(ShotRect {
                x: -100,
                y: 20,
                w: 400,
                h: 300,
            }),
            include_pointer: true,
            include_shadow: false,
            hide_window: true,
            delay_seconds: 3,
            label: Some("Desk".into()),
        };
        let summary = shot_summary(&request).unwrap();
        assert!(summary.contains("Desk"));
        assert!(summary.contains("area -100,20 400×300"));
        assert!(summary.contains("display 2"));
        assert!(summary.contains("pointer on"));
        assert!(summary.contains("shadow off"));
        assert!(summary.contains("hide this window"));
        assert!(summary.contains("delay 3s"));
        assert!(unsupported_native_shot(&summary)
            .to_string()
            .contains("not available on this system"));

        let mut empty = request.clone();
        empty.rect = Some(ShotRect { x: 1, y: 2, w: 0, h: 8 });
        assert!(shot_summary(&empty).is_err());
        let mut odd = request.clone();
        odd.mode = "whole".into();
        assert!(shot_summary(&odd).is_err());
    }

    #[test]
    fn only_steps_that_change_marks_make_open_pins_load_again() {
        let of = |ask: &str| marked_take(ask);
        assert_eq!(
            of(r#"{"step":"note","take":"a1","kind":"marks"}"#).as_deref(),
            Some("a1")
        );
        assert_eq!(of(r#"{"step":"flatten","take":"a1"}"#).as_deref(), Some("a1"));
        assert_eq!(of(r#"{"step":"note","take":"a1","kind":"words"}"#), None);
        assert_eq!(of(r#"{"step":"save","take":"a1"}"#), None);
        assert_eq!(of("not json"), None);
    }

    #[test]
    fn a_missing_permission_or_a_switched_off_overlay_names_its_reason() {
        use CaptureState::{Ask, No, Yes};
        assert_eq!(overlay_refusal(false, Yes, "ready"), Some("off"));
        assert_eq!(overlay_refusal(true, Ask, "permission"), Some("permission"));
        assert_eq!(overlay_refusal(true, No, "windows-version"), Some("system"));
        assert_eq!(overlay_refusal(true, Ask, "portal"), None);
        assert_eq!(overlay_refusal(true, Yes, "ready"), None);
    }
}
