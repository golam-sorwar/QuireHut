//! Where a page may go, and why it did not get there.
use super::{address, later, page::Page, page::Seat, request, rules, view};
use crate::{
    site_policy::{decide, Verdict, Visit},
    Event, Failure, ViewId,
};
use objc2::{
    msg_send,
    rc::{Retained, Weak},
    runtime::NSObjectProtocol,
    sel, DefinedClass,
};
use objc2_app_kit::NSEventModifierFlags;
use objc2_foundation::{ns_string, NSError, NSHTTPURLResponse};
use objc2_web_kit::{
    WKNavigationAction, WKNavigationActionPolicy, WKNavigationResponse, WKNavigationResponsePolicy, WKNavigationType,
    WKWebView, WKWebViewConfiguration,
};
use url::Url;

/// A website that sends https back to http would otherwise go around forever.
const MOST_UPGRADES: u8 = 5;
/// WebKit counts the buttons of a mouse as bits: left, right, middle.
const MIDDLE_BUTTON: isize = 1 << 2;

/// Whether the person caused it. The direct answer is not public, so a click on a link stands in for it.
fn by_click(action: &WKNavigationAction) -> bool {
    // SAFETY: Plain values of an object that is alive. The first is asked for only if it exists, and is a truth value.
    unsafe {
        if action.respondsToSelector(sel!(_isUserInitiated)) {
            msg_send![action, _isUserInitiated]
        } else {
            action.navigationType() == WKNavigationType::LinkActivated
        }
    }
}

/// Cmd or the middle button opens a new tab, and Shift brings it to the front.
fn new_tab(action: &WKNavigationAction) -> Option<bool> {
    // SAFETY: Plain values of an object that is alive.
    let (keys, button) = unsafe { (action.modifierFlags(), action.buttonNumber()) };
    (keys.contains(NSEventModifierFlags::Command) || button == MIDDLE_BUTTON)
        .then(|| !keys.contains(NSEventModifierFlags::Shift))
}

fn reason(error: &NSError) -> Option<Failure> {
    let code = error.code();
    Some(match &*error.domain().to_string() {
        "NSURLErrorDomain" | "kCFErrorDomainCFNetwork" => match code {
            // Stopped, or another page came first.
            -999 => return None,
            -1009 | -1018 | -1020 => Failure::Offline,
            -1003 | -1006 => Failure::NotFound,
            -1007 => Failure::TooManyRedirects,
            -1200 | -1022 => Failure::NoSecureConnection,
            -1204..=-1201 => Failure::Certificate,
            -1002 | -1000 => Failure::Unsupported,
            _ => Failure::Other,
        },
        "WebKitErrorDomain" => match code {
            // It became a download, or a part of WebKit plays it.
            102 | 204 => return None,
            101 => Failure::Unsupported,
            // The rule list. It stops nothing but the own network.
            104 => Failure::OwnNetwork,
            _ => Failure::Other,
        },
        _ => Failure::Other,
    })
}

/// Whether a person may open this link as a page of its own.
pub(super) fn may_open(url: &Url) -> bool {
    let visit = Visit {
        main: true,
        popup: false,
        click: true,
    };
    matches!(url.scheme(), "https" | "http") && matches!(decide(url, visit), Verdict::Open | Verdict::Secure(_))
}

impl Page {
    /// An address from the application. WebKit asks about it once more in `judge`.
    pub(super) fn go(&self, url: &Url) {
        match decide(
            url,
            Visit {
                main: true,
                ..Visit::default()
            },
        ) {
            Verdict::Open => self.request(url),
            Verdict::Secure(url) => {
                self.ivars().upgrades.set(1);
                self.request(&url);
            }
            Verdict::Outside => self.send(Event::Outside {
                view: self.id(),
                url: url.clone(),
            }),
            Verdict::Refuse(reason) => self.fail(reason, url),
        }
    }

    fn request(&self, url: &Url) {
        let this = self.ivars();
        let Some(request) = request(url) else {
            return self.fail(Failure::Unsupported, url);
        };
        this.aim.replace(Some(url.clone()));
        // SAFETY: Called on the main thread with a request that is alive.
        unsafe { this.view.loadRequest(&request) };
    }

