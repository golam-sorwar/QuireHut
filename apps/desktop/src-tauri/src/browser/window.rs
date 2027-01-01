//! Native webview construction, local document protocols and pane layout.
#[cfg(target_os = "linux")]
use super::readers;
use super::{actions::command, editor, tabs::PAGES, Action, Page, Result, Tabs};
#[cfg(feature = "project-preview")]
use super::{
    profile_id::{spell, Id},
    project::{Membership, Shared},
};
use std::borrow::Cow;
#[cfg(not(target_os = "linux"))]
use tao::dpi::LogicalSize;
use tao::{event_loop::EventLoopProxy, window::Window};
use wry::{http, NewWindowResponse, PermissionResponse, WebView, WebViewBuilder};

pub(super) const BAR: u32 = 82;
/// Whether the toolbar can lie over a page, so that the page stays in view under a menu.
/// Child windows on Windows cannot show what is below them.
pub(super) const OVER_PAGE: bool = cfg!(any(target_os = "linux", target_os = "macos"));

/// The menu or dialog of the toolbar that lies over a page, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Panel {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    /// Everything around a dialog is dimmed.
    pub dialog: bool,
}
/// Upper bound for toolbar chrome reported by the trusted controls.
pub(super) const MAX_CHROME: u32 = 480;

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

#[derive(Clone, Copy)]
pub(super) enum Document {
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
                include_str!("controls/page.html")
                    .replace("<!--STYLE-->\n", include_str!("controls/style.css"))
                    .replace(
                        "<!--SCRIPT-->\n",
                        concat!(
                            include_str!("controls/base.js"),
                            include_str!("controls/tabs.js"),
                            include_str!("controls/address.js"),
                            include_str!("controls/menus.js"),
                            include_str!("controls/panels.js"),
                            include_str!("controls/questions.js"),
                            include_str!("controls/start.js"),
                            include_str!("controls/main.js"),
                        ),
                    )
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
pub(super) fn campus(view: &WebView, role: Page) {
    use webkit2gtk::WebViewExt;
    use wry::WebViewExtUnix;
    view.webview().load_html(
        &FIXTURE.replace("@ROLE@", role.name()),
        Some("https://campus.invalid/app"),
    );
}

pub(super) struct Host {
    pub window: Window,
    #[cfg(target_os = "linux")]
    header: gtk::Box,
    /// Keeps the page below the toolbar, which lies over both.
    #[cfg(target_os = "linux")]
    spacer: gtk::Box,
    #[cfg(target_os = "linux")]
    pub fullscreen: std::cell::Cell<Option<u64>>,
    /// The part of the toolbar that is drawn over a page: its height, and the open menu or dialog.
    #[cfg(target_os = "linux")]
    cut: std::rc::Rc<std::cell::Cell<Option<(u32, Panel)>>>,
    #[cfg(target_os = "linux")]
    pub body: gtk::Box,
    #[cfg(windows)]
    profiles: tempfile::TempDir,
    /// Height the trusted toolbar needs, reported by the controls.
    pub chrome: std::cell::Cell<u32>,
    pub overlay: std::cell::Cell<bool>,
    /// Where the menu or dialog of the overlay is.
    pub panel: std::cell::Cell<Option<Panel>>,
    #[cfg(feature = "project-preview")]
    members: std::cell::RefCell<super::profiles::Profiles>,
    /// Where the engines keep the data of kept profiles.
    #[cfg(feature = "project-preview")]
    pub data: std::path::PathBuf,
}

impl Host {
    pub fn new(window: Window, root: Option<&std::path::Path>) -> Result<Self> {
        #[cfg(not(feature = "project-preview"))]
        let _ = root;
        #[cfg(feature = "project-preview")]
        let members = std::cell::RefCell::new(super::profiles::Profiles::new(root.map(Into::into)));
        #[cfg(feature = "project-preview")]
        let data = root.map(|root| root.join("profiles")).unwrap_or_default();
        #[cfg(all(any(target_os = "macos", windows), feature = "project-preview"))]
        super::backend::prepare(&data);
        #[cfg(target_os = "linux")]
        {
            use gtk::prelude::*;
            use tao::platform::unix::WindowExtUnix;
            let root = window.default_vbox().ok_or("Missing window container")?;
            let header = gtk::Box::new(gtk::Orientation::Vertical, 0);
            let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
            let spacer = gtk::Box::new(gtk::Orientation::Vertical, 0);
            let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
            column.pack_start(&spacer, false, false, 0);
            column.pack_start(&body, true, true, 0);
            let layers = gtk::Overlay::new();
            layers.add(&column);
            layers.add_overlay(&header);
            let cut = std::rc::Rc::new(std::cell::Cell::new(None));
            let part = cut.clone();
            header.connect_draw(move |header, paper| {
                let Some((bar, panel)) = part.get() else {
                    return gtk::glib::Propagation::Proceed;
                };
                cut_out(paper, f64::from(header.allocated_width()), f64::from(bar), panel);
                // GTK forgets the cut after this handler, so the toolbar is drawn here.
                for view in header.children() {
                    header.propagate_draw(&view, paper);
                }
                gtk::glib::Propagation::Stop
            });
            root.pack_start(&layers, true, true, 0);
            for part in [
                layers.upcast_ref::<gtk::Widget>(),
                column.upcast_ref(),
                spacer.upcast_ref(),
                header.upcast_ref(),
            ] {
                part.show();
            }
            Ok(Self {
                window,
                header,
                spacer,
                fullscreen: std::cell::Cell::default(),
                cut,
                body,
                chrome: std::cell::Cell::new(BAR),
                overlay: std::cell::Cell::new(false),
                panel: std::cell::Cell::default(),
                #[cfg(feature = "project-preview")]
                members,
                #[cfg(feature = "project-preview")]
                data,
            })
        }
        #[cfg(not(target_os = "linux"))]
        Ok(Self {
            chrome: std::cell::Cell::new(BAR),
            overlay: std::cell::Cell::new(false),
            panel: std::cell::Cell::default(),
            #[cfg(feature = "project-preview")]
            members,
            #[cfg(feature = "project-preview")]
            data,
            window,
            #[cfg(windows)]
            profiles: tempfile::tempdir()?,
        })
    }

