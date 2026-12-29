//! System webviews in a separate process. Only the trusted toolbar receives IPC.
//! Reader stays inert. The optional native backend has no desktop bridge.
mod address;
#[cfg(all(target_os = "linux", feature = "project-preview"))]
mod attachments;
mod backend;
#[cfg(all(target_os = "linux", feature = "project-preview"))]
mod download_file;
#[cfg(all(target_os = "linux", feature = "project-preview"))]
mod downloads;
mod editor;
#[cfg(target_os = "linux")]
mod keys_gtk;
#[cfg(all(target_os = "linux", feature = "project-preview"))]
mod leave;
mod library;
#[cfg(any(test, feature = "project-preview"))]
mod link;
#[cfg(all(target_os = "linux", feature = "project-preview"))]
mod link_gtk;
#[cfg(feature = "project-preview")]
mod local_proxy;
#[cfg(any(test, target_os = "macos"))]
mod menu;
mod navigation;
mod project;
#[cfg(feature = "project-preview")]
mod public_proxy;
mod reader;
mod readers;
mod resources;
#[cfg(all(target_os = "linux", feature = "project-preview"))]
mod selection;
mod session;
mod site_prefs;
pub(crate) mod writing;
use navigation::{Navigation, Request};
use std::borrow::Cow;
use std::io::{BufRead, Read};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    platform::run_return::EventLoopExtRunReturn,
    window::{Window, WindowBuilder},
};
use wry::{http, NewWindowResponse, PermissionResponse, WebView, WebViewBuilder};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    Admin,
    Student,
    Guide,
    Web,
}
const PAGES: [Page; 3] = [Page::Admin, Page::Student, Page::Guide];
const BAR: u32 = 112;
/// Upper bound for toolbar chrome reported by the trusted controls.
const MAX_CHROME: u32 = 480;

/// Toolbar and content geometry in logical pixels: (toolbar height, content top, content height).
/// While a page is open the toolbar is `chrome` tall (at least `BAR`) so chrome below the
/// header, such as the handoff bar or a Studio notice, stays visible.
fn chrome_geometry(window_height: u32, page_open: bool, chrome: u32) -> (u32, u32, u32) {
    let window_height = window_height.max(1);
    let chrome = chrome.clamp(BAR, MAX_CHROME);
    if !page_open {
        return (window_height, chrome, window_height.saturating_sub(chrome).max(1));
    }
    let bar = chrome.min(window_height);
    (bar, bar, window_height.saturating_sub(bar).max(1))
}

/// Side-by-side split pane bounds in logical pixels: `(left, right)` as `(x, y, width, height)`.
/// Both panes sit below the dynamic toolbar height and never overlap.
#[cfg(any(not(target_os = "linux"), test))]
type PaneBounds = (u32, u32, u32, u32);

#[cfg(any(not(target_os = "linux"), test))]
fn split_geometry(window_width: u32, window_height: u32, chrome: u32) -> (PaneBounds, PaneBounds) {
    let width = window_width.max(2);
    let (_, top, body_height) = chrome_geometry(window_height, true, chrome);
    let gap = if width >= 3 { 1 } else { 0 };
    let left_w = ((width - gap) / 2).max(1);
    let right_x = left_w + gap;
    let right_w = width.saturating_sub(right_x).max(1);
    ((0, top, left_w, body_height), (right_x, top, right_w, body_height))
}

fn parse_chrome_height(s: &str) -> Option<u32> {
    let digits = s.strip_prefix("chrome-height:")?;
    if digits.is_empty() || digits.len() > 4 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(digits.parse::<u32>().ok()?.clamp(BAR, MAX_CHROME))
}

impl Page {
    fn name(self) -> &'static str {
        match self {
            Self::Admin => "Admin",
            Self::Student => "Student",
            Self::Guide => "Guide",
            Self::Web => "Web",
        }
    }
}

