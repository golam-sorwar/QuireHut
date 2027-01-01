//! One website view: a WebView2 controller, its protections, and every event the Browser needs from it.
mod content;
mod downloads;
mod host;
mod leave;
mod popups;
mod questions;

use super::{
    ask::Deferred,
    env,
    util::{flag, later, shortcut},
    Shared,
};
use crate::{
    Answer, Bounds, Closing, EngineView, Event, Events, Failure, Guard, PageAction, PageState, Profile, Question, Url,
    ViewId,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::PathBuf,
    rc::{Rc, Weak},
    time::{Duration, Instant},
};
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, FindStartCompletedHandler, Microsoft::Web::WebView2::Win32::*,
    PrintToPdfCompletedHandler, TrySuspendCompletedHandler,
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

mod navigation;
mod setup;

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
    /// Made with the controller, and kept until it has closed.
    host: Cell<Option<HWND>>,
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
    leave: Cell<leave::Leave>,
    /// The process of the page ended, and no document has started since.
    ended: Cell<bool>,
    dark: RefCell<content::Dark>,
}

#[derive(Clone)]
struct Core {
    /// The window that holds the controller, always below the rest of the Browser's window.
    host: HWND,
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
            host: Cell::new(None),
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
            leave: Cell::default(),
            ended: Cell::new(false),
            dark: RefCell::default(),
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

    fn ask(&self, site: String, ask: Question, deferred: Deferred) -> u64 {
        let id = self.number();
        self.asks.borrow_mut().insert(id, deferred);
        self.emit(Event::Question {
            view: self.id,
            id,
            site,
            ask,
        });
        id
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
            self.ended.set(true);
            self.leave_stopped();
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
                host::show(core.host, true);
                let _ = core.controller.SetIsVisible(true);
                return;
            }
            let _ = core.controller.SetIsVisible(false);
            host::show(core.host, false);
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
        // Downloads that wait for a place end. Started ones end with the controller, as WebView2 stops them, and
        // may not report that.
        let waiting: Vec<Deferred> = self
            .downloads
            .borrow_mut()
            .values_mut()
            .filter_map(|download| download.ask.take())
            .collect();
        drop(waiting);
        let core = self.core.borrow_mut().take();
        if let Some(core) = &core {
            // SAFETY: COM calls on the UI thread on this view's objects.
            unsafe {
                let _ = core.controller.SetIsVisible(false);
                if let Some(find) = &core.find {
                    let _ = find.Stop();
                }
            }
            host::show(core.host, false);
        }
        // The view lives until its controller has closed, so late events still find it and refuse.
        let (controller, host, view) = (core.map(|core| core.controller), self.host.take(), self.clone());
        later(Duration::ZERO, move || {
            if let Some(controller) = controller {
                // SAFETY: a COM call on the UI thread, from the window loop and not from inside an engine callback.
                let _ = unsafe { controller.Close() };
            }
            if let Some(host) = host {
                host::destroy(host);
            }
            drop(view);
        });
        if let Some(shared) = self.shared.upgrade() {
            env::leave(&shared, self);
        }
    }
}

fn navigate(core: &Core, url: &str) -> bool {
    // SAFETY: a COM call on the UI thread; the string lives until it returns.
    unsafe { core.webview.Navigate(&HSTRING::from(url)) }.is_ok()
}

/// The host window goes to the place, and the controller fills it. Both follow the scale of the screen.
fn place(core: &Core, bounds: Bounds) {
    let mut scale = 1.0;
    // SAFETY: COM calls on the UI thread on this view's controller; `scale` is a local.
    let _ = unsafe {
        core.controller
            .cast::<ICoreWebView2Controller3>()
            .and_then(|controller| controller.RasterizationScale(&mut scale))
    };
    host::place(core.host, bounds, scale);
    let rect = RECT {
        left: 0,
        top: 0,
        right: bounds.width.max(0.0).round() as i32,
        bottom: bounds.height.max(0.0).round() as i32,
    };
    // SAFETY: a COM call on the UI thread on this view's controller.
    let _ = unsafe { core.controller.SetBounds(rect) };
}

impl EngineView for WinView {
    fn load(&self, url: &Url) {
        match self.0.core() {
            Some(core) => {
                navigate(&core, url.as_str());
            }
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
        let weak = Rc::downgrade(&self.0);
        let handler = PrintToPdfCompletedHandler::create(Box::new(move |result, saved| {
            // A view that the Browser dropped hears nothing more.
            if let Some(this) = weak.upgrade().filter(|this| !this.closed.get()) {
                this.emit(Event::PdfSaved {
                    view,
                    saved: result.is_ok() && saved,
                });
            }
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
            self.0.leave_answered(question, matches!(answer, Answer::Yes));
            waiting.answer(&answer);
        }
    }

    fn save_download(&self, id: u64, to: Option<PathBuf>) {
        self.0.save_download(id, to);
    }

    fn cancel_download(&self, id: u64) {
        self.0.cancel_download(id);
    }

    fn ask_to_close(&self) -> Closing {
        self.ask_to_leave()
    }

    fn keep(&self) {
        self.0.keep();
    }

    fn darken(&self, hosts: &[String]) {
        self.0.darken(hosts);
    }

    fn source(&self, done: Box<dyn FnOnce(Option<String>)>) {
        self.read_source(done);
    }
}
