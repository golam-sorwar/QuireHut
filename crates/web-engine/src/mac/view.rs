//! The view on the screen, and what the application can do with it.
use super::{
    page::{Page, Slept},
    profiles::Store,
    Shared,
};
use crate::{Answer, Bounds, Closing, EngineView, Event, PageAction, PageState, Place};
use block2::RcBlock;
use objc2::{
    define_class, msg_send,
    rc::{Retained, Weak},
    runtime::{AnyObject, NSObjectProtocol},
    sel, ClassType, DefinedClass, MainThreadMarker, MainThreadOnly,
};
use objc2_app_kit::{
    NSApplication, NSEvent, NSEventModifierFlags, NSMenu, NSPrintInfo, NSPrintOperation, NSResponder,
    NSUserInterfaceItemIdentification, NSView,
};
use objc2_foundation::{ns_string, NSArray, NSCopying, NSObject, NSPoint, NSRange, NSRect, NSString};
use objc2_web_kit::{
    WKAudiovisualMediaTypes, WKFindConfiguration, WKFindResult, WKInactiveSchedulingPolicy, WKPreferences, WKWebView,
    WKWebViewConfiguration,
};
use std::{cell::Cell, path::PathBuf, ptr::null_mut, ptr::NonNull, rc::Rc};
use url::Url;

/// What a person may have done in the page. It only ever errs towards yes.
#[derive(Default)]
pub(super) struct Hands {
    /// A key, a click, a drop or a command of a menu reached the page since it loaded.
    pub touched: Cell<bool>,
    /// The same, since the next document may come.
    pub since: Cell<bool>,
    /// A screen reader or another helper looks into the page. It can then type there without this view, so this
    /// stays for as long as the view does.
    helped: Cell<bool>,
}