    pub(super) fn fail(&self, reason: Failure, url: &Url) {
        let this = self.ivars();
        // The rules refuse the same address every time. Then Reload is for the document that is still there.
        let refused = matches!(reason, Failure::OwnNetwork | Failure::Numbers | Failure::Unsupported);
        this.missed.set(!refused || self.shown_address().is_none());
        this.aim.replace(Some(url.clone()));
        this.upgrades.set(0);
        self.send(Event::Failed {
            view: self.id(),
            url: Some(url.clone()),
            reason,
        });
        self.touch();
    }

    pub(super) fn not_arrived(&self, error: &NSError) {
        let this = self.ivars();
        if let Some(reason) = reason(error) {
            this.missed.set(true);
            this.returns.take();
            let upgraded = this.upgrades.replace(0) > 0;
            let reason = if upgraded { Failure::NoSecureConnection } else { reason };
            self.send(Event::Failed {
                view: self.id(),
                url: this.aim.borrow().clone(),
                reason,
            });
        }
        self.touch();
    }

    /// For pages, frames and each redirect of both.
    pub(super) fn judge(&self, action: &WKNavigationAction) -> WKNavigationActionPolicy {
        let this = self.ivars();
        // SAFETY: Plain values of objects that are alive.
        let (url, method, frame, download, kind) = unsafe {
            (
                address(action.request().URL()),
                action.request().HTTPMethod(),
                action.targetFrame().map(|frame| frame.isMainFrame()),
                action.shouldPerformDownload(),
                action.navigationType(),
            )
        };
        let link = kind == WKNavigationType::LinkActivated;
        let Some(url) = url else {
            if frame == Some(true) {
                self.send(Event::Failed {
                    view: self.id(),
                    url: None,
                    reason: Failure::Unsupported,
                });
            }
            return WKNavigationActionPolicy::Cancel;
        };
        if download {
            return if self.may_download(&url, false, None) {
                WKNavigationActionPolicy::Download
            } else {
                WKNavigationActionPolicy::Cancel
            };
        }
        let click = by_click(action);
        let Some(main) = frame else {
            // A new window. Its own view judges the address, so that the page that opened it stays as it is.
            return match decide(
                &url,
                Visit {
                    main: true,
                    popup: true,
                    click,
                },
            ) {
                Verdict::Outside => {
                    self.send(Event::Outside { view: self.id(), url });
                    WKNavigationActionPolicy::Cancel
                }
                _ => WKNavigationActionPolicy::Allow,
            };
        };
        let verdict = decide(
            &url,
            Visit {
                main,
                popup: main && this.fresh.get(),
                click,
            },
        );
        if let (true, Some(background), Verdict::Open | Verdict::Secure(_)) = (link, new_tab(action), &verdict) {
            if matches!(url.scheme(), "https" | "http") {
                self.open_tab(&url, click, background);
                return WKNavigationActionPolicy::Cancel;
            }
        }
        // A page that slept goes back to the address that was checked for it, and nowhere else.
        let returns = this.returns.borrow().clone().filter(|_| main);
        if returns.as_ref().is_some_and(|wanted| *wanted != url) && kind == WKNavigationType::BackForward {
            this.returns.take();
            let page = Weak::new(self);
            later(0.0, move || {
                if let (Some(page), Some(wanted)) = (page.load().filter(|page| !page.closed()), &returns) {
                    page.go(wanted);
                }
            });
            return WKNavigationActionPolicy::Cancel;
        }
        match verdict {
            Verdict::Open => {
                let sends = method.is_none_or(|method| method.to_string() != "GET");
                this.sent.set(this.sent.get() || sends);
                if main {
                    let again = matches!(kind, WKNavigationType::BackForward | WKNavigationType::FormResubmitted);
                    this.carried
                        .set(sends || again && (returns.is_none() || this.worked.get()));
                    this.view.ivars().since.set(false);
                    // A new start, and not the address that `upgrade` loads or a redirect after it.
                    if kind != WKNavigationType::Other {
                        this.upgrades.set(0);
                    }
                    this.fresh.set(this.fresh.get() && url.scheme() == "about");
                    this.aim.replace(Some(url));
                }
                return WKNavigationActionPolicy::Allow;
            }
            Verdict::Secure(url) => self.upgrade(url),
            Verdict::Outside => self.send(Event::Outside { view: self.id(), url }),
            Verdict::Refuse(reason) if main => self.fail(reason, &url),
            Verdict::Refuse(_) => {}
        }
        WKNavigationActionPolicy::Cancel
    }

