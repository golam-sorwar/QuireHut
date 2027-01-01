//! Where the page goes, what it has become, and why it did not get there.
use super::{navigate, View};
use crate::{
    site_policy::{decide, Verdict, Visit},
    win::util::{failure, flag, is_certificate, later, text},
    Event, Failure, Url,
};
use std::{rc::Rc, time::Duration};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::core::Result;

impl View {
    pub(super) fn on_navigation(self: &Rc<Self>, args: Option<ICoreWebView2NavigationStartingEventArgs>) -> Result<()> {
        let Some(args) = args else { return Ok(()) };
        if self.closed.get() {
            // SAFETY: a COM call on the UI thread on arguments of this event.
            return unsafe { args.SetCancel(true) };
        }
        // SAFETY: COM calls on the UI thread on arguments of this event; out values are locals.
        let (uri, click, redirected, navigation) = unsafe {
            let mut navigation = 0;
            let _ = args.NavigationId(&mut navigation);
            (
                text(|value| args.Uri(value)),
                flag(|value| args.IsUserInitiated(value)),
                flag(|value| args.IsRedirected(value)),
                navigation,
            )
        };
        if self.leaving(&uri) {
            // SAFETY: a COM call on the UI thread on arguments of this event.
            return unsafe { args.SetCancel(true) };
        }
        if self.popup_first.replace(false) {
            self.popup_navigation.set(Some(navigation));
        }
        if self.upgrade_to.borrow_mut().take_if(|secure| *secure == uri).is_some() {
            self.upgrade_navigation.set(Some(navigation));
        } else if self.upgrade_navigation.get() != Some(navigation) {
            self.upgrade_navigation.set(None);
        }
        let visit = Visit {
            main: true,
            popup: self.popup_navigation.get() == Some(navigation),
            click,
        };
        let aim = Url::parse(&uri).ok();
        self.aim.replace(aim.clone());
        let verdict = match aim {
            Some(url) => decide(&url, visit),
            None => Verdict::Refuse(Failure::Unsupported),
        };
        if verdict != Verdict::Open {
            // SAFETY: a COM call on the UI thread on arguments of this event.
            unsafe { args.SetCancel(true)? };
        }
        match verdict {
            Verdict::Open => {
                self.certificate_seen.set(false);
                self.ended.set(false);
                let mut page = self.page.borrow_mut();
                page.loading = true;
                page.progress = 0.1;
                drop(page);
                self.changed();
            }
            // The secure address sent us back to `http://`.
            Verdict::Secure(_) if redirected && self.upgrade_navigation.get() == Some(navigation) => {
                self.fail(Failure::NoSecureConnection);
            }
            Verdict::Secure(secure) => {
                *self.upgrade_to.borrow_mut() = Some(secure.to_string());
                // Loaded from the window loop, after the engine has finished with this event.
                let weak = Rc::downgrade(self);
                later(Duration::ZERO, move || {
                    if let Some(core) = weak
                        .upgrade()
                        .filter(|view| !view.closed.get())
                        .and_then(|view| view.core())
                    {
                        navigate(&core, secure.as_str());
                    }
                });
            }
            Verdict::Outside => {
                if let Ok(url) = Url::parse(&uri) {
                    self.emit(Event::Outside { view: self.id, url });
                }
            }
            Verdict::Refuse(reason) => self.fail(reason),
        }
        Ok(())
    }

    pub(super) fn on_frame(self: &Rc<Self>, args: Option<ICoreWebView2NavigationStartingEventArgs>) -> Result<()> {
        let Some(args) = args else { return Ok(()) };
        if self.closed.get() {
            // SAFETY: a COM call on the UI thread on arguments of this event.
            return unsafe { args.SetCancel(true) };
        }
        // SAFETY: COM calls on the UI thread on arguments of this event; out values are locals.
        let (uri, click) = unsafe { (text(|value| args.Uri(value)), flag(|value| args.IsUserInitiated(value))) };
        let url = Url::parse(&uri);
        let verdict = match &url {
            Ok(url) => decide(
                url,
                Visit {
                    main: false,
                    popup: false,
                    click,
                },
            ),
            Err(_) => Verdict::Refuse(Failure::Unsupported),
        };
        if verdict == Verdict::Open {
            return Ok(());
        }
        // SAFETY: a COM call on the UI thread on arguments of this event.
        unsafe { args.SetCancel(true)? };
        if let (Verdict::Outside, Ok(url)) = (verdict, url) {
            self.emit(Event::Outside { view: self.id, url });
        }
        Ok(())
    }

