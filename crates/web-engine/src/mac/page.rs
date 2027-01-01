//! One website view, and the object that WebKit tells everything about it.
use super::{
    address, downloads::Download, later, profiles::Store, questions::site, questions::Challenged, questions::Pending,
    questions::Reply, rules, view::SiteView, words, Shared,
};
use crate::{Bounds, Event, Events, Failure, PageState, Question, ViewId};
use block2::DynBlock;
use objc2::{
    define_class, msg_send,
    rc::{Retained, Weak},
    runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject},
    sel, DefinedClass, MainThreadMarker, MainThreadOnly,
};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSView, NSWindowOrderingMode};
use objc2_foundation::{
    ns_string, NSArray, NSData, NSDictionary, NSError, NSHTTPURLResponse, NSKeyValueChangeKey,
    NSKeyValueObservingOptions, NSObjectNSKeyValueObserverRegistration, NSPoint, NSRect, NSSize, NSString,
    NSURLAuthenticationChallenge, NSURLRequest, NSURLResponse, NSURL,
};
use objc2_web_kit::*;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ffi::c_void,
    rc::Rc,
    time::Instant,
};
use url::Url;

/// Seconds between two `Changed`, and between two reports about a download.
const BETWEEN_CHANGES: f64 = 0.1;

pub(super) struct Ivars {
    id: ViewId,
    pub shared: Rc<Shared>,
    pub events: Events,
    pub view: Retained<SiteView>,
    pub parent: Retained<NSView>,
    pub store: Rc<Store>,
    opened_by_page: bool,
    closed: Cell<bool>,
    pub shown: Cell<bool>,
    pub bounds: Cell<Bounds>,
    /// The rule list is in place. Until then nothing loads and nothing shows.
    pub ready: Cell<bool>,
    /// Waits for the rule list.
    pub held: RefCell<Option<Url>>,
    /// The document that is shown.
    address: RefCell<Option<Url>>,
    /// Another document is on its way, and WebKit already names that one.
    pub ahead: Cell<bool>,
    /// Where the page wants to go, until it is there.
    pub aim: RefCell<Option<Url>>,
    /// It did not get there, so Reload means the aim and not the document before it.
    pub missed: Cell<bool>,
    /// A window that a page opened has not been anywhere yet.
    pub fresh: Cell<bool>,
    /// How often http became https on the way to the next document.
    pub upgrades: Cell<u8>,
    pub muted: Cell<bool>,
    pub search: RefCell<String>,
    pub questions: RefCell<HashMap<u64, Pending>>,
    pub downloads: RefCell<Vec<Download>>,
    changed: Cell<bool>,
    settling: Cell<bool>,
    settled: Cell<Option<Instant>>,
}

/// Where a view belongs.
pub(super) struct Seat {
    pub id: ViewId,
    pub events: Events,
    pub parent: Retained<NSView>,
    pub store: Rc<Store>,
    pub bounds: Bounds,
    pub shown: bool,
    pub opened_by_page: bool,
}