define_class!(
    // SAFETY: WKWebView can have subclasses. All methods are public ones of NSView, NSResponder, NSTextInputClient,
    // NSDraggingDestination and NSAccessibility that WKWebView has too, and call the original. There is no Drop.
    #[unsafe(super(WKWebView, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Hands]
    pub(super) struct SiteView;

    impl SiteView {
        /// WebKit gives every shortcut to the page first, and to the menu only when the page leaves it. These few belong
        /// to the person: a page must not be able to keep its own tab open.
        #[unsafe(method(performKeyEquivalent:))]
        fn shortcut(&self, event: &NSEvent) -> bool {
            let own = self.has_keyboard() && kept_from_pages(event);
            let menu = if own { NSApplication::sharedApplication(self.mtm()).mainMenu() } else { None };
            menu.is_some_and(|menu| menu.performKeyEquivalent(event)) || {
                if self.has_keyboard() {
                    self.touch();
                }
                // SAFETY: The method of the class above, with its own types.
                unsafe { msg_send![super(self), performKeyEquivalent: event] }
            }
        }

        #[unsafe(method(keyDown:))]
        fn key(&self, event: &NSEvent) {
            self.touch();
            // SAFETY: The method of the class above, with its own types. The same for all of these below.
            unsafe { msg_send![super(self), keyDown: event] }
        }

        #[unsafe(method(mouseDown:))]
        fn left(&self, event: &NSEvent) {
            self.touch();
            unsafe { msg_send![super(self), mouseDown: event] }
        }

        #[unsafe(method(rightMouseDown:))]
        fn right(&self, event: &NSEvent) {
            self.touch();
            unsafe { msg_send![super(self), rightMouseDown: event] }
        }

        #[unsafe(method(otherMouseDown:))]
        fn middle(&self, event: &NSEvent) {
            self.touch();
            unsafe { msg_send![super(self), otherMouseDown: event] }
        }

        #[unsafe(method(performDragOperation:))]
        fn dropped(&self, what: &AnyObject) -> bool {
            self.touch();
            unsafe { msg_send![super(self), performDragOperation: what] }
        }

        #[unsafe(method(paste:))]
        fn paste(&self, from: Option<&AnyObject>) {
            self.touch();
            unsafe { msg_send![super(self), paste: from] }
        }

        #[unsafe(method(cut:))]
        fn cut(&self, from: Option<&AnyObject>) {
            self.touch();
            unsafe { msg_send![super(self), cut: from] }
        }

        /// Dictation, the window with emoji and input methods write without a key.
        #[unsafe(method(insertText:replacementRange:))]
        fn write(&self, text: &AnyObject, place: NSRange) {
            self.touch();
            unsafe { msg_send![super(self), insertText: text, replacementRange: place] }
        }

        #[unsafe(method(setMarkedText:selectedRange:replacementRange:))]
        fn compose(&self, text: &AnyObject, chosen: NSRange, place: NSRange) {
            self.touch();
            unsafe { msg_send![super(self), setMarkedText: text, selectedRange: chosen, replacementRange: place] }
        }

        /// The services of other programs, and pictures drawn as letters.
        #[unsafe(method(readSelectionFromPasteboard:))]
        fn serve(&self, from: &AnyObject) -> bool {
            self.touch();
            unsafe { msg_send![super(self), readSelectionFromPasteboard: from] }
        }

        #[unsafe(method(insertAdaptiveImageGlyph:replacementRange:))]
        fn draw_letter(&self, letter: &AnyObject, place: NSRange) {
            self.touch();
            unsafe { msg_send![super(self), insertAdaptiveImageGlyph: letter, replacementRange: place] }
        }

        // A helper reaches the content of the page only through one of these three.
        #[unsafe(method_id(accessibilityFocusedUIElement))]
        fn helper_focus(&self) -> Option<Retained<AnyObject>> {
            self.ivars().helped.set(true);
            unsafe { msg_send![super(self), accessibilityFocusedUIElement] }
        }

        #[unsafe(method_id(accessibilityHitTest:))]
        fn helper_finds(&self, point: NSPoint) -> Option<Retained<AnyObject>> {
            self.ivars().helped.set(true);
            unsafe { msg_send![super(self), accessibilityHitTest: point] }
        }

        #[unsafe(method_id(accessibilityAttributeValue:))]
        fn helper_reads(&self, name: &NSString) -> Option<Retained<AnyObject>> {
            if name.to_string() == "AXChildren" {
                self.ivars().helped.set(true);
            }
            unsafe { msg_send![super(self), accessibilityAttributeValue: name] }
        }

        /// The content view of the window takes every command and does nothing with it. WebKit then believes that a
        /// shortcut was used, and never offers it to the menu. So what a page leaves alone goes past that view.
        #[unsafe(method(viewDidMoveToWindow))]
        fn moved(&self) {
            // SAFETY: The method of the class above, with its own types.
            let () = unsafe { msg_send![super(self), viewDidMoveToWindow] };
            let view = objc2::Message::retain(self);
            // AppKit names the content view once more after this call.
            super::later(0.0, move || {
                // SAFETY: The window holds its views, and goes after them.
                unsafe { view.setNextResponder(view.window().as_deref().map(|window| &**window)) };
            });
        }

        #[unsafe(method(willOpenMenu:withEvent:))]
        fn menu(&self, menu: &NSMenu, event: &NSEvent) {
            // A copy of the list, because some items leave the menu on the way.
            for item in menu.itemArray().to_vec() {
                let Some(name) = item.identifier() else { continue };
                let name = name.to_string();
                let Some(name) = name.strip_prefix("WKMenuItemIdentifier") else { continue };
                match name {
                    "OpenLinkInNewWindow" => item.setTitle(ns_string!("Open Link in New Tab")),
                    "OpenImageInNewWindow" => item.setTitle(ns_string!("Open Image in New Tab")),
                    "OpenMediaInNewWindow" => item.setTitle(ns_string!("Open Media in New Tab")),
                    "OpenFrameInNewWindow" => item.setTitle(ns_string!("Open Frame in New Tab")),
                    // WebKit starts these without asking about the address, and the rule list does not see them. A link
                    // to this computer would be opened.
                    "DownloadLinkedFile" | "DownloadImage" | "DownloadMedia" => menu.removeItem(&item),
                    _ => {}
                }
            }
            // SAFETY: The method of the class above, with its own types.
            unsafe { msg_send![super(self), willOpenMenu: menu, withEvent: event] }
        }
    }

    // SAFETY: There is nothing to keep for this protocol.
    unsafe impl NSObjectProtocol for SiteView {}
);