    pub(super) fn on_source(self: &Rc<Self>, _: Option<ICoreWebView2SourceChangedEventArgs>) -> Result<()> {
        let Some(core) = self.core() else { return Ok(()) };
        // SAFETY: a COM call on the UI thread; the string is freed by `text`.
        let url = Url::parse(&unsafe { text(|value| core.webview.Source(value)) }).ok();
        let mut page = self.page.borrow_mut();
        page.secure = url.as_ref().is_some_and(|url| url.scheme() == "https");
        page.url = url;
        drop(page);
        self.changed();
        Ok(())
    }

    pub(super) fn on_content(self: &Rc<Self>, _: Option<ICoreWebView2ContentLoadingEventArgs>) -> Result<()> {
        self.page.borrow_mut().progress = 0.6;
        self.changed();
        Ok(())
    }

    pub(super) fn on_history(self: &Rc<Self>, _: Option<windows::core::IUnknown>) -> Result<()> {
        let Some(core) = self.core() else { return Ok(()) };
        // SAFETY: COM calls on the UI thread; out values are locals.
        let (back, forward) = unsafe {
            (
                flag(|value| core.webview.CanGoBack(value)),
                flag(|value| core.webview.CanGoForward(value)),
            )
        };
        let mut page = self.page.borrow_mut();
        page.back = back;
        page.forward = forward;
        drop(page);
        self.changed();
        Ok(())
    }

    pub(super) fn on_title(self: &Rc<Self>, _: Option<windows::core::IUnknown>) -> Result<()> {
        let Some(core) = self.core() else { return Ok(()) };
        // SAFETY: a COM call on the UI thread; the string is freed by `text`.
        self.page.borrow_mut().title = unsafe { text(|value| core.webview.DocumentTitle(value)) };
        self.changed();
        Ok(())
    }

    pub(super) fn on_completed(self: &Rc<Self>, args: Option<ICoreWebView2NavigationCompletedEventArgs>) -> Result<()> {
        let Some(args) = args else { return Ok(()) };
        // SAFETY: COM calls on the UI thread on arguments of this event; out values are locals.
        let (success, status, navigation) = unsafe {
            let mut status = COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN;
            let mut navigation = 0;
            let _ = args.WebErrorStatus(&mut status);
            let _ = args.NavigationId(&mut navigation);
            (flag(|value| args.IsSuccess(value)), status, navigation)
        };
        let upgrading = self.upgrade_navigation.get() == Some(navigation);
        if upgrading {
            self.upgrade_navigation.set(None);
        }
        let mut page = self.page.borrow_mut();
        page.loading = false;
        page.progress = 1.0;
        drop(page);
        // Cancelled covers Stop, a new address, and every address that the rules refused, which was reported.
        let reason = match status {
            _ if success => None,
            COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED => None,
            status if is_certificate(status) && self.certificate_seen.get() => None,
            _ if upgrading => Some(Failure::NoSecureConnection),
            status => Some(failure(status)),
        };
        if let Some(reason) = reason {
            self.emit_failed(reason);
        }
        self.changed();
        Ok(())
    }

    pub(super) fn on_certificate(
        self: &Rc<Self>,
        args: Option<ICoreWebView2ServerCertificateErrorDetectedEventArgs>,
    ) -> Result<()> {
        let Some(args) = args else { return Ok(()) };
        // There is no way past a bad certificate.
        // SAFETY: a COM call on the UI thread on arguments of this event.
        unsafe { args.SetAction(COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_CANCEL)? };
        if !self.closed.get() {
            self.certificate_seen.set(true);
            self.fail(Failure::Certificate);
        }
        Ok(())
    }

    pub(super) fn on_outside(
        self: &Rc<Self>,
        args: Option<ICoreWebView2LaunchingExternalUriSchemeEventArgs>,
    ) -> Result<()> {
        let Some(args) = args else { return Ok(()) };
        // The Browser asks the person itself, so the engine never opens another program.
        // SAFETY: COM calls on the UI thread on arguments of this event; out values are locals.
        let (uri, click) = unsafe {
            args.SetCancel(true)?;
            (text(|value| args.Uri(value)), flag(|value| args.IsUserInitiated(value)))
        };
        if self.closed.get() {
            return Ok(());
        }
        if let Ok(url) = Url::parse(&uri) {
            if decide(
                &url,
                Visit {
                    main: false,
                    popup: false,
                    click,
                },
            ) == Verdict::Outside
            {
                self.emit(Event::Outside { view: self.id, url });
            }
        }
        Ok(())
    }
}
