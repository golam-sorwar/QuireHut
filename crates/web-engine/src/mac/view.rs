//! The view on the screen, and what the application can do with it.
use super::page::Page;
use crate::{Answer, Bounds, EngineView, Event, PageAction, PageState};
use block2::RcBlock;
use objc2::{
    define_class, msg_send,
    rc::{Retained, Weak},
    runtime::NSObjectProtocol,
    sel, DefinedClass, MainThreadMarker, MainThreadOnly,
};
use objc2_app_kit::{
    NSApplication, NSEvent, NSEventModifierFlags, NSMenu, NSPrintInfo, NSPrintOperation, NSResponder,
    NSUserInterfaceItemIdentification, NSView,
};
use objc2_foundation::{ns_string, NSCopying, NSData, NSError, NSObject, NSRect, NSString, NSURL};
use objc2_web_kit::{WKFindConfiguration, WKFindResult, WKWebView, WKWebViewConfiguration};
use std::{path::PathBuf, ptr::null_mut, ptr::NonNull};
use url::Url;

define_class!(
    // SAFETY: WKWebView can have subclasses. Both methods are public ones of NSView and call the original. There is no
    // Drop.
    #[unsafe(super(WKWebView, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    pub(super) struct SiteView;

    impl SiteView {
        /// WebKit gives every shortcut to the page first, and to the menu only when the page leaves it. These few belong
        /// to the person: a page must not be able to keep its own tab open.
        #[unsafe(method(performKeyEquivalent:))]
        fn shortcut(&self, event: &NSEvent) -> bool {
            let own = self.has_keyboard() && kept_from_pages(event);
            let menu = if own { NSApplication::sharedApplication(self.mtm()).mainMenu() } else { None };
            // SAFETY: The method of the class above, with its own types.
            menu.is_some_and(|menu| menu.performKeyEquivalent(event))
                || unsafe { msg_send![super(self), performKeyEquivalent: event] }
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
            && matches!(key.as_str(), "t" | "n" | "w" | "q" | "l")
    } else {
        // Tab arrives as another sign while Shift is held.
        keys.contains(NSEventModifierFlags::Control) && matches!(key.as_str(), "\t" | "\u{19}")
    }
}

impl SiteView {
    pub fn new(mtm: MainThreadMarker, config: &WKWebViewConfiguration) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(());
        // SAFETY: The first initialiser of WKWebView, with its own types.
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO, configuration: config] }
    }

    fn has_keyboard(&self) -> bool {
        let first = self.window().and_then(|window| window.firstResponder());
        first.is_some_and(|first| std::ptr::addr_eq(Retained::as_ptr(&first), self))
    }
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
            self.page.shown_address();
            this.ahead.set(true);
            this.missed.set(false);
            this.upgrades.set(0);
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
                self.page.ivars().upgrades.set(0);
                // SAFETY: Called on the main thread.
                unsafe { self.view().stopLoading() };
                self.page.touch();
            }
            PageAction::Print => self.print(),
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

    fn save_pdf(&self, to: PathBuf) {
        let page = Weak::new(&*self.page);
        let drawn = RcBlock::new(move |data: *mut NSData, _: *mut NSError| {
            let Some(page) = page.load() else { return };
            // SAFETY: WebKit passes data that is alive during this call, or nothing when it failed.
            let data = unsafe { data.as_ref() };
            // Written beside the path and then moved, so a full disk leaves no half file.
            let saved = data
                .zip(NSURL::from_file_path(&to))
                .is_some_and(|(data, to)| data.writeToURL_atomically(&to, true));
            page.send(Event::PdfSaved { view: page.id(), saved });
        });
        // SAFETY: Called on the main thread. The block is copied. Without settings it draws the whole page.
        unsafe { self.view().createPDFWithConfiguration_completionHandler(None, &drawn) };
    }

    fn answer(&self, question: u64, answer: Answer) {
        self.page.answer(question, answer);
    }

    fn save_download(&self, id: u64, to: Option<PathBuf>) {
        self.page.save_download(id, to);
    }

    fn cancel_download(&self, id: u64) {
        self.page.cancel_download(id);
    }
}
