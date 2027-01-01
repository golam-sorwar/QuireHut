//! Leaving a page that may hold unsaved work. WebView2 skips beforeunload when it closes, and it has no call that
//! only asks. A new address asks first, as Microsoft advises: the engine raises the question of the page, and only
//! after Yes, or when the page has nothing to ask, does the navigation start. That start is cancelled and becomes
//! `Close`, so the page stays as it is until the Browser drops the view.
use super::{navigate, View, WinView};
use crate::{win::util::later, Closing, Event, SILENT_AFTER};
use std::{
    rc::Rc,
    time::{Duration, Instant},
};
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_3;
use windows::core::Interface;

/// The address that stands for closing. WebView2 raises NavigationStarting for navigations that make a request, and
/// the name is reserved, so even a request that got out would reach nothing. It is cancelled before that.
const LEAVING: &str = "https://closing.invalid/";
/// How long the engine may take to start the navigation after the person agreed.
const CLOSE_WITHIN: Duration = Duration::from_secs(1);

/// Where a request of `ask_to_close` stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Leave {
    #[default]
    Idle,
    /// The engine asks the page since then.
    Asked(Instant),
    /// The page asks the person this question.
    Prompted(u64),
    /// The person agreed. `Close` follows.
    Agreed,
    /// `Close` went out, once for this request. The Browser may keep the view when a later page makes the person
    /// stay, and then the next request asks again.
    Done,
}

impl WinView {
    pub(super) fn ask_to_leave(&self) -> Closing {
        let view = &self.0;
        match view.leave.get() {
            _ if view.closed.get() || view.ended.get() => return Closing::Free,
            Leave::Idle | Leave::Done => {}
            Leave::Prompted(_) => return Closing::Prompted,
            Leave::Asked(since) if since.elapsed() >= SILENT_AFTER => return Closing::Silent,
            Leave::Asked(_) | Leave::Agreed => return Closing::Asked,
        }
        let Some(core) = view.core() else { return Closing::Free };
        // A hidden view may rest, and would not ask while it does.
        // SAFETY: a COM call on the UI thread on this view's objects.
        let _ = unsafe {
            core.webview
                .cast::<ICoreWebView2_3>()
                .and_then(|webview| webview.Resume())
        };
        if !navigate(&core, LEAVING) {
            return Closing::Free;
        }
        view.leave.set(Leave::Asked(Instant::now()));
        Closing::Asked
    }
}

impl View {
    /// True when this navigation is the one of `ask_to_close`. It is then cancelled, also when the person stayed
    /// before the page answered.
    pub(super) fn leaving(&self, uri: &str) -> bool {
        let ours = uri == LEAVING;
        if ours && self.leave.get() != Leave::Idle {
            self.leave_now();
        }
        ours
    }

    pub(super) fn keep(&self) {
        if let Leave::Asked(_) = self.leave.get() {
            self.leave.set(Leave::Idle);
        }
    }

    /// A question of the page arrived while it was asked.
    pub(super) fn leave_asked(&self, question: u64) {
        if let Leave::Asked(_) = self.leave.get() {
            self.leave.set(Leave::Prompted(question));
        }
    }

    /// Before the answer goes to the engine.
    pub(super) fn leave_answered(self: &Rc<Self>, question: u64, yes: bool) {
        if self.leave.get() != Leave::Prompted(question) {
            return;
        }
        if !yes {
            self.leave.set(Leave::Idle);
            return;
        }
        self.leave.set(Leave::Agreed);
        let weak = Rc::downgrade(self);
        later(CLOSE_WITHIN, move || {
            if let Some(view) = weak.upgrade().filter(|view| view.leave.get() == Leave::Agreed) {
                view.leave_now();
            }
        });
    }

    /// The process ended while it was asked, and nothing can object any more.
    pub(super) fn leave_stopped(&self) {
        if matches!(self.leave.get(), Leave::Asked(_) | Leave::Prompted(_) | Leave::Agreed) {
            self.leave_now();
        }
    }

    /// The page closed its own window, also after the Browser kept it following an earlier `Close`.
    pub(super) fn closes_itself(&self) {
        if self.leave.get() == Leave::Done {
            self.leave.set(Leave::Idle);
        }
        self.leave_now();
    }

    /// `Close` for this view, at most once for each request.
    fn leave_now(&self) {
        if self.leave.replace(Leave::Done) != Leave::Done && !self.closed.get() {
            self.emit(Event::Close(self.id));
        }
    }
}
