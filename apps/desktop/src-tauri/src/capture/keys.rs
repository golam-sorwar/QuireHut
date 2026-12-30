//! System-wide shortcuts shared by the quick note and capture actions.
//! One list names every action, and a change touches only the action that changed.
use crate::{capture, quick, tray, updates};
use ff_broker::{Broker, Command, Reply};
use ff_core::FfError;
use serde::Serialize;
use std::{
    collections::BTreeMap,
    sync::{atomic::Ordering, Mutex},
};
use tauri::{AppHandle, Manager, WebviewWindow, Wry};
use tauri_plugin_global_shortcut::{GlobalShortcut, GlobalShortcutExt, Shortcut, ShortcutState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    QuickNote,
    Capture(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Action {
    pub id: &'static str,
    pub name: &'static str,
    pub suggested: &'static str,
    pub target: Target,
    pub windows_only: bool,
    /// Print Screen is its own choice and not part of the suggested number keys.
    pub separate: bool,
}

pub const ACTIONS: &[Action] = &[
    Action {
        id: "quick-note",
        name: "Quick note from any program",
        suggested: "",
        target: Target::QuickNote,
        windows_only: false,
        separate: false,
    },
    Action {
        id: "global-capture-area",
        name: "Capture an area from any program",
        suggested: "Mod+Shift+Alt+1",
        target: Target::Capture("capture-area"),
        windows_only: false,
        separate: false,
    },
    Action {
        id: "global-capture-window",
        name: "Capture a window from any program",
        suggested: "Mod+Shift+Alt+2",
        target: Target::Capture("capture-window"),
        windows_only: false,
        separate: false,
    },
    Action {
        id: "global-capture-screen",
        name: "Capture a screen from any program",
        suggested: "Mod+Shift+Alt+3",
        target: Target::Capture("capture-screen"),
        windows_only: false,
        separate: false,
    },
    Action {
        id: "global-capture-record",
        name: "Start or stop recording from any program",
        suggested: "Mod+Shift+Alt+4",
        target: Target::Capture("toggle-recording"),
        windows_only: false,
        separate: false,
    },
    Action {
        id: "global-capture-text",
        name: "Capture text from any program",
        suggested: "Mod+Shift+Alt+5",
        target: Target::Capture("capture-text"),
        windows_only: false,
        separate: false,
    },
    Action {
        id: "global-capture-same-area",
        name: "Capture the same area again",
        suggested: "",
        target: Target::Capture("capture-same-area"),
        windows_only: false,
        separate: false,
    },
    Action {
        id: "global-capture-card",
        name: "Move to the newest capture card",
        suggested: "",
        target: Target::Capture("focus-card"),
        windows_only: false,
        separate: false,
    },
    Action {
        id: "global-capture-print-screen",
        name: "Capture a screen with Print Screen",
        suggested: "PrintScreen",
        target: Target::Capture("capture-screen"),
        windows_only: true,
        separate: true,
    },
];

pub fn action(id: &str) -> Option<&'static Action> {
    ACTIONS.iter().find(|a| a.id == id)
}

/// The keys as the settings write them, such as `Mod+Alt+N`.
pub fn shortcut(keys: &str) -> Option<Shortcut> {
    if keys.len() > 80 {
        return None;
    }
    let mut parts: Vec<&str> = keys.split('+').collect();
    let key = parts.pop()?;
    if key.is_empty() {
        return None;
    }
    // A single key would be lost for every other program, except Print Screen on Windows.
    let print_screen = key.eq_ignore_ascii_case("PrintScreen");
    if !print_screen && !parts.iter().any(|p| matches!(*p, "Mod" | "Alt")) {
        return None;
    }
    let mut all: Vec<&str> = parts
        .iter()
        .map(|p| if *p == "Mod" { "CommandOrControl" } else { *p })
        .collect();
    all.push(key);
    all.join("+").parse().ok()
}

pub trait Binder {
    fn bind(&mut self, keys: &str) -> bool;
    fn unbind(&mut self, keys: &str);
}

/// What this app has registered now, keyed by action id.
#[derive(Default)]
pub struct Registry {
    keys: BTreeMap<String, String>,
}

impl Registry {
    /// Changes one action and leaves every other action alone. A key that cannot be bound keeps the old one.
    pub fn change<B: Binder>(&mut self, id: &str, next: Option<&str>, binder: &mut B) -> bool {
        if action(id).is_none() {
            return false;
        }
        let next = next.map(str::trim).filter(|k| !k.is_empty());
        let old = self.keys.get(id).cloned();
        if old.as_deref() == next {
            return true;
        }
        if let Some(new) = next {
            if shortcut(new).is_none() {
                return false;
            }
            if self.keys.iter().any(|(other, keys)| other != id && keys == new) {
                return false;
            }
            if !binder.bind(new) {
                return false;
            }
            if let Some(old) = old.as_deref() {
                binder.unbind(old);
            }
            self.keys.insert(id.to_owned(), new.to_owned());
            true
        } else {
            if let Some(old) = old.as_deref() {
                binder.unbind(old);
            }
            self.keys.remove(id);
            true
        }
    }
}

struct OsBinder<'a> {
    app: &'a AppHandle,
}

