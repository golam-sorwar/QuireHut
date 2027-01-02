//! What the Browser asks of a system engine, and what an engine tells the Browser.
//! A website view has no way into the application: no message handler, no own protocol.
//! Everything here belongs to the main thread, except `Event`, which is plain data.
pub mod site_policy;

#[cfg(all(target_os = "macos", feature = "mac-live"))]
pub mod mac;
#[cfg(all(target_os = "windows", feature = "win-live"))]
pub mod win;

use std::{fmt, path::PathBuf, rc::Rc, time::Duration};
use tao::window::Window;
pub use url::Url;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ViewId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Profile {
    /// Kept on disk under this identifier.
    Kept([u8; 16]),
    /// Lives in memory. Tabs with the same number share it.
    Private(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EraseKind {
    All,
    Cookies,
    Cache,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Erase {
    /// Exact display name of one engine record, which may group several hosts.
    pub site: Option<String>,
    /// Modified in the last hour or day. None means all time.
    pub hours: Option<u32>,
    pub kind: EraseKind,
}

impl Erase {
    pub fn whole_profile(&self) -> bool {
        self.site.is_none() && self.hours.is_none() && self.kind == EraseKind::All
    }

    pub fn valid(&self) -> bool {
        match &self.site {
            Some(site) => self.hours.is_none() && !site.trim().is_empty(),
            None => matches!(self.hours, None | Some(1 | 24)),
        }
    }
}

/// Where a page was: its address, the pages before it and the place on them, as the engine that made it writes that
/// down. It can hold what a person typed, so it stays in memory and never reaches a disk or a log.
pub type Place = Rc<dyn std::any::Any>;

/// The proxy of a profile on this computer. Every byte of a website goes through it.
#[derive(Clone)]
pub struct Guard {
    pub port: u16,
    pub user: String,
    pub password: String,
}

/// Logical pixels, measured from the top left of the window.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

pub struct OpenSpec {
    pub view: ViewId,
    pub profile: Profile,
    pub guard: Guard,
    pub url: Url,
    /// Goes back to this place instead of only opening `url`. Every rule applies to both.
    pub place: Option<Place>,
    pub bounds: Bounds,
    /// Folder for the data of kept profiles, for engines that do not choose one themselves.
    pub data: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Support {
    Live,
    /// Why websites cannot open here, as a sentence for the person.
    Unavailable(&'static str),
}

#[derive(Debug)]
pub struct EngineError(pub String);

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for EngineError {}

pub type Events = Rc<dyn Fn(Event)>;

/// `EngineView::source` gives nothing for a page that is longer than this, in bytes.
pub const LONGEST_SOURCE: usize = 8 * 1024 * 1024;

/// The style sheet of `EngineView::darken`. Pictures and films are turned back, so they keep their colours.
pub const DARK: &str =
    "@media not (forced-colors:active){html{background:#fff;filter:invert(.9) hue-rotate(180deg)!important}
img,video{filter:invert(1) hue-rotate(180deg)!important}}";

/// Host names that are safe to put into a pattern or a script: letters, digits, `-` and `.`, as `url` writes them.
#[cfg(any(
    all(target_os = "macos", feature = "mac-live"),
    all(target_os = "windows", feature = "win-live")
))]
fn plain_hosts(hosts: &[String]) -> Vec<String> {
    let plain = |host: &String| {
        (1..=253).contains(&host.len())
            && !host.starts_with(['.', '-'])
            && host
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.')
    };
    hosts.iter().filter(|host| plain(host)).cloned().collect()
}

pub trait Engine {
    fn support(&self) -> Support;
    /// Shows nothing and loads nothing until every protection of the view is in place.
    fn open(&self, window: &Window, spec: OpenSpec, events: Events) -> Result<Box<dyn EngineView>, EngineError>;
    /// Finds the record name to show before asking whether to remove a site's data.
    fn site_data(&self, profile: Profile, host: String, done: Box<dyn FnOnce(Option<String>)>);
    /// Refuses an unsupported scope rather than removing more data.
    fn erase(&self, profile: Profile, scope: Erase, done: Box<dyn FnOnce(bool)>);
    /// Takes over a view that the engine made for a pop-up. The engine closes it when nobody does within 5 seconds.
    fn adopt(&self, view: ViewId) -> Option<Box<dyn EngineView>>;
}

/// Dropping a view stops its page and removes it from the window.
pub trait EngineView {
    fn load(&self, url: &Url);
    fn act(&self, action: PageAction);
    fn state(&self) -> PageState;
    fn set_bounds(&self, bounds: Bounds);
    fn show(&self, visible: bool);
    fn zoom(&self, factor: f64);
    fn find(&self, text: &str);
    /// False when this engine cannot do it.
    fn mute(&self, muted: bool) -> bool;
    fn answer(&self, question: u64, answer: Answer);
    /// Downloads and exports still waiting for a destination, even before their first event reaches the application.
    /// Engines that hand them over immediately have nothing to add to the application's list.
    fn pending_downloads(&self) -> Vec<u64> {
        Vec::new()
    }
    /// Answers `DownloadState::Named`. Without a path the download ends.
    fn save_download(&self, id: u64, to: Option<PathBuf>);
    fn cancel_download(&self, id: u64);
    /// Asks the page whether it may be left, so that its beforeunload question can come as the usual event. `Close`
    /// follows when it may go, and nothing when the person stays. The view may outlive `Close`, for example when the
    /// person closes the Browser and a later page makes them stay: the next call then asks the page again. A page that
    /// closed itself needs nothing of this, because the Browser drops it.
    fn ask_to_close(&self) -> Closing;
    /// The person stays. A page that has not answered yet does not close any more when it does.
    fn keep(&self);
    /// The hosts whose pages are shown dark, with `DARK`. Replaces the earlier list, and applies to pages that are open
    /// and to later ones.
    fn darken(&self, hosts: &[String]);
    /// Whether this page cannot hold work of a person: no click, key, drop or command of a menu reached it since it
    /// loaded. An engine that cannot know says false.
    fn untouched(&self) -> bool {
        false
    }
    /// Whether something would be cut off if the page ended now, such as a question, a window for files or a print.
    /// An engine that cannot know says true.
    fn occupied(&self) -> bool {
        true
    }
    fn place(&self) -> Option<Place> {
        None
    }
    /// The HTML of the page on the screen as it is now. `done` is called exactly once, never from inside this call.
    /// None when it is longer than `LONGEST_SOURCE` or cannot be read.
    fn source(&self, done: Box<dyn FnOnce(Option<String>)>);
}

/// A page that has not answered for so long probably hangs.
pub const SILENT_AFTER: Duration = Duration::from_secs(4);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closing {
    /// Nothing to wait for: the caller closes the view.
    Free,
    /// The page was asked, now or a moment ago.
    Asked,
    /// The person sees the question of the page. Only their answer counts.
    Prompted,
    /// The page was asked before and does not answer. It may hold unsaved work, so the person decides.
    Silent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageAction {
    Back,
    Forward,
    Reload,
    /// Without the cache.
    ReloadFresh,
    Stop,
    Print,
    Focus,
    FindNext,
    FindPrevious,
    FindClose,
    /// Saves the page as a file, which comes as a `Download` of this view.
    Export(Export),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Export {
    /// Pages of paper, as in a print.
    Pdf,
    /// A picture of what is on the screen.
    View,
    /// A picture of the page from top to bottom.
    Page,
}

impl Export {
    /// A name that every system takes. The title comes from the website.
    pub fn name(self, title: &str, url: &Url) -> String {
        let hidden = |c: &char| {
            c.is_control()
                || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
        };
        let plain = |c: char| {
            if "/\\:*?\"<>|".contains(c) {
                ' '
            } else {
                c
            }
        };
        let words: String = title.chars().take(200).filter(|c| !hidden(c)).map(plain).collect();
        let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
        let words = words.trim_start_matches(['.', '-', ' ']);
        let words = words[..words.floor_char_boundary(140)].trim_end();
        // Windows takes `aux.js` for a device, whatever stands after the first point.
        let stem = words.split_once('.').map_or("", |(stem, _)| stem.trim_end());
        let device = matches!(
            stem.to_ascii_lowercase().as_bytes(),
            b"con" | b"prn" | b"aux" | b"nul" | [b'c', b'o', b'm', b'1'..=b'9'] | [b'l', b'p', b't', b'1'..=b'9']
        );
        let words = if device { format!("Page {words}") } else { words.into() };
        let host = url.host_str().unwrap_or("page");
        let host = &host[host.ceil_char_boundary(host.len().saturating_sub(80))..];
        let end = if self == Self::Pdf { "pdf" } else { "png" };
        if words.is_empty() {
            format!("Page ({host}).{end}")
        } else {
            format!("{words} ({host}).{end}")
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageState {
    /// The address of the document that is shown, never one that is still loading.
    pub url: Option<Url>,
    pub title: String,
    pub loading: bool,
    /// From 0 to 1.
    pub progress: f64,
    pub back: bool,
    pub forward: bool,
    pub secure: bool,
    pub muted: bool,
    pub playing: bool,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// Ask for `state` again. At most ten times a second while a page loads.
    Changed(ViewId),
    /// A native menu request. The application must decide where to open it before it loads.
    SplitLink {
        view: ViewId,
        url: Url,
    },
    /// The engine made this view while the page waited. Take it with `adopt`.
    Popup {
        opener: ViewId,
        view: ViewId,
        by_click: bool,
        background: bool,
        /// It has no address of a website: the page that opened it fills it.
        empty: bool,
    },
    Question {
        view: ViewId,
        id: u64,
        /// The site that asks, which can be a frame of another site.
        site: String,
        ask: Question,
    },
    Download {
        view: ViewId,
        /// Unique over all views of the engine, so downloads of different views never share a number. `save_download`
        /// and `cancel_download` still go to the view that sent it.
        id: u64,
        state: DownloadState,
    },
    Failed {
        view: ViewId,
        /// The address that did not open, when the engine knows it.
        url: Option<Url>,
        reason: Failure,
    },
    /// The process of the page ended.
    Stopped(ViewId),
    Found {
        view: ViewId,
        count: Option<u32>,
    },
    /// An address for another program, such as `mailto:`.
    Outside {
        view: ViewId,
        url: Url,
    },
    /// A shortcut of the Browser that was pressed inside the page.
    Key {
        view: ViewId,
        key: Shortcut,
    },
    /// The page closed itself. Only a page that another page opened can do that.
    Close(ViewId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Question {
    Alert(String),
    Confirm(String),
    Prompt { message: String, default: String },
    LeavePage,
    Password { realm: String },
    Permission(Permission),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Permission {
    Camera,
    Microphone,
    CameraAndMicrophone,
    Location,
    Notifications,
}

/// `No` is right for every question, and is what a view that closes gives.
#[derive(Clone)]
pub enum Answer {
    No,
    Yes,
    Text(String),
    Password { user: String, password: String },
    Files(Vec<PathBuf>),
}

#[derive(Clone, Debug)]
pub enum DownloadState {
    /// The download can already be cancelled, but the website has not given it a name yet.
    Preparing,
    /// Waits for `save_download`. The name comes from the website and is not safe as it is.
    Named {
        name: String,
        url: Url,
        total: Option<u64>,
    },
    /// A page the person chose to save. Keep its working files out of the public download names.
    Saving {
        name: String,
        url: Url,
    },
    Running {
        received: u64,
        total: Option<u64>,
    },
    Finished,
    /// Hold the open file until the application accepts or discards this event.
    #[cfg(all(target_os = "macos", feature = "mac-live"))]
    Exported {
        file: std::sync::Arc<mac::Output>,
    },
    Cancelled,
    Failed,
    /// The page could not become a file.
    NotMade,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Offline,
    NotFound,
    Certificate,
    /// An address on this computer or the local network.
    OwnNetwork,
    /// An address made of numbers instead of a name.
    Numbers,
    /// A kind of address that the Browser does not open.
    Unsupported,
    NoSecureConnection,
    TooManyRedirects,
    /// The process of the page ended.
    Stopped,
    Other,
}

/// The key without Cmd or Ctrl, which is always held.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub key: String,
    pub shift: bool,
    pub alt: bool,
}
