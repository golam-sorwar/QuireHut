//! The page on the screen as a text for Markdown Studio. A sent text stays here until another page is sent or the tab
//! closes, so that it can be shown or sent again exactly as it was.
use super::{article, draft::Receipt, readers::Tab, Page, Tabs};
use crate::browser_process::{encode_studio_handoff, transfer_id};
use std::time::{Duration, Instant};
use tauri::Url;
use web_engine::LONGEST_SOURCE;

const PATIENCE: Duration = Duration::from_secs(30);
const CHANGED: &str = "The page changed. Choose Send to Studio again.";
const SILENT: &str = "This page did not give its text. Reload it and try again.";

pub(super) struct Sent {
    id: String,
    document: u64,
    title: String,
    markdown: String,
    state: State,
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    /// The page is being turned into Markdown.
    Reading(Instant),
    Pending(Instant),
    Retry,
    Opened,
    Durable,
    Closed,
}

/// What has to happen next to bring a page to Studio.
pub(super) enum Step {
    Read(Url),
    Write(String),
}

pub(super) type Text = Result<(String, String), &'static str>;

/// Runs beside the window, because a long page takes a moment. `done` gets the title and the text.
pub(super) fn convert(url: Url, source: Option<String>, done: impl FnOnce(Text) + Send + 'static) {
    let work = move || {
        let source = source.filter(|text| text.len() <= LONGEST_SOURCE).ok_or(SILENT);
        done(source.and_then(|text| article::text(&url, &text)));
    };
    // A page can nest its parts deeply.
    let _ = std::thread::Builder::new()
        .name("studio-text".into())
        .stack_size(32 * 1024 * 1024)
        .spawn(work);
}

impl Sent {
    fn frame(&mut self) -> Result<String, &'static str> {
        let frame = encode_studio_handoff(&self.title, &self.markdown, &self.id, self.document)?;
        self.state = State::Pending(Instant::now() + PATIENCE);
        Ok(frame)
    }
    /// The pipe to the app broke before Studio could answer.
    pub fn lost(&mut self) {
        self.state = State::Retry;
    }
    pub fn deadline(&self) -> Option<Instant> {
        match self.state {
            State::Reading(until) | State::Pending(until) => Some(until),
            _ => None,
        }
    }
}

fn sendable(tab: &Tab) -> Option<Url> {
    let project = tab.project.as_ref().filter(|p| p.live() && !tab.private)?;
    let status = project.status();
    status
        .url
        .filter(|_| !status.loading && status.failure.is_none() && tab.document != 0)
}

impl<V> Tabs<V> {
    /// The tab and the page that can be sent, when it is in front.
    pub fn studio_source(&self) -> Option<(u64, u64)> {
        let tab = self.readers.active();
        let front = self.selected == Some(Page::Web) && !self.dialog && !self.resources && !self.library_open;
        (front && sendable(tab).is_some()).then_some((tab.id, tab.document))
    }

    pub fn studio_snapshot(&self, snapshot: &mut serde_json::Value) {
        let Some((id, document)) = self.studio_source() else {
            return;
        };
        snapshot["studioSource"] = format!("{id}:{document}").into();
        let sent = self
            .readers
            .active()
            .sent
            .as_ref()
            .filter(|sent| sent.document == document);
        snapshot["studioState"] = sent
            .map(|sent| match sent.state {
                State::Reading(_) => "reading",
                State::Pending(_) => "pending",
                State::Retry => "retry",
                State::Opened => "opened",
                State::Durable => "durable",
                State::Closed => "closed",
            })
            .into();
    }