impl Binder for OsBinder<'_> {
    fn bind(&mut self, keys: &str) -> bool {
        let Some(shortcut) = shortcut(keys) else {
            return false;
        };
        self.app.global_shortcut().register(shortcut).is_ok()
    }

    fn unbind(&mut self, keys: &str) {
        if let Some(shortcut) = shortcut(keys) {
            let _ = self.app.global_shortcut().unregister(shortcut);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Os,
    Portal,
    Manual,
}

/// Chooses how shortcuts reach this app. Wayland needs the shortcut portal; without it, the system settings are the way.
pub fn mode_for(wayland: bool, portal: bool, plugin: bool) -> Mode {
    if wayland {
        if portal {
            Mode::Portal
        } else {
            Mode::Manual
        }
    } else if plugin {
        Mode::Os
    } else {
        Mode::Manual
    }
}

pub const MANUAL_MESSAGE: &str =
    "This desktop does not let QuireHut set shortcuts for other programs. Set a shortcut for QuireHut in the system settings, or use the Capture menu.";
#[cfg(target_os = "linux")]
pub const PORTAL_MESSAGE: &str = "Your desktop may ask you to confirm a shortcut when you choose it.";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutInfo {
    pub mode: String,
    pub message: String,
    pub platform: String,
}

struct ModeInfo {
    mode: Mode,
    message: String,
}

impl Default for ModeInfo {
    fn default() -> Self {
        Self {
            mode: Mode::Manual,
            message: MANUAL_MESSAGE.to_owned(),
        }
    }
}

#[cfg(target_os = "linux")]
mod portal {
    use super::*;
    use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
    use ashpd::desktop::CreateSessionOptions;
    use futures_util::StreamExt;

    pub struct Ask {
        pub entries: Vec<(String, String, Option<String>)>,
        pub reply: std::sync::mpsc::Sender<bool>,
    }

    pub type Sender = tokio::sync::mpsc::UnboundedSender<Ask>;

    pub fn xdg_trigger(keys: &str) -> Option<String> {
        let mut parts: Vec<&str> = keys.split('+').collect();
        let key = parts.pop()?;
        if key.is_empty() || parts.len() > 4 {
            return None;
        }
        let mut out = String::new();
        for part in parts {
            match part {
                "Mod" | "Control" | "Ctrl" => out.push_str("<Control>"),
                "Alt" | "Option" => out.push_str("<Alt>"),
                "Shift" => out.push_str("<Shift>"),
                _ => return None,
            }
        }
        if key.eq_ignore_ascii_case("PrintScreen") {
            out.push_str("Print");
        } else if key.chars().count() == 1 {
            out.push_str(&key.to_ascii_lowercase());
        } else {
            out.push_str(key);
        }
        Some(out)
    }

    pub fn exists() -> bool {
        ashpd::zbus::block_on(async { GlobalShortcuts::new().await.is_ok() })
    }

    pub fn start(app: AppHandle) -> Option<Sender> {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Ask>();
        let (ready, waiting) = std::sync::mpsc::channel::<bool>();
        std::thread::Builder::new()
            .name("quirehut-shortcut-portal".into())
            .spawn(move || {
                ashpd::zbus::block_on(async move {
                    let proxy = match GlobalShortcuts::new().await {
                        Ok(proxy) => proxy,
                        Err(_) => {
                            let _ = ready.send(false);
                            return;
                        }
                    };
                    let session = match proxy.create_session(CreateSessionOptions::default()).await {
                        Ok(session) => session,
                        Err(_) => {
                            let _ = ready.send(false);
                            return;
                        }
                    };
                    let stream = match proxy.receive_activated().await {
                        Ok(stream) => stream,
                        Err(_) => {
                            let _ = ready.send(false);
                            return;
                        }
                    };
                    let mut activated = Box::pin(stream);
                    let _ = ready.send(true);
                    loop {
                        tokio::select! {
                            Some(ask) = rx.recv() => {
                                let list: Vec<NewShortcut> = ask
                                    .entries
                                    .iter()
                                    .map(|(id, name, keys)| {
                                        NewShortcut::new(id.clone(), name.clone())
                                            .preferred_trigger(keys.as_deref())
                                    })
                                    .collect();
                                let ok = match proxy
                                    .bind_shortcuts(&session, &list, None, Default::default())
                                    .await
                                {
                                    Ok(request) => request.response().is_ok(),
                                    Err(_) => false,
                                };
                                let _ = ask.reply.send(ok);
                            }
                            Some(event) = activated.next() => {
                                trigger(&app, event.shortcut_id());
                            }
                            else => break,
                        }
                    }
                });
            })
            .ok()?;
        if waiting.recv().ok()? {
            Some(tx)
        } else {
            None
        }
    }
}

pub struct Keys {
    registry: Mutex<Registry>,
    failed: Mutex<Vec<String>>,
    mode: Mutex<ModeInfo>,
    #[cfg(target_os = "linux")]
    portal: Mutex<Option<portal::Sender>>,
}

impl Default for Keys {
    fn default() -> Self {
        Self {
            registry: Mutex::new(Registry::default()),
            failed: Mutex::new(Vec::new()),
            mode: Mutex::new(ModeInfo::default()),
            #[cfg(target_os = "linux")]
            portal: Mutex::new(None),
        }
    }
}

fn mode_info(app: &AppHandle) -> (Mode, String) {
    app.try_state::<Keys>()
        .map(|state| {
            let info = state.mode.lock().unwrap_or_else(|e| e.into_inner());
            (info.mode, info.message.clone())
        })
        .unwrap_or((Mode::Manual, MANUAL_MESSAGE.to_owned()))
}

pub fn info(app: &AppHandle) -> ShortcutInfo {
    let (mode, message) = mode_info(app);
    ShortcutInfo {
        mode: match mode {
            Mode::Os => "ready",
            Mode::Portal => "portal",
            Mode::Manual => "manual",
        }
        .into(),
        message,
        platform: std::env::consts::OS.into(),
    }
}

pub fn available(app: &AppHandle) -> bool {
    mode_info(app).0 != Mode::Manual
}

#[tauri::command]
pub fn global_shortcut_info(app: AppHandle) -> ShortcutInfo {
    info(&app)
}

#[tauri::command]
pub fn global_keys_taken(app: AppHandle) -> Vec<String> {
    app.try_state::<Keys>()
        .map(|state| state.failed.lock().unwrap_or_else(|e| e.into_inner()).clone())
        .unwrap_or_default()
}

#[tauri::command]
pub fn global_key(app: AppHandle, window: WebviewWindow, name: String, keys: Option<String>) -> Result<bool, FfError> {
    if window.label() != "main" {
        return Ok(false);
    }
    Ok(apply(&app, &name, keys.as_deref()))
}

fn settings(app: &AppHandle) -> Option<serde_json::Value> {
    match app.state::<std::sync::Arc<Broker>>().run(Command::Settings) {
        Ok(Reply::Json(settings)) => Some(settings),
        _ => None,
    }
}

fn configured(app: &AppHandle) -> Vec<(String, String)> {
    let Some(settings) = settings(app) else {
        return Vec::new();
    };
    let Some(map) = settings["shortcuts"].as_object() else {
        return Vec::new();
    };
    map.iter()
        .filter_map(|(id, keys)| keys.as_str().map(|keys| (id.clone(), keys.to_owned())))
        .filter(|(id, _)| action(id).is_some())
        .collect()
}

fn platform_allows(action: &Action) -> bool {
    !action.windows_only || std::env::consts::OS == "windows"
}

#[cfg(target_os = "linux")]
fn on_wayland() -> bool {
    let present = |value: Option<&str>| value.is_some_and(|text| !text.trim().is_empty());
    let wayland = std::env::var("WAYLAND_DISPLAY").ok();
    let session = std::env::var("XDG_SESSION_TYPE").ok();
    present(wayland.as_deref()) || session.is_some_and(|text| text.trim().eq_ignore_ascii_case("wayland"))
}

pub fn start(app: &AppHandle) {
    app.manage(Keys::default());

    #[cfg(target_os = "linux")]
    if on_wayland() {
        let portal_exists = portal::exists();
        let mode = mode_for(true, portal_exists, false);
        match mode {
            Mode::Portal => {
                if let Some(sender) = portal::start(app.clone()) {
                    let state = app.state::<Keys>();
                    *state.mode.lock().unwrap_or_else(|e| e.into_inner()) = ModeInfo {
                        mode: Mode::Portal,
                        message: PORTAL_MESSAGE.to_owned(),
                    };
                    *state.portal.lock().unwrap_or_else(|e| e.into_inner()) = Some(sender);
                    for (id, keys) in configured(app) {
                        let Some(def) = action(&id) else { continue };
                        if !platform_allows(def) {
                            continue;
                        }
                        if !apply(app, &id, Some(&keys)) {
                            app.state::<Keys>()
                                .failed
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .push(def.name.to_owned());
                        }
                    }
                    return;
                }
                *app.state::<Keys>().mode.lock().unwrap_or_else(|e| e.into_inner()) = ModeInfo {
                    mode: Mode::Manual,
                    message: MANUAL_MESSAGE.to_owned(),
                };
                return;
            }
            Mode::Manual => {
                *app.state::<Keys>().mode.lock().unwrap_or_else(|e| e.into_inner()) = ModeInfo {
                    mode: Mode::Manual,
                    message: MANUAL_MESSAGE.to_owned(),
                };
                return;
            }
            Mode::Os => {}
        }
    }

    let handler = tauri_plugin_global_shortcut::Builder::new().with_handler(|app, shortcut, event| {
        if event.state() != ShortcutState::Pressed {
            return;
        }
        on_shortcut(app, shortcut);
    });
    // Some desktops have no shortcuts for all programs. Everything else works there as before.
    let plugin = app.plugin(handler.build()).is_ok();
    let mode = mode_for(false, false, plugin);
    *app.state::<Keys>().mode.lock().unwrap_or_else(|e| e.into_inner()) = ModeInfo {
        mode,
        message: if mode == Mode::Manual {
            MANUAL_MESSAGE.to_owned()
        } else {
            String::new()
        },
    };
    if mode == Mode::Manual {
        return;
    }
    for (id, keys) in configured(app) {
        let Some(def) = action(&id) else { continue };
        if !platform_allows(def) {
            continue;
        }
        if !apply(app, &id, Some(&keys)) {
            app.state::<Keys>()
                .failed
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(def.name.to_owned());
        }
    }
}

fn on_shortcut(app: &AppHandle, pressed: &Shortcut) {
    let Some(state) = app.try_state::<Keys>() else {
        return;
    };
    let id = {
        let registry = state.registry.lock().unwrap_or_else(|e| e.into_inner());
        registry
            .keys
            .iter()
            .find_map(|(id, keys)| (shortcut(keys).as_ref() == Some(pressed)).then(|| id.clone()))
    };
    if let Some(id) = id {
        trigger(app, &id);
    }
}

fn trigger(app: &AppHandle, id: &str) {
    if updates::installing(app) {
        tray::show(app);
        return;
    }
    if app.state::<crate::Leaving>().0.load(Ordering::Acquire) {
        return;
    }
    let Some(action) = action(id) else {
        return;
    };
    match action.target {
        Target::QuickNote => quick::open(app),
        Target::Capture(name) => {
            let _ = capture::dispatch_action(app, name);
        }
    }
}

#[cfg(target_os = "linux")]
fn portal_trigger(keys: &str) -> Option<String> {
    portal::xdg_trigger(keys)
}

pub(crate) fn apply(app: &AppHandle, name: &str, keys: Option<&str>) -> bool {
    let Some(def) = action(name) else {
        return false;
    };
    if !platform_allows(def) {
        return false;
    }
    let Some(state) = app.try_state::<Keys>() else {
        return false;
    };
    let (mode, _) = mode_info(app);
    if mode == Mode::Manual {
        return false;
    }

    #[cfg(target_os = "linux")]
    if mode == Mode::Portal {
        let next = keys.map(str::trim).filter(|k| !k.is_empty());
        let candidate = {
            let registry = state.registry.lock().unwrap_or_else(|e| e.into_inner());
            let old = registry.keys.get(name).cloned();
            if old.as_deref() == next {
                return true;
            }
            let mut candidate = registry.keys.clone();
            if let Some(new) = next {
                if shortcut(new).is_none() {
                    return false;
                }
                if candidate.iter().any(|(other, keys)| other != name && keys == new) {
                    return false;
                }
                candidate.insert(name.to_owned(), new.to_owned());
            } else {
                candidate.remove(name);
            }
            candidate
        };
        let sender = state.portal.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let Some(sender) = sender else {
            return false;
        };
        let entries = candidate
            .iter()
            .filter_map(|(id, keys)| {
                let def = action(id)?;
                Some((id.clone(), def.name.to_owned(), portal_trigger(keys)))
            })
            .collect();
        let (reply, waiting) = std::sync::mpsc::channel();
        if sender.send(portal::Ask { entries, reply }).is_err() {
            return false;
        }
        return if waiting.recv().unwrap_or(false) {
            let mut registry = state.registry.lock().unwrap_or_else(|e| e.into_inner());
            registry.keys = candidate;
            true
        } else {
            false
        };
    }

    if app.try_state::<GlobalShortcut<Wry>>().is_none() {
        return false;
    }
    let mut registry = state.registry.lock().unwrap_or_else(|e| e.into_inner());
    let mut binder = OsBinder { app };
    registry.change(name, keys, &mut binder)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[derive(Default)]
    struct FakeBinder {
        taken: BTreeSet<String>,
        bound: BTreeSet<String>,
    }

    impl Binder for FakeBinder {
        fn bind(&mut self, keys: &str) -> bool {
            if self.taken.contains(keys) || shortcut(keys).is_none() {
                return false;
            }
            self.bound.insert(keys.to_owned())
        }

        fn unbind(&mut self, keys: &str) {
            self.bound.remove(keys);
        }
    }

    #[test]
    fn a_shortcut_for_every_program_needs_a_key_that_is_held() {
        for keys in [
            "Mod+Alt+N",
            "Alt+Shift+Q",
            "Mod+Space",
            "Alt+F9",
            "Mod+Alt+ArrowUp",
            "PrintScreen",
        ] {
            assert!(super::shortcut(keys).is_some(), "{keys}");
        }
        for keys in ["", "N", "Shift+N", "F9", "Mod+", "Mod+Nothing", "Ctrl"] {
            assert!(super::shortcut(keys).is_none(), "{keys}");
        }
    }

    #[test]
    fn the_quick_note_keeps_working_when_a_capture_key_changes() {
        let mut registry = Registry::default();
        let mut binder = FakeBinder::default();
        assert!(registry.change("quick-note", Some("Mod+Alt+N"), &mut binder));
        assert!(registry.change("global-capture-area", Some("Mod+Shift+Alt+1"), &mut binder));
        assert!(registry.change("global-capture-area", Some("Mod+Shift+Alt+7"), &mut binder));
        assert_eq!(registry.keys.get("quick-note").map(String::as_str), Some("Mod+Alt+N"));
        assert_eq!(
            registry.keys.get("global-capture-area").map(String::as_str),
            Some("Mod+Shift+Alt+7")
        );
        assert!(binder.bound.contains("Mod+Alt+N"));
        assert!(binder.bound.contains("Mod+Shift+Alt+7"));
        assert!(!binder.bound.contains("Mod+Shift+Alt+1"));
    }

    #[test]
    fn a_capture_key_keeps_working_when_the_quick_note_changes() {
        let mut registry = Registry::default();
        let mut binder = FakeBinder::default();
        assert!(registry.change("global-capture-screen", Some("Mod+Shift+Alt+3"), &mut binder));
        assert!(registry.change("quick-note", Some("Mod+Alt+N"), &mut binder));
        assert!(registry.change("quick-note", Some("Mod+Alt+M"), &mut binder));
        assert!(registry.change("quick-note", None, &mut binder));
        assert_eq!(
            registry.keys.get("global-capture-screen").map(String::as_str),
            Some("Mod+Shift+Alt+3")
        );
        assert!(binder.bound.contains("Mod+Shift+Alt+3"));
        assert!(!binder.bound.contains("Mod+Alt+N"));
        assert!(!binder.bound.contains("Mod+Alt+M"));
    }

    #[test]
    fn a_taken_key_keeps_the_old_one() {
        let mut registry = Registry::default();
        let mut binder = FakeBinder::default();
        assert!(registry.change("global-capture-area", Some("Mod+Shift+Alt+1"), &mut binder));
        binder.taken.insert("Mod+Shift+Alt+9".into());
        assert!(!registry.change("global-capture-area", Some("Mod+Shift+Alt+9"), &mut binder));
        assert_eq!(
            registry.keys.get("global-capture-area").map(String::as_str),
            Some("Mod+Shift+Alt+1")
        );
        assert!(binder.bound.contains("Mod+Shift+Alt+1"));
        assert!(!binder.bound.contains("Mod+Shift+Alt+9"));
    }

    #[test]
    fn two_actions_never_share_one_key() {
        let mut registry = Registry::default();
        let mut binder = FakeBinder::default();
        assert!(registry.change("global-capture-area", Some("Mod+Shift+Alt+1"), &mut binder));
        assert!(!registry.change("global-capture-window", Some("Mod+Shift+Alt+1"), &mut binder));
        assert_eq!(
            registry.keys.get("global-capture-area").map(String::as_str),
            Some("Mod+Shift+Alt+1")
        );
        assert!(!registry.keys.contains_key("global-capture-window"));
    }

    #[test]
    fn suggested_keys_use_one_to_five_and_print_screen_is_separate() {
        let suggested: Vec<&str> = ACTIONS.iter().map(|a| a.suggested).filter(|s| !s.is_empty()).collect();
        assert_eq!(
            suggested,
            [
                "Mod+Shift+Alt+1",
                "Mod+Shift+Alt+2",
                "Mod+Shift+Alt+3",
                "Mod+Shift+Alt+4",
                "Mod+Shift+Alt+5",
                "PrintScreen"
            ]
        );
        let print = action("global-capture-print-screen").unwrap();
        assert!(print.separate && print.windows_only);
        assert!(ACTIONS
            .iter()
            .filter(|a| !a.separate)
            .all(|a| a.id == "quick-note" || a.id.starts_with("global-capture-")));
    }

    #[test]
    fn wayland_uses_the_shortcut_portal_and_explains_when_it_is_missing() {
        assert_eq!(mode_for(true, true, false), Mode::Portal);
        assert_eq!(mode_for(true, false, true), Mode::Manual);
        assert_eq!(mode_for(false, false, true), Mode::Os);
        assert_eq!(mode_for(false, false, false), Mode::Manual);
        let message = MANUAL_MESSAGE.to_lowercase();
        assert!(message.contains("system settings"));
        assert!(message.contains("capture menu"));
    }
}
