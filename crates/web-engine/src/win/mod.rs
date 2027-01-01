//! WebView2, used directly. Every byte of a website goes through the guard of its profile; the engine gets no
//! host object, no web message, no script in the world of the page and no mapping of a local folder.
mod ask;
mod env;
mod util;
mod view;

use crate::{Engine, EngineError, EngineView, Events, OpenSpec, Profile, Support, ViewId};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
};
use tao::{platform::windows::WindowExtWindows, window::Window};
use view::{View, WinView};
use webview2_com::{take_pwstr, Microsoft::Web::WebView2::Win32::GetAvailableCoreWebView2BrowserVersionString};
use windows::{
    core::{PCWSTR, PWSTR},
    Win32::{
        Foundation::HWND,
        System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED},
    },
};

/// The newest call this engine needs is the memory target of hidden views, in WebView2 build 1823. A runtime
/// works with every call of a build that is not newer than its own third number.
const NEEDED_BUILD: u32 = 1823;
const MISSING: &str = "Websites need Microsoft Edge WebView2, which is not on this computer. \
                       Install it from Microsoft, then open the Browser again.";
const TOO_OLD: &str =
    "Websites need a newer Microsoft Edge WebView2. Update it from Microsoft, then open the Browser again.";

/// Numbers of views that the engine makes for pop-ups, far from the numbers the Browser gives.
const POPUP_IDS: u64 = 1 << 62;

pub struct WinEngine {
    shared: Rc<Shared>,
}

struct Shared {
    envs: RefCell<HashMap<Profile, env::Env>>,
    /// Pop-ups that wait for `adopt`.
    popups: RefCell<HashMap<ViewId, WinView>>,
    next_popup: Cell<u64>,
    generation: Cell<u64>,
    /// The same folder as `OpenSpec::data`, for erasing a profile that has no view.
    data: PathBuf,
    support: Cell<Option<Support>>,
}

impl Shared {
    fn popup_id(&self) -> ViewId {
        let number = self.next_popup.get() + 1;
        self.next_popup.set(number);
        ViewId(POPUP_IDS | number)
    }
}

impl WinEngine {
    /// `data` is the folder that the Browser also gives in `OpenSpec::data`. What Private and erasing left there
    /// after a crash is removed now.
    pub fn new(data: PathBuf) -> Self {
        env::clean_leftovers(&data);
        Self {
            shared: Rc::new(Shared {
                envs: RefCell::new(HashMap::new()),
                popups: RefCell::new(HashMap::new()),
                next_popup: Cell::new(0),
                generation: Cell::new(0),
                data,
                support: Cell::new(None),
            }),
        }
    }
}

fn support_now() -> Support {
    let mut version = PWSTR::null();
    // SAFETY: a null folder asks for the installed runtime; the engine allocates the string and `take_pwstr`
    // frees it, also when it is empty.
    let found = unsafe { GetAvailableCoreWebView2BrowserVersionString(PCWSTR::null(), &mut version) };
    let version = take_pwstr(version);
    if found.is_err() || version.is_empty() {
        return Support::Unavailable(MISSING);
    }
    // For example "131.0.2903.70", maybe followed by a channel name.
    let build = version
        .split_whitespace()
        .next()
        .and_then(|number| number.split('.').nth(2)?.parse::<u32>().ok());
    match build {
        Some(build) if build >= NEEDED_BUILD => Support::Live,
        _ => Support::Unavailable(TOO_OLD),
    }
}

impl Engine for WinEngine {
    fn support(&self) -> Support {
        if let Some(known) = self.shared.support.get() {
            return known;
        }
        let known = support_now();
        self.shared.support.set(Some(known));
        known
    }

    fn open(&self, window: &Window, spec: OpenSpec, events: Events) -> Result<Box<dyn EngineView>, EngineError> {
        if let Support::Unavailable(why) = self.support() {
            return Err(EngineError(why.into()));
        }
        // SAFETY: WebView2 needs a single-threaded apartment on the window's thread. When the app has made one
        // already, this only counts it again; a thread of another kind makes the engine fail with a sentence.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let view = View::new(
            &self.shared,
            spec.view,
            spec.profile,
            spec.guard,
            events,
            HWND(window.hwnd() as *mut _),
            false,
            Some(spec.url),
            spec.bounds,
        );
        env::attach(&self.shared, &view, &spec.data);
        Ok(Box::new(WinView(view)))
    }

    fn site_data(&self, _profile: Profile, _host: String, done: Box<dyn FnOnce(Option<String>)>) {
        done(None);
    }

    fn erase(&self, profile: Profile, scope: crate::Erase, done: Box<dyn FnOnce(bool)>) {
        if !scope.whole_profile() {
            return done(false);
        }
        env::erase(&self.shared, profile, done);
    }

    fn adopt(&self, view: ViewId) -> Option<Box<dyn EngineView>> {
        let popup = self.shared.popups.borrow_mut().remove(&view)?;
        Some(Box::new(popup))
    }
}