enum Action {
    #[cfg(feature = "project-preview")]
    PageChanged(u64),
    #[cfg(feature = "project-preview")]
    DownloadChanged(u64),
    #[cfg(feature = "project-preview")]
    Transfer(u64, bool),
    #[cfg(target_os = "linux")]
    Shortcut(u64, char, bool),
    #[cfg(target_os = "linux")]
    Pane(u64),
    #[cfg(target_os = "macos")]
    Menu(&'static str, bool),
    #[cfg(feature = "project-preview")]
    Find(String),
    #[cfg(feature = "project-preview")]
    Matches(u64, u32),
    Memory(Option<u64>),
    ResourceTick,
    Writing(editor::Event),
    Navigate(Request),
    Open(Page),
    Close(Page),
    Ready,
    Reader(readers::Command),
    Reload,
    Resources,
    Protect,
    Unload,
    Focus,
    Theme(&'static str),
    AlwaysExternal(String, bool),
    ForgetDarken(String),
    ResetSitePrefs(String),
    ClearSitePrefs,
    ToggleDarken,
    SendArticle(u64, u64),
    SendDraft(String),
    ChromeHeight(u32),
    Edited(Page, bool),
    KeepDraft,
    DiscardDraft,
    Exit,
}

fn command(s: &str) -> Option<Action> {
    #[cfg(feature = "project-preview")]
    if let Some((op @ ("cancel-download" | "dismiss-download"), id)) = s.split_once(':') {
        return Some(Action::Transfer(id.parse().ok()?, op == "cancel-download"));
    }
    Some(match s {
        #[cfg(feature = "project-preview")]
        "find-next" | "find-prev" | "find-close" => Action::Find(s.into()),
        #[cfg(feature = "project-preview")]
        _ if s.starts_with("find:")
            && (6..=4101).contains(&s.len())
            && s[5..].encode_utf16().count() <= 1024
            && !s.contains(char::is_control) =>
        {
            Action::Find(s.into())
        }
        "ready" => Action::Ready,
        "keep-draft" => Action::KeepDraft,
        "discard-draft" => Action::DiscardDraft,
        "reload" => Action::Reload,
        "resources" => Action::Resources,
        "protect" if cfg!(feature = "browser-fixtures") => Action::Protect,
        "unload" if cfg!(feature = "browser-fixtures") => Action::Unload,
        "toggle-darken" => Action::ToggleDarken,
        "clear-site-prefs" => Action::ClearSitePrefs,
        _ if s.starts_with("chrome-height:") => Action::ChromeHeight(parse_chrome_height(s)?),
        "Admin" if cfg!(feature = "browser-fixtures") => Action::Open(Page::Admin),
        "Student" if cfg!(feature = "browser-fixtures") => Action::Open(Page::Student),
        "Guide" if cfg!(feature = "browser-fixtures") => Action::Open(Page::Guide),
        "close-Admin" if cfg!(feature = "browser-fixtures") => Action::Close(Page::Admin),
        "close-Student" if cfg!(feature = "browser-fixtures") => Action::Close(Page::Student),
        "close-Guide" if cfg!(feature = "browser-fixtures") => Action::Close(Page::Guide),
        _ => {
            if let Some(host) = s.strip_prefix("always-external-on:") {
                return Some(Action::AlwaysExternal(host.to_owned(), true));
            }
            if let Some(host) = s
                .strip_prefix("always-external-off:")
                .or_else(|| s.strip_prefix("forget-external:"))
            {
                return Some(Action::AlwaysExternal(host.to_owned(), false));
            }
            if let Some(host) = s.strip_prefix("forget-darken:") {
                return Some(Action::ForgetDarken(host.to_owned()));
            }
            if let Some(host) = s.strip_prefix("reset-site-prefs:") {
                return Some(Action::ResetSitePrefs(host.to_owned()));
            }
            if let Some(source) = s.strip_prefix("send-studio:") {
                let (tab, document) = source.split_once(':')?;
                return Some(Action::SendArticle(tab.parse().ok()?, document.parse().ok()?));
            }
            if let Some(text) = s.strip_prefix("send-draft-studio:") {
                return Some(Action::SendDraft(text.to_owned()));
            }
            return editor::command(s)
                .map(Action::Writing)
                .or_else(|| navigation::parse(s).map(Action::Navigate))
                .or_else(|| readers::parse(s).map(Action::Reader));
        }
    })
}

struct Tabs<V> {
    views: [Option<V>; 3],
    readers: readers::Readers<V>,
    library_open: bool,
    dirty: [bool; 2],
    dialog: bool,
    selected: Option<Page>,
    resources: bool,
    keep_guide: bool,
    unloaded: bool,
}

impl<V> Default for Tabs<V> {
    fn default() -> Self {
        Self {
            views: [None, None, None],
            readers: Default::default(),
            library_open: false,
            dirty: [false; 2],
            dialog: false,
            selected: None,
            resources: false,
            keep_guide: false,
            unloaded: false,
        }
    }
}

impl<V> Tabs<V> {
    // A queued toolbar click refers only to the actual article the person saw.
    fn studio_source(&self) -> Option<(u64, u64)> {
        let tab = self.readers.active();
        (self.selected == Some(Page::Web)
            && !self.dialog
            && !self.resources
            && !self.library_open
            && !tab.private
            && tab.view.is_some()
            && tab.project.is_none()
            && tab.markdown.is_some())
        .then_some((tab.id, tab.document))
    }

    fn prompt(&self, action: &Action) -> Option<&'static str> {
        match action {
            Action::Reader(readers::Command::Tab("reset-tab", id)) if self.can_reset_session(*id) => {
                Some("reset-session")
            }
            Action::Exit
                if self
                    .readers
                    .slots
                    .iter()
                    .any(|t| t.project.as_ref().is_some_and(|p| p.downloading())) =>
            {
                Some("downloads")
            }
            Action::Reader(readers::Command::Tab("close-tab", id))
                if self
                    .readers
                    .slots
                    .iter()
                    .any(|t| t.id == *id && t.project.as_ref().is_some_and(|p| p.downloading())) =>
            {
                Some("download")
            }
            Action::Reader(readers::Command::Tab("close-tab", id))
                if self.readers.slots.iter().any(|t| t.id == *id && t.project.is_some()) =>
            {
                Some(
                    if self
                        .readers
                        .slots
                        .iter()
                        .any(|t| t.id == *id && t.project.as_ref().is_some_and(|p| p.live()))
                    {
                        "site"
                    } else {
                        "project"
                    },
                )
            }
            Action::Reload if self.selected == Some(Page::Web) && self.readers.active().project.is_some() => {
                Some("reload-site")
            }
            Action::Exit
                if self
                    .readers
                    .slots
                    .iter()
                    .any(|t| t.project.as_ref().is_some_and(|p| p.live())) =>
            {
                Some("sites")
            }
            Action::Exit if self.readers.slots.iter().any(|t| t.project.is_some()) => Some("projects"),
            Action::Exit => Some(if self.dirty.contains(&true) { "all" } else { "window" }),
            Action::Close(page) if self.dirty.get(*page as usize) == Some(&true) => Some("tab"),
            Action::Reload if self.selected.and_then(|page| self.dirty.get(page as usize)) == Some(&true) => {
                Some("reload")
            }
            _ => None,
        }
    }
    fn view(&self, page: Page) -> Option<&V> {
        if page == Page::Web {
            self.readers.active().view.as_ref()
        } else {
            self.views[page as usize].as_ref()
        }
    }
    fn select(&mut self, page: Page, create: impl FnOnce() -> Result<V>) -> Result<()> {
        let view = &mut self.views[page as usize];
        if view.is_none() {
            *view = Some(create()?);
        }
        if page == Page::Guide {
            self.unloaded = false;
        }
        self.library_open = false;
        self.selected = Some(page);
        self.resources = false;
        Ok(())
    }

    fn close(&mut self, page: Page) {
        if let Some(flag) = self.dirty.get_mut(page as usize) {
            *flag = false;
        }
        self.views[page as usize] = None;
        if self.selected == Some(page) {
            self.reveal();
        }
        if page == Page::Guide {
            self.keep_guide = false;
            self.unloaded = false;
        }
    }

    // Only the static guide is safe to recreate. Opening Resources never makes
    // the selected tab eligible, even if its native view is temporarily hidden.
    fn can_unload(&self) -> bool {
        self.views[Page::Guide as usize].is_some() && self.selected != Some(Page::Guide) && !self.keep_guide
    }

    fn unload(&mut self) {
        if self.resources && self.can_unload() {
            self.views[Page::Guide as usize] = None;
            self.unloaded = true;
        }
    }

    fn title(&self, project_review: bool, link_review: bool) -> String {
        let name = if self.resources {
            "Resources"
        } else if self.library_open {
            "Library"
        } else if link_review {
            if self.private() {
                "Review private link"
            } else {
                "Review link"
            }
        } else if project_review {
            "Review project"
        } else if self.selected == Some(Page::Web) && self.readers.active().project.is_some() {
            if self.readers.active().project.as_ref().is_some_and(|p| p.live()) {
                "Website"
            } else {
                "Project session"
            }
        } else {
            self.selected
                .map(Page::name)
                .unwrap_or(if self.private() { "Private tab" } else { "New tab" })
        };
        let loaded = self.views.iter().flatten().count() + self.readers.slots.iter().filter(|t| t.loaded()).count();
        let unloaded = usize::from(self.unloaded)
            + self
                .readers
                .slots
                .iter()
                .filter(|t| t.view.is_none() && t.url().is_some())
                .count();
        format!("QuireHut Browser · {name} · {loaded} loaded · {unloaded} unloaded")
    }

    fn snapshot(&self) -> serde_json::Value {
        serde_json::json!({
            "active": self.selected.map(Page::name),
            "readers": self.readers.describe(self.in_reader()),
            "canReopen": self.readers.can_reopen()&&!self.private(),
            "libraryOpen":self.library_open,
            "zoom":self.readers.active().zoom,
            "resources": self.resources,
            "loaded": PAGES.iter().filter(|&&p| self.views[p as usize].is_some()).map(|p| p.name()).collect::<Vec<_>>(),
            "unloaded": self.unloaded,
            "protected": self.keep_guide,
            "eligible": self.can_unload()
        })
    }
}

const FIXTURE: &str = if cfg!(feature = "browser-fixtures") {
    include_str!("app.html")
} else {
    ""
};
/// Whether an address is one of our own local documents.
fn local(uri: &str, url: &str) -> bool {
    // WebView2 maps the local protocol to a synthetic origin.
    #[cfg(windows)]
    if url == format!("http://{}", uri.replace("://", ".")) {
        return true;
    }
    uri == url
}

fn respond(content: Cow<'static, [u8]>, policy: &'static str) -> http::Response<Cow<'static, [u8]>> {
    let mut response = http::Response::new(content);
    let headers = response.headers_mut();
    headers.insert(
        http::header::CONTENT_TYPE,
        http::HeaderValue::from_static("text/html; charset=utf-8"),
    );
    headers.insert(http::header::CACHE_CONTROL, http::HeaderValue::from_static("no-store"));
    headers.insert(
        http::header::CONTENT_SECURITY_POLICY,
        http::HeaderValue::from_static(policy),
    );
    response
}

fn denied() -> http::Response<Cow<'static, [u8]>> {
    let mut denied = http::Response::default();
    *denied.status_mut() = http::StatusCode::FORBIDDEN;
    denied
}

/// The rebuilt text of a page. A document that is handed over as a string
/// arrives under a data address on Windows, which the navigation check refuses,
/// and may not pass 2 MiB there.
const ARTICLE: &str = "qharticle://localhost/page";

fn article(html: &str, request: &http::Request<Vec<u8>>) -> http::Response<Cow<'static, [u8]>> {
    if request.method() != http::Method::GET || request.uri() != ARTICLE {
        return denied();
    }
    respond(Cow::Owned(html.as_bytes().to_vec()), reader::POLICY)
}

