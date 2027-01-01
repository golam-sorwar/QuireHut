//! Site selection review is requested from native controls. There is no
//! page bridge. The selection never travels in a URL or command line.
use super::{Action, Page, Tabs};
use crate::writing;
use tao::event_loop::EventLoopProxy;
use wry::WebView;

pub(super) enum Event {
    Enable(bool, Option<u64>),
    Loaded(Page),
    #[cfg(feature = "project-preview")]
    #[cfg_attr(
        not(target_os = "linux"),
        expect(
            dead_code,
            reason = "Only on Linux can the words that are marked on a website be read"
        )
    )]
    Site(u64),
    #[cfg(feature = "project-preview")]
    #[cfg_attr(
        not(target_os = "linux"),
        expect(
            dead_code,
            reason = "Only on Linux can the words that are marked on a website be read"
        )
    )]
    Applied(u64, bool),
    Review(Page),
    Selected(Page, u64, String),
    Generate(String),
    Result(u64, Result<String, &'static str>),
    Finish(Option<String>),
    Cancel,
}

pub(super) fn command(input: &str) -> Option<Event> {
    match input {
        "cancel-writing" => Some(Event::Cancel),
        "dismiss" => Some(Event::Finish(None)),
        _ => {
            if let Some(raw) = input.strip_prefix("rewrite:") {
                return (raw.len() <= 112_000).then(|| Event::Generate(raw.to_owned()));
            }
            let text = input.strip_prefix("replace:")?;
            (!text.trim().is_empty() && text.encode_utf16().count() <= 32_768)
                .then(|| Event::Finish(Some(text.to_owned())))
        }
    }
}