define_class!(
    // SAFETY: NSObject has no rules for its subclasses, and this one has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    pub(super) struct Page;

    impl Page {
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn observe(
            &self,
            _key: Option<&NSString>,
            object: Option<&AnyObject>,
            _change: Option<&NSDictionary<NSKeyValueChangeKey, AnyObject>>,
            _context: *mut c_void,
        ) {
            // The progress of a download may report from any thread. Nothing here may be touched from another one, and
            // the next report comes soon.
            if MainThreadMarker::new().is_none() || self.closed() {
                return;
            }
            if !object.is_some_and(|object| self.download_moved(object)) {
                self.place();
                self.ivars().changed.set(true);
            }
            self.settle_soon();
        }
    }

    // SAFETY: There is nothing to keep for this protocol.
    unsafe impl NSObjectProtocol for Page {}

    // SAFETY: The types are those of the protocol. Every handler is called once: at the end of the method, or by the
    // `Pending` that takes it.
    unsafe impl WKNavigationDelegate for Page {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn action(
            &self,
            _view: &WKWebView,
            action: &WKNavigationAction,
            done: &DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            done.call((self.judge(action),));
        }

        #[unsafe(method(webView:decidePolicyForNavigationResponse:decisionHandler:))]
        fn response(
            &self,
            _view: &WKWebView,
            response: &WKNavigationResponse,
            done: &DynBlock<dyn Fn(WKNavigationResponsePolicy)>,
        ) {
            done.call((self.judge_response(response),));
        }

        #[unsafe(method(webView:didStartProvisionalNavigation:))]
        fn started(&self, _view: &WKWebView, _navigation: Option<&WKNavigation>) {
            self.ivars().ahead.set(true);
            self.touch();
        }

        #[unsafe(method(webView:didCommitNavigation:))]
        fn committed(&self, _view: &WKWebView, _navigation: Option<&WKNavigation>) {
            self.arrived();
        }

        #[unsafe(method(webView:didFinishNavigation:))]
        fn finished(&self, _view: &WKWebView, _navigation: Option<&WKNavigation>) {
            self.touch();
        }

        // Part of the document is there. Like every browser, this shows that part.
        #[unsafe(method(webView:didFailNavigation:withError:))]
        fn broke_off(&self, _view: &WKWebView, _navigation: Option<&WKNavigation>, _error: &NSError) {
            self.touch();
        }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn failed(&self, _view: &WKWebView, _navigation: Option<&WKNavigation>, error: &NSError) {
            self.not_arrived(error);
        }

        #[unsafe(method(webView:didReceiveAuthenticationChallenge:completionHandler:))]
        fn challenged(&self, _view: &WKWebView, challenge: &NSURLAuthenticationChallenge, done: &Challenged) {
            self.challenge(challenge, done);
        }

        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn stopped(&self, _view: &WKWebView) {
            self.ivars().ahead.set(false);
            self.drop_questions();
            self.send(Event::Stopped(self.id()));
        }

        #[unsafe(method(webView:navigationAction:didBecomeDownload:))]
        fn action_downloads(&self, _view: &WKWebView, _action: &WKNavigationAction, download: &WKDownload) {
            self.take_download(download, false);
        }

        #[unsafe(method(webView:navigationResponse:didBecomeDownload:))]
        fn response_downloads(&self, _view: &WKWebView, _response: &WKNavigationResponse, download: &WKDownload) {
            self.take_download(download, false);
        }
    }

    // SAFETY: The same as above.
    unsafe impl WKUIDelegate for Page {
        #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn new_window(
            &self,
            _view: &WKWebView,
            config: &WKWebViewConfiguration,
            action: &WKNavigationAction,
            _features: &WKWindowFeatures,
        ) -> Option<Retained<WKWebView>> {
            self.popup(config, action)
        }

        // A page may also close a window that only ever had one document. The tab of a person is not its to close.
        #[unsafe(method(webViewDidClose:))]
        fn closes(&self, _view: &WKWebView) {
            if self.ivars().opened_by_page {
                self.send(Event::Close(self.id()));
            }
        }

        #[unsafe(method(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn alert(&self, _view: &WKWebView, message: &NSString, frame: &WKFrameInfo, done: &DynBlock<dyn Fn()>) {
            self.ask(asker(frame), Question::Alert(words(message)), Reply::Alert(done.copy()));
        }

        #[unsafe(method(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn confirm(
            &self,
            _view: &WKWebView,
            message: &NSString,
            frame: &WKFrameInfo,
            done: &DynBlock<dyn Fn(Bool)>,
        ) {
            self.ask(asker(frame), Question::Confirm(words(message)), Reply::Confirm(done.copy()));
        }

        #[unsafe(method(webView:runJavaScriptTextInputPanelWithPrompt:defaultText:initiatedByFrame:completionHandler:))]
        fn prompt(
            &self,
            _view: &WKWebView,
            message: &NSString,
            default: Option<&NSString>,
            frame: &WKFrameInfo,
            done: &DynBlock<dyn Fn(*mut NSString)>,
        ) {
            let question =
                Question::Prompt { message: words(message), default: default.map(words).unwrap_or_default() };
            self.ask(asker(frame), question, Reply::Prompt(done.copy()));
        }

        #[unsafe(method(webView:runOpenPanelWithParameters:initiatedByFrame:completionHandler:))]
        fn files(
            &self,
            _view: &WKWebView,
            wanted: &WKOpenPanelParameters,
            frame: &WKFrameInfo,
            done: &DynBlock<dyn Fn(*mut NSArray<NSURL>)>,
        ) {
            // SAFETY: Plain values of an object that is alive.
            let question = unsafe {
                Question::Files { several: wanted.allowsMultipleSelection(), folders: wanted.allowsDirectories() }
            };
            self.ask(asker(frame), question, Reply::Files(done.copy()));
        }

        #[unsafe(method(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:))]
        fn capture(
            &self,
            _view: &WKWebView,
            _page: &WKSecurityOrigin,
            frame: &WKFrameInfo,
            kind: WKMediaCaptureType,
            done: &DynBlock<dyn Fn(WKPermissionDecision)>,
        ) {
            self.ask_capture(asker(frame), kind, Reply::Capture(done.copy()));
        }
    }

    // SAFETY: The same as above.
    unsafe impl WKDownloadDelegate for Page {
        #[unsafe(method(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:))]
        fn download_named(
            &self,
            download: &WKDownload,
            response: &NSURLResponse,
            name: &NSString,
            done: &DynBlock<dyn Fn(*mut NSURL)>,
        ) {
            self.name_download(download, response, name, Pending::new(Reply::Place(done.copy())));
        }

        #[unsafe(method(download:willPerformHTTPRedirection:newRequest:decisionHandler:))]
        fn download_redirected(
            &self,
            download: &WKDownload,
            _response: &NSHTTPURLResponse,
            request: &NSURLRequest,
            done: &DynBlock<dyn Fn(WKDownloadRedirectPolicy)>,
        ) {
            done.call((self.judge_redirect(download, request),));
        }

        #[unsafe(method(download:didReceiveAuthenticationChallenge:completionHandler:))]
        fn download_challenged(
            &self,
            _download: &WKDownload,
            challenge: &NSURLAuthenticationChallenge,
            done: &Challenged,
        ) {
            self.challenge(challenge, done);
        }

        #[unsafe(method(downloadDidFinish:))]
        fn download_finished(&self, download: &WKDownload) {
            self.finish_download(download);
        }

        #[unsafe(method(download:didFailWithError:resumeData:))]
        fn download_failed(&self, download: &WKDownload, error: &NSError, _rest: Option<&NSData>) {
            self.fail_download(download, error);
        }
    }
);

