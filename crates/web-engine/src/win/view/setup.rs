//! Making the engine's view, and every protection that is in place before it shows or loads anything.
use super::{host, navigate, place, Core, Then, View};
use crate::{
    win::{
        env,
        util::{later, text},
    },
    Profile,
};
use std::{cell::Cell, rc::Rc, time::Duration};
use webview2_com::{
    AcceleratorKeyPressedEventHandler, BasicAuthenticationRequestedEventHandler, ContentLoadingEventHandler,
    CreateCoreWebView2ControllerCompletedHandler, DocumentTitleChangedEventHandler, DownloadStartingEventHandler,
    FindMatchCountChangedEventHandler, HistoryChangedEventHandler, IsDocumentPlayingAudioChangedEventHandler,
    IsMutedChangedEventHandler, LaunchingExternalUriSchemeEventHandler, Microsoft::Web::WebView2::Win32::*,
    NavigationCompletedEventHandler, NavigationStartingEventHandler, NewWindowRequestedEventHandler,
    PermissionRequestedEventHandler, ProcessFailedEventHandler, RasterizationScaleChangedEventHandler,
    ScriptDialogOpeningEventHandler, ServerCertificateErrorDetectedEventHandler, SourceChangedEventHandler,
    WindowCloseRequestedEventHandler,
};
use windows::{
    core::{Error, Interface, Result, HSTRING},
    Win32::Foundation::E_FAIL,
};

impl View {
    pub(in crate::win) fn start(self: &Rc<Self>, env: &ICoreWebView2Environment) {
        self.create(env, None);
    }

