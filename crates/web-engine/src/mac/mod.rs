//! Websites on the Mac, shown by WebKit. A page is kept away from this computer by three things that only work
//! together: the guard as the proxy of its data store, the rule list, and the parts of WebKit that heed neither, such as
//! WebRTC, switched off.
mod content;
mod downloads;
mod export;
mod leave;
mod navigation;
mod page;
mod profiles;
mod questions;
mod rules;
mod view;

pub use export::Output;

use crate::{Engine, EngineError, EngineView, Event, Events, OpenSpec, Profile, Support, ViewId};
use block2::RcBlock;
use objc2::{
    class, msg_send,
    rc::{Retained, Weak},
    runtime::NSObject,
    sel, ClassType, DefinedClass, MainThreadMarker,
};
use objc2_app_kit::NSView;
use objc2_foundation::{
    ns_string, NSBundle, NSProcessInfo, NSRunLoop, NSRunLoopCommonModes, NSString, NSTimer, NSURLRequest, NSURL,
};
use objc2_web_kit::{WKPreferences, WKWebView, WKWebsiteDataStore};
use page::{Page, Seat};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    ptr::NonNull,
    rc::Rc,
};
use tao::{platform::macos::WindowExtMacOS, window::Window};
use url::Url;
use view::MacView;

/// Pop-ups that nobody has adopted yet. Each costs a process, and a page can ask for any number of them.
const MOST_WAITING: usize = 8;
const ADOPT_WITHIN: f64 = 5.0;
/// Numbers made here start far above those of the application, and stay exact in the script of the toolbar.
const FIRST_NUMBER: u64 = 1 << 52;

pub struct MacEngine {
    shared: Rc<Shared>,
}

/// What all views of the engine have in common.
struct Shared {
    mtm: MainThreadMarker,
    support: Support,
    agent: Retained<NSString>,
    /// The group of processes for websites. When a worker starts and none of its pages is open, WebKit takes the
    /// oldest group and the rules of the view that was made there last. That must never be a view of the toolbar.
    pool: Retained<NSObject>,
    profiles: RefCell<profiles::Profiles>,
    rules: RefCell<rules::Rules>,
    waiting: RefCell<HashMap<ViewId, MacView>>,
    outbox: RefCell<VecDeque<(Weak<Page>, Event)>>,
    next: Cell<u64>,
}

impl MacEngine {
    /// Only the main thread can have one, as WebKit works nowhere else.
    pub fn new() -> Result<Self, EngineError> {
        let mtm = MainThreadMarker::new()
            .ok_or_else(|| EngineError("The Browser can only start on the main thread.".into()))?;
        let shared = Shared {
            mtm,
            support: support(mtm),
            agent: NSString::from_str(&agent()),
            // SAFETY: Called on the main thread, as the marker shows. The class is a plain object with `new`.
            pool: unsafe { msg_send![class!(WKProcessPool), new] },
            profiles: RefCell::default(),
            rules: RefCell::default(),
            waiting: RefCell::default(),
            outbox: RefCell::default(),
            next: Cell::new(FIRST_NUMBER),
        };
        Ok(Self {
            shared: Rc::new(shared),
        })
    }

    /// A partial removal needs a guarded store even before the first tab opens.
    pub fn prepare_store(&self, profile: Profile, guard: &crate::Guard) -> Result<(), EngineError> {
        if let Support::Unavailable(why) = self.shared.support {
            return Err(EngineError(why.into()));
        }
        self.shared
            .profiles
            .borrow_mut()
            .open(self.shared.mtm, profile, guard)?;
        Ok(())
    }
}

impl Engine for MacEngine {
    fn support(&self) -> Support {
        self.shared.support
    }

    fn open(&self, window: &Window, spec: OpenSpec, events: Events) -> Result<Box<dyn EngineView>, EngineError> {
        let shared = &self.shared;
        if let Support::Unavailable(why) = shared.support {
            return Err(EngineError(why.into()));
        }
        // SAFETY: tao hands out the content view of a window that is alive, and this is the main thread.
        let parent = unsafe { Retained::retain(window.ns_view().cast::<NSView>()) }
            .ok_or_else(|| EngineError("The window has no place for a page.".into()))?;
        let store = shared
            .profiles
            .borrow_mut()
            .open(shared.mtm, spec.profile, &spec.guard)?;
        let config = view::configuration(shared, &store);
        let seat = Seat {
            id: spec.view,
            events,
            parent,
            store,
            bounds: spec.bounds,
            shown: true,
            opened_by_page: false,
        };
        let page = Page::new(shared, &config, seat);
        page.ivars().place.replace(spec.place);
        page.load(&spec.url);
        Ok(Box::new(MacView { page }))
    }

    fn site_data(&self, profile: Profile, host: String, done: Box<dyn FnOnce(Option<String>)>) {
        profiles::site_data(&self.shared, profile, host, done);
    }

    fn erase(&self, profile: Profile, scope: crate::Erase, done: Box<dyn FnOnce(bool)>) {
        profiles::erase(&self.shared, profile, scope, done);
    }

