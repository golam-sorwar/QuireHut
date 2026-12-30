//! A small window for a quick note over other programs. Its shortcut is off until a person chooses one.
use crate::{run, tray};
use ff_broker::{Broker, Command, Event, Reply};
use ff_core::FfError;
use serde_json::json;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Wry};
use tauri_plugin_global_shortcut::{GlobalShortcut, GlobalShortcutExt, Shortcut, ShortcutState};

pub const LABEL: &str = "quick-note";
/// The name of the shortcut in the settings.
const NAME: &str = "quick-note";
const LONGEST: usize = 100_000;

/// The keys as the settings write them, such as `Mod+Alt+N`.
fn shortcut(keys: &str) -> Option<Shortcut> {
    let mut parts: Vec<&str> = keys.split('+').collect();
    let key = parts.pop()?;
    // A single key would be lost for every other program.
    if key.is_empty() || !parts.iter().any(|p| matches!(*p, "Mod" | "Alt")) {
        return None;
    }
    let mut all: Vec<&str> = parts
        .iter()
        .map(|p| if *p == "Mod" { "CommandOrControl" } else { p })
        .collect();
    all.push(key);
    all.join("+").parse().ok()
}

/// Uses these keys from now on, or none. False when another program has them already.
fn set(app: &AppHandle, keys: Option<&str>) -> bool {
    let all = app.global_shortcut();
    let _ = all.unregister_all();
    match keys.filter(|k| !k.is_empty()) {
        None => true,
        Some(k) => shortcut(k).is_some_and(|s| all.register(s).is_ok()),
    }
}

pub fn start(app: &AppHandle) {
    let handler = tauri_plugin_global_shortcut::Builder::new().with_handler(|app, _, event| {
        if event.state() == ShortcutState::Pressed
            && !app
                .state::<crate::Leaving>()
                .0
                .load(std::sync::atomic::Ordering::Acquire)
            && !app
                .state::<crate::updates::Updates>()
                .installing
                .load(std::sync::atomic::Ordering::Acquire)
        {
            open(app);
        }
    });
    // Some desktops have no shortcuts for all programs. Everything else works there as before.
    if app.plugin(handler.build()).is_err() {
        return;
    }
    if let Some(settings) = settings(app) {
        set(app, settings["shortcuts"][NAME].as_str());
    }
}
fn settings(app: &AppHandle) -> Option<serde_json::Value> {
    match app.state::<Arc<Broker>>().run(Command::Settings) {
        Ok(Reply::Json(settings)) => Some(settings),
        _ => None,
    }
}

fn open(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        return;
    }
    // The small window has no settings of its own, only the look of the large one.
    let look = settings(app).and_then(|s| s["theme"].as_str().map(str::to_owned));
    let address = format!("index.html?window={LABEL}&theme={}", look.unwrap_or_default());
    let _ = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App(address.into()))
        .title("Quick note")
        .inner_size(420.0, 300.0)
        .min_inner_size(300.0, 200.0)
        .always_on_top(true)
        .center()
        .build();
}

/// Lets the small window keep its words before the application ends. False when it can't, and says so there.
pub async fn finish(app: &AppHandle) -> bool {
    if app.get_webview_window(LABEL).is_none() {
        return true;
    }
    let _ = app.emit_to(LABEL, "quick-close", ());
    for _ in 0..40 {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        if app.get_webview_window(LABEL).is_none() {
            return true;
        }
    }
    open(app);
    false
}

#[tauri::command]
pub fn quick_key(app: AppHandle, window: WebviewWindow, keys: Option<String>) -> Result<bool, FfError> {
    if window.label() != "main" || app.try_state::<GlobalShortcut<Wry>>().is_none() {
        return Ok(false);
    }
    Ok(set(&app, keys.as_deref()))
}

/// Keeps the words of the small window as a new note. Without words, or once they are kept, the window goes away.
#[tauri::command]
pub async fn quick_note(
    app: AppHandle,
    window: WebviewWindow,
    title: String,
    text: String,
    show: bool,
) -> Result<(), FfError> {
    if window.label() != LABEL {
        return Err(FfError::invalid("window"));
    }
    if text.len() > LONGEST {
        return Err(FfError::invalid("Shorten this note, or write it in QuireHut."));
    }
    if !text.trim().is_empty() {
        let broker = app.state::<Arc<Broker>>().inner().clone();
        let note =
            json!({"id":"","revision":"","modified":0,"pinned":false,"tags":[],"links":[],"title":title,"text":text});
        run(broker, json!({"do":"notebook","ask":{"act":"save","note":note}})).await?;
    }
    if show {
        tray::show(&app);
        let _ = app.emit_to("main", "app", Event::QuickNote);
    }
    let _ = window.destroy();
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_shortcut_for_every_program_needs_a_key_that_is_held() {
        for keys in ["Mod+Alt+N", "Alt+Shift+Q", "Mod+Space", "Alt+F9", "Mod+Alt+ArrowUp"] {
            assert!(super::shortcut(keys).is_some(), "{keys}");
        }
        for keys in ["", "N", "Shift+N", "F9", "Mod+", "Mod+Nothing", "Ctrl"] {
            assert!(super::shortcut(keys).is_none(), "{keys}");
        }
    }
}
