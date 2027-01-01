//! Leaving a page that may hold unsaved work. WebKit asks the page itself, and the question comes through `questions`.
//! Without the delegate method for it WebKit leaves without asking, also on a new address and on Reload.
use super::{later, page::Page};
use crate::{Closing, Event, Question, SILENT_AFTER};
use block2::DynBlock;
use objc2::{
    msg_send,
    runtime::{Bool, NSObjectProtocol},
    sel, DefinedClass,
};
use objc2_web_kit::WKFrameInfo;
use std::time::Instant;

/// How long WebKit may take to close by itself after the person agreed. It forgets to when it was asked twice, because
/// both requests share one timer.
const CLOSE_WITHIN: f64 = 0.5;

/// Where a request of `ask_to_close` stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Leave {
    #[default]
    Idle,
    /// WebKit asks the page since then.
    Asked(Instant),
    /// The person stayed before the page answered. WebKit may still close it, and that no longer counts.
    Kept,
    /// The page asks the person this question.
    Prompted(u64),
    /// The person agreed. `Close` follows, from WebKit or from here.
    Agreed,
    /// `Close` went out, once for this request. The Browser may keep the view when a later page makes the person
    /// stay, and then the next request asks again.
    Done,
}

impl Page {
    pub(super) fn ask_to_close(&self) -> Closing {
        let this = self.ivars();
        match this.leave.get() {
            _ if self.closed() => return Closing::Free,
            Leave::Idle | Leave::Kept | Leave::Done => {}
            Leave::Prompted(_) => return Closing::Prompted,
            Leave::Asked(since) if since.elapsed() >= SILENT_AFTER => return Closing::Silent,
            Leave::Asked(_) | Leave::Agreed => return Closing::Asked,
        }
        let view = &this.view;
        if !view.respondsToSelector(sel!(_tryClose)) {
            return Closing::Free;
        }
        // SAFETY: The method exists and returns a truth value. True means that the page can go at once: it has no
        // process, or nothing that WebKit must ask.
        let now: bool = unsafe { msg_send![&**view, _tryClose] };
        if now {
            return Closing::Free;
        }
        let asked = Leave::Asked(Instant::now());
        this.leave.set(asked);
        // The page handles this after the request, so an answer means that it had nothing to ask.
        let page = objc2::rc::Weak::new(self);
        self.after_all(move || {
            if let Some(page) = page.load().filter(|page| page.ivars().leave.get() == asked) {
                page.leave_now();
            }
        });
        Closing::Asked
    }

    /// `closes_itself` then takes no notice of a late answer.
    pub(super) fn keep(&self) {
        if let Leave::Asked(_) = self.ivars().leave.get() {
            self.ivars().leave.set(Leave::Kept);
        }
    }

    /// From the delegate. The text of the site never reaches the person, as it could pretend to be the Browser.
    pub(super) fn ask_leave(&self, frame: Option<&WKFrameInfo>, done: &DynBlock<dyn Fn(Bool)>) {
        let site = frame.map_or_else(|| "An unknown site".into(), super::page::asker);
        let id = self.ask(site, Question::LeavePage, super::questions::Reply::Confirm(done.copy()));
        if let (Some(id), Leave::Asked(_)) = (id, self.ivars().leave.get()) {
            self.ivars().leave.set(Leave::Prompted(id));
        }
    }

    /// Before the answer goes to WebKit.
    pub(super) fn leave_answered(&self, question: u64, yes: bool) {
        let this = self.ivars();
        if this.leave.get() != Leave::Prompted(question) {
            return;
        }
        if !yes {
            this.leave.set(Leave::Idle);
            return;
        }
        this.leave.set(Leave::Agreed);
        let page = objc2::rc::Weak::new(self);
        later(CLOSE_WITHIN, move || {
            if let Some(page) = page.load().filter(|page| page.ivars().leave.get() == Leave::Agreed) {
                page.leave_now();
            }
        });
    }

    /// The questions of the page are gone, and with them its answer.
    pub(super) fn leave_forgotten(&self) {
        if let Leave::Prompted(_) = self.ivars().leave.get() {
            self.ivars().leave.set(Leave::Idle);
        }
    }

    /// `webViewDidClose:`. A page may also close a window that only ever had one document. The tab of a person is not
    /// its to close, unless it was asked.
    pub(super) fn closes_itself(&self) {
        match self.ivars().leave.get() {
            // WebKit gives a page 50 ms to object and then says that it closed, also when the page was only busy.
            Leave::Asked(_) => {}
            Leave::Prompted(_) | Leave::Agreed => self.leave_now(),
            Leave::Kept => self.ivars().leave.set(Leave::Idle),
            // Also a pop-up that the Browser kept after an earlier `Close`.
            Leave::Idle | Leave::Done if self.ivars().opened_by_page => {
                self.ivars().leave.set(Leave::Idle);
                self.leave_now();
            }
            Leave::Idle | Leave::Done => {}
        }
    }

    /// The process ended while it was asked. WebKit then never closes, and nothing can object any more.
    pub(super) fn leave_stopped(&self) {
        if matches!(
            self.ivars().leave.get(),
            Leave::Asked(_) | Leave::Prompted(_) | Leave::Agreed
        ) {
            self.leave_now();
        }
    }

    fn leave_now(&self) {
        if self.ivars().leave.replace(Leave::Done) != Leave::Done {
            self.send(Event::Close(self.id()));
        }
    }
}
