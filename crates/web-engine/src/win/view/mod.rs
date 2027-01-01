//! One website view: a WebView2 controller, its protections, and every event the Browser needs from it.
mod downloads;
mod popups;
mod questions;

use super::{
    ask::Deferred,
    env,
    util::{failure, flag, is_certificate, later, shortcut, text},
    Shared,
};
use crate::{
    site_policy::{decide, Verdict, Visit},
    Answer, Bounds, EngineView, Event, Events, Failure, Guard, PageAction, PageState, Profile, Question, Url, ViewId,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::PathBuf,
    rc::{Rc, Weak},
    time::{Duration, Instant},
};
use webview2_com::{
    AcceleratorKeyPressedEventHandler, BasicAuthenticationRequestedEventHandler,
    CallDevToolsProtocolMethodCompletedHandler, ContentLoadingEventHandler,
    CreateCoreWebView2ControllerCompletedHandler, DocumentTitleChangedEventHandler, DownloadStartingEventHandler,
    FindMatchCountChangedEventHandler, FindStartCompletedHandler, HistoryChangedEventHandler,
    IsDocumentPlayingAudioChangedEventHandler, IsMutedChangedEventHandler, LaunchingExternalUriSchemeEventHandler,
    Microsoft::Web::WebView2::Win32::*, NavigationCompletedEventHandler, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, PermissionRequestedEventHandler, PrintToPdfCompletedHandler,
    ProcessFailedEventHandler, ScriptDialogOpeningEventHandler, ServerCertificateErrorDetectedEventHandler,
    SourceChangedEventHandler, TrySuspendCompletedHandler, WindowCloseRequestedEventHandler,
};
use windows::{
    core::{Interface, Result, HSTRING},
    Win32::Foundation::{HWND, RECT},
};

/// `Changed` reaches the Browser at most ten times a second.
const CHANGED_GAP: Duration = Duration::from_millis(100);

/// Builds an event handler that holds its view weakly, so a handler never keeps a closed view alive, and that
/// does nothing once the view has closed. With `always` it runs after that too, for events whose default would
/// let the engine act alone: its own window, a download straight to a folder, or its own password box.
macro_rules! handler {
    ($kind:ident, $view:expr, $on:ident, always) => {{
        let weak = Rc::downgrade($view);
        $kind::create(Box::new(move |_, args| match weak.upgrade() {
            Some(view) => view.$on(args),
            None => Ok(()),
        }))
    }};
    ($kind:ident, $view:expr, $on:ident) => {{
        let weak = Rc::downgrade($view);
        $kind::create(Box::new(move |_, args| match weak.upgrade() {
            Some(view) if !view.closed.get() => view.$on(args),
            _ => Ok(()),
        }))
    }};
}

/// Taken over by the Browser. Dropping it closes the view.
pub(super) struct WinView(pub(super) Rc<View>);

impl Drop for WinView {
    fn drop(&mut self) {
        self.0.close();
    }
}

type Then = Box<dyn FnOnce(Option<ICoreWebView2>)>;

pub(super) struct View {
    pub(super) id: ViewId,
    pub(super) profile: Profile,
    pub(super) guard: Guard,
    pub(super) generation: Cell<u64>,
    pub(super) closed: Cell<bool>,
    events: Events,
    shared: Weak<Shared>,
    window: HWND,
    core: RefCell<Option<Core>>,
    /// What the Browser asked for before the engine was ready.
    want: RefCell<Want>,
    page: RefCell<PageState>,
    /// Where the newest navigation of the page itself wanted to go.
    aim: RefCell<Option<Url>>,
    asks: RefCell<HashMap<u64, Deferred>>,
    downloads: RefCell<HashMap<u64, Download>>,
    next: Cell<u64>,
    /// A pop-up's first address may be `about:blank` or `blob:`, which a typed address may not.
    popup_first: Cell<bool>,
    popup_navigation: Cell<Option<u64>>,
    /// The `https://` address tried instead of an `http://` one, and then its navigation.
    upgrade_to: RefCell<Option<String>>,
    upgrade_navigation: Cell<Option<u64>>,
    certificate_seen: Cell<bool>,
    last_changed: Cell<Option<Instant>>,
    changed_due: Cell<bool>,
}