/// The frame that asks can belong to another site than the page.
fn asker(frame: &WKFrameInfo) -> String {
    // SAFETY: A plain value of an object that is alive.
    let origin = unsafe { frame.securityOrigin() };
    site(&origin)
}

/// For a view that the person opens. A pop-up gets its own from WebKit, which already holds all of this.
pub(super) fn configuration(shared: &Shared, store: &Store) -> Retained<WKWebViewConfiguration> {
    // SAFETY: Called on the main thread, as the marker shows. `support` made sure that the last method exists, and it
    // takes a truth value. Playing in place needs no setting on the Mac.
    unsafe {
        let config = WKWebViewConfiguration::new(shared.mtm);
        config.setWebsiteDataStore(&store.data);
        config.setApplicationNameForUserAgent(Some(&shared.agent));
        let preferences = config.preferences();
        preferences.setElementFullscreenEnabled(true);
        // The application decides about windows that open without a click, and can say that one was blocked.
        preferences.setJavaScriptCanOpenWindowsAutomatically(true);
        preferences.setInactiveSchedulingPolicy(WKInactiveSchedulingPolicy::Throttle);
        // WebRTC would reach this computer past the guard and past the rule list.
        let () = msg_send![&preferences, _setPeerConnectionEnabled: false];
        config
    }
}

/// What a change is reported for. The last one is not public, so older or newer systems may not have it.
fn watched(view: &SiteView) -> impl Iterator<Item = &'static NSString> {
    let always = [
        ns_string!("title"),
        ns_string!("URL"),
        ns_string!("loading"),
        ns_string!("estimatedProgress"),
        ns_string!("canGoBack"),
        ns_string!("canGoForward"),
        ns_string!("hasOnlySecureContent"),
        ns_string!("fullscreenState"),
    ];
    let playing = view
        .respondsToSelector(sel!(_isPlayingAudio))
        .then_some(ns_string!("_isPlayingAudio"));
    always.into_iter().chain(playing)
}

