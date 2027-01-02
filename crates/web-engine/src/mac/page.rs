//! One website view, and the object that WebKit tells everything about it.
use super::{
    address, content::Dark, downloads::Download, export::Made, later, leave::Leave, profiles::Store, questions::site,
    questions::Challenged, questions::Pending, questions::Reply, rules, view::watched, view::SiteView, words, Shared,
};
use crate::{Bounds, DownloadState, Event, Events, Failure, PageState, Place, Question, ViewId};
use block2::DynBlock;
use objc2::{
    define_class, msg_send,
    rc::{Retained, Weak},
    runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject},
    sel, DefinedClass, MainThreadMarker, MainThreadOnly,
};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSMenu, NSMenuItem, NSOpenPanel, NSPrintOperation, NSView, NSWindowOrderingMode,
};
use objc2_foundation::{
    NSArray, NSData, NSDictionary, NSError, NSHTTPURLResponse, NSKeyValueChangeKey, NSKeyValueObservingOptions,
    NSObjectNSKeyValueObserverRegistration, NSPoint, NSRect, NSSize, NSString, NSURLAuthenticationChallenge,
    NSURLRequest, NSURLResponse, NSURL,
};
use objc2_web_kit::*;
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    ffi::c_void,
    rc::Rc,
    time::Instant,
};
use url::Url;

/// Seconds between two `Changed`, and between two reports about a download.
const BETWEEN_CHANGES: f64 = 0.1;
/// `WKDisplayCapturePermissionDecisionDeny`.
const DISPLAY_CAPTURE_DENY: isize = 0;

pub(super) struct Ivars {
    id: ViewId,
    pub shared: Rc<Shared>,
    pub events: Events,
    pub view: Retained<SiteView>,
    pub parent: Retained<NSView>,
    pub store: Rc<Store>,
    pub opened_by_page: bool,
    closed: Cell<bool>,
    pub leave: Cell<Leave>,
    pub dark: RefCell<Dark>,
    /// The window for files, while it is open.
    pub panel: RefCell<Weak<NSOpenPanel>>,
    pub shown: Cell<bool>,
    pub bounds: Cell<Bounds>,
    /// The rule list is in place. Until then nothing loads and nothing shows.
    pub ready: Cell<bool>,
    /// Waits for the rule list.
    pub held: RefCell<Option<Url>>,
    /// Where the page was before it went to sleep. It goes there as soon as the rule list is in place.
    pub place: RefCell<Option<Place>>,
    /// The address of that place, until the page is there.
    pub returns: RefCell<Option<Url>>,
    /// The next document may bring back what a person typed, or came from a form that must not be sent again.
    pub carried: Cell<bool>,
    /// Somebody had worked in the page before it went to sleep.
    pub worked: Cell<bool>,
    /// A form went out from this view. Its history could send it again.
    pub sent: Cell<bool>,
    /// Counts the documents, so that a file never gets another one than it is named after.
    pub document: Cell<u64>,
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
    /// Requests made here that WebKit has not handed back as downloads yet.
    pub starting: RefCell<HashSet<u64>>,
    pub downloads: RefCell<Vec<Download>>,
    pub exports: RefCell<HashMap<u64, Made>>,
    changed: Cell<bool>,
    settling: Cell<bool>,
    settled: Cell<Option<Instant>>,
}

/// What a page needs to come back to its place.
pub(super) struct Slept {
    pub state: Retained<AnyObject>,
    pub worked: bool,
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
        #[unsafe(method(_webView:getContextMenuFromProposedMenu:forElement:userInfo:completionHandler:))]
        fn context_menu(&self, _view: &WKWebView, menu: &NSMenu, element: Option<&NSObject>, _info: Option<&AnyObject>, done: &DynBlock<dyn Fn(*const NSMenu)>) {
            if let Some(element) = element.filter(|e| e.respondsToSelector(sel!(hitTestResult))) {
                // SAFETY: The checked property of _WKContextMenuElementInfo returns an object or nil.
                let hit: Option<Retained<NSObject>> = unsafe { msg_send![element, hitTestResult] };
                if let Some(hit) = hit {
                    self.download_items(menu, &hit);
                }
            }
            done.call((menu,));
        }