#[derive(Clone, Copy)]
enum Document {
    Toolbar,
    Fixture(Page),
}

impl Document {
    fn uri(self) -> &'static str {
        match self {
            Self::Toolbar => "qhcontrols://localhost/browser",
            Self::Fixture(Page::Guide) => "qhfixture://localhost/guide",
            Self::Fixture(_) => "qhfixture://localhost/app",
        }
    }

    fn permits(self, url: &str) -> bool {
        local(self.uri(), url)
    }

    fn serve(self, request: &http::Request<Vec<u8>>) -> http::Response<Cow<'static, [u8]>> {
        if request.method() != http::Method::GET || request.uri() != self.uri() {
            return denied();
        }
        let content: Cow<'static, [u8]> = match self {
            Self::Toolbar => Cow::Owned(
                include_str!("controls.html")
                    .replace("<!--WRITING-->", include_str!("writing.html"))
                    .into_bytes(),
            ),
            Self::Fixture(Page::Guide) => Cow::Borrowed(include_bytes!("guide.html")),
            Self::Fixture(role) => Cow::Owned(FIXTURE.replace("@ROLE@", role.name()).into_bytes()),
        };
        respond(content, "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; form-action 'none'; base-uri 'none'; frame-ancestors 'none'; connect-src 'none'; worker-src 'none'")
    }
}

// GTK does not expose a cookie jar to custom schemes. Give the immutable
// fixture a shared, reserved base origin without ever fetching that URL.
#[cfg(target_os = "linux")]
fn campus(view: &WebView, role: Page) {
    use webkit2gtk::WebViewExt;
    use wry::WebViewExtUnix;
    view.webview().load_html(
        &FIXTURE.replace("@ROLE@", role.name()),
        Some("https://campus.invalid/app"),
    );
}

struct Host {
    window: Window,
    #[cfg(target_os = "linux")]
    header: gtk::Box,
    #[cfg(target_os = "linux")]
    body: gtk::Box,
    #[cfg(windows)]
    profiles: tempfile::TempDir,
    /// Height the trusted toolbar needs, reported by the controls.
    chrome: std::cell::Cell<u32>,
}

impl Host {
    fn new(window: Window) -> Result<Self> {
        #[cfg(target_os = "linux")]
        {
            use gtk::prelude::*;
            use tao::platform::unix::WindowExtUnix;
            let root = window.default_vbox().ok_or("Missing window container")?;
            let header = gtk::Box::new(gtk::Orientation::Vertical, 0);
            let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
            root.pack_start(&header, true, true, 0);
            root.pack_start(&body, true, true, 0);
            header.show();
            Ok(Self {
                window,
                header,
                body,
                chrome: std::cell::Cell::new(BAR),
            })
        }
        #[cfg(not(target_os = "linux"))]
        Ok(Self {
            chrome: std::cell::Cell::new(BAR),
            window,
            #[cfg(windows)]
            profiles: tempfile::tempdir()?,
        })
    }

    fn view(&self, document: Document, proxy: Option<EventLoopProxy<Action>>) -> Result<WebView> {
        self.build(document, proxy, None)
    }

    fn build(
        &self,
        document: Document,
        proxy: Option<EventLoopProxy<Action>>,
        page: Option<(String, u64, u64)>,
    ) -> Result<WebView> {
        #[cfg(windows)]
        let mut context = {
            let id = match document {
                Document::Toolbar => "Toolbar",
                Document::Fixture(p) => p.name(),
            };
            wry::WebContext::new(Some(self.profiles.path().join(id)))
        };
        #[cfg(windows)]
        let builder = {
            use wry::WebViewBuilderExtWindows;
            // Do not inherit the framework's default switch disabling SmartScreen.
            WebViewBuilder::new_with_web_context(&mut context).with_additional_browser_args("")
        };
        #[cfg(not(windows))]
        let builder = WebViewBuilder::new();
        let scheme = match document {
            Document::Toolbar => "qhcontrols",
            Document::Fixture(_) => "qhfixture",
        };
        let mut builder = builder
            .with_incognito(true)
            .with_devtools(false)
            .with_clipboard(false)
            .with_general_autofill_enabled(false)
            .with_drag_drop_handler(|_| true)
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .with_permission_handler(|_| PermissionResponse::Deny)
            .with_download_started_handler(|_, _| false);
        let navigation = proxy.clone();
        let permits = move |url: String| {
            if let Document::Fixture(role @ (Page::Admin | Page::Student)) = document {
                if matches!(url.as_str(), "qh-rewrite://changed/" | "qh-rewrite://restored/") {
                    if let Some(channel) = &navigation {
                        let _ = channel.send_event(Action::Edited(role, url == "qh-rewrite://changed/"));
                    }
                    return false;
                }
                if url == "qh-rewrite://selection/" {
                    if let Some(channel) = &navigation {
                        let _ = channel.send_event(Action::Writing(editor::Event::Review(role)));
                    }
                    return false;
                }
                #[cfg(target_os = "linux")]
                return url == "about:blank" || url == "https://campus.invalid/app";
            }
            document.permits(&url)
        };
        if let Document::Fixture(role @ (Page::Admin | Page::Student)) = document {
            if let Some(channel) = proxy.clone() {
                builder = builder.with_on_page_load_handler(move |event, _| {
                    if matches!(event, wry::PageLoadEvent::Finished) {
                        let _ = channel.send_event(Action::Writing(editor::Event::Loaded(role)));
                    }
                });
            }
        }
        #[cfg(target_os = "linux")]
        if let Document::Fixture(role @ (Page::Admin | Page::Student)) = document {
            use wry::WebViewBuilderExtUnix;
            let view = builder.with_navigation_handler(permits).build_gtk(&self.body)?;
            campus(&view, role);
            return Ok(view);
        }
        #[cfg(target_os = "linux")]
        let watched = page.as_ref().map(|(.., tab)| *tab).zip(proxy.clone());
        if let Some((html, id, _)) = page {
            let channel = proxy.ok_or("Missing navigation channel")?;
            builder = builder
                .with_javascript_disabled()
                .with_navigation_handler(move |url| {
                    if url.starts_with("qh-reader://open/?url=") && url.len() <= 16384 {
                        let _ = channel.send_event(Action::Navigate(Request::Follow(id, url.clone())));
                    }
                    local(ARTICLE, &url)
                })
                .with_custom_protocol("qharticle".into(), move |_, request| article(&html, &request))
                .with_url(ARTICLE);
        } else {
            builder = builder
                .with_navigation_handler(permits)
                .with_custom_protocol(scheme.into(), move |_, request| document.serve(&request))
                .with_url(document.uri());
            if let (Document::Toolbar, Some(proxy)) = (document, proxy) {
                builder = builder.with_ipc_handler(move |request| {
                    if document.permits(&request.uri().to_string()) {
                        if let Some(action) = command(request.body()) {
                            let _ = proxy.send_event(action);
                        }
                    }
                });
            }
        }
        #[cfg(target_os = "linux")]
        {
            use wry::{WebViewBuilderExtUnix, WebViewExtUnix};
            let view = builder.build_gtk(match document {
                Document::Toolbar => &self.header,
                Document::Fixture(_) => &self.body,
            })?;
            if let Some((tab, events)) = watched {
                keys_gtk::watch(&view.webview(), tab, events);
            }
            Ok(view)
        }
        #[cfg(not(target_os = "linux"))]
        Ok(builder.build_as_child(&self.window)?)
    }

