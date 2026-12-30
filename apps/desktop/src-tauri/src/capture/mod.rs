//! Native screen capture commands, monitor discovery, floating recording controller and shared session state.
// Parts marked for tests are finished and tested, but no command reaches them yet. Remove the mark with the
// change that connects one, so the program never holds code that nothing can start.
pub mod card;
#[cfg(test)]
mod drag;
pub mod engine;
#[cfg(debug_assertions)]
mod fake;
pub mod keys;
#[cfg(any(all(not(target_os = "macos"), not(target_os = "windows")), test))]
mod linux;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(test)]
mod motion;
pub mod overlay;
pub mod pins;
#[cfg(test)]
mod recording;
#[cfg(test)]
mod replay;
#[cfg(test)]
mod scroll;
mod session;
#[cfg(test)]
mod stage;
#[cfg(test)]
mod steps;
#[cfg(any(target_os = "windows", test))]
mod windows;
use ff_broker::{Broker, Command, Reply};
use ff_core::capture::{CaptureAbilities, CaptureSource, CaptureState, RecordAsk, RecordState, SoundDevice, StillAsk};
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
            | "capture-same-area"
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
        "capture-same-area" => Some("capture-same-area"),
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
    let abilities = engine::current().abilities();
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
        native_screen_recorder: abilities.most_fps > 0,
        system_audio_native: abilities.computer_sound.state == CaptureState::Yes,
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
pub fn capture_engine_abilities(session: State<'_, CaptureSession>) -> CaptureAbilities {
    session.abilities()
}

#[tauri::command]
pub fn capture_engine_sources(session: State<'_, CaptureSession>) -> Result<Vec<CaptureSource>, FfError> {
    session.engine().sources()
}

#[tauri::command]
pub fn capture_engine_microphones(session: State<'_, CaptureSession>) -> Result<Vec<SoundDevice>, FfError> {
    session.engine().microphones()
}

#[tauri::command]
pub fn capture_engine_stills(session: State<'_, CaptureSession>, ask: StillAsk) -> Result<Vec<engine::Still>, FfError> {
    session.engine().stills(&ask)
}

#[tauri::command]
pub fn capture_record_start(
    session: State<'_, CaptureSession>,
    broker: State<'_, Arc<Broker>>,
    ask: RecordAsk,
) -> Result<CaptureSessionState, FfError> {
    match broker.run(Command::Settings) {
        Ok(Reply::Json(settings)) if settings["capture"]["native"] == "off" => {
            return Err(FfError::invalid("native capture is turned off"));
        }
        Ok(_) => {}
        Err(_) => return Err(FfError::invalid("capture settings are unavailable")),
    }
    let label = settings_label(&ask);
    session.start_recording(broker.inner(), &ask, label)
}

fn settings_label(ask: &RecordAsk) -> Option<String> {
    if !ask.preset.is_empty() {
        Some(format!("{} recording", ask.preset))
    } else {
        None
    }
}

#[tauri::command]
pub fn capture_record_state(session: State<'_, CaptureSession>) -> Option<RecordState> {
    session.recording_state()
}

#[tauri::command]
pub fn capture_record_stop(
    app: AppHandle,
    session: State<'_, CaptureSession>,
    broker: State<'_, Arc<Broker>>,
) -> Result<serde_json::Value, FfError> {
    let result = session.stop_recording(broker.inner())?;
    let _ = app.emit("capture-native-take", &result);
    if let Some(ctrl) = app.get_webview_window("capture-controller") {
        let _ = ctrl.emit("capture-state", session.snapshot());
    }
    Ok(result)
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
    if session.is_recording() {
        return Err(FfError::invalid("a recording is already running"));
    }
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
    let broker = app.try_state::<Arc<Broker>>().map(|b| b.inner().clone());
    handle_control(&app, &session, broker.as_deref(), &action, session_id.as_deref())
}

/// Menu, shortcut, tray and bar all reach this one owner for a capture action.
pub fn dispatch_action(app: &AppHandle, action: &str) -> Result<(), FfError> {
    if !allowed_control_action(action) {
        return Err(FfError::invalid("capture action"));
    }
    let session = app
        .try_state::<CaptureSession>()
        .ok_or_else(|| FfError::invalid("capture session"))?;
    let broker = app.try_state::<Arc<Broker>>().map(|b| b.inner().clone());
    handle_control(app, &session, broker.as_deref(), action, None)
}

