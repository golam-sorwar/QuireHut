//! Windows that a page opens. Each is made inside the engine's callback with the opener's environment, so
//! `window.opener` stays, and waits hidden for `adopt`.
use super::{View, WinView};
use crate::{
    site_policy::{decide, Verdict, Visit},
    win::{
        ask::{Deferred, Pending},
        env,
        util::{flag, later, text},
    },
    Event, Failure, Url,
};
use std::{rc::Rc, time::Duration};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::core::Result;

/// Windows that wait for a tab.
const MOST_WAITING: usize = 8;

impl View {
    pub(super) fn on_new_window(self: &Rc<Self>, args: Option<ICoreWebView2NewWindowRequestedEventArgs>) -> Result<()> {
        let Some(args) = args else { return Ok(()) };
        if self.closed.get() {
            // SAFETY: a COM call on the UI thread on arguments of this event.
            return unsafe { args.SetHandled(true) };
        }
        // SAFETY: COM calls on the UI thread on arguments of this event; out values are locals.
        let (uri, by_click) = unsafe { (text(|value| args.Uri(value)), flag(|value| args.IsUserInitiated(value))) };
        let url = Url::parse(&uri);
        let verdict = match &url {
            Ok(url) => decide(
                url,
                Visit {
                    main: true,
                    popup: true,
                    click: by_click,
                },
            ),
            Err(_) => Verdict::Refuse(Failure::Unsupported),
        };
        let empty = !url.as_ref().is_ok_and(|url| matches!(url.scheme(), "https" | "http"));
        let shared = self.shared.upgrade();
        let blocked = match (&verdict, &shared) {
            // `Secure` is upgraded by the pop-up itself when its first address starts.
            (Verdict::Open | Verdict::Secure(_), Some(_)) => false,
            (Verdict::Outside, _) => {
                if let Ok(url) = url {
                    self.emit(Event::Outside { view: self.id, url });
                }
                true
            }
            _ => true,
        };
        let Some(shared) = shared.filter(|_| !blocked) else {
            // Handled without a window, so the engine opens none of its own.
            // SAFETY: a COM call on the UI thread on arguments of this event.
            return unsafe { args.SetHandled(true) };
        };
        // Each one is a window of the system, so a page gets none without a click, and never many at once.
        if !by_click || shared.popups.borrow().len() >= MOST_WAITING {
            self.emit(Event::Popup {
                opener: self.id,
                view: self.id,
                by_click: false,
                background: false,
                split: false,
                empty,
            });
            // SAFETY: a COM call on the UI thread on arguments of this event.
            return unsafe { args.SetHandled(true) };
        }
        let popup = View::new(
            &shared,
            shared.popup_id(),
            self.profile,
            self.guard.clone(),
            self.events.clone(),
            self.window,
            true,
            None,
            self.want.borrow().bounds,
        );
        // Dark like the page that opened it, until the Browser says otherwise.
        popup.darken(&self.darkened());
        let Some(env) = env::join(&shared, &popup) else {
            // SAFETY: a COM call on the UI thread on arguments of this event.
            return unsafe { args.SetHandled(true) };
        };
        // SAFETY: a COM call on the UI thread on arguments of this event.
        let deferral = unsafe { args.GetDeferral()? };
        // Held by the opener, so closing the opener completes it.
        let key = self.number();
        self.asks
            .borrow_mut()
            .insert(key, Deferred::new(deferral, Pending::Window(args)));
        let id = popup.id;
        shared.popups.borrow_mut().insert(id, WinView(popup.clone()));
        let opener = Rc::downgrade(self);
        let weak_shared = Rc::downgrade(&shared);
        popup.create(
            &env,
            Some(Box::new(move |webview| {
                let waiting = opener
                    .upgrade()
                    .and_then(|opener| opener.asks.borrow_mut().remove(&key));
                let Some(shared) = weak_shared.upgrade() else { return };
                match (waiting, webview, opener.upgrade()) {
                    (Some(waiting), Some(webview), Some(opener)) => {
                        waiting.open_window(&webview);
                        opener.emit(Event::Popup {
                            opener: opener.id,
                            view: id,
                            by_click,
                            background: false,
                            split: false,
                            empty,
                        });
                        let weak_shared = Rc::downgrade(&shared);
                        later(Duration::from_secs(5), move || {
                            if let Some(shared) = weak_shared.upgrade() {
                                let unclaimed = shared.popups.borrow_mut().remove(&id);
                                drop(unclaimed);
                            }
                        });
                    }
                    (waiting, _, _) => {
                        // Dropping the question tells the page that no window came.
                        drop(waiting);
                        let gone = shared.popups.borrow_mut().remove(&id);
                        drop(gone);
                    }
                }
            })),
        );
        Ok(())
    }

    pub(super) fn on_close(self: &Rc<Self>, _: Option<windows::core::IUnknown>) -> Result<()> {
        // A pop-up that nobody took yet simply ends.
        let unclaimed = self
            .shared
            .upgrade()
            .and_then(|shared| shared.popups.borrow_mut().remove(&self.id));
        if unclaimed.is_none() {
            self.closes_itself();
        }
        drop(unclaimed);
        Ok(())
    }
}