#[derive(Default)]
pub(super) struct Editor {
    pub enabled: bool,
    pub selection: Option<serde_json::Value>,
    serial: u64,
    pub target: Option<Page>,
    #[cfg(feature = "project-preview")]
    pub source: Option<tauri::Url>,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl Editor {
    fn cancel(&mut self) {
        self.serial = self.serial.wrapping_add(1);
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }

    pub fn reset(&mut self, toolbar: &WebView) {
        self.cancel();
        self.target = None;
        #[cfg(feature = "project-preview")]
        {
            self.source = None;
        }
        self.selection = None;
        let _ = toolbar.evaluate_script("window.closeWriting?.()");
    }

    fn set_enabled(&self, page: Page, tabs: &Tabs<WebView>) {
        if let Some(view) = &tabs.views[page as usize] {
            let _ = view.evaluate_script(&format!("window.setWriting?.({})", self.enabled));
        }
    }

    // Only re-layout on transitions between the practice page and toolbar.
    pub fn handle(
        &mut self,
        event: Event,
        tabs: &mut Tabs<WebView>,
        toolbar: &WebView,
        proxy: &EventLoopProxy<Action>,
    ) -> bool {
        match event {
            Event::Enable(on, request) => {
                if self.enabled == on {
                    if let Some(id) = request {
                        super::close_reply(id, "applied");
                    }
                    return false;
                }
                if let Some(page) = self.target {
                    tabs.selected = Some(page);
                }
                self.reset(toolbar);
                self.enabled = on;
                for tab in &tabs.readers.slots {
                    if let Some(project) = &tab.project {
                        project.enable_writing(on && !tab.private);
                    }
                }
                for page in [Page::Admin, Page::Student] {
                    self.set_enabled(page, tabs);
                }
                if let Some(id) = request {
                    super::close_reply(id, "applied");
                }
                return true;
            }
            Event::Loaded(page) => self.set_enabled(page, tabs),
            _ if !self.enabled => (),
            #[cfg(feature = "project-preview")]
            Event::Site(tab)
                if !tabs.private()
                    && !tabs.library_open
                    && !tabs.resources
                    && tabs.selected == Some(Page::Web)
                    && tabs.readers.active().id == tab =>
            {
                let Some(project) = &tabs.readers.active().project else {
                    return false;
                };
                let status = project.status();
                if status.loading || status.failure.is_some() || status.url.is_none() {
                    return false;
                }
                self.cancel();
                self.source = status.url;
                project.read_site_selection(self.serial, proxy.clone());
            }
            #[cfg(feature = "project-preview")]
            Event::Applied(id, ok) if self.serial == id && self.target == Some(Page::Web) => {
                if !ok {
                    let _ = toolbar.evaluate_script("window.rewriteStale()");
                    return false;
                }
                self.target = None;
                self.source = None;
                tabs.selected = Some(Page::Web);
                let _ = toolbar.evaluate_script("window.rewriteApplied()");
                return true;
            }
            Event::Review(page) if tabs.selected == Some(page) && !tabs.resources => {
                let Some(view) = &tabs.views[page as usize] else {
                    return false;
                };
                self.cancel();
                let id = self.serial;
                let sender = proxy.clone();
                let _ = view.evaluate_script_with_callback("window.selectedDraft()", move |raw| {
                    if let Ok(text) = serde_json::from_str::<String>(&raw) {
                        let _ = sender.send_event(Action::Writing(Event::Selected(page, id, text)));
                    }
                });
            }
            #[cfg(feature = "project-preview")]
            Event::Selected(Page::Web, id, text)
                if id == self.serial && (text.trim().is_empty() || text.encode_utf16().count() > 16_384) =>
            {
                if let Some(project) = &tabs.readers.active().project {
                    project.finish_site_selection(0, None, proxy.clone());
                }
                self.source = None;
            }
            Event::Selected(page, id, text)
                if id == self.serial
                    && tabs.selected == Some(page)
                    && !tabs.resources
                    && !text.trim().is_empty()
                    && text.encode_utf16().count() <= 16_384 =>
            {
                #[cfg(feature = "project-preview")]
                if page == Page::Web
                    && (self.source.is_none()
                        || self.source != tabs.readers.active().project.as_ref().and_then(|p| p.status().url))
                {
                    return false;
                }
                self.target = Some(page);
                tabs.selected = None;
                let selection = serde_json::json!({"text":text,"editable":true,"site":page==Page::Web});
                self.selection = Some(selection);
                return true;
            }
            Event::Generate(raw) if tabs.selected.is_none() && !tabs.resources => {
                self.cancel();
                let id = self.serial;
                let sender = proxy.clone();
                self.task = Some(tauri::async_runtime::handle().inner().spawn(async move {
                    let result = writing::generate(raw).await;
                    let _ = sender.send_event(Action::Writing(Event::Result(id, result)));
                }));
            }
            Event::Result(id, result) if self.serial == id && self.task.take().is_some() => {
                let reply = match result {
                    Ok(text) => serde_json::json!({"text":text,"error":""}),
                    Err(error) => serde_json::json!({"text":"","error":error}),
                };
                let _ = toolbar.evaluate_script(&format!("window.rewriteResult({reply})"));
            }
            Event::Finish(replacement) => {
                self.cancel();
                #[cfg(feature = "project-preview")]
                if self.target == Some(Page::Web) {
                    let Some(project) = &tabs.readers.active().project else {
                        return false;
                    };
                    let applying = replacement.is_some();
                    let status = project.status();
                    if applying
                        && (status.loading
                            || status.failure.is_some()
                            || self.source.is_none()
                            || status.url != self.source)
                    {
                        let _ = toolbar.evaluate_script("window.rewriteStale()");
                        return false;
                    }
                    project.finish_site_selection(self.serial, replacement, proxy.clone());
                    if applying {
                        return false;
                    }
                    self.target = None;
                    self.source = None;
                    tabs.selected = Some(Page::Web);
                    return true;
                }
                let Some(page) = self.target.take() else { return false };
                let Some(view) = &tabs.views[page as usize] else {
                    return false;
                };
                tabs.selected = Some(page);
                let text = serde_json::json!(replacement);
                let _ = view.evaluate_script(&format!("window.finishDraft({text})"));
                return true;
            }
            Event::Cancel => self.cancel(),
            _ => (),
        }
        false
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_replace_returns_text_to_the_editor() {
        let request = r#"{"text":"replace: this phrase","action":"shorten","model":""}"#;
        assert!(matches!(command(&format!("rewrite:{request}")), Some(Event::Generate(raw)) if raw == request));
        assert!(matches!(command("dismiss"), Some(Event::Finish(None))));
        assert!(matches!(command("cancel-writing"), Some(Event::Cancel)));
        let edited = "  বাংলা: <b>€15</b>\n🌿  ";
        assert!(matches!(command(&format!("replace:{edited}")), Some(Event::Finish(Some(text))) if text == edited));
    }

    #[test]
    fn restrict_selection_commands_and_invalidate_late_replies() {
        for input in ["enable", "writing-on", "replace:", "replace:  ", "close", "generate"] {
            assert!(command(input).is_none());
        }
        assert!(command(&format!("replace:{}", "💬".repeat(16_385))).is_none());
        let mut editor = Editor::default();
        assert!(!editor.enabled);
        let id = editor.serial;
        editor.cancel();
        assert_ne!(id, editor.serial);
    }
}