/// New tab, new window, close, quit, address, and the next tab.
fn kept_from_pages(event: &NSEvent) -> bool {
    let keys = event.modifierFlags();
    let Some(key) = event.charactersIgnoringModifiers() else {
        return false;
    };
    let key = key.to_string().to_lowercase();
    if keys.contains(NSEventModifierFlags::Command) {
        !keys.intersects(NSEventModifierFlags::Option | NSEventModifierFlags::Control)
            && matches!(key.as_str(), "t" | "n" | "w" | "q" | "l" | "[" | "]")
    } else {
        // Tab arrives as another sign while Shift is held.
        keys.contains(NSEventModifierFlags::Control) && matches!(key.as_str(), "\t" | "\u{19}")
    }
}

impl SiteView {
    pub fn new(mtm: MainThreadMarker, config: &WKWebViewConfiguration) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(Hands::default());
        // SAFETY: The first initialiser of WKWebView, with its own types.
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO, configuration: config] }
    }

    pub fn touch(&self) {
        self.ivars().touched.set(true);
        self.ivars().since.set(true);
    }

    pub fn untouched(&self) -> bool {
        !self.ivars().touched.get() && !self.ivars().helped.get()
    }

    fn has_keyboard(&self) -> bool {
        let first = self.window().and_then(|window| window.firstResponder());
        first.is_some_and(|first| std::ptr::addr_eq(Retained::as_ptr(&first), self))
    }
}

/// Parts of WebKit that connect by themselves: WebRTC and WebTransport take no notice of the proxy, and a server's early
/// hint takes none of the rule list. Says whether all that exist are off. `support` made sure of that once.
pub(super) fn close_gaps(preferences: &WKPreferences) -> bool {
    let class = WKPreferences::class();
    if !class.metaclass().responds_to(sel!(_features))
        || !class.responds_to(sel!(_setEnabled:forFeature:))
        || !class.responds_to(sel!(_isEnabledForFeature:))
        || !class.responds_to(sel!(_setPeerConnectionEnabled:))
    {
        return false;
    }
    // SAFETY: The methods exist, as was just asked, with the types of WKPreferencesPrivate.h: a list of objects that
    // each have a text as their key, and a truth value for one of them.
    unsafe {
        let () = msg_send![preferences, _setPeerConnectionEnabled: false];
        let all: Retained<NSArray<NSObject>> = msg_send![class, _features];
        all.iter()
            .filter(|feature| {
                let key: Retained<NSString> = msg_send![&**feature, key];
                let key = key.to_string();
                key.contains("WebTransport") || key == "LinkPreconnectEarlyHintsEnabled"
            })
            .all(|feature| {
                let () = msg_send![preferences, _setEnabled: false, forFeature: &*feature];
                let on: bool = msg_send![preferences, _isEnabledForFeature: &*feature];
                !on
            })
    }
}