fn handle_control(
    app: &AppHandle,
    session: &CaptureSession,
    broker: Option<&Broker>,
    action: &str,
    session_id: Option<&str>,
) -> Result<(), FfError> {
    if action == "show-main" {
        if let Some(main) = app.get_webview_window("main") {
            let _ = main.show();
            let _ = main.unminimize();
            let _ = main.set_focus();
        }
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
    if session.is_recording() {
        let broker = broker.ok_or_else(|| FfError::invalid("capture session"))?;
        match resolved {
            "pause" => session.pause_recording(true)?,
            "resume" => session.pause_recording(false)?,
            "toggle-mic" => {
                let muted = session.state.lock().unwrap_or_else(|e| e.into_inner()).mic_muted;
                session.mute_recording(!muted)?;
            }
            "stop" => {
                let result = session.stop_recording(broker)?;
                let _ = app.emit("capture-native-take", &result);
            }
            "discard" => session.cancel_recording(broker)?,
            _ => {}
        }
        let snapshot = session.snapshot();
        if let Some(ctrl) = app.get_webview_window("capture-controller") {
            let _ = ctrl.emit("capture-state", &snapshot);
        }
        return Ok(());
    }
    if matches!(
        resolved,
        "capture-area" | "capture-window" | "capture-screen" | "capture-text" | "capture-same-area"
    ) {
        if let (Some(stills), Some(overlay_state)) = (
            app.try_state::<crate::preview::Stills>(),
            app.try_state::<overlay::OverlayState>(),
        ) {
            let mode = match resolved {
                "capture-window" => "window",
                "capture-screen" => "screen",
                "capture-text" => "text",
                _ => "area",
            };
            if overlay::open(
                app,
                session,
                &stills,
                &overlay_state,
                OverlayOpenAsk {
                    mode: mode.into(),
                    label: None,
                },
            )
            .is_ok()
            {
                return Ok(());
            }
        }
    }
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.emit("capture-action", resolved.to_owned());
    }
    Ok(())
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

/// The small capture windows each have their own capability file, with only the commands they need.
pub const SMALL_WINDOWS: [&str; 6] = [
    "capture-overlay",
    "capture-card",
    "capture-camera",
    "capture-pin",
    "capture-draw",
    "capture-notes",
];

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct CaptureLevelAsk {
    pub microphone: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureLevel {
    pub microphone: f32,
    pub computer: f32,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct CaptureStartAsk {
    pub mode: String,
    pub source: Option<String>,
    pub area: Option<Area>,
    pub label: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct CaptureKeysAsk {
    pub take: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct OverlayOpenAsk {
    pub mode: String,
    pub label: Option<String>,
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
pub struct CardOpenAsk {
    pub take: Option<String>,
    pub token: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct CardActAsk {
    pub action: String,
    pub take: Option<String>,
    pub token: Option<String>,
    pub name: Option<String>,
}

pub use pins::{PinActAsk, PinOpenAsk};

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct SideWindowAsk {
    pub window: String,
    pub open: bool,
    pub theme: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ScrollActAsk {
    pub action: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct GuideActAsk {
    pub action: String,
    pub take: Option<String>,
}

fn not_available(what: &str) -> FfError {
    FfError::invalid(format!("{what} is not available yet"))
}

#[tauri::command]
pub fn capture_sources(session: State<'_, CaptureSession>) -> Result<Vec<CaptureSource>, FfError> {
    session.engine().sources()
}

#[tauri::command]
pub fn capture_microphones(session: State<'_, CaptureSession>) -> Result<Vec<SoundDevice>, FfError> {
    session.engine().microphones()
}

#[tauri::command]
pub fn capture_level(_session: State<'_, CaptureSession>, _ask: CaptureLevelAsk) -> Result<CaptureLevel, FfError> {
    Err(not_available("audio levels"))
}

#[tauri::command]
pub fn capture_start(
    _session: State<'_, CaptureSession>,
    _broker: State<'_, Arc<Broker>>,
    _ask: CaptureStartAsk,
) -> Result<CaptureSessionState, FfError> {
    Err(not_available("starting capture"))
}

#[tauri::command]
pub fn capture_keys(
    _broker: State<'_, Arc<Broker>>,
    _ask: CaptureKeysAsk,
) -> Result<Vec<ff_core::capture::KeyEntry>, FfError> {
    Err(not_available("key capture"))
}

#[tauri::command]
pub fn overlay_open(
    app: AppHandle,
    session: State<'_, CaptureSession>,
    stills: State<'_, crate::preview::Stills>,
    state: State<'_, overlay::OverlayState>,
    ask: OverlayOpenAsk,
) -> Result<Vec<String>, FfError> {
    overlay::open(&app, &session, &stills, &state, ask)
}

#[tauri::command]
pub fn overlay_done(
    app: AppHandle,
    broker: State<'_, Arc<Broker>>,
    stills: State<'_, crate::preview::Stills>,
    state: State<'_, overlay::OverlayState>,
    card_state: State<'_, card::CardState>,
    ask: OverlayDoneAsk,
) -> Result<Option<serde_json::Value>, FfError> {
    let saved = overlay::done(&app, &broker, &stills, &state, ask)?;
    if let Some(ref take_json) = saved {
        let show_card = match broker.run(Command::Settings) {
            Ok(Reply::Json(s)) => s["capture"]["card"].as_bool().unwrap_or(true),
            _ => true,
        };
        if show_card {
            if let Some(take_id) = take_json["take"].as_str() {
                let _ = card_state.open(
                    &app,
                    &broker,
                    &CardOpenAsk {
                        take: Some(take_id.to_owned()),
                        token: None,
                    },
                );
                spawn_card_ticker(app.clone());
            }
        }
    }
    Ok(saved)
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

#[tauri::command]
pub fn card_open(
    app: AppHandle,
    broker: State<'_, Arc<Broker>>,
    state: State<'_, card::CardState>,
    ask: CardOpenAsk,
) -> Result<bool, FfError> {
    let opened = state.open(&app, &broker, &ask)?;
    if opened {
        spawn_card_ticker(app);
    }
    Ok(opened)
}

#[tauri::command]
pub fn card_act(
    app: AppHandle,
    broker: State<'_, Arc<Broker>>,
    state: State<'_, card::CardState>,
    ask: CardActAsk,
) -> Result<(), FfError> {
    state.act(&app, &broker, &ask)
}

#[tauri::command]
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

#[tauri::command]
pub fn side_window(_app: AppHandle, ask: SideWindowAsk) -> Result<bool, FfError> {
    if !SMALL_WINDOWS.contains(&ask.window.as_str()) || ask.window == "capture-overlay" {
        return Err(FfError::invalid("that side window is not available"));
    }
    Err(not_available("side capture windows"))
}

#[tauri::command]
pub fn scroll_act(
    _session: State<'_, CaptureSession>,
    _broker: State<'_, Arc<Broker>>,
    _ask: ScrollActAsk,
) -> Result<(), FfError> {
    Err(not_available("scroll capture"))
}

#[tauri::command]
pub fn guide_act(_broker: State<'_, Arc<Broker>>, _ask: GuideActAsk) -> Result<(), FfError> {
    Err(not_available("the capture guide"))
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
        ] {
            assert!(allowed_control_action(ok), "{ok}");
        }
        for bad in ["delete-file", "exec", "open-url", "", "quit"] {
            assert!(!allowed_control_action(bad), "{bad}");
        }
        assert_eq!(resolve_toggle_action("recording", "toggle-pause"), Some("pause"));
        assert_eq!(resolve_toggle_action("paused", "toggle-pause"), Some("resume"));
        assert_eq!(resolve_toggle_action("idle", "toggle-pause"), None);
        assert_eq!(resolve_toggle_action("paused", "pause"), None);
        assert_eq!(resolve_toggle_action("recording", "resume"), None);
        assert!(allowed_control_action("toggle-recording"));
        assert_eq!(
            resolve_toggle_action("idle", "toggle-recording"),
            Some("start-recording")
        );
        assert_eq!(resolve_toggle_action("recording", "toggle-recording"), Some("stop"));
        assert_eq!(resolve_toggle_action("paused", "toggle-recording"), Some("stop"));
        assert_eq!(resolve_toggle_action("countdown", "toggle-recording"), Some("discard"));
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
}