    fn layout(&self, toolbar: &WebView, tabs: &Tabs<WebView>) -> Result<()> {
        let current = tabs
            .selected
            .filter(|_| !tabs.resources && !tabs.library_open && !tabs.dialog);
        let foreground = tabs.readers.active().id;
        let secondary = tabs.readers.split_tab().map(|t| t.id);
        let split_active = current == Some(Page::Web) && secondary.is_some();
        for tab in &tabs.readers.slots {
            let show_tab = current == Some(Page::Web) && (tab.id == foreground || Some(tab.id) == secondary);
            if let Some(project) = &tab.project {
                project.show(show_tab);
            }
            if let Some(view) = &tab.view {
                view.set_visible(show_tab)?;
            }
        }
        for page in PAGES {
            if let Some(view) = &tabs.views[page as usize] {
                view.set_visible(current == Some(page))?;
            }
        }
        #[cfg(target_os = "linux")]
        {
            use gtk::prelude::*;
            use tao::platform::unix::WindowExtUnix;
            let root = self.window.default_vbox().ok_or("Missing window container")?;
            root.set_child_expand(&self.header, current.is_none());
            // Use the real window height so the toolbar can grow past `BAR`; an unknown
            // (zero) height falls back to the largest chrome instead of clamping to `BAR`.
            let height = self
                .window
                .inner_size()
                .to_logical::<u32>(self.window.scale_factor())
                .height;
            let window_height = if height == 0 { MAX_CHROME } else { height.max(BAR) };
            let (toolbar_height, _, _) = chrome_geometry(window_height, current.is_some(), self.chrome.get());
            self.header.set_height_request(toolbar_height as i32);
            self.body.set_orientation(if split_active {
                gtk::Orientation::Horizontal
            } else {
                gtk::Orientation::Vertical
            });
            self.body.set_homogeneous(split_active);
            if split_active {
                use wry::WebViewExtUnix;
                let reorder = |widget: &gtk::Widget, pos: i32| {
                    let mut child = widget.clone();
                    while let Some(parent) = child.parent() {
                        if parent.upcast_ref::<gtk::Widget>() == self.body.upcast_ref::<gtk::Widget>() {
                            self.body.reorder_child(&child, pos);
                            return;
                        }
                        child = parent;
                    }
                };
                let place = |tab: &readers::Tab<WebView>, pos: i32| {
                    if let Some(project) = &tab.project {
                        project.reorder_in(&self.body, pos);
                    }
                    if let Some(view) = &tab.view {
                        reorder(view.webview().upcast_ref::<gtk::Widget>(), pos);
                    }
                };
                if let Some((left, right)) = tabs.readers.panes() {
                    place(left, 0);
                    place(right, 1);
                }
            }
            self.body.set_visible(current.is_some());
            let _ = toolbar;
        }
        #[cfg(not(target_os = "linux"))]
        {
            let size = self.window.inner_size().to_logical::<u32>(self.window.scale_factor());
            let bounds = |y, height| wry::Rect {
                position: tao::dpi::LogicalPosition::new(0, y).into(),
                size: LogicalSize::new(size.width.max(1), height).into(),
            };
            let (toolbar_height, top, body_height) = chrome_geometry(size.height, current.is_some(), self.chrome.get());
            toolbar.set_bounds(bounds(0, toolbar_height))?;
            let rect = |(x, y, w, h)| wry::Rect {
                position: tao::dpi::LogicalPosition::new(x, y).into(),
                size: LogicalSize::new(w, h).into(),
            };
            let body = bounds(top, body_height);
            if split_active {
                let (left, right) = split_geometry(size.width, size.height, self.chrome.get());
                if let Some((first, second)) = tabs.readers.panes() {
                    for (tab, bounds) in [(first, rect(left)), (second, rect(right))] {
                        if let Some(project) = &tab.project {
                            project.set_bounds(bounds)?;
                        }
                        if let Some(view) = &tab.view {
                            view.set_bounds(bounds)?;
                        }
                    }
                }
            } else {
                if current == Some(Page::Web) {
                    if let Some(project) = &tabs.readers.active().project {
                        project.set_bounds(body)?;
                    }
                }
                if let Some(view) = current.and_then(|page| tabs.view(page)) {
                    view.set_bounds(body)?;
                }
            }
        }
        Ok(())
    }
}

fn listen(proxy: EventLoopProxy<Action>) -> std::io::Result<()> {
    std::thread::Builder::new().name("owner".into()).spawn(move || {
        let mut input = std::io::stdin().lock();
        let mut line = String::new();
        loop {
            line.clear();
            if !matches!(input.by_ref().take(16).read_line(&mut line), Ok(1..)) {
                // Close on an explicit stop, a broken pipe or loss of the owner.
                let _ = proxy.send_event(Action::Exit);
                return;
            }
            let action = match line.as_str() {
                "focus\n" => Action::Focus,
                "writing-on\n" => Action::Writing(editor::Event::Enable(true)),
                "writing-off\n" => Action::Writing(editor::Event::Enable(false)),
                "theme:light\n" => Action::Theme("light"),
                "theme:dark\n" => Action::Theme("dark"),
                "theme:contrast\n" => Action::Theme("contrast"),
                "theme:system\n" => Action::Theme("system"),
                _ => Action::Exit,
            };
            if proxy.send_event(action).is_err() {
                return;
            }
        }
    })?;
    Ok(())
}

/// Gives the toolbar a key that the window received. Keys that lead to one of
/// its fields take the keyboard along, so the next words arrive there.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn press(toolbar: &WebView, tabs: &Tabs<WebView>, key: &str, shift: bool) {
    let finds = tabs.library_open || tabs.resources || tabs.readers.active().project.is_some();
    if matches!(key, "l" | "t" | "p" | "h" | "a") || key == "f" && finds {
        let _ = toolbar.focus();
    }
    let _ = toolbar.evaluate_script(&format!("window.pressKey?.({},{shift})", serde_json::json!(key)));
}