/// For a view that the person opens. A pop-up gets its own from WebKit, which already holds all of this.
pub(super) fn configuration(shared: &Shared, store: &Store) -> Retained<WKWebViewConfiguration> {
    // SAFETY: Called on the main thread, as the marker shows. `support` made sure that the first private setter exists;
    // the other two are asked for. All three take a truth value (WKPreferencesPrivate.h). Playing in place needs no
    // setting on the Mac.
    unsafe {
        let config = WKWebViewConfiguration::new(shared.mtm);
        let () = msg_send![&config, setProcessPool: &*shared.pool];
        config.setWebsiteDataStore(&store.data);
        config.setApplicationNameForUserAgent(Some(&shared.agent));
        // A page starts its sound only after a click or a key. Silent films play.
        config.setMediaTypesRequiringUserActionForPlayback(WKAudiovisualMediaTypes::Audio);
        let preferences = config.preferences();
        preferences.setElementFullscreenEnabled(true);
        // The application decides about windows that open without a click, and can say that one was blocked.
        preferences.setJavaScriptCanOpenWindowsAutomatically(true);
        preferences.setInactiveSchedulingPolicy(WKInactiveSchedulingPolicy::Throttle);
        // No page gets camera, microphone or screen, so none sees that they exist. The delegate refuses them too,
        // on systems without these settings.
        if preferences.respondsToSelector(sel!(_setMediaDevicesEnabled:)) {
            let () = msg_send![&preferences, _setMediaDevicesEnabled: false];
        }
        if preferences.respondsToSelector(sel!(_setScreenCaptureEnabled:)) {
            let () = msg_send![&preferences, _setScreenCaptureEnabled: false];
        }
        close_gaps(&preferences);
        config
    }
}

/// What a change is reported for. The last one is not public, so older or newer systems may not have it.
pub(super) fn watched(view: &SiteView) -> impl Iterator<Item = &'static NSString> {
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

/// The application's hold on a page. The page ends with it.
pub(super) struct MacView {
    pub page: Retained<Page>,
}

impl Drop for MacView {
    fn drop(&mut self) {
        self.page.close();
    }
}

impl MacView {
    fn view(&self) -> &SiteView {
        &self.page.ivars().view
    }

    fn reload(&self, fresh: bool) {
        let this = self.page.ivars();
        let aim = this.aim.borrow().clone();
        if let (true, Some(url)) = (this.missed.get(), aim) {
            return self.page.load(&url);
        }
        // SAFETY: Called on the main thread.
        unsafe {
            if fresh {
                self.view().reloadFromOrigin();
            } else {
                self.view().reload();
            }
        }
    }

    fn travel(&self, back: bool) {
        let this = self.page.ivars();
        // SAFETY: Called on the main thread.
        unsafe {
            if !(if back {
                this.view.canGoBack()
            } else {
                this.view.canGoForward()
            }) {
                return;
            }
            this.missed.set(false);
            this.upgrades.set(0);
            this.returns.take();
            if back {
                this.view.goBack();
            } else {
                this.view.goForward();
            }
        }
    }

    fn search(&self, backwards: bool) {
        let text = self.page.ivars().search.borrow().clone();
        if text.is_empty() {
            return;
        }
        let page = Weak::new(&*self.page);
        let found = RcBlock::new(move |result: NonNull<WKFindResult>| {
            // SAFETY: WebKit passes a result that is alive during this call. It only says whether there is a match, so
            // zero is the one number that is known.
            let count = if unsafe { result.as_ref().matchFound() } {
                None
            } else {
                Some(0)
            };
            if let Some(page) = page.load() {
                page.send(Event::Found { view: page.id(), count });
            }
        });
        // SAFETY: Called on the main thread. The block is copied.
        unsafe {
            let how = WKFindConfiguration::new(self.view().mtm());
            how.setBackwards(backwards);
            how.setWraps(true);
            self.view()
                .findString_withConfiguration_completionHandler(&NSString::from_str(&text), Some(&how), &found);
        }
    }

    fn print(&self) {
        let view = self.view();
        let Some(window) = view.window() else { return };
        // A copy, so that the next document of the application starts with its own settings.
        let info: Retained<NSPrintInfo> = NSPrintInfo::sharedPrintInfo().copy();
        // SAFETY: Called on the main thread with the types of both methods. WebKit has nothing to print before the first
        // page and after its process ended, which the binding does not know.
        unsafe {
            let job: Option<Retained<NSPrintOperation>> = msg_send![view, printOperationWithPrintInfo: &*info];
            let Some(job) = job else { return };
            // Without a size the pages stay empty.
            if let Some(paper) = job.view() {
                paper.setFrame(view.bounds());
            }
            job.runOperationModalForWindow_delegate_didRunSelector_contextInfo(&window, None, None, null_mut());
        }
    }
}