        #[unsafe(method(paper:worked:context:))]
        fn paper_ended(&self, _job: &NSPrintOperation, worked: bool, context: *mut c_void) {
            // SAFETY: Only `paper` names this method, with a context of its own each time.
            unsafe { Self::paper_done(worked, context) }
        }

        #[unsafe(method(openBeside:))]
        fn open_link_beside(&self, item: &NSMenuItem) {
            if !self.closed() {
                self.beside(item);
            }
        }

        #[unsafe(method(saveBrowserFile:))]
        fn save_file(&self, item: &NSMenuItem) {
            if !self.closed() {
                self.download_item(item);
            }
        }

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

        // Not public, so it is declared here and not with the protocol. WebKit looks for it when it gets its delegate.
        // SAFETY: The types of WKUIDelegatePrivate.h, where text and frame may be nil. The handler is called once, by
        // the `Pending` that takes it.
        #[unsafe(method(_webView:runBeforeUnloadConfirmPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn leave_question(
            &self,
            _view: &WKWebView,
            _message: Option<&NSString>,
            frame: Option<&WKFrameInfo>,
            done: &DynBlock<dyn Fn(Bool)>,
        ) {
            self.ask_leave(frame, done);
        }

        // Without this method WebKit offers the screen, and the sound of the computer, in a window of its own.
        // SAFETY: The types of WKUIDelegatePrivate.h, where the objects may be nil; the decision is an NSInteger. The
        // handler is called once, here.
        #[unsafe(method(_webView:requestDisplayCapturePermissionForOrigin:initiatedByFrame:withSystemAudio:decisionHandler:))]
        fn display_capture(
            &self,
            _view: Option<&WKWebView>,
            _origin: Option<&WKSecurityOrigin>,
            _frame: Option<&WKFrameInfo>,
            _sound: Bool,
            done: &DynBlock<dyn Fn(isize)>,
        ) {
            done.call((DISPLAY_CAPTURE_DENY,));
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
            self.leave_stopped();
            self.drop_questions();
            self.send(Event::Stopped(self.id()));
        }

        #[unsafe(method(webView:navigationAction:didBecomeDownload:))]
        fn action_downloads(&self, _view: &WKWebView, _action: &WKNavigationAction, download: &WKDownload) {
            self.take_download(download, None);
        }

        #[unsafe(method(webView:navigationResponse:didBecomeDownload:))]
        fn response_downloads(&self, _view: &WKWebView, _response: &WKNavigationResponse, download: &WKDownload) {
            self.take_download(download, None);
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

        #[unsafe(method(webViewDidClose:))]
        fn closes(&self, _view: &WKWebView) {
            self.closes_itself();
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
            let (several, folders) = unsafe { (wanted.allowsMultipleSelection(), wanted.allowsDirectories()) };
            self.choose_files(&asker(frame), several, folders, Pending::new(Reply::Files(done.copy())));
        }

        // Camera and microphone are refused without asking. A page that records could send it past every question
        // of the Browser, and calls are off anyway.
        #[unsafe(method(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:))]
        fn capture(
            &self,
            _view: &WKWebView,
            _page: &WKSecurityOrigin,
            _frame: &WKFrameInfo,
            _kind: WKMediaCaptureType,
            done: &DynBlock<dyn Fn(WKPermissionDecision)>,
        ) {
            done.call((WKPermissionDecision::Deny,));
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
pub(super) fn asker(frame: &WKFrameInfo) -> String {
    // SAFETY: A plain value of an object that is alive.
    let origin = unsafe { frame.securityOrigin() };
    site(&origin)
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
            leave: Cell::default(),
            dark: RefCell::default(),
            panel: RefCell::default(),
            shown: Cell::new(seat.shown),
            bounds: Cell::new(seat.bounds),
            ready: Cell::new(false),
            held: RefCell::default(),
            place: RefCell::default(),
            returns: RefCell::default(),
            carried: Cell::new(false),
            worked: Cell::new(false),
            sent: Cell::new(false),
            document: Cell::new(0),
            aim: RefCell::default(),
            missed: Cell::new(false),
            fresh: Cell::new(seat.opened_by_page),
            upgrades: Cell::new(0),
            muted: Cell::new(false),
            search: RefCell::default(),
            questions: RefCell::default(),
            starting: RefCell::default(),
            downloads: RefCell::default(),
            exports: RefCell::default(),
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
            view.setAllowsBackForwardNavigationGestures(true);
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
        // A cancellation or failure can overtake the announcement or the request for a destination.
        if let Event::Download {
            id,
            state: DownloadState::Preparing | DownloadState::Named { .. } | DownloadState::Saving { .. },
            ..
        } = &event
        {
            if !self.pending_downloads().contains(id) {
                return;
            }
        }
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
            self.start(&url);
        }
    }

    /// Goes back to the place of a page that was asleep, or opens the address when there is none.
    fn start(&self, url: &Url) {
        let this = self.ivars();
        let place = this.place.take();
        let Some(slept) = place.as_deref().and_then(|place| place.downcast_ref::<Slept>()) else {
            return self.go(url);
        };
        this.worked.set(slept.worked);
        this.returns.replace(Some(url.clone()));
        this.aim.replace(Some(url.clone()));
        // SAFETY: A public method of WKWebView, with an object that `interactionState` of another view gave.
        let () = unsafe { msg_send![&*this.view, setInteractionState: &*slept.state] };
        // SAFETY: A plain value of a view that is alive. A state that WebKit does not take loads nothing.
        if !unsafe { this.view.isLoading() } {
            this.returns.take();
            self.go(url);
        }
    }

    /// Nothing that a person did is in this page, as far as anyone can tell.
    pub fn untouched(&self) -> bool {
        self.ivars().view.untouched()
    }

    /// Ending the page now would cut something off.
    pub fn occupied(&self) -> bool {
        let this = self.ivars();
        // SAFETY: Plain values of a view that is alive.
        let (loading, whole_screen) = unsafe {
            (
                this.view.isLoading(),
                this.view.fullscreenState() != WKFullscreenState::NotInFullscreen,
            )
        };
        this.opened_by_page
            || loading
            || whole_screen
            || this.held.borrow().is_some()
            || this.missed.get()
            || this.leave.get() != Leave::Idle
            || !this.questions.borrow().is_empty()
            || !this.starting.borrow().is_empty()
            || !this.downloads.borrow().is_empty()
            || this.exports.borrow().values().any(|made| made.wanted)
            || this.panel.borrow().load().is_some()
            || this
                .view
                .window()
                .is_some_and(|window| window.attachedSheet().is_some())
    }

    pub fn load(&self, url: &Url) {
        let this = self.ivars();
        if self.closed() {
            return;
        }
        this.upgrades.set(0);
        this.missed.set(false);
        this.returns.take();
        if this.ready.get() {
            self.start(url);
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

    /// The address of the document that is there. The public one of WebKit already names a document that is only on its
    /// way, and the person must never see that above another one.
    pub fn shown_address(&self) -> Option<Url> {
        let view = &self.ivars().view;
        // SAFETY: The view is alive, and `support` made sure that the method exists. It gives an address or nothing.
        address(unsafe { msg_send![&**view, _committedURL] })
    }

    fn arrived(&self) {
        let this = self.ivars();
        this.missed.set(false);
        this.upgrades.set(0);
        this.aim.take();
        this.returns.take();
        this.document.set(this.document.get() + 1);
        let hands = this.view.ivars();
        // WebKit tells of the document a moment after the person can already write in it.
        hands.touched.set(this.carried.take() | hands.since.take());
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
        self.undarken();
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