impl Page {
    pub fn new(shared: &Rc<Shared>, config: &WKWebViewConfiguration, seat: Seat) -> Retained<Self> {
        let view = SiteView::new(shared.mtm, config);
        view.setHidden(true);
        if !seat.parent.isFlipped() {
            // Keeps the distance to the toolbar until the application has answered a new size of the window.
            view.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinYMargin);
        }
        // Below everything else, so that a page can never cover the toolbar.
        seat.parent
            .addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Below, None);
        let this = shared.mtm.alloc::<Self>().set_ivars(Ivars {
            id: seat.id,
            shared: shared.clone(),
            events: seat.events,
            view,
            parent: seat.parent,
            store: seat.store,
            opened_by_page: seat.opened_by_page,
            closed: Cell::new(false),
            shown: Cell::new(seat.shown),
            bounds: Cell::new(seat.bounds),
            ready: Cell::new(false),
            held: RefCell::default(),
            address: RefCell::default(),
            ahead: Cell::new(false),
            aim: RefCell::default(),
            missed: Cell::new(false),
            fresh: Cell::new(seat.opened_by_page),
            upgrades: Cell::new(0),
            muted: Cell::new(false),
            search: RefCell::default(),
            questions: RefCell::default(),
            downloads: RefCell::default(),
            changed: Cell::new(false),
            settling: Cell::new(false),
            settled: Cell::new(None),
        });
        // SAFETY: `init` of NSObject, with its own types.
        let page: Retained<Self> = unsafe { msg_send![super(this), init] };
        let view = &page.ivars().view;
        // SAFETY: The view keeps only weak references to its delegates, and `close` removes them and the observers
        // before this object ends. Inspecting is a tool for developers and stays out of a release.
        unsafe {
            view.setInspectable(cfg!(debug_assertions));
            view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*page)));
            view.setUIDelegate(Some(ProtocolObject::from_ref(&*page)));
            for key in watched(view) {
                view.addObserver_forKeyPath_options_context(
                    &page,
                    key,
                    NSKeyValueObservingOptions::empty(),
                    std::ptr::null_mut(),
                );
            }
        }
        page.place();
        page
    }

    pub fn id(&self) -> ViewId {
        self.ivars().id
    }

    pub fn closed(&self) -> bool {
        self.ivars().closed.get()
    }

    pub fn send(&self, event: Event) {
        self.ivars().shared.send(self, event);
    }

    /// Only the outbox and the clock below call this, so the application is never in the middle of something.
    pub fn tell(&self, event: Event) {
        if !self.closed() {
            (self.ivars().events)(event);
        }
    }

    /// The rule list is there, or cannot be made. The page that waited opens now, or never.
    pub fn release(&self, list: Option<&WKContentRuleList>) {
        let this = self.ivars();
        if self.closed() {
            return;
        }
        let held = this.held.take();
        let Some(list) = list else {
            if let Some(url) = held {
                self.fail(Failure::Other, &url);
            }
            return;
        };
        if !this.ready.replace(true) {
            // SAFETY: Called on the main thread. The configuration is a copy, but it names the same controller.
            unsafe {
                this.view
                    .configuration()
                    .userContentController()
                    .addContentRuleList(list)
            };
            this.view.setHidden(!this.shown.get());
        }
        if let Some(url) = held {
            self.go(&url);
        }
    }

    pub fn load(&self, url: &Url) {
        let this = self.ivars();
        if self.closed() {
            return;
        }
        this.upgrades.set(0);
        this.missed.set(false);
        if this.ready.get() {
            self.go(url);
        } else {
            this.held.replace(Some(url.clone()));
            self.touch();
            rules::wait(&this.shared, self);
        }
    }

    pub fn place(&self) {
        let this = self.ivars();
        // In full screen WebKit has moved the view to a window of its own. It comes back with a new report.
        // SAFETY: A plain value of a view that is alive.
        if unsafe { this.view.fullscreenState() } != WKFullscreenState::NotInFullscreen {
            return;
        }
        let Bounds { x, y, width, height } = this.bounds.get();
        let parent = &this.parent;
        let y = if parent.isFlipped() {
            y
        } else {
            parent.bounds().size.height - y - height
        };
        let frame = NSRect::new(NSPoint::new(x, y), NSSize::new(width.max(0.0), height.max(0.0)));
        if this.view.frame() != frame {
            this.view.setFrame(frame);
        }
    }

    /// Reports a change, at most ten times a second. The first one goes out at once.
    pub fn touch(&self) {
        self.ivars().changed.set(true);
        self.settle_soon();
    }

    fn settle_soon(&self) {
        let this = self.ivars();
        if this.settling.replace(true) {
            return;
        }
        let passed = this
            .settled
            .get()
            .map_or(BETWEEN_CHANGES, |last| last.elapsed().as_secs_f64());
        let page = Weak::new(self);
        later((BETWEEN_CHANGES - passed).max(0.0), move || {
            if let Some(page) = page.load() {
                page.settle();
            }
        });
    }

    fn settle(&self) {
        let this = self.ivars();
        this.settling.set(false);
        this.settled.set(Some(Instant::now()));
        if this.changed.take() {
            self.tell(Event::Changed(this.id));
        }
        for (id, state) in self.moved_downloads() {
            self.tell(Event::Download {
                view: this.id,
                id,
                state,
            });
        }
    }

    /// While another document is on its way WebKit gives the address of that one. The person must never see it above
    /// the document that is still there.
    pub fn shown_address(&self) -> Option<Url> {
        let this = self.ivars();
        // SAFETY: Plain values of a view that is alive.
        unsafe {
            if !(this.ahead.get() && this.view.isLoading()) {
                this.address.replace(address(this.view.URL()));
            }
        }
        this.address.borrow().clone()
    }

    fn arrived(&self) {
        let this = self.ivars();
        this.ahead.set(false);
        this.missed.set(false);
        this.upgrades.set(0);
        this.aim.take();
        self.shown_address();
        self.drop_questions();
        self.touch();
    }

    pub fn state(&self) -> PageState {
        let this = self.ivars();
        let view = &this.view;
        let url = self.shown_address();
        let held = this.held.borrow().is_some();
        // SAFETY: Plain values of a view that is alive. The last one is asked for only if it exists, and is a truth
        // value.
        unsafe {
            PageState {
                secure: url.as_ref().is_some_and(|url| url.scheme() == "https") && view.hasOnlySecureContent(),
                url,
                title: view.title().map(|title| words(&title)).unwrap_or_default(),
                loading: held || view.isLoading(),
                progress: view.estimatedProgress().clamp(0.0, 1.0),
                back: view.canGoBack(),
                forward: view.canGoForward(),
                muted: this.muted.get(),
                playing: view.respondsToSelector(sel!(_isPlayingAudio)) && msg_send![&**view, _isPlayingAudio],
            }
        }
    }

    /// Ends the page. Every question still open gets its No, and every download stops.
    pub fn close(&self) {
        let this = self.ivars();
        if this.closed.replace(true) {
            return;
        }
        let view = &this.view;
        // SAFETY: These observers were added in `new`, and `closed` lets this run only once.
        unsafe {
            for key in watched(view) {
                view.removeObserver_forKeyPath(self, key);
            }
            view.setNavigationDelegate(None);
            view.setUIDelegate(None);
        }
        self.drop_questions();
        self.end_downloads();
        // SAFETY: Called on the main thread. The block holds the view until WebKit has closed the window that it made
        // for full screen. Without that the window and the view would keep each other forever.
        unsafe {
            view.stopLoading();
            if view.fullscreenState() == WKFullscreenState::NotInFullscreen {
                view.removeFromSuperview();
            } else {
                let last = view.clone();
                let out = block2::RcBlock::new(move || last.removeFromSuperview());
                view.closeAllMediaPresentationsWithCompletionHandler(Some(&out));
            }
        }
    }
}