#[derive(Clone)]
struct Core {
    controller: ICoreWebView2Controller,
    webview: ICoreWebView2,
    env: ICoreWebView2Environment,
    /// Missing in engines older than the find calls.
    find: Option<ICoreWebView2Find>,
}

struct Want {
    bounds: Bounds,
    visible: bool,
    zoom: f64,
    muted: bool,
    url: Option<Url>,
}

struct Download {
    /// Present until the Browser has chosen where the file goes.
    ask: Option<Deferred>,
    operation: ICoreWebView2DownloadOperation,
}

impl View {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        shared: &Rc<Shared>,
        id: ViewId,
        profile: Profile,
        guard: Guard,
        events: Events,
        window: HWND,
        popup: bool,
        url: Option<Url>,
        bounds: Bounds,
    ) -> Rc<Self> {
        Rc::new(Self {
            id,
            profile,
            guard,
            generation: Cell::new(0),
            closed: Cell::new(false),
            events,
            shared: Rc::downgrade(shared),
            window,
            core: RefCell::new(None),
            want: RefCell::new(Want {
                bounds,
                visible: !popup,
                zoom: 1.0,
                muted: false,
                url,
            }),
            page: RefCell::new(PageState::default()),
            aim: RefCell::new(None),
            asks: RefCell::new(HashMap::new()),
            downloads: RefCell::new(HashMap::new()),
            next: Cell::new(1),
            popup_first: Cell::new(popup),
            popup_navigation: Cell::new(None),
            upgrade_to: RefCell::new(None),
            upgrade_navigation: Cell::new(None),
            certificate_seen: Cell::new(false),
            last_changed: Cell::new(None),
            changed_due: Cell::new(false),
        })
    }

    fn emit(&self, event: Event) {
        (self.events)(event);
    }

    fn core(&self) -> Option<Core> {
        self.core.borrow().clone()
    }

    pub(super) fn webview(&self) -> Option<ICoreWebView2> {
        self.core.borrow().as_ref().map(|core| core.webview.clone())
    }

    fn number(&self) -> u64 {
        let number = self.next.get();
        self.next.set(number + 1);
        number
    }

    /// Asks for `state` again, at most ten times a second. The last change is always sent.
    fn changed(self: &Rc<Self>) {
        if self.changed_due.get() {
            return;
        }
        let wait = self
            .last_changed
            .get()
            .map_or(Duration::ZERO, |last| CHANGED_GAP.saturating_sub(last.elapsed()));
        if wait.is_zero() {
            self.last_changed.set(Some(Instant::now()));
            self.emit(Event::Changed(self.id));
            return;
        }
        self.changed_due.set(true);
        let weak = Rc::downgrade(self);
        later(wait, move || {
            if let Some(view) = weak.upgrade() {
                view.changed_due.set(false);
                if !view.closed.get() {
                    view.changed();
                }
            }
        });
    }

    fn fail(self: &Rc<Self>, reason: Failure) {
        self.page.borrow_mut().loading = false;
        self.emit_failed(reason);
        self.changed();
    }

    fn emit_failed(&self, reason: Failure) {
        let url = self.aim.borrow().clone();
        self.emit(Event::Failed {
            view: self.id,
            url,
            reason,
        });
    }

    /// The environment could not be made or could not make this view.
    pub(super) fn broken(self: &Rc<Self>) {
        if !self.closed.get() {
            self.fail(Failure::Other);
        }
    }

    fn ask(&self, site: String, ask: Question, deferred: Deferred) {
        let id = self.number();
        self.asks.borrow_mut().insert(id, deferred);
        self.emit(Event::Question {
            view: self.id,
            id,
            site,
            ask,
        });
    }

    pub(super) fn start(self: &Rc<Self>, env: &ICoreWebView2Environment) {
        self.create(env, None);
    }

    /// Makes the engine's view. `then` hears the result, for a pop-up whose page waits for it.
    fn create(self: &Rc<Self>, env: &ICoreWebView2Environment, then: Option<Then>) {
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
        // SAFETY: COM calls on the UI thread; `self.window` is the Browser's window, which outlives its views.
        let started = unsafe {
            env.cast::<ICoreWebView2Environment10>().and_then(|env| {
                let options = env.CreateCoreWebView2ControllerOptions()?;
                options.SetIsInPrivateModeEnabled(matches!(self.profile, Profile::Private(_)))?;
                env.CreateCoreWebView2ControllerWithOptions(self.window, &options, &handler)
            })
        };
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
            Ok(Core {
                controller: controller.clone(),
                webview,
                env: env.clone(),
                find,
            })
        }
    }

    fn on_navigation(self: &Rc<Self>, args: Option<ICoreWebView2NavigationStartingEventArgs>) -> Result<()> {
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

    fn on_frame(self: &Rc<Self>, args: Option<ICoreWebView2NavigationStartingEventArgs>) -> Result<()> {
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

    fn on_source(self: &Rc<Self>, _: Option<ICoreWebView2SourceChangedEventArgs>) -> Result<()> {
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

    fn on_content(self: &Rc<Self>, _: Option<ICoreWebView2ContentLoadingEventArgs>) -> Result<()> {
        self.page.borrow_mut().progress = 0.6;
        self.changed();
        Ok(())
    }

    fn on_history(self: &Rc<Self>, _: Option<windows::core::IUnknown>) -> Result<()> {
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

    fn on_title(self: &Rc<Self>, _: Option<windows::core::IUnknown>) -> Result<()> {
        let Some(core) = self.core() else { return Ok(()) };
        // SAFETY: a COM call on the UI thread; the string is freed by `text`.
        self.page.borrow_mut().title = unsafe { text(|value| core.webview.DocumentTitle(value)) };
        self.changed();
        Ok(())
    }

    fn on_completed(self: &Rc<Self>, args: Option<ICoreWebView2NavigationCompletedEventArgs>) -> Result<()> {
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

    fn on_certificate(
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

    fn on_outside(self: &Rc<Self>, args: Option<ICoreWebView2LaunchingExternalUriSchemeEventArgs>) -> Result<()> {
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

    fn on_process(self: &Rc<Self>, args: Option<ICoreWebView2ProcessFailedEventArgs>) -> Result<()> {
        let Some(args) = args else { return Ok(()) };
        let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE;
        // SAFETY: a COM call on the UI thread on arguments of this event; `kind` is a local.
        unsafe { args.ProcessFailedKind(&mut kind)? };
        if matches!(
            kind,
            COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED
                | COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
        ) {
            self.page.borrow_mut().loading = false;
            self.emit(Event::Stopped(self.id));
            self.changed();
        }
        Ok(())
    }

    fn on_sound(self: &Rc<Self>, _: Option<windows::core::IUnknown>) -> Result<()> {
        self.changed();
        Ok(())
    }

    fn on_key(self: &Rc<Self>, args: Option<ICoreWebView2AcceleratorKeyPressedEventArgs>) -> Result<()> {
        let Some(args) = args else { return Ok(()) };
        // SAFETY: COM calls on the UI thread on arguments of this event; out values are locals.
        unsafe {
            let mut kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_UP;
            let mut key = 0;
            let mut status = COREWEBVIEW2_PHYSICAL_KEY_STATUS::default();
            args.KeyEventKind(&mut kind)?;
            if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN {
                return Ok(());
            }
            args.VirtualKey(&mut key)?;
            // Every other key belongs to the page.
            let Some(shortcut) = shortcut(key) else { return Ok(()) };
            args.SetHandled(true)?;
            let _ = args.PhysicalKeyStatus(&mut status);
            if !status.WasKeyDown.as_bool() {
                self.emit(Event::Key {
                    view: self.id,
                    key: shortcut,
                });
            }
        }
        Ok(())
    }

    fn on_found(self: &Rc<Self>, _: Option<windows::core::IUnknown>) -> Result<()> {
        self.report_found();
        Ok(())
    }

    fn report_found(&self) {
        let count = self.core().and_then(|core| core.find).and_then(|find| {
            let mut count = 0;
            // SAFETY: a COM call on the UI thread; `count` is a local.
            unsafe { find.MatchCount(&mut count) }
                .ok()
                .and_then(|()| u32::try_from(count).ok())
        });
        self.emit(Event::Found { view: self.id, count });
    }

    /// Hidden views sleep unless they play sound, download or wait for an answer.
    fn visibility(&self, core: &Core, visible: bool) {
        let resting = !visible && self.asks.borrow().is_empty() && self.downloads.borrow().is_empty();
        // SAFETY: COM calls on the UI thread on this view's objects.
        unsafe {
            let memory = core.webview.cast::<ICoreWebView2_19>();
            if visible {
                if let Ok(webview) = &memory {
                    let _ = webview.SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL);
                }
                // A visible view wakes from sleep by itself.
                let _ = core.controller.SetIsVisible(true);
                return;
            }
            let _ = core.controller.SetIsVisible(false);
            if let Ok(webview) = &memory {
                let _ = webview.SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW);
            }
            let playing = core
                .webview
                .cast::<ICoreWebView2_8>()
                .is_ok_and(|webview| flag(|value| webview.IsDocumentPlayingAudio(value)));
            if resting && !playing {
                if let Ok(webview) = core.webview.cast::<ICoreWebView2_3>() {
                    let _ = webview.TrySuspend(&TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(()))));
                }
            }
        }
    }

    /// Completes every open question, hides the view, and closes it after the current engine callback.
    fn close(self: &Rc<Self>) {
        if self.closed.replace(true) {
            return;
        }
        let asks = std::mem::take(&mut *self.asks.borrow_mut());
        drop(asks);
        // Downloads that wait for a place end; started ones go on in the engine and keep reporting.
        let waiting: Vec<Deferred> = self
            .downloads
            .borrow_mut()
            .values_mut()
            .filter_map(|download| download.ask.take())
            .collect();
        drop(waiting);
        let core = self.core.borrow_mut().take();
        if let Some(core) = core {
            // SAFETY: COM calls on the UI thread on this view's objects.
            unsafe {
                let _ = core.controller.SetIsVisible(false);
                if let Some(find) = &core.find {
                    let _ = find.Stop();
                }
            }
            // The view lives until its controller has closed, so late events still find it and refuse.
            let (controller, view) = (core.controller, self.clone());
            later(Duration::ZERO, move || {
                // SAFETY: a COM call on the UI thread, from the window loop and not from inside an engine callback.
                let _ = unsafe { controller.Close() };
                drop(view);
            });
        }
        if let Some(shared) = self.shared.upgrade() {
            env::leave(&shared, self);
        }
    }
}

fn navigate(core: &Core, url: &str) {
    // SAFETY: a COM call on the UI thread; the string lives until it returns.
    let _ = unsafe { core.webview.Navigate(&HSTRING::from(url)) };
}

fn place(core: &Core, bounds: Bounds) {
    let rect = RECT {
        left: bounds.x.round() as i32,
        top: bounds.y.round() as i32,
        right: (bounds.x + bounds.width).round() as i32,
        bottom: (bounds.y + bounds.height).round() as i32,
    };
    // SAFETY: a COM call on the UI thread on this view's controller.
    let _ = unsafe { core.controller.SetBounds(rect) };
}

impl EngineView for WinView {
    fn load(&self, url: &Url) {
        match self.0.core() {
            Some(core) => navigate(&core, url.as_str()),
            None => self.0.want.borrow_mut().url = Some(url.clone()),
        }
    }

    fn act(&self, action: PageAction) {
        let Some(core) = self.0.core() else { return };
        // SAFETY: COM calls on the UI thread on this view's objects.
        unsafe {
            let _ = match action {
                PageAction::Back => core.webview.GoBack(),
                PageAction::Forward => core.webview.GoForward(),
                PageAction::Reload => core.webview.Reload(),
                PageAction::ReloadFresh => core.webview.CallDevToolsProtocolMethod(
                    &HSTRING::from("Page.reload"),
                    &HSTRING::from(r#"{"ignoreCache":true}"#),
                    &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(()))),
                ),
                PageAction::Stop => core.webview.Stop(),
                PageAction::Print => core
                    .webview
                    .cast::<ICoreWebView2_16>()
                    .and_then(|webview| webview.ShowPrintUI(COREWEBVIEW2_PRINT_DIALOG_KIND_BROWSER)),
                PageAction::Focus => core.controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC),
                PageAction::FindNext => core.find.as_ref().map_or(Ok(()), |find| find.FindNext()),
                PageAction::FindPrevious => core.find.as_ref().map_or(Ok(()), |find| find.FindPrevious()),
                PageAction::FindClose => core.find.as_ref().map_or(Ok(()), |find| find.Stop()),
            };
        }
    }

    fn state(&self) -> PageState {
        let mut page = self.0.page.borrow().clone();
        if let Some(core) = self.0.core() {
            // SAFETY: COM calls on the UI thread; out values are locals.
            unsafe {
                if let Ok(webview) = core.webview.cast::<ICoreWebView2_8>() {
                    page.muted = flag(|value| webview.IsMuted(value));
                    page.playing = flag(|value| webview.IsDocumentPlayingAudio(value));
                }
            }
        }
        page
    }

    fn set_bounds(&self, bounds: Bounds) {
        self.0.want.borrow_mut().bounds = bounds;
        if let Some(core) = self.0.core() {
            place(&core, bounds);
        }
    }

    fn show(&self, visible: bool) {
        self.0.want.borrow_mut().visible = visible;
        if let Some(core) = self.0.core() {
            self.0.visibility(&core, visible);
        }
    }

    fn zoom(&self, factor: f64) {
        self.0.want.borrow_mut().zoom = factor;
        if let Some(core) = self.0.core() {
            // SAFETY: a COM call on the UI thread on this view's controller.
            let _ = unsafe { core.controller.SetZoomFactor(factor) };
        }
    }

    fn find(&self, text: &str) {
        let Some(core) = self.0.core() else { return };
        let Some(find) = core.find.clone() else {
            return self.0.emit(Event::Found {
                view: self.0.id,
                count: None,
            });
        };
        let weak = Rc::downgrade(&self.0);
        // SAFETY: COM calls on the UI thread on this view's objects; the engine answers through the handler.
        let started = unsafe {
            if text.is_empty() {
                let _ = find.Stop();
                return;
            }
            core.env.cast::<ICoreWebView2Environment15>().and_then(|env| {
                let options = env.CreateFindOptions()?;
                options.SetFindTerm(&HSTRING::from(text))?;
                options.SetSuppressDefaultFindDialog(true)?;
                options.SetShouldHighlightAllMatches(true)?;
                find.Start(
                    &options,
                    &FindStartCompletedHandler::create(Box::new(move |_| {
                        if let Some(view) = weak.upgrade().filter(|view| !view.closed.get()) {
                            view.report_found();
                        }
                        Ok(())
                    })),
                )
            })
        };
        if started.is_err() {
            self.0.emit(Event::Found {
                view: self.0.id,
                count: None,
            });
        }
    }

    fn mute(&self, muted: bool) -> bool {
        self.0.want.borrow_mut().muted = muted;
        if let Some(core) = self.0.core() {
            // SAFETY: a COM call on the UI thread on this view's objects.
            let _ = unsafe {
                core.webview
                    .cast::<ICoreWebView2_8>()
                    .and_then(|webview| webview.SetIsMuted(muted))
            };
        }
        true
    }

    fn save_pdf(&self, to: PathBuf) {
        let view = self.0.id;
        let Some(core) = self.0.core() else {
            return self.0.emit(Event::PdfSaved { view, saved: false });
        };
        let events = self.0.events.clone();
        let handler = PrintToPdfCompletedHandler::create(Box::new(move |result, saved| {
            events(Event::PdfSaved {
                view,
                saved: result.is_ok() && saved,
            });
            Ok(())
        }));
        // SAFETY: a COM call on the UI thread; the path lives until it returns and the engine answers through
        // the handler.
        let started = unsafe {
            core.webview.cast::<ICoreWebView2_7>().and_then(|webview| {
                webview.PrintToPdf(
                    &HSTRING::from(to.as_path()),
                    None::<&ICoreWebView2PrintSettings>,
                    &handler,
                )
            })
        };
        if started.is_err() {
            self.0.emit(Event::PdfSaved { view, saved: false });
        }
    }

    fn answer(&self, question: u64, answer: Answer) {
        let waiting = self.0.asks.borrow_mut().remove(&question);
        if let Some(waiting) = waiting {
            waiting.answer(&answer);
        }
    }

    fn save_download(&self, id: u64, to: Option<PathBuf>) {
        self.0.save_download(id, to);
    }

    fn cancel_download(&self, id: u64) {
        self.0.cancel_download(id);
    }
}