    /// Makes the engine's view. `then` hears the result, for a pop-up whose page waits for it.
    pub(super) fn create(self: &Rc<Self>, env: &ICoreWebView2Environment, then: Option<Then>) {
        let slot = Rc::new(Cell::new(then));
        let answer = slot.clone();
        let weak = Rc::downgrade(self);
        let made_in = env.clone();
        let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |result, controller| {
            let then = answer.take();
            match (weak.upgrade(), result, controller) {
                (Some(view), Ok(()), Some(controller)) if !view.closed.get() => view.ready(&controller, &made_in, then),
                (view, _, controller) => {
                    if let Some(controller) = controller {
                        // SAFETY: a COM call on the UI thread on a controller nobody else holds.
                        let _ = unsafe { controller.Close() };
                    }
                    if let Some(then) = then {
                        then(None);
                    }
                    if let Some(view) = view {
                        view.broken();
                    }
                }
            }
            Ok(())
        }));
        let host = host::make(self.window);
        self.host.set(host);
        // SAFETY: COM calls on the UI thread; the host is a window of this view, which lives until the controller has
        // closed.
        let started = host.ok_or_else(|| Error::from(E_FAIL)).and_then(|host| unsafe {
            env.cast::<ICoreWebView2Environment10>().and_then(|env| {
                let options = env.CreateCoreWebView2ControllerOptions()?;
                options.SetIsInPrivateModeEnabled(matches!(self.profile, Profile::Private(_)))?;
                env.CreateCoreWebView2ControllerWithOptions(host, &options, &handler)
            })
        });
        if started.is_err() {
            if let Some(then) = slot.take() {
                then(None);
            }
            let weak = Rc::downgrade(self);
            later(Duration::ZERO, move || {
                if let Some(view) = weak.upgrade() {
                    view.broken();
                }
            });
        }
    }

    fn ready(
        self: &Rc<Self>,
        controller: &ICoreWebView2Controller,
        env: &ICoreWebView2Environment,
        then: Option<Then>,
    ) {
        let core = match self.protect(controller, env) {
            Ok(core) => core,
            Err(_) => {
                // SAFETY: a COM call on the UI thread on a controller that only this function holds.
                let _ = unsafe { controller.Close() };
                if let Some(then) = then {
                    then(None);
                }
                return self.broken();
            }
        };
        *self.core.borrow_mut() = Some(core.clone());
        // A pop-up gets its page before any address loads.
        if let Some(then) = then {
            then(Some(core.webview.clone()));
        }
        let (bounds, zoom, muted, visible, url) = {
            let mut want = self.want.borrow_mut();
            (want.bounds, want.zoom, want.muted, want.visible, want.url.take())
        };
        place(&core, bounds);
        // SAFETY: COM calls on the UI thread on the view made above.
        unsafe {
            let _ = core.controller.SetZoomFactor(zoom);
            if muted {
                let _ = core
                    .webview
                    .cast::<ICoreWebView2_8>()
                    .and_then(|webview| webview.SetIsMuted(true));
            }
        }
        // A view that starts hidden, like a pop-up before `adopt`, must still load its first page, so it only
        // rests after the Browser hides it.
        if visible {
            self.visibility(&core, true);
        }
        // Before the first address, so that its document starts dark.
        if !self.dark.borrow().hosts_empty() {
            self.apply_dark(&core);
        }
        if let Some(url) = url {
            navigate(&core, url.as_str());
        }
        if let Some(shared) = self.shared.upgrade() {
            env::erase_waiting(&shared, self.profile, &core.webview);
        }
    }

    /// Puts every protection in place before the view shows or loads anything.
    fn protect(self: &Rc<Self>, controller: &ICoreWebView2Controller, env: &ICoreWebView2Environment) -> Result<Core> {
        let mut token = 0;
        // SAFETY: COM calls on the UI thread on a view that the engine has just handed over; `token` is a local
        // that each call writes once. The handlers hold the view weakly.
        unsafe {
            controller.SetIsVisible(false)?;
            // Bounds in the same logical pixels as the Browser; the engine follows the scale of the screen.
            controller
                .cast::<ICoreWebView2Controller3>()?
                .SetBoundsMode(COREWEBVIEW2_BOUNDS_MODE_USE_RASTERIZATION_SCALE)?;
            let webview = controller.CoreWebView2()?;

            let settings = webview.Settings()?;
            settings.SetIsWebMessageEnabled(false)?;
            settings.SetAreHostObjectsAllowed(false)?;
            settings.SetAreDefaultScriptDialogsEnabled(false)?;
            settings.SetAreDevToolsEnabled(cfg!(debug_assertions))?;
            // A failure gets a calm page of the Browser instead of the engine's page.
            settings.SetIsBuiltInErrorPageEnabled(false)?;
            let settings = settings.cast::<ICoreWebView2Settings2>()?;
            let agent = text(|value| settings.UserAgent(value));
            if !agent.is_empty() {
                settings.SetUserAgent(&HSTRING::from(format!(
                    "{agent} QuireHut/{}",
                    env!("CARGO_PKG_VERSION")
                )))?;
            }

            webview.add_NavigationStarting(
                &handler!(NavigationStartingEventHandler, self, on_navigation, always),
                &mut token,
            )?;
            webview.add_FrameNavigationStarting(
                &handler!(NavigationStartingEventHandler, self, on_frame, always),
                &mut token,
            )?;
            webview.add_SourceChanged(&handler!(SourceChangedEventHandler, self, on_source), &mut token)?;
            webview.add_ContentLoading(&handler!(ContentLoadingEventHandler, self, on_content), &mut token)?;
            webview.add_HistoryChanged(&handler!(HistoryChangedEventHandler, self, on_history), &mut token)?;
            webview
                .add_DocumentTitleChanged(&handler!(DocumentTitleChangedEventHandler, self, on_title), &mut token)?;
            webview.add_NavigationCompleted(
                &handler!(NavigationCompletedEventHandler, self, on_completed),
                &mut token,
            )?;
            webview.add_NewWindowRequested(
                &handler!(NewWindowRequestedEventHandler, self, on_new_window, always),
                &mut token,
            )?;
            webview
                .add_WindowCloseRequested(&handler!(WindowCloseRequestedEventHandler, self, on_close), &mut token)?;
            webview.add_ScriptDialogOpening(&handler!(ScriptDialogOpeningEventHandler, self, on_dialog), &mut token)?;
            webview.add_PermissionRequested(
                &handler!(PermissionRequestedEventHandler, self, on_permission, always),
                &mut token,
            )?;
            webview.add_ProcessFailed(&handler!(ProcessFailedEventHandler, self, on_process), &mut token)?;
            webview.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
                &handler!(DownloadStartingEventHandler, self, on_download, always),
                &mut token,
            )?;
            let sound = webview.cast::<ICoreWebView2_8>()?;
            sound.add_IsMutedChanged(&handler!(IsMutedChangedEventHandler, self, on_sound), &mut token)?;
            sound.add_IsDocumentPlayingAudioChanged(
                &handler!(IsDocumentPlayingAudioChangedEventHandler, self, on_sound),
                &mut token,
            )?;
            webview.cast::<ICoreWebView2_10>()?.add_BasicAuthenticationRequested(
                &handler!(BasicAuthenticationRequestedEventHandler, self, on_password, always),
                &mut token,
            )?;
            webview.cast::<ICoreWebView2_14>()?.add_ServerCertificateErrorDetected(
                &handler!(ServerCertificateErrorDetectedEventHandler, self, on_certificate, always),
                &mut token,
            )?;
            webview.cast::<ICoreWebView2_18>()?.add_LaunchingExternalUriScheme(
                &handler!(LaunchingExternalUriSchemeEventHandler, self, on_outside, always),
                &mut token,
            )?;
            // Needed later for hidden views; asked now so an engine without it fails here and not in silence.
            webview.cast::<ICoreWebView2_19>()?;
            controller
                .add_AcceleratorKeyPressed(&handler!(AcceleratorKeyPressedEventHandler, self, on_key), &mut token)?;

            let find = webview
                .cast::<ICoreWebView2_28>()
                .and_then(|webview| webview.Find())
                .ok();
            if let Some(find) = &find {
                find.add_MatchCountChanged(&handler!(FindMatchCountChangedEventHandler, self, on_found), &mut token)?;
            }
            let controller3 = controller.cast::<ICoreWebView2Controller3>()?;
            controller3.add_RasterizationScaleChanged(
                &handler!(RasterizationScaleChangedEventHandler, self, on_scale),
                &mut token,
            )?;
            Ok(Core {
                host: self.host.get().ok_or_else(|| Error::from(E_FAIL))?,
                controller: controller.clone(),
                webview,
                env: env.clone(),
                find,
            })
        }
    }

    /// The screen changed its scale, so the same logical place has other pixels.
    fn on_scale(self: &Rc<Self>, _: Option<windows::core::IUnknown>) -> Result<()> {
        if let Some(core) = self.core() {
            place(&core, self.want.borrow().bounds);
        }
        Ok(())
    }
}
