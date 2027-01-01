//! Questions that keep the engine waiting. Each holds the engine's deferral and completes it exactly once:
//! with the person's answer, or with `No` when it is dropped, for example because the view closed.
use crate::Answer;
use std::path::Path;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::core::HSTRING;

pub(super) enum Pending {
    Dialog(ICoreWebView2ScriptDialogOpeningEventArgs),
    Password(ICoreWebView2BasicAuthenticationRequestedEventArgs),
    Permission(ICoreWebView2PermissionRequestedEventArgs),
    Download(ICoreWebView2DownloadStartingEventArgs),
    /// A page waits for the window it opened.
    Window(ICoreWebView2NewWindowRequestedEventArgs),
}

pub(super) struct Deferred {
    /// Taken when completed, so a second completion cannot happen.
    deferral: Option<ICoreWebView2Deferral>,
    pending: Pending,
}

impl Deferred {
    pub(super) fn new(deferral: ICoreWebView2Deferral, pending: Pending) -> Self {
        Self {
            deferral: Some(deferral),
            pending,
        }
    }

    pub(super) fn answer(mut self, answer: &Answer) {
        self.finish(answer);
    }

    /// Gives the waiting page its new window.
    pub(super) fn open_window(mut self, window: &ICoreWebView2) {
        let Some(deferral) = self.deferral.take() else { return };
        if let Pending::Window(args) = &self.pending {
            // SAFETY: COM calls on the UI thread on arguments the engine handed to this event.
            unsafe {
                if args.SetNewWindow(window).is_err() {
                    let _ = args.SetHandled(true);
                }
            }
        }
        // SAFETY: the deferral was taken above, so this is its only completion.
        let _ = unsafe { deferral.Complete() };
    }

    /// Lets a download start into `to`, without the engine's own download window.
    pub(super) fn save(mut self, to: &Path) {
        let Some(deferral) = self.deferral.take() else { return };
        if let Pending::Download(args) = &self.pending {
            // SAFETY: COM calls on the UI thread on arguments the engine handed to this event.
            unsafe {
                if args.SetResultFilePath(&HSTRING::from(to)).is_err() {
                    let _ = args.SetCancel(true);
                }
                let _ = args.SetHandled(true);
            }
        }
        // SAFETY: the deferral was taken above, so this is its only completion.
        let _ = unsafe { deferral.Complete() };
    }

    fn finish(&mut self, answer: &Answer) {
        let Some(deferral) = self.deferral.take() else { return };
        // SAFETY: COM calls on the UI thread on arguments the engine handed to this event. A failed call still
        // completes the deferral below, so the page never waits forever.
        unsafe {
            let _ = match (&self.pending, answer) {
                (Pending::Dialog(args), Answer::Yes) => args.Accept(),
                (Pending::Dialog(args), Answer::Text(text)) => args
                    .SetResultText(&HSTRING::from(text.as_str()))
                    .and_then(|()| args.Accept()),
                // Not accepting is the answer No: the dialog is cancelled and the page stays.
                (Pending::Dialog(_), _) => Ok(()),
                (Pending::Password(args), Answer::Password { user, password }) => {
                    args.Response().and_then(|response| {
                        response.SetUserName(&HSTRING::from(user.as_str()))?;
                        response.SetPassword(&HSTRING::from(password.as_str()))
                    })
                }
                (Pending::Password(args), _) => args.SetCancel(true),
                (Pending::Permission(args), Answer::Yes) => args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW),
                (Pending::Permission(args), _) => args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY),
                (Pending::Download(args), _) => args.SetCancel(true),
                // Handled without a window: the engine opens nothing of its own.
                (Pending::Window(args), _) => args.SetHandled(true),
            };
            let _ = deferral.Complete();
        }
    }
}

impl Drop for Deferred {
    fn drop(&mut self) {
        self.finish(&Answer::No);
    }
}
