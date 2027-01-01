//! Questions a page asks: its dialogs, leaving the page, a website password and permissions. The guard's own
//! password is answered here without asking.
use super::View;
use crate::{
    win::{
        ask::{Deferred, Pending},
        util::{from_guard, realm, site, text},
    },
    Permission, Question,
};
use std::rc::Rc;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::core::{Interface, Result, HSTRING};

impl View {
    pub(super) fn on_dialog(self: &Rc<Self>, args: Option<ICoreWebView2ScriptDialogOpeningEventArgs>) -> Result<()> {
        let Some(args) = args else { return Ok(()) };
        // SAFETY: COM calls on the UI thread on arguments of this event; out values are locals.
        let (uri, kind, message, default) = unsafe {
            let mut kind = COREWEBVIEW2_SCRIPT_DIALOG_KIND_ALERT;
            args.Kind(&mut kind)?;
            (
                text(|value| args.Uri(value)),
                kind,
                text(|value| args.Message(value)),
                text(|value| args.DefaultText(value)),
            )
        };
        let ask = match kind {
            COREWEBVIEW2_SCRIPT_DIALOG_KIND_ALERT => Question::Alert(message),
            COREWEBVIEW2_SCRIPT_DIALOG_KIND_CONFIRM => Question::Confirm(message),
            COREWEBVIEW2_SCRIPT_DIALOG_KIND_PROMPT => Question::Prompt { message, default },
            COREWEBVIEW2_SCRIPT_DIALOG_KIND_BEFOREUNLOAD => Question::LeavePage,
            // An unknown kind is cancelled: the page stays and nothing is accepted.
            _ => return Ok(()),
        };
        // SAFETY: a COM call on the UI thread on arguments of this event.
        let deferral = unsafe { args.GetDeferral()? };
        let leaving = ask == Question::LeavePage;
        let id = self.ask(site(&uri), ask, Deferred::new(deferral, Pending::Dialog(args)));
        if leaving {
            self.leave_asked(id);
        }
        Ok(())
    }

    pub(super) fn on_permission(
        self: &Rc<Self>,
        args: Option<ICoreWebView2PermissionRequestedEventArgs>,
    ) -> Result<()> {
        let Some(args) = args else { return Ok(()) };
        if self.closed.get() {
            // SAFETY: a COM call on the UI thread on arguments of this event.
            return unsafe { args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY) };
        }
        // SAFETY: COM calls on the UI thread on arguments of this event; out values are locals.
        unsafe {
            let mut kind = COREWEBVIEW2_PERMISSION_KIND_UNKNOWN_PERMISSION;
            args.PermissionKind(&mut kind)?;
            // The Browser keeps choices for each site itself; the engine remembers none.
            if let Ok(args) = args.cast::<ICoreWebView2PermissionRequestedEventArgs3>() {
                let _ = args.SetSavesInProfile(false);
            }
            let permission = match kind {
                COREWEBVIEW2_PERMISSION_KIND_CAMERA => Permission::Camera,
                COREWEBVIEW2_PERMISSION_KIND_MICROPHONE => Permission::Microphone,
                COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION => Permission::Location,
                COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS => Permission::Notifications,
                // Everything the Browser cannot ask about is refused.
                _ => return args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY),
            };
            let uri = text(|value| args.Uri(value));
            let deferral = args.GetDeferral()?;
            self.ask(
                site(&uri),
                Question::Permission(permission),
                Deferred::new(deferral, Pending::Permission(args)),
            );
        }
        Ok(())
    }

    pub(super) fn on_password(
        self: &Rc<Self>,
        args: Option<ICoreWebView2BasicAuthenticationRequestedEventArgs>,
    ) -> Result<()> {
        let Some(args) = args else { return Ok(()) };
        if self.closed.get() {
            // SAFETY: a COM call on the UI thread on arguments of this event.
            return unsafe { args.SetCancel(true) };
        }
        // SAFETY: COM calls on the UI thread on arguments of this event; out values are locals.
        unsafe {
            let uri = text(|value| args.Uri(value));
            if from_guard(&uri, self.guard.port) {
                let response = args.Response()?;
                response.SetUserName(&HSTRING::from(self.guard.user.as_str()))?;
                return response.SetPassword(&HSTRING::from(self.guard.password.as_str()));
            }
            let realm = realm(&text(|value| args.Challenge(value)));
            let deferral = args.GetDeferral()?;
            self.ask(
                site(&uri),
                Question::Password { realm },
                Deferred::new(deferral, Pending::Password(args)),
            );
        }
        Ok(())
    }
}