pub fn run(root: Option<std::path::PathBuf>) -> Result<()> {
    let mut events = EventLoopBuilder::<Action>::with_user_event().build();
    let host = Host::new(
        WindowBuilder::new()
            .with_title("QuireHut Browser")
            .with_inner_size(LogicalSize::new(1024, 700))
            .with_min_inner_size(LogicalSize::new(560, 400))
            .build(&events)?,
    )?;
    let toolbar = host.view(Document::Toolbar, Some(events.create_proxy()))?;
    #[cfg(target_os = "macos")]
    let _menu = menu::install(events.create_proxy())?;
    #[cfg(target_os = "macos")]
    let mut _quit = None;
    let mut tabs = Tabs::default();
    tabs.load_resources(root.as_deref());
    let mut site_prefs = site_prefs::SitePrefs::new(root.clone());
    let mut session_store = session::SessionStore::new(root.clone(), tabs.reopens());
    let mut studio_notice: Option<&'static str> = None;
    let mut library = library::Library::new(root);
    let mut theme = "system";
    host.layout(&toolbar, &tabs)?;
    listen(events.create_proxy())?;
    let mut started = false;
    let mut pending: Option<Action> = None;
    let proxy = events.create_proxy();
    let mut nav = Navigation::default();
    let mut editor = editor::Editor::default();
    // Return so that the views are dropped before the host and its profile directory.
    events.run_return(|event, _, flow| {
        *flow = tabs.resource_flow();
        // A parent shutdown must always end the helper. Normal window close,
        // reload and tab close go through one trusted, cancellable draft prompt.
        let action = match event {
            Event::NewEvents(tao::event::StartCause::ResumeTimeReached { .. }) => Action::ResourceTick,
            // A click in the other pane of a split makes that pane current.
            #[cfg(target_os = "linux")]
            Event::UserEvent(Action::Pane(id)) => {
                if tabs.selected != Some(Page::Web)
                    || !tabs.readers.split_tab().is_some_and(|t| t.id == id)
                    || tabs.dialog
                    || tabs.library_open
                    || tabs.resources
                {
                    return;
                }
                Action::Reader(readers::Command::Tab("select-tab", id))
            }
            #[cfg(target_os = "linux")]
            Event::UserEvent(Action::Shortcut(id, key, shift)) => {
                if tabs.selected == Some(Page::Web)
                    && tabs.readers.active().id == id
                    && !tabs.dialog
                    && !tabs.library_open
                    && !tabs.resources
                {
                    let key = if key == '\t' {
                        "Tab".to_string()
                    } else {
                        key.to_string()
                    };
                    press(&toolbar, &tabs, &key, shift);
                }
                return;
            }
            #[cfg(target_os = "macos")]
            Event::UserEvent(Action::Menu("q", _)) if started => Action::Exit,
            #[cfg(target_os = "macos")]
            Event::UserEvent(Action::Menu("q", _)) => {
                *flow = ControlFlow::Exit;
                return;
            }
            #[cfg(target_os = "macos")]
            Event::UserEvent(Action::Menu(key, shift)) => {
                if !tabs.dialog {
                    press(&toolbar, &tabs, key, shift);
                }
                return;
            }
            #[cfg(feature = "project-preview")]
            Event::UserEvent(Action::Matches(id, count)) => {
                if tabs.selected == Some(Page::Web)
                    && tabs.readers.active().id == id
                    && !tabs.dialog
                    && !tabs.library_open
                    && !tabs.resources
                {
                    let result = serde_json::json!({"id":id.to_string(),"count":count});
                    let _ = toolbar.evaluate_script(&format!("window.findResult?.({result})"));
                }
                return;
            }
            #[cfg(feature = "project-preview")]
            Event::UserEvent(Action::Find(cmd)) => {
                if tabs.selected == Some(Page::Web) && !tabs.dialog && !tabs.library_open && !tabs.resources {
                    if let Some(project) = &tabs.readers.active().project {
                        project.find(&cmd);
                    }
                }
                return;
            }
            #[cfg(feature = "project-preview")]
            Event::UserEvent(Action::DownloadChanged(id) | Action::Transfer(id, _)) => {
                let Some(tab) = tabs.readers.slots.iter().find(|t| t.id == id) else { return };
                let Some(project) = tab.project.as_ref() else {
                    return;
                };
                let current = tabs.readers.active();
                let hidden = (current.private || tab.private) && !(tabs.in_reader() && id == current.id);
                if let Event::UserEvent(Action::Transfer(_, cancel)) = event {
                    if !hidden && !tabs.dialog && (tabs.resources || current.id == id) {
                        if cancel {
                            project.cancel_download(id);
                        } else {
                            project.dismiss_download(id);
                        }
                    }
                } else {
                    project.acknowledge_download();
                    if !hidden {
                        let update = serde_json::json!({"id":id.to_string(),"download":project.download()});
                        let _ = toolbar.evaluate_script(&format!("window.downloadChanged?.({update})"));
                    }
                }
                return;
            }
            #[cfg(feature = "project-preview")]
            Event::UserEvent(Action::PageChanged(id)) => {
                let Some(t) = tabs.readers.slots.iter().find(|t| t.id == id) else {
                    return;
                };
                let Some(project) = &t.project else { return };
                let status = project.status();
                let redirected = project.take_origin_change() && project.live();
                let visible = !t.private || (tabs.in_reader() && tabs.readers.active().id == id);
                if project.changed() && !t.private && !status.failed {
                    if let Some(url) = &status.url {
                        library.visit(url);
                    }
                }
                if editor.source.is_some()
                    && id == tabs.readers.active().id
                    && (status.failed || status.loading || status.url != editor.source)
                {
                    project.finish_site_selection(0, None, proxy.clone());
                    editor.reset(&toolbar);
                    tabs.reveal();
                    let _ = host.layout(&toolbar, &tabs);
                }
                if tabs.selected != Some(Page::Web)
                    || tabs.readers.active().id != id
                    || tabs.dialog
                    || tabs.library_open
                    || tabs.resources
                {
                    if redirected && visible {
                        let origin = status.url.as_ref().map(|url| url.origin().ascii_serialization());
                        let update = serde_json::json!({"id":id.to_string(),"origin":origin});
                        let _ = toolbar.evaluate_script(&format!("window.updateOrigin?.({update})"));
                    }
                    return;
                }
                let update = serde_json::json!({"id":id.to_string(),"nav":nav.snapshot(&tabs),"saved": !tabs.private() && library.saved(status.url.as_ref()),"sitePrefs":site_prefs.snapshot_for(status.url.as_ref(), tabs.private())});
                let _ = toolbar.evaluate_script(&format!("window.updatePage?.({update})"));
                return;
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } if started => Action::Exit,
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            }
            | Event::UserEvent(Action::Exit) => {
                *flow = ControlFlow::Exit;
                return;
            }
            Event::WindowEvent {
                event: WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. },
                ..
            } => {
                let _ = host.layout(&toolbar, &tabs);
                return;
            }
            // The toolbar reports its own height after drawing. Drawing it again
            // here would clear the notice that made it grow.
            Event::UserEvent(Action::ChromeHeight(height)) => {
                host.chrome.set(height);
                let _ = host.layout(&toolbar, &tabs);
                return;
            }
            Event::UserEvent(Action::Edited(role, dirty)) => {
                if tabs.view(role).is_some() {
                    tabs.dirty[role as usize] = dirty;
                }
                return;
            }
            Event::UserEvent(Action::KeepDraft) => {
                pending = None;
                tabs.dialog = false;
                *flow = tabs.resource_flow();
                let _ = host.layout(&toolbar, &tabs);
                return;
            }
            Event::UserEvent(action) => action,
            _ => return,
        };
        let action = if matches!(action, Action::DiscardDraft) {
            let Some(confirmed) = pending.take() else { return };
            tabs.dialog = false;
            if matches!(confirmed, Action::Exit) {
                *flow = ControlFlow::Exit;
                return;
            }
            confirmed
        } else {
            if tabs.dialog
                && !matches!(
                    action,
                    Action::Writing(editor::Event::Enable(_) | editor::Event::Loaded(_) | editor::Event::Result(..))
                        | Action::Navigate(Request::Finished(..))
                        | Action::Memory(_)
                )
            {
                return;
            }
            if let Some(mode) = tabs.prompt(&action) {
                let session = match &action {
                    Action::Reader(readers::Command::Tab("reset-tab", id)) => {
                        let Some(tab) = tabs.readers.slots.iter().find(|t| t.id == *id) else { return };
                        let Some(project) = &tab.project else { return };
                        format!("Session {id} · {}", project.origin())
                    }
                    _ => String::new(),
                };
                tabs.dialog = true;
                if host.layout(&toolbar, &tabs).is_err()
                    || toolbar
                        .evaluate_script(&format!("window.checkDraft('{mode}', {})", serde_json::json!(session)))
                        .is_err()
                {
                    tabs.dialog = false;
                    let _ = host.layout(&toolbar, &tabs);
                } else {
                    pending = Some(action);
                }
                return;
            }
            // Only a matching confirmation may reach the destructive handler.
            if matches!(action, Action::Reader(readers::Command::Tab("reset-tab", _))) {
                return;
            }
            action
        };
        #[cfg(feature = "project-preview")]
        if matches!(&action, Action::Navigate(Request::Link(..))) && editor.target.is_some() {
            return;
        }
        if matches!(&action,Action::Navigate(req) if nav.stale(req,&tabs)) {
            return;
        }
        let mut failed = false;
        let resource_update = matches!(action, Action::ResourceTick | Action::Memory(_));
        let ready = matches!(action, Action::Ready);
        let restore_focus = matches!(action, Action::Writing(editor::Event::Finish(_)));
        #[cfg(feature = "project-preview")]
        let restore_focus = restore_focus || matches!(action, Action::Writing(editor::Event::Applied(_, true)))
            || (matches!(action, Action::Navigate(Request::Cancel)) && nav.link_review());
        #[cfg(feature = "project-preview")]
        let focus_review = matches!(action, Action::Navigate(Request::Link(..)));
        #[cfg(feature = "project-preview")]
        if editor.source.is_some()
            && (matches!(action, Action::Writing(editor::Event::Enable(false)))
                || (!resource_update && !matches!(action, Action::Writing(_) | Action::Focus | Action::Ready | Action::Theme(_))))
        {
            if let Some(project) = &tabs.readers.active().project {
                project.finish_site_selection(0, None, proxy.clone());
            }
        }
        if !resource_update && !matches!(action, Action::Writing(_) | Action::Focus | Action::Ready | Action::Theme(_)) {
            editor.reset(&toolbar);
        }
        let interrupts = match &action {
            Action::Reader(readers::Command::Tab(op, id)) => {
                matches!(*op, "select-tab" | "duplicate-tab")
                    || (matches!(*op, "close-tab" | "reset-tab") && tabs.in_reader() && tabs.readers.active().id == *id)
            }
            Action::Close(p) => tabs.selected == Some(*p),
            Action::Reader(readers::Command::Resources(_) | readers::Command::Label(..)) => false,
            Action::Reader(_) | Action::Open(_) | Action::Resources | Action::Reload => true,
            _ => false,
        };
        if interrupts {
            if nav.reviewing() && tabs.selected.is_none() && !tabs.resources && !tabs.library_open {
                tabs.reveal();
            }
            nav.cancel();
        }
        match action {
            Action::ResourceTick => {}
            Action::Memory(value) => tabs.accept_memory(value),
            #[cfg(feature = "project-preview")]
            Action::DownloadChanged(_)
            | Action::Transfer(..)
            | Action::PageChanged(_)
            | Action::Matches(..)
            | Action::Find(_) => return,
            #[cfg(target_os = "linux")]
            Action::Shortcut(..) | Action::Pane(_) => return,
            #[cfg(target_os = "macos")]
            Action::Menu(..) => return,
            Action::Writing(editor::Event::Generate(_))
                if tabs.library_open
                    || (editor.target.is_none() && (tabs.private() || tabs.readers.active().project.is_some())) =>
            {
                return
            }
            Action::Writing(event) => {
                if !editor.handle(event, &mut tabs, &toolbar, &proxy) {
                    return;
                }
            }
            Action::Navigate(req) => {
                let tab = tabs.readers.active().id;
                nav.handle(req, &mut tabs, &mut library, &host, &proxy, |html, id| {
                    host.build(Document::Fixture(Page::Web), Some(proxy.clone()), Some((html, id, tab)))
                });
            }
            Action::Reader(readers::Command::Tab("reset-tab", id)) => tabs.reset_session(id),
            Action::Reader(readers::Command::RestoreSession) => {
                if !tabs.private() {
                    if let Some(url) = session_store
                        .take_previous()
                        .and_then(|saved| tabs.restore_session(saved))
                    {
                        nav.revisit(url, &mut tabs);
                    }
                }
            }
            Action::Reader(readers::Command::DismissSession) => {
                if !tabs.private() {
                    session_store.dismiss();
                }
            }
            Action::Reader(cmd) => {
                let forget = !tabs.private()
                    && matches!(&cmd, readers::Command::Saved(key) if matches!(key.as_str(), "history-off" | "clear-history"));
                nav.controls(cmd, &mut tabs, &mut library);
                if forget {
                    session_store.forget();
                }
                session_store.enable(tabs.reopens());
            }
            Action::Reload if tabs.selected == Some(Page::Web) => nav.reload(&mut tabs),
            Action::Open(p) => {
                failed = tabs
                    .select(p, || host.view(Document::Fixture(p), Some(proxy.clone())))
                    .is_err()
            }
            Action::Close(p) => tabs.close(p),
            #[cfg(target_os = "linux")]
            Action::Reload if matches!(tabs.selected, Some(Page::Admin | Page::Student)) => {
                if let Some(role) = tabs.selected {
                    if let Some(view) = &tabs.views[role as usize] {
                        campus(view, role);
                        tabs.dirty[role as usize] = false;
                    }
                }
            }
            Action::Reload => {
                if let Some(view) = tabs.selected.and_then(|p| tabs.view(p)) {
                    failed = view.reload().is_err();
                    if !failed {
                        if let Some(flag) = tabs.selected.and_then(|p| tabs.dirty.get_mut(p as usize)) {
                            *flag = false;
                        }
                    }
                }
            }
            Action::Resources => {
                tabs.library_open = false;
                tabs.resources = !tabs.resources;
            }
            Action::Protect => tabs.keep_guide = !tabs.keep_guide,
            Action::Unload => tabs.unload(),
            Action::Focus => {
                host.window.set_minimized(false);
                host.window.set_focus();
                return;
            }
            Action::Theme(next_theme) => theme = next_theme,
            Action::AlwaysExternal(host, enabled) => {
                if !tabs.private() {
                    let _ = site_prefs.set_always_external(&host, enabled);
                }
            }
            Action::ForgetDarken(host) => {
                if !tabs.private() {
                    let _ = site_prefs.set_darkened(&host, false);
                }
            }
            Action::ResetSitePrefs(host) => {
                if !tabs.private() {
                    let _ = site_prefs.clear_host(&host);
                }
            }
            Action::ClearSitePrefs => {
                if !tabs.private() {
                    let _ = site_prefs.clear_all();
                }
            }
            Action::ToggleDarken => {
                if !tabs.private() {
                    let active_url = tabs
                        .readers
                        .active()
                        .project
                        .as_ref()
                        .and_then(|p| p.status().url)
                        .or_else(|| tabs.readers.active().url().cloned());
                    if let Some(host) = active_url.as_ref().and_then(site_prefs::normalized_host) {
                        let _ = site_prefs.toggle_darkened(&host);
                    }
                }
            }
            // A private page must not end up in the recovery files of the Studio.
            Action::SendDraft(_) | Action::SendArticle(_, _) if tabs.private() => {}
            action @ (Action::SendDraft(_) | Action::SendArticle(_, _)) => {
                let frame = match action {
                    Action::SendDraft(text) => crate::browser_process::encode_studio_handoff("Browser draft", &text),
                    Action::SendArticle(id, document) if tabs.studio_source() == Some((id, document)) => {
                        let tab = tabs.readers.active();
                        let fallback = tab.url().and_then(|u| u.host_str()).unwrap_or("Reader article");
                        let markdown = tab.markdown.as_deref().unwrap_or_default();
                        crate::browser_process::encode_studio_handoff(&reader::studio_title(markdown, fallback), markdown)
                    }
                    _ => Err("The article changed. Choose Send to Studio again."),
                };
                studio_notice = Some(match frame {
                    Ok(frame) => {
                        use std::io::Write;
                        let mut out = std::io::stdout().lock();
                        if out.write_all(frame.as_bytes()).and_then(|()| out.flush()).is_ok() {
                            "Sent to Markdown Studio."
                        } else {
                            "Could not send to Markdown Studio."
                        }
                    }
                    Err(reason) => reason,
                });
            }
            Action::ChromeHeight(_) | Action::Edited(..) | Action::Ready | Action::Exit | Action::KeepDraft | Action::DiscardDraft => {}
        }
        // The saved choice for a site holds however its review began.
        if let Some(url) = nav.pending_url() {
            let external = !tabs.private() && site_prefs.is_always_external(url);
            nav.remember(external);
        }
        if let Some(project) = &tabs.readers.active().project {
            project.enable_writing(editor.enabled && !tabs.private() && editor.target.is_none() && !tabs.dialog);
        }
        tabs.update_resources(&proxy);
        *flow = tabs.resource_flow();
        if !resource_update && host.layout(&toolbar, &tabs).is_err() {
            *flow = ControlFlow::Exit;
            return;
        }
        // A link gesture originates in another engine view. Focus the
        // trusted controls before asking the user to review its address.
        #[cfg(feature = "project-preview")]
        if focus_review {
            let _ = toolbar.focus();
        }
        host.window.set_title(&tabs.title(nav.local_allowed(&tabs), nav.link_review()));
        let mut snapshot = tabs.snapshot();
        tabs.resource_snapshot(&mut snapshot);
        snapshot["examples"] = cfg!(feature = "browser-fixtures").into();
        snapshot["theme"] = theme.into();
        let active_web_url = if tabs.selected == Some(Page::Web) {
            tabs.readers
                .active()
                .project
                .as_ref()
                .and_then(|p| p.status().url)
                .or_else(|| tabs.readers.active().url().cloned())
        } else {
            nav.pending_url().cloned()
        };
        if tabs.selected == Some(Page::Web) {
            for tab in [Some(tabs.readers.active()), tabs.readers.split_tab()].into_iter().flatten() {
                let allowed = theme != "contrast" && !tab.private;
                if let Some(project) = &tab.project {
                    project.darken(if allowed { site_prefs.darkened_hosts() } else { &[] });
                }
                if let Some(view) = &tab.view {
                    let darken = allowed && tab.url().is_some_and(|u| site_prefs.is_darkened(u));
                    let _ = view.evaluate_script(&format!(
                        "document.documentElement.classList.toggle('qh-darken',{darken})"
                    ));
                }
            }
        }
        if !resource_update && !ready {
            session_store.save(&tabs);
        }
        snapshot["sitePrefs"] = site_prefs.snapshot_for(active_web_url.as_ref(), tabs.private());
        snapshot["session"] = session_store.snapshot(tabs.private());
        snapshot["split"] = tabs.readers.split_tab().map(|t| t.id.to_string()).into();
        snapshot["splitLeft"] = tabs.readers.panes().map(|(left, _)| left.id.to_string()).into();
        snapshot["studioSource"] = tabs.studio_source().map(|(id, document)| format!("{id}:{document}")).into();
        if let Some(note) = studio_notice.take() {
            snapshot["studioNotice"] = note.into();
        }
        if let Some(note) = session_store.take_notice() {
            snapshot["sessionNotice"] = note.into();
        }
        if resource_update {
            let _ = toolbar.evaluate_script(&format!("window.updateResources?.({snapshot})"));
            return;
        }
        if let Some(page) = editor.target {
            // Show the source role and its trusted address behind the review.
            snapshot["active"] = page.name().into();
            snapshot["readers"] = tabs.readers.describe(page == Page::Web).into();
        }
        snapshot["nav"] = nav.snapshot(&tabs);
        if editor.target == Some(Page::Web) {
            snapshot["nav"]["current"] = tabs.readers.active().project.as_ref().map(|p| p.origin()).into();
        }
        let private = tabs.private() && editor.target.is_none();
        snapshot["library"] = if private {
            serde_json::json!({"bookmarks":[],"history":[],"available":false,"saved":false,"recording":false})
        } else {
            let native = tabs.readers.active().project.as_ref().and_then(|p| p.status().url);
            library.snapshot(if tabs.selected == Some(Page::Web) {
                native.as_ref().or_else(|| tabs.readers.active().url())
            } else {
                None
            })
        };
        snapshot["siteSelection"] = (editor.target == Some(Page::Web)).into();
        snapshot["writing"] = (editor.enabled && !private).into();
        snapshot["ollama"] = (editor.enabled && !private).into();
        if toolbar
            .evaluate_script(&format!("render({snapshot}, {failed})"))
            .is_err()
        {
            *flow = ControlFlow::Exit;
        } else if let Some(selection) = editor.selection.take() {
            let _ = toolbar.focus();
            let _ = toolbar.evaluate_script(&format!("window.rewriteSelection({selection})"));
        } else if restore_focus {
            #[cfg(feature = "project-preview")]
            if tabs.selected == Some(Page::Web) {
                if let Some(project) = &tabs.readers.active().project {
                    project.focus_content();
                }
            }
            if let Some(view) = tabs.selected.and_then(|page| tabs.view(page)) {
                let _ = view.focus();
                let _ = view.evaluate_script("document.getElementById('draft')?.focus()");
            }
        } else if !started && ready {
            started = true;
            #[cfg(target_os = "macos")]
            {
                _quit = Some(menu::catch_quit(proxy.clone()));
            }
            println!("ready");
        }
    });
    nav.cancel();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    #[test]
    fn only_the_current_public_reader_revision_can_be_sent_to_studio() {
        let mut tabs = Tabs::default();
        let tab = tabs.readers.active_mut();
        let id = tab.id;
        tab.commit((), 8, tauri::Url::parse("https://example.org/guide").unwrap(), None);
        tab.markdown = Some("Reader text".into());
        tabs.reveal();
        assert_eq!(tabs.studio_source(), Some((id, 8)));
        tabs.readers.active_mut().document += 1;
        assert_ne!(tabs.studio_source(), Some((id, 8)));
        tabs.resources = true;
        assert_eq!(tabs.studio_source(), None);
        tabs.resources = false;
        tabs.readers.active_mut().private = true;
        assert_eq!(tabs.studio_source(), None);
        tabs.selected = Some(Page::Guide);
        assert_eq!(tabs.studio_source(), None);
    }

    #[test]
    fn closing_or_reloading_checks_the_right_draft() {
        let mut tabs = Tabs::default();
        tabs.select(Page::Admin, || Ok(())).unwrap();
        tabs.dirty[0] = true;
        assert_eq!(tabs.prompt(&Action::Reload), Some("reload"));
        tabs.select(Page::Student, || Ok(())).unwrap();
        assert_eq!(tabs.prompt(&Action::Reload), None);
        assert_eq!(tabs.prompt(&Action::Close(Page::Student)), None);
        assert_eq!(tabs.prompt(&Action::Close(Page::Admin)), Some("tab"));
        assert_eq!(tabs.prompt(&Action::Exit), Some("all"));
        tabs.close(Page::Admin);
        assert_eq!(tabs.prompt(&Action::Exit), Some("window"));
    }

    #[test]
    fn only_a_background_guide_can_be_released_and_its_view_is_recreated_on_demand() {
        let mut tabs = Tabs::default();
        for p in [Page::Admin, Page::Student, Page::Guide] {
            tabs.select(p, || Ok(Rc::new(p))).unwrap();
        }
        let guide = Rc::downgrade(tabs.views[2].as_ref().unwrap());
        tabs.resources = true;
        tabs.unload();
        assert!(guide.upgrade().is_some());
        tabs.select(Page::Student, || panic!("existing view")).unwrap();
        tabs.unload();
        assert!(guide.upgrade().is_some());
        tabs.keep_guide = true;
        tabs.resources = true;
        tabs.unload();
        assert!(guide.upgrade().is_some());
        tabs.keep_guide = false;
        tabs.unload();
        assert!(guide.upgrade().is_none());
        assert_eq!(tabs.snapshot()["loaded"], serde_json::json!(["Admin", "Student"]));
        assert!(tabs.unloaded);
        assert_eq!(
            tabs.title(false, false),
            "QuireHut Browser · Resources · 2 loaded · 1 unloaded"
        );
        assert!(tabs.select(Page::Guide, || Err("engine unavailable".into())).is_err());
        assert!(tabs.unloaded);
        assert_eq!(tabs.selected, Some(Page::Student));
        tabs.select(Page::Guide, || Ok(Rc::new(Page::Guide))).unwrap();
        assert!(!tabs.unloaded);
        assert!(!tabs.resources);
        tabs.close(Page::Guide);
        assert_eq!(tabs.selected, None);
        assert!(!tabs.can_unload());
    }

    #[test]
    fn pages_and_controls_cannot_be_substituted_or_fetch_arbitrary_addresses() {
        let doc = Document::Fixture(Page::Admin);
        let path = doc.uri();
        assert_eq!(Document::Fixture(Page::Student).uri(), path);
        for url in [
            "https://example.org",
            "http://127.0.0.1:8080/",
            "ipc://localhost/call",
            "tauri://localhost",
            "qhfixture://localhost/app?x",
            "qhfixture://localhost/app/other",
            "qhfixture://localhost@elsewhere/app",
            Document::Toolbar.uri(),
        ] {
            assert!(!doc.permits(url));
            let forbidden = http::Request::get(url).body(vec![]).unwrap();
            assert_eq!(doc.serve(&forbidden).status(), http::StatusCode::FORBIDDEN);
        }
        // File URLs lack an HTTP authority, and fragments disappear before a
        // request is formed. They must be refused at the navigation boundary.
        for url in ["file:///tmp/test", "qhfixture://localhost/app#x"] {
            assert!(!doc.permits(url));
        }
        let post = http::Request::post(path).body(vec![]).unwrap();
        assert_eq!(doc.serve(&post).status(), http::StatusCode::FORBIDDEN);
        let request = http::Request::get(path).body(vec![]).unwrap();
        let response = doc.serve(&request);
        assert!(response.status().is_success());
        assert!(response.headers()[http::header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap()
            .contains("connect-src 'none'"));
        assert!(!Document::Toolbar.permits(path));

        let page = http::Request::get(ARTICLE).body(vec![]).unwrap();
        let response = article("<p>Text</p>", &page);
        assert_eq!(&response.body()[..], b"<p>Text</p>");
        assert!(response.headers()[http::header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap()
            .starts_with("default-src 'none'; style-src"));
        assert!(local(ARTICLE, ARTICLE));
        for url in [
            "about:blank",
            "data:text/html,x",
            "qharticle://localhost/other",
            Document::Toolbar.uri(),
        ] {
            assert!(!local(ARTICLE, url));
        }
        let other = http::Request::get("qharticle://localhost/other").body(vec![]).unwrap();
        assert_eq!(article("", &other).status(), http::StatusCode::FORBIDDEN);
        #[cfg(windows)]
        assert!(local(ARTICLE, "http://qharticle.localhost/page"));
        assert!(!String::from_utf8_lossy(response.body()).contains("ipc"));
        for invalid in ["exit", "open", "focus", "Admin\n", "Admin 2", path, "launch", "file"] {
            assert!(command(invalid).is_none());
        }
    }
}

#[cfg(test)]
mod slice3_command_tests {
    use super::*;

    #[test]
    fn parses_slice3_ipc_commands() {
        assert!(matches!(
            command("always-external-on:accounts.google.com"),
            Some(Action::AlwaysExternal(h, true)) if h == "accounts.google.com"
        ));
        assert!(matches!(
            command("always-external-off:accounts.google.com"),
            Some(Action::AlwaysExternal(h, false)) if h == "accounts.google.com"
        ));
        assert!(matches!(
            command("forget-external:mail.google.com"),
            Some(Action::AlwaysExternal(h, false)) if h == "mail.google.com"
        ));
        assert!(matches!(command("toggle-darken"), Some(Action::ToggleDarken)));
        assert!(command("send-studio").is_none());
        assert!(command("send-studio:7:stale").is_none());
        assert!(matches!(command("send-studio:7:19"), Some(Action::SendArticle(7, 19))));
        assert!(matches!(
            command("send-draft-studio:hello world"),
            Some(Action::SendDraft(t)) if t == "hello world"
        ));
        assert!(matches!(command("chrome-height:168"), Some(Action::ChromeHeight(168))));
        assert!(matches!(command("chrome-height:20"), Some(Action::ChromeHeight(112))));
        assert!(matches!(command("chrome-height:9999"), Some(Action::ChromeHeight(480))));
        for bad in [
            "chrome-height:",
            "chrome-height:-1",
            "chrome-height:12.5",
            "chrome-height:12345",
            "chrome-height:1e3",
        ] {
            assert!(command(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn toolbar_grows_for_chrome_below_the_header_while_a_page_is_open() {
        // Handoff inactive: the fixed header height.
        assert_eq!(chrome_geometry(700, true, BAR), (112, 112, 588));
        // Handoff bar active: toolbar grows and the page moves down by the same amount.
        assert_eq!(chrome_geometry(700, true, 172), (172, 172, 528));
        // Resize keeps the expanded toolbar and shrinks the page.
        assert_eq!(chrome_geometry(400, true, 172), (172, 172, 228));
        // No page open: the toolbar fills the window.
        assert_eq!(chrome_geometry(700, false, 172), (700, 172, 528));
        // Never smaller than the header, never taller than the window.
        assert_eq!(chrome_geometry(700, true, 40), (112, 112, 588));
        assert_eq!(chrome_geometry(150, true, 172), (150, 150, 1));
        // Linux header request: with the real window height the toolbar expands above `BAR`.
        assert_eq!(chrome_geometry(800, true, 172), (172, 172, 628));
        assert_eq!(chrome_geometry(800, true, MAX_CHROME), (480, 480, 320));
        // Passing `BAR` as the window height would clamp the expansion back to `BAR`.
        assert_eq!(chrome_geometry(BAR, true, 172).0, BAR);
        // An unknown window height falls back to the largest chrome, not `BAR`.
        assert_eq!(chrome_geometry(MAX_CHROME, true, 172).0, 172);
    }

    #[test]
    fn split_geometry_divides_width_without_overlap_below_dynamic_toolbar() {
        let (left, right) = split_geometry(1024, 700, 112);
        assert_eq!(left, (0, 112, 511, 588));
        assert_eq!(right, (512, 112, 512, 588));
        assert!(left.0 + left.2 < right.0);
        assert_eq!(right.0 + right.2, 1024);

        // Odd width and expanded toolbar (handoff/split bar active).
        let (l2, r2) = split_geometry(1025, 700, 180);
        assert_eq!(l2, (0, 180, 512, 520));
        assert_eq!(r2, (513, 180, 512, 520));
        assert_eq!(r2.0 + r2.2, 1025);

        // Toolbar clamped to MAX_CHROME.
        let (l3, r3) = split_geometry(800, 700, 999);
        assert_eq!(l3.1, MAX_CHROME);
        assert_eq!(r3.1, MAX_CHROME);
        assert_eq!(l3.3, 700 - MAX_CHROME);

        // Narrowest degenerate window still produces non-overlapping >= 1px panes.
        let (l4, r4) = split_geometry(2, 120, 112);
        assert_eq!(l4, (0, 112, 1, 8));
        assert_eq!(r4, (1, 112, 1, 8));
    }

    #[test]
    fn parses_slice4_ipc_commands() {
        assert!(matches!(
            command("suspend-tab:4"),
            Some(Action::Reader(readers::Command::Tab("suspend-tab", 4)))
        ));
        assert!(matches!(
            command("wake-tab:4"),
            Some(Action::Reader(readers::Command::Tab("wake-tab", 4)))
        ));
        assert!(matches!(
            command("split-toggle"),
            Some(Action::Reader(readers::Command::SplitToggle))
        ));
        assert!(matches!(
            command("split-swap"),
            Some(Action::Reader(readers::Command::SplitSwap))
        ));
        assert!(matches!(
            command("split-close"),
            Some(Action::Reader(readers::Command::SplitClose))
        ));
        assert!(matches!(
            command("split-tab:2"),
            Some(Action::Reader(readers::Command::Tab("split-tab", 2)))
        ));
        assert!(matches!(
            command("restore-session"),
            Some(Action::Reader(readers::Command::RestoreSession))
        ));
        assert!(matches!(
            command("dismiss-session"),
            Some(Action::Reader(readers::Command::DismissSession))
        ));
        assert!(matches!(
            command("idle:10"),
            Some(Action::Reader(readers::Command::Resources(
                resources::Setting::IdleMinutes(10)
            )))
        ));
        assert!(
            matches!(command("forget-darken:docs.example.org"), Some(Action::ForgetDarken(h)) if h == "docs.example.org")
        );
        assert!(
            matches!(command("reset-site-prefs:docs.example.org"), Some(Action::ResetSitePrefs(h)) if h == "docs.example.org")
        );
        assert!(matches!(command("clear-site-prefs"), Some(Action::ClearSitePrefs)));
    }
}