impl EngineView for MacView {
    fn load(&self, url: &Url) {
        self.page.load(url);
    }

    fn act(&self, action: PageAction) {
        match action {
            PageAction::Back => self.travel(true),
            PageAction::Forward => self.travel(false),
            PageAction::Reload => self.reload(false),
            PageAction::ReloadFresh => self.reload(true),
            PageAction::Stop => {
                self.page.ivars().held.take();
                self.page.ivars().returns.take();
                self.page.ivars().upgrades.set(0);
                // SAFETY: Called on the main thread.
                unsafe { self.view().stopLoading() };
                self.page.touch();
            }
            PageAction::Print => self.print(),
            PageAction::Export(what) => self.page.export(what, self),
            PageAction::Focus => {
                if let Some(window) = self.view().window() {
                    window.makeFirstResponder(Some(self.view()));
                }
            }
            PageAction::FindNext => self.search(false),
            PageAction::FindPrevious => self.search(true),
            PageAction::FindClose => self.page.ivars().search.borrow_mut().clear(),
        }
    }

    fn state(&self) -> PageState {
        self.page.state()
    }

    fn set_bounds(&self, bounds: Bounds) {
        self.page.ivars().bounds.set(bounds);
        self.page.place();
    }

    fn show(&self, visible: bool) {
        let this = self.page.ivars();
        this.shown.set(visible);
        this.view.setHidden(!(visible && this.ready.get()));
        if !visible {
            self.page.end_panel();
        }
    }

    fn zoom(&self, factor: f64) {
        if factor.is_finite() {
            // SAFETY: Called on the main thread.
            unsafe { self.view().setPageZoom(factor.clamp(0.25, 5.0)) };
        }
    }

    fn find(&self, text: &str) {
        self.page.ivars().search.replace(text.into());
        self.search(false);
    }

    fn mute(&self, muted: bool) -> bool {
        let view = self.view();
        if !view.respondsToSelector(sel!(_setPageMuted:)) {
            return false;
        }
        // SAFETY: The method exists and takes a set of bits as an unsigned number. The first bit is the sound.
        let () = unsafe { msg_send![view, _setPageMuted: usize::from(muted)] };
        self.page.ivars().muted.set(muted);
        self.page.touch();
        true
    }

    fn answer(&self, question: u64, answer: Answer) {
        self.page.answer(question, answer);
    }

    fn pending_downloads(&self) -> Vec<u64> {
        self.page.pending_downloads()
    }

    fn save_download(&self, id: u64, to: Option<PathBuf>) {
        self.page.save_download(id, to);
    }

    fn cancel_download(&self, id: u64) {
        self.page.cancel_download(id);
    }

    fn ask_to_close(&self) -> Closing {
        self.page.ask_to_close()
    }

    fn keep(&self) {
        self.page.keep();
    }

    fn darken(&self, hosts: &[String]) {
        self.page.darken(hosts);
    }

    fn untouched(&self) -> bool {
        self.page.untouched()
    }

    fn occupied(&self) -> bool {
        self.page.occupied()
    }

    fn place(&self) -> Option<Place> {
        if self.page.ivars().sent.get() {
            return None;
        }
        // SAFETY: A public method of WKWebView on the main thread. The object is only ever given back to another view.
        let state: Option<Retained<AnyObject>> = unsafe { msg_send![self.view(), interactionState] };
        Some(Rc::new(Slept {
            state: state?,
            worked: !self.page.untouched(),
        }))
    }

    fn source(&self, done: Box<dyn FnOnce(Option<String>)>) {
        self.page.source(done);
    }
}
