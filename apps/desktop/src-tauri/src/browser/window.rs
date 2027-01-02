//! Native webview construction, local document protocols and pane layout.
#[cfg(any(target_os = "linux", feature = "project-preview"))]
use super::readers;
use super::{actions::command, editor, tabs::PAGES, Action, Page, Result, Tabs};
#[cfg(feature = "project-preview")]
use super::{
    profile_id::{spell, Id},
    profiles::DataRequest,
    project::{Membership, Shared},
};
use std::borrow::Cow;
#[cfg(not(target_os = "linux"))]
use tao::dpi::LogicalSize;
use tao::{event_loop::EventLoopProxy, window::Window};
use wry::{http, NewWindowResponse, PermissionResponse, WebView, WebViewBuilder};

pub(super) const BAR: u32 = 78;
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
/// Lower bound: the one line of the compact view, which always names the site.
pub(super) const MIN_CHROME: u32 = 28;
/// Tabs at the side: only their symbols, and the widest they can be.
pub(super) const SIDE_RAIL: u32 = 52;
pub(super) const SIDE_MAX: u32 = 360;
/// The tabs at the side give way before a page gets narrower than this.
const NARROWEST: u32 = 320;
/// Between the two pages of a split view. The toolbar lies behind it and moves the border there.
const GAP: u32 = 6;
/// Upper bound for toolbar chrome reported by the trusted controls.
pub(super) const MAX_CHROME: u32 = 480;

/// A rectangle in the window, in logical pixels: x, y, width and height.
type Area = (u32, u32, u32, u32);

/// The one rectangle for pages: below the toolbar, which grows for notices, and right of the tabs at the side.
fn page_area(width: u32, height: u32, chrome: u32, side: u32) -> Area {
    let (width, height) = (width.max(1), height.max(1));
    let top = chrome.clamp(MIN_CHROME, MAX_CHROME).min(height);
    let side = [side.min(SIDE_MAX), side.min(SIDE_RAIL)]
        .into_iter()
        .find(|side| width >= side + NARROWEST)
        .unwrap_or(0);
    (side, top, width - side, (height - top).max(1))
}