    /// The session that a website needs. Tabs of one profile, and all private tabs, share it.
    #[cfg(feature = "project-preview")]
    pub fn join(&self, member: Membership) -> std::result::Result<Shared, &'static str> {
        let mut members = self.members.borrow_mut();
        match member {
            Membership::Private(Some(session)) => Ok(session),
            Membership::Private(None) => members.enter_private(),
            Membership::Kept(id) => match id.or(members.list().first().map(|entry| entry.id)) {
                Some(id) => members.enter(web_engine::Profile::Kept(id)),
                None => Err(members.problem().unwrap_or_default()),
            },
        }
    }

    #[cfg(feature = "project-preview")]
    pub fn add_profile(&self, name: &str, colour: super::profiles::Colour) -> std::result::Result<Id, &'static str> {
        self.members.borrow_mut().add(name, colour)
    }

    #[cfg(feature = "project-preview")]
    pub fn site_data(&self, id: Id, host: String, done: Box<dyn FnOnce(Option<String>)>) {
        let session = self.members.borrow_mut().enter(web_engine::Profile::Kept(id));
        match session {
            Ok(session) => super::backend::active().site_data(session, &self.data, host, done),
            Err(_) => done(None),
        }
    }

    /// Erases what websites kept in a profile. `done` comes later.
    #[cfg(feature = "project-preview")]
    pub fn erase_profile(&self, id: Id, scope: web_engine::Erase, done: Box<dyn FnOnce(bool)>) {
        let session = self.members.borrow_mut().enter(web_engine::Profile::Kept(id));
        match session {
            Ok(session) => super::backend::active().erase(session, &self.data, scope, done),
            Err(_) => done(false),
        }
    }

    /// Whether this is the profile of tabs that name none.
    #[cfg(feature = "project-preview")]
    pub fn first_profile(&self, id: Id) -> bool {
        self.profile_id(None) == Some(id)
    }

    #[cfg(feature = "project-preview")]
    pub fn profile_id(&self, current: Option<Id>) -> Option<Id> {
        current.or_else(|| self.members.borrow().list().first().map(|entry| entry.id))
    }

    #[cfg(feature = "project-preview")]
    pub fn keep_profiles(&self) -> std::result::Result<(), &'static str> {
        self.members.borrow_mut().keep_ids()
    }

    /// Every profile, and the one that a new tab gets.
    #[cfg(feature = "project-preview")]
    pub fn describe_profiles(&self, current: Option<Id>, snapshot: &mut serde_json::Value) {
        let members = self.members.borrow();
        let list = members.list();
        snapshot["profiles"] = serde_json::json!(list);
        snapshot["profile"] = current.or(list.first().map(|entry| entry.id)).map(spell).into();
        if let Some(problem) = members.problem() {
            snapshot["profileNotice"] = problem.into();
        }
    }

    pub fn view(&self, document: Document, proxy: Option<EventLoopProxy<Action>>) -> Result<WebView> {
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
        // WebKitGTK loses parts of a transparent view when it draws only what changed. Linux cuts the toolbar out instead.
        if cfg!(target_os = "macos") && matches!(document, Document::Toolbar) {
            builder = builder.with_transparent(true);
        }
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
        #[cfg(target_os = "linux")]
        {
            use wry::WebViewBuilderExtUnix;
            Ok(builder.build_gtk(match document {
                Document::Toolbar => &self.header,
                Document::Fixture(_) => &self.body,
            })?)
        }
        #[cfg(not(target_os = "linux"))]
        Ok(builder.build_as_child(&self.window)?)
    }

    pub fn layout(&self, toolbar: &WebView, tabs: &Tabs<WebView>) -> Result<()> {
        // A menu or a question of the toolbar takes the whole window.
        let covered = tabs.dialog || self.overlay.get();
        let current = tabs
            .selected
            .filter(|_| !tabs.resources && !tabs.library_open && (OVER_PAGE || !covered));
        let foreground = tabs.readers.active().id;
        let secondary = tabs.readers.split_tab().map(|t| t.id);
        #[cfg(target_os = "linux")]
        let secondary = {
            use gtk::prelude::WidgetExt;
            let video = self.fullscreen.get() == Some(foreground) && current == Some(Page::Web) && !covered;
            if !video {
                self.fullscreen.set(None);
            }
            self.header.set_visible(!video);
            self.spacer.set_visible(!video);
            secondary.filter(|_| !video)
        };
        let split_active = current == Some(Page::Web) && secondary.is_some();
        for tab in &tabs.readers.slots {
            let show_tab = current == Some(Page::Web) && (tab.id == foreground || Some(tab.id) == secondary);
            if let Some(project) = &tab.project {
                project.show(show_tab);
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
            // Use the real window height so the toolbar can grow past `BAR`; an unknown
            // (zero) height falls back to the largest chrome instead of clamping to `BAR`.
            let height = self
                .window
                .inner_size()
                .to_logical::<u32>(self.window.scale_factor())
                .height;
            let window_height = if height == 0 { MAX_CHROME } else { height.max(BAR) };
            let (toolbar_height, _, _) = chrome_geometry(window_height, current.is_some(), self.chrome.get());
            // GTK treats a request as a minimum, so a toolbar that fills the window asks for nothing.
            let full = current.is_none() || covered;
            self.header
                .set_valign(if full { gtk::Align::Fill } else { gtk::Align::Start });
            self.header
                .set_height_request(if full { -1 } else { toolbar_height as i32 });
            self.spacer.set_height_request(toolbar_height as i32);
            let panel = self
                .panel
                .get()
                .filter(|_| covered && !tabs.dialog && current.is_some());
            self.cut.set(panel.map(|panel| (toolbar_height, panel)));
            self.header.queue_draw();
            self.body.set_orientation(if split_active {
                gtk::Orientation::Horizontal
            } else {
                gtk::Orientation::Vertical
            });
            self.body.set_homogeneous(split_active);
            if split_active {
                let place = |tab: &readers::Tab, pos: i32| {
                    if let Some(project) = &tab.project {
                        project.reorder_in(&self.body, pos);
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
            let full = if covered { size.height.max(1) } else { toolbar_height };
            toolbar.set_bounds(bounds(0, full))?;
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

/// Leaves only the bar and the open menu or dialog of the toolbar, so that the page shows around them.
#[cfg(target_os = "linux")]
fn cut_out(paper: &gtk::cairo::Context, width: f64, bar: f64, panel: Panel) {
    use std::f64::consts::{FRAC_PI_2, PI};
    let Panel {
        x,
        y,
        width: wide,
        height: tall,
        dialog,
    } = panel;
    let (x, y, wide, tall) = (f64::from(x), f64::from(y), f64::from(wide), f64::from(tall));
    if dialog {
        paper.set_source_rgba(0.0, 0.0, 0.0, 0.35);
        let _ = paper.paint();
    }
    // The corners of `.popup` and of the dialogs in the style sheet.
    let round = match (dialog, x) {
        // The settings fill the window.
        (true, 0.0) => 0.0,
        (true, _) => 16.0,
        (false, _) => 13.0,
    };
    paper.new_path();
    paper.rectangle(0.0, 0.0, width, bar);
    paper.new_sub_path();
    for (x, y, turn) in [
        (x + wide - round, y + round, -FRAC_PI_2),
        (x + wide - round, y + tall - round, 0.0),
        (x + round, y + tall - round, FRAC_PI_2),
        (x + round, y + round, PI),
    ] {
        paper.arc(x, y, round, turn, turn + FRAC_PI_2);
    }
    paper.close_path();
    paper.clip();
}

/// Gives the toolbar a key that the window received. Keys that lead to one of
/// its fields take the keyboard along, so the next words arrive there.
#[cfg(any(target_os = "macos", feature = "project-preview"))]
pub(super) fn press(toolbar: &WebView, tabs: &Tabs<WebView>, key: &str, shift: bool) {
    let finds = tabs.library_open || tabs.resources || tabs.readers.active().project.is_some();
    let fields = matches!(key, "F6" | "l" | "t" | "n" | "h" | "y" | "a" | "j") || key == "p" && shift;
    if fields || key == "f" && finds {
        let _ = toolbar.focus();
    }
    let _ = toolbar.evaluate_script(&format!("window.pressKey?.({},{shift})", serde_json::json!(key)));
}

#[cfg(test)]
mod tests {
    use super::*;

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

        for url in ["about:blank", "data:text/html,x", "qhcontrols://localhost/other"] {
            assert!(!Document::Toolbar.permits(url));
        }
        assert!(!String::from_utf8_lossy(response.body()).contains("ipc"));
        for invalid in ["exit", "open", "focus", "Admin\n", "Admin 2", path, "launch", "file"] {
            assert!(command(invalid).is_none());
        }
    }

    #[test]
    fn toolbar_grows_for_chrome_below_the_header_while_a_page_is_open() {
        // Handoff inactive: the fixed header height.
        assert_eq!(chrome_geometry(400, true, BAR), (82, 82, 318));
        // Handoff bar active: toolbar grows and the page moves down by the same amount.
        assert_eq!(chrome_geometry(700, true, 172), (172, 172, 528));
        // Resize keeps the expanded toolbar and shrinks the page.
        assert_eq!(chrome_geometry(400, true, 172), (172, 172, 228));
        // No page open: the toolbar fills the window.
        assert_eq!(chrome_geometry(700, false, 172), (700, 172, 528));
        // Never smaller than the header, never taller than the window.
        assert_eq!(chrome_geometry(700, true, 40), (82, 82, 618));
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
}