    fn adopt(&self, view: ViewId) -> Option<Box<dyn EngineView>> {
        let view = self.shared.waiting.borrow_mut().remove(&view)?;
        Some(Box::new(view))
    }
}

impl Shared {
    fn number(&self) -> u64 {
        let number = self.next.get();
        self.next.set(number + 1);
        number
    }

    fn room_for_popup(&self) -> bool {
        self.waiting.borrow().len() < MOST_WAITING
    }

    /// Keeps a view that a page asked for until the application adopts it, but not for long.
    fn wait_for_adoption(self: &Rc<Self>, page: Retained<Page>) {
        let id = page.id();
        self.waiting.borrow_mut().insert(id, MacView { page });
        let shared = Rc::downgrade(self);
        later(ADOPT_WITHIN, move || {
            // Taken out first, because closing a view can lead back here.
            let late = shared.upgrade().and_then(|s| s.waiting.borrow_mut().remove(&id));
            drop(late);
        });
    }

    /// An event never reaches the application from inside a call that it made itself, or from inside WebKit. So it
    /// may close the view or answer a question straight away.
    fn send(self: &Rc<Self>, page: &Page, event: Event) {
        let first = {
            let mut outbox = self.outbox.borrow_mut();
            outbox.push_back((Weak::new(page), event));
            outbox.len() == 1
        };
        if first {
            let shared = self.clone();
            later(0.0, move || {
                for (page, event) in shared.outbox.take() {
                    if let Some(page) = page.load() {
                        page.tell(event);
                    }
                }
            });
        }
    }
}

/// Runs something once, on the main thread, also while a menu or a print sheet is open. From another thread, give it
/// only what may go to the main one.
fn later(seconds: f64, run: impl FnOnce() + 'static) {
    let run = Cell::new(Some(run));
    let block = RcBlock::new(move |_: NonNull<NSTimer>| {
        if let Some(run) = run.take() {
            run();
        }
    });
    // SAFETY: The block runs only on the main thread, because the timer is on the run loop of the main thread. Run
    // loops take timers from any thread. The name of the modes is a constant of the system.
    unsafe {
        let timer = NSTimer::timerWithTimeInterval_repeats_block(seconds, false, &block);
        NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes);
    }
}

fn support(mtm: MainThreadMarker) -> Support {
    if NSProcessInfo::processInfo().operatingSystemVersion().majorVersion < 14 {
        return Support::Unavailable("Websites need macOS 14 or newer.");
    }
    let store = WKWebsiteDataStore::class();
    let safe = store.metaclass().responds_to(sel!(dataStoreForIdentifier:))
        && store.responds_to(sel!(setProxyConfigurations:))
        && store.responds_to(sel!(_setServiceWorkerOverridePreferences:))
        && WKPreferences::class().responds_to(sel!(_setPeerConnectionEnabled:))
        && WKWebView::class().responds_to(sel!(_committedURL))
        && profiles::Network::load().is_some()
        // SAFETY: Called on the main thread, as the marker shows.
        && view::close_gaps(&*unsafe { WKPreferences::new(mtm) });
    if safe {
        Support::Live
    } else {
        Support::Unavailable("This version of macOS cannot open websites safely.")
    }
}

/// Many websites send an old page to a browser without a version of Safari. WebKit writes the part before this.
fn agent() -> String {
    let places = [
        ns_string!("/Applications/Safari.app"),
        ns_string!("/System/Cryptexes/App/System/Applications/Safari.app"),
    ];
    let installed = places.into_iter().find_map(|place| {
        let version =
            NSBundle::bundleWithPath(place)?.objectForInfoDictionaryKey(ns_string!("CFBundleShortVersionString"))?;
        let version = version.downcast_ref::<NSString>()?.to_string();
        let plain = !version.is_empty() && version.bytes().all(|b| b.is_ascii_digit() || b == b'.');
        plain.then_some(version)
    });
    let safari = installed.unwrap_or_else(|| {
        // Safari was three ahead of macOS until both took the number of the year. A program made with older tools is
        // told 16 instead of 26.
        let major = match NSProcessInfo::processInfo().operatingSystemVersion().majorVersion {
            system @ ..=15 => system + 3,
            16 => 26,
            system => system,
        };
        format!("{major}.0")
    });
    format!(
        "Version/{safari} Safari/605.1.15 QuireHut/{}",
        env!("CARGO_PKG_VERSION")
    )
}

fn address(url: Option<Retained<NSURL>>) -> Option<Url> {
    Url::parse(&url?.absoluteString()?.to_string()).ok()
}

fn request(url: &Url) -> Option<Retained<NSURLRequest>> {
    let url = NSURL::URLWithString(&NSString::from_str(url.as_str()))?;
    Some(NSURLRequest::requestWithURL(&url))
}

/// Words of a website for the screen. A page can send any amount of them.
fn words(text: &NSString) -> String {
    text.to_string().chars().take(4000).collect()
}
