//! A small window for a quick note over other programs. Its shortcut is off until a person chooses one.
use crate::{tray, updates};
use ff_broker::{Broker, Command, Event, Reply};
use ff_core::FfError;
use serde_json::json;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Wry};
use tauri_plugin_global_shortcut::{GlobalShortcut, GlobalShortcutExt, Shortcut, ShortcutState};

pub const LABEL: &str = "quick-note";
/// The name of the shortcut in the settings.
const NAME: &str = "quick-note";

/// Whether the small window still answers when the application wants to end.
#[derive(Default)]
pub struct Answers(Mutex<Answer>);
#[derive(Default)]
struct Answer {
    /// Notes that are being saved right now.
    saving: u32,
    /// It tried to keep its words since it was asked.
    heard: bool,
    /// It gave no sign of life the last time.
    silent: bool,
}
impl Answers {
    fn change<T>(&self, with: impl FnOnce(&mut Answer) -> T) -> T {
        with(&mut self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
    fn begins(&self) {
        self.change(|a| (a.saving, a.heard, a.silent) = (a.saving + 1, true, false));
    }
    fn ends(&self) {
        self.change(|a| a.saving = a.saving.saturating_sub(1));
    }
    /// A request begins. Tells whether an earlier one had already ended without an answer.
    fn asked(&self) -> bool {
        self.change(|a| {
            a.heard = false;
            a.silent
        })
    }
    /// It is still open after the wait. True when it was silent twice in a row, so that waiting again is useless.
    /// Requests at the same time, such as a double click, are one: only what was known `before` counts.
    fn stuck(&self, before: bool) -> bool {
        self.change(|a| {
            a.silent = !a.heard && a.saving == 0;
            before && a.silent
        })
    }
}

#[derive(Debug, PartialEq)]
enum Kept {
    /// The window kept its words and went away.
    Gone,
    /// It is still there with its words.
    Held,
    /// It does not answer, for the second time.
    Stuck,
}
/// Asks the window to keep its words and go, and waits a moment for it.
async fn kept(answers: &Answers, ask: impl FnOnce(), gone: impl Fn() -> bool, tries: u32) -> Kept {
    if gone() {
        return Kept::Gone;
    }
    let before = answers.asked();
    ask();
    for _ in 0..tries {
        tokio::time::sleep(Duration::from_millis(50)).await;
        if gone() {
            return Kept::Gone;
        }
    }
    if answers.stuck(before) {
        Kept::Stuck
    } else {
        Kept::Held
    }
}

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
    // Even if the shortcut has been removed, an interrupted note must still be reachable.
    if !crate::start_quiet::at_login(app, true) {
        let broker = app.state::<Arc<Broker>>();
        if broker
            .quick_draft(None)
            .map_or(true, |draft| draft.is_some_and(|(_, text)| !text.is_empty()))
        {
            open(app);
        }
    }
    let handler = tauri_plugin_global_shortcut::Builder::new().with_handler(|app, _, event| {
        if event.state() != ShortcutState::Pressed {
            return;
        }
        // A note begun now would be lost when the new version starts. The large window says what is going on.
        if updates::installing(app) {
            tray::show(app);
        } else if !app
            .state::<crate::Leaving>()
            .0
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
    // What an earlier window left unanswered says nothing about this one.
    app.state::<Answers>().change(|a| a.silent = false);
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
/// Repeated silence does not mean the window saved its contents.
pub async fn finish(app: &AppHandle) -> bool {
    let answers = app.state::<Answers>();
    let ask = || {
        let _ = app.emit_to(LABEL, "quick-close", ());
    };
    let gone = || app.get_webview_window(LABEL).is_none();
    match kept(&answers, ask, gone, 40).await {
        Kept::Gone => return true,
        Kept::Held | Kept::Stuck => {}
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

#[derive(serde::Deserialize)]
#[serde(tag = "act", rename_all = "camelCase", deny_unknown_fields)]
pub enum QuickAction {
    Read,
    Draft {
        text: String,
        revision: String,
    },
    Finish {
        title: String,
        text: String,
        show: bool,
        revision: String,
    },
}

/// Only the small window may read its draft. A checkpoint is never a reply to a close request.
#[tauri::command]
pub async fn quick_note(
    app: AppHandle,
    window: WebviewWindow,
    request: QuickAction,
) -> Result<serde_json::Value, FfError> {
    if window.label() != LABEL {
        return Err(FfError::invalid("window"));
    }
    let broker = app.state::<Arc<Broker>>().inner().clone();
    let QuickAction::Finish {
        title,
        text,
        show,
        revision,
    } = request
    else {
        let draft = tauri::async_runtime::spawn_blocking(move || {
            if let QuickAction::Draft { text, revision } = request {
                if text.is_empty() {
                    return Err(FfError::invalid("empty draft"));
                }
                broker.quick_draft(Some((&revision, text)))
            } else {
                broker.quick_draft(None)
            }
        })
        .await
        .map_err(|_| FfError::WorkerCrashed)??;
        return Ok(json!(
            draft.map(|(revision, text)| json!({"revision": revision, "text": text}))
        ));
    };
    let answers = app.state::<Answers>();
    answers.begins();
    let done = tauri::async_runtime::spawn_blocking(move || broker.finish_quick_note(title, text, &revision)).await;
    answers.ends();
    if !done.map_err(|_| FfError::WorkerCrashed)?? {
        return Ok(json!(false));
    }
    if show {
        tray::show(&app);
        let _ = app.emit_to("main", "app", Event::QuickNote);
    }
    Ok(json!(window.destroy().is_ok()))
}

#[cfg(test)]
mod tests {
    use super::{kept, Answers, Kept};
    use std::cell::Cell;
    use tauri::async_runtime::block_on;

    #[test]
    fn a_note_that_cannot_be_saved_holds_the_application_back_every_time() {
        let answers = Answers::default();
        for _ in 0..3 {
            // The window tries to save, and stays because that failed.
            let ask = || {
                answers.begins();
                answers.ends();
            };
            assert_eq!(block_on(kept(&answers, ask, || false, 1)), Kept::Held);
        }
        // Once its words are saved or discarded, the window is gone and nothing waits for it.
        let open = Cell::new(true);
        let saved = block_on(kept(&answers, || open.set(false), || !open.get(), 1));
        assert_eq!(saved, Kept::Gone);
        assert_eq!(
            block_on(kept(&answers, || panic!("nobody to ask"), || true, 1)),
            Kept::Gone
        );
    }

    #[test]
    fn a_note_window_that_never_answers_is_given_up_at_the_second_request() {
        let answers = Answers::default();
        let ask = || block_on(kept(&answers, || (), || false, 1));
        assert_eq!(ask(), Kept::Held);
        assert_eq!(ask(), Kept::Stuck);
        // A sign of life in between starts again, and a note that takes long to save is an answer too.
        let answers = Answers::default();
        let ask = || block_on(kept(&answers, || (), || false, 1));
        assert_eq!(ask(), Kept::Held);
        answers.begins();
        assert_eq!((ask(), ask()), (Kept::Held, Kept::Held));
        answers.ends();
        assert_eq!((ask(), ask()), (Kept::Held, Kept::Stuck));
    }

    #[test]
    fn two_requests_at_once_count_as_one_for_a_note_window_that_is_busy() {
        let answers = Answers::default();
        let twice =
            block_on(async { tokio::join!(kept(&answers, || (), || false, 2), kept(&answers, || (), || false, 4)) });
        assert_eq!(twice, (Kept::Held, Kept::Held));
        // A person who asks again after that has seen it stay open.
        assert_eq!(block_on(kept(&answers, || (), || false, 1)), Kept::Stuck);
    }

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