/// The two pages of a split view. `ratio` is the part of the left one in percent.
fn split_area((x, y, width, height): Area, ratio: u32) -> (Area, Area) {
    let width = width.max(2);
    let gap = GAP.min(width - 2);
    let left = ((width - gap) * ratio.clamp(25, 75) / 100).max(1);
    let after = left + gap;
    ((x, y, left, height), (x + after, y, width - after, height))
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
    /// Holds the toolbar and the pages. Either can lie in front.
    #[cfg(target_os = "linux")]
    layers: gtk::Overlay,
    #[cfg(target_os = "linux")]
    pub fullscreen: std::cell::Cell<Option<u64>>,
    /// The toolbar leaves the pages out when it draws, except for the menu or dialog in here.
    #[cfg(target_os = "linux")]
    cut: std::rc::Rc<std::cell::Cell<Option<Option<Panel>>>>,
    #[cfg(target_os = "linux")]
    pub body: gtk::Box,
    #[cfg(windows)]
    profiles: tempfile::TempDir,
    /// Height the trusted toolbar needs, reported by the controls.
    pub chrome: std::cell::Cell<u32>,
    /// Room for tabs at the left of the page.
    pub side: std::cell::Cell<u32>,
    /// The part of the left page in a split view, in percent.
    pub ratio: std::cell::Cell<u32>,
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
            let layers = gtk::Overlay::new();
            layers.add_overlay(&header);
            layers.add_overlay(&body);
            // The space between two pages belongs to the toolbar behind it.
            layers.set_overlay_pass_through(&body, true);
            let cut = std::rc::Rc::new(std::cell::Cell::new(None));
            let (part, pages) = (cut.clone(), body.clone());
            header.connect_draw(move |header, paper| {
                let Some(panel) = part.get() else {
                    return gtk::glib::Propagation::Proceed;
                };
                cut_out(paper, header, &pages, panel);
                // GTK forgets the cut after this handler, so the toolbar is drawn here.
                for view in header.children() {
                    header.propagate_draw(&view, paper);
                }
                gtk::glib::Propagation::Stop
            });
            root.pack_start(&layers, true, true, 0);
            layers.show();
            header.show();
            Ok(Self {
                window,
                header,
                layers,
                fullscreen: std::cell::Cell::default(),
                cut,
                body,
                chrome: std::cell::Cell::new(BAR),
                side: std::cell::Cell::default(),
                ratio: std::cell::Cell::new(50),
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
            side: std::cell::Cell::default(),
            ratio: std::cell::Cell::new(50),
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
    pub fn begin_data(&self, id: Id, request: DataRequest) -> std::result::Result<(Id, Shared), &'static str> {
        self.members.borrow_mut().begin_data(id, request)
    }

    #[cfg(feature = "project-preview")]
    pub fn finish_data(&self, ticket: Id, request: DataRequest) -> Option<Id> {
        self.members.borrow_mut().finish_data(ticket, request)
    }

    #[cfg(feature = "project-preview")]
    pub fn erasing(&self) -> bool {
        self.members.borrow().erasing()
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
        // A tab that sleeps keeps its profile open, or it would wake up signed out. Only websites count.
        #[cfg(feature = "project-preview")]
        {
            let first = self.profile_id(None);
            let website = |tab: &readers::Tab| tab.loaded() && !tab.local_project() || tab.url().is_some();
            let has = |id| move |tab: &readers::Tab| !tab.private && website(tab) && tab.profile.or(first) == Some(id);
            self.members
                .borrow_mut()
                .hold(|id| tabs.readers.slots.iter().any(has(id)));
        }
        // A menu or a question of the toolbar takes the whole window.
        let covered = tabs.dialog || self.overlay.get();
        let current = tabs
            .selected
            .filter(|_| !tabs.resources && !tabs.library_open && (OVER_PAGE || !covered));
        let foreground = tabs.readers.active().id;
        let secondary = tabs.readers.split_tab().map(|t| t.id);
        #[cfg(target_os = "linux")]
        let video = {
            let video = self.fullscreen.get() == Some(foreground) && current == Some(Page::Web) && !covered;
            if !video {
                self.fullscreen.set(None);
            }
            video
        };
        #[cfg(target_os = "linux")]
        let secondary = secondary.filter(|_| !video);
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
        let size = self.window.inner_size().to_logical::<u32>(self.window.scale_factor());
        // Before GTK knows the height, the toolbar may be as tall as it likes.
        let height = if size.height == 0 { MAX_CHROME } else { size.height };
        // Child windows on Windows cannot lie behind each other, so the tabs stay on top there.
        let side = if OVER_PAGE { self.side.get() } else { 0 };
        let page = page_area(size.width, height, self.chrome.get(), side);
        let (left, right) = split_area(page, self.ratio.get());
        // The toolbar fills the window behind the pages when it has something to show beside them. A menu or a question
        // brings it to the front.
        let beside = OVER_PAGE && current.is_some() && (page.0 > 0 || split_active);
        let behind = beside && !covered;
        let full = current.is_none() || covered || beside;
        #[cfg(target_os = "linux")]
        {
            use gtk::prelude::*;
            let _ = toolbar;
            self.header.set_visible(!video);
            // GTK treats a request as a minimum, so a toolbar that fills the window asks for nothing.
            self.header
                .set_valign(if full { gtk::Align::Fill } else { gtk::Align::Start });
            self.header.set_height_request(if full { -1 } else { page.1 as i32 });
            let (start, top) = if video { (0, 0) } else { (page.0, page.1) };
            self.body.set_margin_start(start as i32);
            self.body.set_margin_top(top as i32);
            if behind {
                self.layers.reorder_overlay(&self.body, -1);
            } else {
                self.layers.reorder_overlay(&self.header, -1);
            }
            let panel = self
                .panel
                .get()
                .filter(|_| covered && !tabs.dialog && current.is_some());
            // Behind a page that moves, drawing the toolbar too would cost half as much again.
            self.cut.set(panel.map(Some).or(behind.then_some(None)));
            self.header.queue_draw();
            self.body.set_orientation(if split_active {
                gtk::Orientation::Horizontal
            } else {
                gtk::Orientation::Vertical
            });
            self.body.set_spacing(if split_active { GAP as i32 } else { 0 });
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
            // A page would like to be as wide as its content, and GTK gives it that before the other page gets anything.
            // So both ask for exactly their part. A single page takes the room there is.
            let widths = [left.2 as i32, right.2 as i32];
            for (at, view) in self.body.children().iter().enumerate() {
                view.set_width_request(widths.get(at).copied().filter(|_| split_active).unwrap_or(-1));
            }
            self.body.set_visible(current.is_some());
        }
        #[cfg(not(target_os = "linux"))]
        {
            let rect = |(x, y, width, height)| wry::Rect {
                position: tao::dpi::LogicalPosition::new(x, y).into(),
                size: LogicalSize::new(width, height).into(),
            };
            let tall = if full { height.max(1) } else { page.1 };
            toolbar.set_bounds(rect((0, 0, size.width.max(1), tall)))?;
            #[cfg(target_os = "macos")]
            stack(toolbar, behind);
            #[cfg(windows)]
            let _ = behind;
            if split_active {
                if let Some((first, second)) = tabs.readers.panes() {
                    for (tab, area) in [(first, left), (second, right)] {
                        if let Some(project) = &tab.project {
                            project.set_bounds(rect(area))?;
                        }
                    }
                }
            } else {
                if current == Some(Page::Web) {
                    if let Some(project) = &tabs.readers.active().project {
                        project.set_bounds(rect(page))?;
                    }
                }
                if let Some(view) = current.and_then(|page| tabs.view(page)) {
                    view.set_bounds(rect(page))?;
                }
            }
        }
        Ok(())
    }
}

/// Puts the toolbar behind all pages or in front of them. A new page starts below everything, so this looks at the order
/// itself and not at what was asked for last.
#[cfg(target_os = "macos")]
fn stack(toolbar: &WebView, behind: bool) {
    use objc2::{msg_send, runtime::AnyObject};
    use wry::WebViewExtMacOS;
    let view = toolbar.webview();
    let this: *const AnyObject = std::ptr::from_ref(&*view).cast();
    // SAFETY: Called from the event loop on the main thread. The toolbar is held here while it moves, a view in a window has
    // a parent with a list of views, and the types are those of NSView, NSArray and NSWindow.
    unsafe {
        let parent: *mut AnyObject = msg_send![this, superview];
        let window: *mut AnyObject = msg_send![this, window];
        if parent.is_null() || window.is_null() {
            return;
        }
        let all: *mut AnyObject = msg_send![parent, subviews];
        let outer: *mut AnyObject = if behind {
            msg_send![all, firstObject]
        } else {
            msg_send![all, lastObject]
        };
        if std::ptr::eq(outer, this) {
            return;
        }
        let first: *mut AnyObject = msg_send![window, firstResponder];
        // NSWindowBelow and NSWindowAbove.
        let order: isize = if behind { -1 } else { 1 };
        let none: *mut AnyObject = std::ptr::null_mut();
        let () = msg_send![parent, addSubview: this, positioned: order, relativeTo: none];
        // A view that moves loses the keyboard.
        let _: bool = msg_send![window, makeFirstResponder: first];
    }
}

/// Leaves everything of the toolbar that is beside the pages, and its open menu or dialog.
#[cfg(target_os = "linux")]
fn cut_out(paper: &gtk::cairo::Context, header: &gtk::Box, pages: &gtk::Box, panel: Option<Panel>) {
    use gtk::prelude::*;
    use std::f64::consts::{FRAC_PI_2, PI};
    if panel.is_some_and(|panel| panel.dialog) {
        paper.set_source_rgba(0.0, 0.0, 0.0, 0.35);
        let _ = paper.paint();
    }
    paper.new_path();
    let size = |view: &gtk::Widget| (f64::from(view.allocated_width()), f64::from(view.allocated_height()));
    let (width, height) = size(header.upcast_ref());
    paper.rectangle(0.0, 0.0, width, height);
    for page in pages.children().iter().filter(|page| page.is_visible()) {
        if let Some((x, y)) = page.translate_coordinates(header, 0, 0) {
            let (width, height) = size(page);
            // Drawn the other way round, a rectangle is a hole.
            paper.rectangle(f64::from(x) + width, f64::from(y), -width, height);
        }
    }
    if let Some(Panel {
        x,
        y,
        width,
        height,
        dialog,
    }) = panel
    {
        let (x, y, width, height) = (f64::from(x), f64::from(y), f64::from(width), f64::from(height));
        // The corners of `.popup` and of the dialogs in the style sheet.
        let round = match (dialog, x) {
            // The settings fill the window.
            (true, 0.0) => 0.0,
            (true, _) => 16.0,
            (false, _) => 13.0,
        };
        paper.new_sub_path();
        for (x, y, turn) in [
            (x + width - round, y + round, -FRAC_PI_2),
            (x + width - round, y + height - round, 0.0),
            (x + round, y + height - round, FRAC_PI_2),
            (x + round, y + round, PI),
        ] {
            paper.arc(x, y, round, turn, turn + FRAC_PI_2);
        }
        paper.close_path();
    }
    paper.clip();
}

/// Gives the toolbar a key that the window received. Keys that lead to one of
/// its fields take the keyboard along, so the next words arrive there.
#[cfg(any(target_os = "macos", feature = "project-preview"))]
pub(super) fn press(toolbar: &WebView, tabs: &Tabs<WebView>, key: &str, shift: bool) {
    let finds = tabs.library_open || tabs.resources || tabs.readers.active().project.is_some();
    let fields = matches!(key, "F6" | "l" | "t" | "n" | "h" | "y" | "a" | "j") || matches!(key, "p" | "k") && shift;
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
    fn a_page_gets_the_room_below_the_toolbar_and_beside_the_tabs() {
        assert_eq!(page_area(1024, 700, BAR, 0), (0, 78, 1024, 622));
        // A notice makes the toolbar grow, and the page moves down by the same amount.
        assert_eq!(page_area(1024, 400, 172, 0), (0, 172, 1024, 228));
        // Never smaller than the compact line, never taller than the window or the largest toolbar.
        assert_eq!(page_area(1024, 700, 20, 0), (0, 28, 1024, 672));
        assert_eq!(page_area(1024, 150, 172, 0), (0, 150, 1024, 1));
        assert_eq!(page_area(1024, 800, 999, 0), (0, 480, 1024, 320));
        assert_eq!(page_area(1024, 700, 44, 240), (240, 44, 784, 656));
        assert_eq!(page_area(0, 0, BAR, 240), (0, 1, 1, 1));
    }

    #[test]
    fn tabs_at_the_side_give_way_before_a_page_gets_too_narrow() {
        for (width, asked, side) in [
            (560, 240, 240),
            (559, 240, SIDE_RAIL),
            (560, SIDE_MAX, SIDE_RAIL),
            (680, SIDE_MAX, SIDE_MAX),
            (2000, 999, SIDE_MAX),
            (372, 240, SIDE_RAIL),
            (371, 240, 0),
            (371, SIDE_RAIL, 0),
        ] {
            let (x, _, page, _) = page_area(width, 700, 44, asked);
            assert_eq!((x, page), (side, width - side), "{asked} of {width}");
        }
    }

    #[test]
    fn two_pages_share_the_room_of_one_with_a_gap_between_them() {
        for width in [2, 7, 8, 560, 1024, 1025] {
            for ratio in [0, 25, 30, 50, 75, 99] {
                let page = (52, 112, width, 588);
                let (left, right) = split_area(page, ratio);
                assert!(
                    left.2 > 0 && right.2 > 0 && left.0 + left.2 <= right.0,
                    "{width} {ratio}"
                );
                assert_eq!((left.0, right.0 + right.2), (52, 52 + width));
                assert_eq!((left.1, left.3, right.1, right.3), (112, 588, 112, 588));
                assert!(width < 8 || right.0 - left.0 - left.2 == GAP);
            }
        }
        let page = page_area(1024, 700, BAR, 0);
        assert_eq!(split_area(page, 50), ((0, 78, 509, 622), (515, 78, 509, 622)));
        assert_eq!(split_area(page, 30), ((0, 78, 305, 622), (311, 78, 713, 622)));
        assert_eq!(split_area(page, 10), split_area(page, 25));
    }
}