    /// Sends a page for the first time, or the same text again. `show` only brings back what Studio already has.
    pub fn send_page(&mut self, id: u64, document: u64, show: bool) -> Result<Step, &'static str> {
        if self.studio_source() != Some((id, document)) {
            return Err(CHANGED);
        }
        let tab = self.readers.active_mut();
        let url = sendable(tab).ok_or(CHANGED)?;
        if let Some(sent) = tab.sent.as_mut().filter(|sent| sent.document == document) {
            match sent.state {
                State::Reading(_) | State::Pending(_) => return Err("This page is already on its way to Studio."),
                State::Retry if !show => return sent.frame().map(Step::Write),
                State::Opened | State::Durable => return sent.frame().map(Step::Write),
                _ => {}
            }
        }
        if show {
            return Err(CHANGED);
        }
        tab.sent = Some(Sent {
            id: transfer_id()?,
            document,
            title: String::new(),
            markdown: String::new(),
            state: State::Reading(Instant::now() + PATIENCE),
        });
        Ok(Step::Read(url))
    }

    /// The text of a page is ready. Nothing happens when nobody waits for it any more.
    pub fn page_text(&mut self, id: u64, document: u64, text: Text) -> Option<Result<String, &'static str>> {
        let tab = self.readers.slots.iter_mut().find(|t| t.id == id)?;
        let waits = |sent: &&mut Sent| sent.document == document && matches!(sent.state, State::Reading(_));
        let sent = tab.sent.as_mut().filter(waits)?;
        let frame = text.and_then(|(title, markdown)| {
            sent.title = title;
            sent.markdown = markdown;
            sent.frame()
        });
        if frame.is_err() {
            tab.sent = None;
        }
        Some(frame)
    }

    pub fn page_receipt(&mut self, id: &str, document: u64, outcome: Receipt) -> Option<()> {
        let mut all = self.readers.slots.iter_mut().filter_map(|t| t.sent.as_mut());
        let sent = all.find(|sent| sent.document == document && sent.id == id)?;
        sent.state = match (sent.state, outcome) {
            (State::Closed | State::Reading(_), _) => return None,
            (_, Receipt::Closed) => State::Closed,
            (State::Durable, _) | (State::Opened, Receipt::Unconfirmed) => return None,
            (_, Receipt::Durable) => State::Durable,
            (_, Receipt::Opened) => State::Opened,
            (_, Receipt::Unconfirmed) => State::Retry,
        };
        Some(())
    }

    /// Studio no longer keeps recovery copies.
    pub fn page_recovery_off(&mut self) {
        for sent in self.readers.slots.iter_mut().filter_map(|t| t.sent.as_mut()) {
            if sent.state == State::Durable {
                sent.state = State::Opened;
            }
        }
    }

    /// Ends the waiting for an answer that did not come. Says so when a page never gave its text.
    pub fn expire(&mut self, now: Instant) -> Option<&'static str> {
        let mut silent = None;
        for tab in &mut self.readers.slots {
            let Some(sent) = tab
                .sent
                .as_mut()
                .filter(|sent| sent.deadline().is_some_and(|until| now >= until))
            else {
                continue;
            };
            if matches!(sent.state, State::Reading(_)) {
                tab.sent = None;
                silent = Some(SILENT);
            } else {
                sent.state = State::Retry;
            }
        }
        silent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "বাংলা\n\n| أ | ب |\n| --- | --- |\n| 一 | 二 |";

    /// A tab with a page in front, and the number of that page.
    fn open(address: &str) -> (Tabs<()>, u64) {
        let mut tabs = Tabs::default();
        tabs.readers.active_mut().visit(Url::parse(address).unwrap());
        tabs.readers.turn(1, true);
        tabs.reveal();
        let document = tabs.readers.active().document;
        (tabs, document)
    }

    fn sent(tabs: &mut Tabs<()>, document: u64) -> (String, String) {
        assert!(matches!(tabs.send_page(1, document, false), Ok(Step::Read(_))));
        let text = Ok(("Guide.md".into(), TEXT.into()));
        let frame = tabs.page_text(1, document, text).unwrap().unwrap();
        let id = tabs.readers.active().sent.as_ref().unwrap().id.clone();
        (frame, id)
    }

    fn state(tabs: &Tabs<()>) -> serde_json::Value {
        let mut snapshot = serde_json::json!({});
        tabs.studio_snapshot(&mut snapshot);
        snapshot["studioState"].clone()
    }

    #[test]
    fn only_the_page_in_front_that_is_not_private_can_be_sent() {
        let (mut tabs, document) = open("https://example.org/guide?part=2");
        assert_eq!(tabs.studio_source(), Some((1, document)));
        assert!(tabs.send_page(1, document + 1, false).is_err());
        tabs.resources = true;
        assert_eq!(tabs.studio_source(), None);
        tabs.resources = false;
        // Another page in the same tab has to be sent for itself, even while the first one is read.
        assert!(tabs.send_page(1, document, false).is_ok());
        tabs.readers
            .active_mut()
            .visit(Url::parse("https://example.org/next").unwrap());
        tabs.readers.turn(1, false);
        assert!(tabs.send_page(1, document, false).is_err());
        assert!(state(&tabs).is_null());
        tabs.readers.active_mut().private = true;
        assert_eq!(tabs.studio_source(), None);
        tabs.start(false);
        assert_eq!(tabs.studio_source(), None);
    }

    #[test]
    fn a_page_is_sent_again_exactly_until_studio_has_it() {
        let (mut tabs, document) = open("https://example.org/guide");
        let (frame, id) = sent(&mut tabs, document);
        assert_eq!(state(&tabs), "pending");
        assert!(tabs.send_page(1, document, false).is_err());
        assert_eq!(tabs.page_receipt("wrong", document, Receipt::Durable), None);
        let due = tabs.readers.active().sent.as_ref().unwrap().deadline().unwrap();
        assert_eq!(tabs.expire(due), None);
        assert_eq!(state(&tabs), "retry");
        let Ok(Step::Write(again)) = tabs.send_page(1, document, false) else {
            panic!("the same text");
        };
        assert_eq!(again, frame);
        assert!(tabs.page_receipt(&id, document, Receipt::Durable).is_some());
        assert_eq!(state(&tabs), "durable");
        assert!(tabs.page_receipt(&id, document, Receipt::Unconfirmed).is_none());
        tabs.page_recovery_off();
        assert_eq!(state(&tabs), "opened");
        assert!(tabs.page_receipt(&id, document, Receipt::Closed).is_some());
        // A late answer cannot bring a closed document back. The next send is a fresh copy.
        assert!(tabs.page_receipt(&id, document, Receipt::Durable).is_none());
        assert!(tabs.send_page(1, document, true).is_err());
        assert!(matches!(tabs.send_page(1, document, false), Ok(Step::Read(_))));
    }

    #[test]
    fn a_page_that_gives_no_text_leaves_nothing_waiting() {
        let (mut tabs, document) = open("https://example.org/guide");
        assert!(tabs.send_page(1, document, false).is_ok());
        assert_eq!(state(&tabs), "reading");
        let due = tabs.readers.active().sent.as_ref().unwrap().deadline().unwrap();
        assert_eq!(tabs.expire(due), Some(SILENT));
        assert!(state(&tabs).is_null());
        assert!(tabs.page_text(1, document, Ok(("A".into(), "B".into()))).is_none());
        assert!(tabs.send_page(1, document, false).is_ok());
        assert_eq!(tabs.page_text(1, document, Err("no text")), Some(Err("no text")));
        assert!(state(&tabs).is_null());
    }
}