    fn upgrade(&self, url: Url) {
        let this = self.ivars();
        let count = this.upgrades.get() + 1;
        if count > MOST_UPGRADES {
            return self.fail(Failure::NoSecureConnection, &url);
        }
        this.upgrades.set(count);
        // After WebKit has its answer, or it would cancel the new address together with the old one.
        let page = Weak::new(self);
        later(0.0, move || {
            // Zero when something else was opened or stopped in the meantime.
            if let Some(page) = page
                .load()
                .filter(|page| !page.closed() && page.ivars().upgrades.get() > 0)
            {
                page.request(&url);
            }
        });
    }

    pub(super) fn judge_response(&self, answer: &WKNavigationResponse) -> WKNavigationResponsePolicy {
        // SAFETY: Plain values of an object that is alive.
        let (response, can_show) = unsafe { (answer.response(), answer.canShowMIMEType()) };
        let attached = response
            .downcast_ref::<NSHTTPURLResponse>()
            .and_then(|response| response.valueForHTTPHeaderField(ns_string!("Content-Disposition")))
            .is_some_and(|value| {
                value
                    .to_string()
                    .trim_start()
                    .to_ascii_lowercase()
                    .starts_with("attachment")
            });
        if can_show && !attached {
            return WKNavigationResponsePolicy::Allow;
        }
        match address(response.URL()) {
            Some(url) if self.may_download(&url, false, None) => WKNavigationResponsePolicy::Download,
            _ => WKNavigationResponsePolicy::Cancel,
        }
    }

    /// The page waits for this view. It must be made with the settings that WebKit hands over, or the new window loses
    /// its link to the page and a sign-in never ends.
    pub(super) fn popup(
        &self,
        config: &WKWebViewConfiguration,
        action: &WKNavigationAction,
    ) -> Option<Retained<WKWebView>> {
        // SAFETY: A plain value of an object that is alive.
        let url = address(unsafe { action.request() }.URL());
        let click = by_click(action);
        let empty = !url.as_ref().is_some_and(|url| matches!(url.scheme(), "https" | "http"));
        if let Some(url) = url {
            if decide(
                &url,
                Visit {
                    main: true,
                    popup: true,
                    click,
                },
            ) == Verdict::Outside
            {
                self.send(Event::Outside { view: self.id(), url });
                return None;
            }
        }
        let page = self.sibling(config, true)?;
        rules::wait(&self.ivars().shared, &page);
        // Without the rule list the view would load at once and unprotected.
        if !page.ivars().ready.get() {
            page.close();
            return None;
        }
        let view = Retained::into_super(page.ivars().view.clone());
        self.hand_over(page, click, new_tab(action).unwrap_or(false), empty);
        Some(view)
    }

    /// A link of the menu, beside this page.
    pub(super) fn open_beside(&self, url: &Url) {
        if !self.closed() && may_open(url) {
            self.send(Event::SplitLink {
                view: self.id(),
                url: url.clone(),
            });
        }
    }

    fn open_tab(&self, url: &Url, by_click: bool, background: bool) {
        let this = self.ivars();
        let config = view::configuration(&this.shared, &this.store);
        if let Some(page) = self.sibling(&config, false) {
            // A pop-up shares the sheet of this page through its controller; a new tab has a controller of its own.
            page.darken(&self.darkened());
            page.load(url);
            self.hand_over(page, by_click, background, false);
        }
    }

    /// A hidden view with the same profile, in the same place.
    fn sibling(&self, config: &WKWebViewConfiguration, opened_by_page: bool) -> Option<Retained<Page>> {
        let this = self.ivars();
        if self.closed() || !this.shared.room_for_popup() {
            return None;
        }
        let seat = Seat {
            id: ViewId(this.shared.number()),
            events: this.events.clone(),
            parent: this.parent.clone(),
            store: this.store.clone(),
            bounds: this.bounds.get(),
            shown: false,
            opened_by_page,
        };
        Some(Page::new(&this.shared, config, seat))
    }

    fn hand_over(&self, page: Retained<Page>, by_click: bool, background: bool, empty: bool) {
        let view = page.id();
        self.ivars().shared.wait_for_adoption(page);
        self.send(Event::Popup {
            opener: self.id(),
            view,
            by_click,
            background,
            empty,
        });
    }
}
