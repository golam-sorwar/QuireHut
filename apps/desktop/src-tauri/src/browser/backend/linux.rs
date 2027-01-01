use super::{
    public_destination, BackendError, NativeSession, NativeSessionBackend, ProbeResult, SessionMode, SessionSpec,
    UnsupportedReason, MIN_WEBKITGTK_VERSION,
};
use crate::browser::project::{Movement, Status};
use crate::browser::{
    attachments::Picker,
    download_item::Step,
    downloads::{self, Downloads},
    keys_gtk::{self, Touch},
    leave::Guard,
    link_gtk::{LinkDecision, Links},
    local_proxy::{permitted, LocalProxy},
    profiles, public_proxy, readers,
    site_prefs::MAX_HOSTS,
    Action, Host, Result,
};
use gtk::prelude::*;
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    os::unix::fs::DirBuilderExt,
    process::{Command, Stdio},
    rc::Rc,
    sync::OnceLock,
    time::{Duration, Instant},
};
use tao::event_loop::EventLoopProxy;
use tauri::Url;
use web_engine::{
    site_policy::{decide, shown, site_record, Verdict, Visit},
    Answer, Closing, Erase, EraseKind, Event, Failure, Permission, Place, Profile, Question, ViewId, SILENT_AFTER,
};
use webkit2gtk::{
    AuthenticationRequest, AuthenticationRequestExt, BackForwardListExt, BackForwardListItemExt, CookieManagerExt,
    CookiePersistentStorage, DownloadExt, FileChooserRequestExt, FindControllerExt, GeolocationPermissionRequest,
    NavigationPolicyDecision, NavigationPolicyDecisionExt, NavigationType, NetworkProxyMode, NetworkProxySettings,
    NotificationPermissionRequest, PermissionRequest, PermissionRequestExt, PointerLockPermissionRequest,
    PolicyDecisionExt, PolicyDecisionType, PrintOperation, PrintOperationExt, ResponsePolicyDecision,
    ResponsePolicyDecisionExt, ScriptDialog, ScriptDialogType, SettingsExt, URIRequestExt, URIResponseExt,
    UserContentInjectedFrames, UserContentManagerExt, UserStyleLevel, UserStyleSheet, WebContext, WebContextExt,
    WebResourceExt, WebView, WebViewExt, WebViewSessionState, WebsiteDataManager, WebsiteDataManagerExt,
    WebsiteDataManagerExtManual, WebsiteDataTypes,
};

pub(super) struct LinuxBackend;

fn sandbox_helper(path: &std::path::Path) -> bool {
    // Absolute paths make GLib check execute access without searching PATH.
    path.is_absolute() && path.is_file() && gtk::glib::find_program_in_path(path).is_some()
}

/// Whether the web engine in use belongs to the computer and not to an AppImage.
fn own_engine() -> bool {
    std::fs::read_to_string("/proc/self/maps").is_ok_and(|maps| {
        maps.lines()
            .filter_map(|line| line.find('/').map(|at| &line[at..]))
            .any(|path| path.starts_with("/usr/") && path.contains("/libwebkit2gtk-4.1.so"))
    })
}

/// Starts the sandbox once with nothing in it. Some systems forbid it, and WebKitGTK then ends the whole Browser.
fn sandbox_starts() -> bool {
    static STARTS: OnceLock<bool> = OnceLock::new();
    *STARTS.get_or_init(|| {
        Command::new("/usr/bin/bwrap")
            .args([
                "--unshare-pid",
                "--unshare-uts",
                "--unshare-ipc",
                "--unshare-net",
                "--ro-bind",
                "/",
                "/",
            ])
            .args(["--dev", "/dev", "--proc", "/proc", "--tmpfs", "/tmp", "/usr/bin/true"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    })
}

impl NativeSessionBackend for LinuxBackend {
    fn probe(&self, url: &Url) -> ProbeResult {
        if env!("QUIREHUT_BROWSER_MODE") != "live" {
            return ProbeResult::Unsupported(UnsupportedReason::SandboxUnavailable(
                "Websites are turned off in this version.",
            ));
        }
        // SAFETY: these version getters have no parameters or initialization
        // preconditions and return the version of the linked system library.
        let version = unsafe {
            (
                webkit2gtk::ffi::webkit_get_major_version(),
                webkit2gtk::ffi::webkit_get_minor_version(),
            )
        };
        if version < MIN_WEBKITGTK_VERSION {
            return ProbeResult::Unsupported(UnsupportedReason::EngineTooOld {
                found: format!("{}.{}", version.0, version.1),
                minimum: "2.40",
            });
        }
        if std::env::var_os("WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS").is_some() {
            return ProbeResult::Unsupported(UnsupportedReason::SandboxUnavailable(
                "The setting WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS turns the protection off. Remove it to open websites.",
            ));
        }
        if !["/usr/bin/bwrap", "/usr/bin/xdg-dbus-proxy"]
            .iter()
            .all(|p| sandbox_helper(std::path::Path::new(p)))
        {
            return ProbeResult::Unsupported(UnsupportedReason::SandboxUnavailable(
                "Websites need the packages bubblewrap and xdg-dbus-proxy. Install them, then open Browser again.",
            ));
        }
        if !own_engine() {
            return ProbeResult::Unsupported(UnsupportedReason::SandboxUnavailable(
                "Websites need WebKitGTK 4.1 from your system. Install it, then open Browser again.",
            ));
        }
        if !sandbox_starts() {
            return ProbeResult::Unsupported(UnsupportedReason::SandboxUnavailable(
                "This system doesn’t let the protection for websites start. Your default browser opens them.",
            ));
        }
        if !permitted(url) && !public_destination(url) {
            return ProbeResult::Unsupported(UnsupportedReason::UrlNotPermitted);
        }
        ProbeResult::Supported
    }

    fn open(
        &self,
        host: &Host,
        spec: SessionSpec,
        proxy: EventLoopProxy<Action>,
    ) -> std::result::Result<Box<dyn NativeSession>, BackendError> {
        spec.validate()?;
        if !self.probe(&spec.url).is_supported() {
            return Err(BackendError("Interactive browsing is unavailable.".into()));
        }
        let session = Session::open(host, &spec, proxy).map_err(BackendError::from)?;
        Ok(Box::new(session))
    }

    fn site_data(
        &self,
        session: Rc<profiles::Session>,
        data: &std::path::Path,
        host: String,
        done: Box<dyn FnOnce(Option<String>)>,
    ) {
        let Ok(context) = profile_context(&session, data) else {
            return done(None);
        };
        let Some(manager) = context.website_data_manager() else {
            return done(None);
        };
        manager.fetch(WebsiteDataTypes::all(), None::<&gtk::gio::Cancellable>, move |result| {
            let _held = (context, session);
            done(result.ok().and_then(|records| {
                let names = records
                    .iter()
                    .filter_map(|record| record.name().map(|name| name.to_string()));
                site_record(&host, names)
            }));
        });
    }

    fn erase(&self, session: Rc<profiles::Session>, data: &std::path::Path, scope: Erase, done: Box<dyn FnOnce(bool)>) {
        // WebKitGTK does not remove cookies with a nonzero timespan, even when clear reports success.
        if !scope.valid() || (scope.hours.is_some() && scope.kind != EraseKind::Cache) {
            return done(false);
        }
        let Ok(context) = profile_context(&session, data) else {
            return done(false);
        };
        let Some(manager) = context.website_data_manager() else {
            return done(false);
        };
        let kinds = match scope.kind {
            EraseKind::All => WebsiteDataTypes::all(),
            EraseKind::Cookies => WebsiteDataTypes::COOKIES,
            EraseKind::Cache => WebsiteDataTypes::MEMORY_CACHE | WebsiteDataTypes::DISK_CACHE,
        };
        let site = scope.site.clone();
        let span = gtk::glib::TimeSpan::from_hours(i64::from(scope.hours.unwrap_or(0)));
        // The data belongs to this context, which has to stay until all of it is gone. WebKit answers on this thread.
        let held = gtk::glib::thread_guard::ThreadGuard::new((context, session, done));
        let finish = move |worked| {
            let (_context, session, done) = held.into_inner();
            // Dropping the context clears HTTP passwords, but also other sites' session cookies.
            if worked && forget_passwords(&scope, &mut session.http_auth.borrow_mut()) {
                session.context.take();
            }
            done(worked);
        };
        let cancel = None::<&gtk::gio::Cancellable>;
        if let Some(site) = site {
            let store = manager.clone();
            manager.fetch(kinds, cancel, move |result| {
                let Ok(records) = result else {
                    return finish(false);
                };
                let mut matches = records
                    .iter()
                    .filter(|record| record.name().as_deref() == Some(site.as_str()));
                let (Some(record), None) = (matches.next(), matches.next()) else {
                    return finish(false);
                };
                store.remove(kinds, &[record], cancel, move |result| finish(result.is_ok()));
            });
        } else {
            manager.clear(kinds, span, cancel, move |result| finish(result.is_ok()));
        }
    }

    fn adopt(&self, view: u64) -> Option<Box<dyn NativeSession>> {
        let session = WAITING.take().into_iter().find(|s| s.id == view)?;
        Some(Box::new(session))
    }
}

/// Never evict an individual host: WebKit would still remember its password. None means any site could match.
fn remember_auth(hosts: &mut Option<HashSet<String>>, host: &str) {
    let Some(known) = hosts else { return };
    if host.len() > 254
        || (known.len() >= MAX_HOSTS && !known.contains(host))
        || site_record(host, std::iter::once(host.to_owned())).is_none()
    {
        *hosts = None;
    } else {
        known.insert(host.to_owned());
    }
}

/// A confirmed WebKit record can cover the host of a challenge in a subdomain.
fn forget_passwords(scope: &Erase, hosts: &mut Option<HashSet<String>>) -> bool {
    if scope.kind == EraseKind::Cache {
        return false;
    }
    if let (Some(site), Some(known)) = (&scope.site, hosts.as_ref()) {
        if !known
            .iter()
            .any(|host| site_record(host, std::iter::once(site.clone())).is_some())
        {
            return false;
        }
    }
    *hosts = Some(HashSet::new());
    true
}

thread_local! {
    /// The pop-up that no tab has taken yet. A page cannot collect hidden windows, because a new one ends the last.
    static WAITING: Cell<Option<Session>> = const { Cell::new(None) };
    static HELPERS: Helpers = Helpers::watch();
    /// Pop-ups get their number here, far above the numbers of tabs that a person opens.
    static NEXT: Cell<u64> = const { Cell::new(1 << 40) };
}

/// Programs such as a screen reader press and choose in a page without any event in this window. Once one was on, no page
/// counts as untouched, and neither while the system does not say.
struct Helpers {
    seen: Rc<Cell<bool>>,
    status: Rc<RefCell<Option<gtk::gio::DBusProxy>>>,
}

impl Helpers {
    fn watch() -> Self {
        let helpers = Self {
            seen: Rc::default(),
            status: Rc::default(),
        };
        let (seen, status) = (helpers.seen.clone(), helpers.status.clone());
        gtk::gio::DBusProxy::for_bus(
            gtk::gio::BusType::Session,
            gtk::gio::DBusProxyFlags::NONE,
            None,
            "org.a11y.Bus",
            "/org/a11y/bus",
            "org.a11y.Status",
            None::<&gtk::gio::Cancellable>,
            move |answer| {
                let Ok(proxy) = answer else { return };
                seen.set(Self::on(&proxy));
                proxy.connect_local("g-properties-changed", false, move |values| {
                    let proxy = values[0].get::<gtk::gio::DBusProxy>();
                    seen.set(seen.get() || proxy.is_ok_and(|proxy| Self::on(&proxy)));
                    None
                });
                status.replace(Some(proxy));
            },
        );
        helpers
    }

    fn on(status: &gtk::gio::DBusProxy) -> bool {
        ["IsEnabled", "ScreenReaderEnabled"]
            .iter()
            .any(|name| status.cached_property(name).and_then(|value| value.get()) != Some(false))
    }

    fn possible(&self) -> bool {
        self.seen.get() || self.status.borrow().as_ref().is_none_or(Self::on)
    }
}

/// A page that is asleep. Its state can hold what a person typed, so it stays in memory.
struct Asleep {
    state: WebViewSessionState,
    touched: bool,
}

/// What every view of a tab and of its pop-ups shares.
#[derive(Clone)]
struct Maker {
    channel: EventLoopProxy<Action>,
    body: gtk::Box,
    mode: SessionMode,
    start: Url,
    profile: Option<Rc<profiles::Session>>,
    local: Option<Rc<LocalProxy>>,
}

/// One store for cookies, site data and cache for each profile.
fn profile_context(session: &profiles::Session, data: &std::path::Path) -> Result<WebContext> {
    // Only the session can lend a context. WebKit may still hold the previous one after an erase.
    if let Some(context) = session.context.borrow().as_ref() {
        return Ok(context.clone());
    }
    let context = match session.profile {
        Profile::Private(_) => WebContext::new_ephemeral(),
        Profile::Kept(id) => {
            let root = data.join(format!("{:032x}", u128::from_be_bytes(id)));
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&root)?;
            let root = root.to_str().ok_or("The Browser data folder has an unusual name.")?;
            let manager = WebsiteDataManager::builder()
                .base_data_directory(format!("{root}/data"))
                .base_cache_directory(format!("{root}/cache"))
                .build();
            let cookies = manager.cookie_manager().ok_or("No cookie store")?;
            cookies.set_persistent_storage(&format!("{root}/cookies"), CookiePersistentStorage::Sqlite);
            WebContext::with_website_data_manager(&manager)
        }
    };
    if context.is_ephemeral() != matches!(session.profile, Profile::Private(_)) {
        return Err("The profile could not be separated.".into());
    }
    guarded(&context, &session.proxy.address())?;
    downloads::watch(&context);
    session.context.replace(Some(context.clone()));
    Ok(context)
}

/// Nothing opens before the sandbox is on and all traffic goes to the guard.
fn guarded(context: &WebContext, guard: &str) -> Result<()> {
    // WebKit ends the program when this is called for a profile that already has an open page.
    if !context.is_sandbox_enabled() {
        context.set_sandbox_enabled(true);
    }
    if !context.is_sandbox_enabled() {
        return Err("The sandbox of the web engine is unavailable.".into());
    }
    let manager = context.website_data_manager().ok_or("No WebKit data manager")?;
    let mut proxy = NetworkProxySettings::new(Some(guard), &[]);
    manager.set_network_proxy_settings(NetworkProxyMode::Custom, Some(&mut proxy));
    Ok(())
}

/// How often a page may come back without encryption before it counts as having none.
const MOST_UPGRADES: usize = 5;

/// A question of a page that waits for the person.
enum Waiting {
    Script(ScriptDialog),
    Permission(PermissionRequest),
    Password(
        AuthenticationRequest,
        std::rc::Weak<profiles::Session>,
        gtk::glib::WeakRef<WebContext>,
    ),
}

impl Waiting {
    fn answer(self, answer: Answer) {
        match (self, answer) {
            (Self::Script(dialog), answer) => {
                match (dialog.dialog_type(), answer) {
                    (ScriptDialogType::Confirm, answer) => {
                        dialog.confirm_set_confirmed(matches!(answer, Answer::Yes));
                    }
                    (ScriptDialogType::Prompt, Answer::Text(text)) => dialog.prompt_set_text(&text),
                    _ => (),
                }
                dialog.close();
            }
            (Self::Permission(request), Answer::Yes) => request.allow(),
            (Self::Permission(request), _) => request.deny(),
            (Self::Password(request, profile, context), Answer::Password { user, password }) => {
                let (Some(profile), Some(context)) = (profile.upgrade(), context.upgrade()) else {
                    return request.cancel();
                };
                if profile.context.borrow().as_ref() != Some(&context) {
                    return request.cancel();
                }
                // A subresource can use a password without a later authentication signal from the page.
                remember_auth(&mut profile.http_auth.borrow_mut(), &request.host().unwrap_or_default());
                public_proxy::answer(&request, &user, &password);
            }
            (Self::Password(request, ..), _) => request.cancel(),
        }
    }
}

struct Questions {
    channel: EventLoopProxy<Action>,
    last: Cell<u64>,
    /// The person wants no more questions from this page.
    quiet: Cell<bool>,
    waiting: RefCell<Vec<(u64, Waiting)>>,
}

impl Questions {
    /// One page may ask a few things at once. More than that is refused.
    fn ask(&self, view: &WebView, id: u64, site: String, ask: Question, waiting: Waiting) {
        if self.quiet.get() || !view.is_drawable() || self.waiting.borrow().len() >= 4 {
            // WebKit answers a dialog with No when nobody keeps it, and crashes when it is closed while it opens.
            if !matches!(waiting, Waiting::Script(_)) {
                waiting.answer(Answer::No);
            }
            return;
        }
        self.last.set(self.last.get() + 1);
        self.waiting.borrow_mut().push((self.last.get(), waiting));
        let _ = self.channel.send_event(Action::Engine(Event::Question {
            view: ViewId(id),
            id: self.last.get(),
            site,
            ask,
        }));
    }

    fn answer(&self, question: u64, answer: Answer) {
        let found = {
            let mut all = self.waiting.borrow_mut();
            let index = all.iter().position(|(id, _)| *id == question);
            index.map(|i| all.remove(i).1)
        };
        if let Some(waiting) = found {
            waiting.answer(answer);
        }
    }

    fn refuse_all(&self) {
        for (_, waiting) in self.waiting.take() {
            waiting.answer(Answer::No);
        }
    }
}

pub(super) struct Session {
    id: u64,
    mode: SessionMode,
    pub(in crate::browser) view: WebView,
    pub(in crate::browser) writing: Rc<Cell<bool>>,
    picker: Option<Rc<Picker>>,
    guard: Rc<Guard>,
    closed: Rc<Cell<bool>>,
    pub(in crate::browser) links: Option<Rc<Links>>,
    pub(in crate::browser) downloads: Option<Rc<Downloads>>,
    questions: Rc<Questions>,
    /// The guard stops with the last view that holds this.
    maker: Maker,
    failed: Rc<Cell<Option<Failure>>>,
    /// The address that did not open.
    missed: Rc<RefCell<Option<Url>>>,
    blocked: Rc<Cell<bool>>,
    committed: Rc<RefCell<Option<Url>>>,
    arrived: Rc<Cell<bool>>,
    /// The encrypted addresses that were tried since the last page arrived.
    upgraded: Rc<RefCell<Vec<Url>>>,
    visited: Rc<Cell<bool>>,
    pending: Rc<Cell<bool>>,
    darkened: RefCell<Vec<String>>,
    touch: Rc<Touch>,
    /// Lives until the paper is done or the person cancels.
    print: Rc<gtk::glib::WeakRef<PrintOperation>>,
}

/// Whether a page or a frame inside it may go to an address. WebKit does not say which of the two asks, so this
/// uses the rules for frames. A page without encryption is caught when its answer arrives.
fn within(origin: &Url, uri: &str) -> bool {
    Url::parse(uri).is_ok_and(|url| match origin.scheme() {
        "https" => decide(&url, Visit::default()) == Verdict::Open,
        "http" => url.origin() == origin.origin() && permitted(&url),
        _ => false,
    })
}

/// The encrypted address of a page that a site opened without encryption.
fn secure(uri: &str) -> Option<Url> {
    let visit = Visit {
        main: true,
        ..Visit::default()
    };
    match decide(&Url::parse(uri).ok()?, visit) {
        Verdict::Secure(url) => Some(url),
        _ => None,
    }
}

/// The page that arrived. The view itself already names another one that the program asked for in the meantime. It is
/// only right about the part after `#`, which the document it loaded does not have.
fn arrival(page: &WebView) -> Option<Url> {
    let here = Url::parse(&page.main_resource()?.uri()?).ok()?;
    let site = shown(&here).or_else(|| permitted(&here).then_some(here))?;
    current_uri(page)
        .filter(|url| url.origin() == site.origin())
        .or(Some(site))
}

// A same-document change can contain a sign-in fragment. Report the actual
// location; this is not permission to keep it or to hand it over.
fn current_uri(page: &WebView) -> Option<Url> {
    page.uri()
        .and_then(|u| Url::parse(&u).ok())
        .and_then(|u| shown(&u).or_else(|| permitted(&u).then_some(u)))
}

impl Session {
    fn open(host: &Host, spec: &SessionSpec, channel: EventLoopProxy<Action>) -> Result<Self> {
        if !LinuxBackend.probe(&spec.url).is_supported() {
            return Err("The project sandbox is unavailable.".into());
        }
        let maker = Maker {
            channel,
            body: host.body.clone(),
            mode: spec.mode,
            start: spec.url.join("/")?,
            local: match spec.mode {
                SessionMode::LocalProject => Some(Rc::new(LocalProxy::start(&spec.url)?)),
                SessionMode::PublicBrowse => None,
            },
            profile: spec.profile.clone(),
        };
        let context = match (&maker.profile, &maker.local) {
            (Some(profile), None) => profile_context(profile, &spec.data)?,
            (None, Some(local)) => {
                let context = WebContext::new_ephemeral();
                guarded(&context, &local.address())?;
                if !context.is_ephemeral() {
                    return Err("This project needs a temporary profile.".into());
                }
                context.connect_download_started(|_, d| d.cancel());
                context
            }
            _ => return Err("Missing network profile".into()),
        };
        let session = Self::dress(maker, WebView::with_context(&context), spec.tab_id, None)?;
        let place = spec.place.clone().and_then(|place| place.downcast::<Asleep>().ok());
        if !place.is_some_and(|place| session.wake(&place, &spec.url)) {
            session.view.load_uri(spec.url.as_str());
        }
        Ok(session)
    }

    /// Goes back to where the page was. Like any other load, this asks `connect_decide_policy` and the guard.
    fn wake(&self, place: &Asleep, url: &Url) -> bool {
        self.view.restore_session_state(&place.state);
        let item = self.view.back_forward_list().and_then(|list| list.current_item());
        let Some(item) = item.filter(|item| {
            let here = item.uri().and_then(|uri| Url::parse(&uri).ok());
            here.and_then(|here| shown(&here)).as_ref() == Some(url)
        }) else {
            return false;
        };
        if !place.touched {
            self.touch.wake();
        }
        self.view.go_to_back_forward_list_item(&item);
        true
    }

    /// Waits a moment for a tab that takes this view.
    fn offer(self, opener: u64, split: bool, empty: bool) {
        let (id, channel) = (self.id, self.maker.channel.clone());
        WAITING.set(Some(self));
        let _ = channel.send_event(Action::Engine(Event::Popup {
            opener: ViewId(opener),
            view: ViewId(id),
            by_click: true,
            background: false,
            split,
            empty,
        }));
        gtk::glib::timeout_add_local_once(Duration::from_secs(5), move || {
            if let Some(other) = WAITING.take().filter(|s| s.id != id) {
                WAITING.set(Some(other));
            }
        });
    }

    /// Puts every protection on a view before it loads anything.
    fn dress(maker: Maker, view: WebView, id: u64, opener: Option<&Rc<Downloads>>) -> Result<Self> {
        let live = maker.mode == SessionMode::PublicBrowse;
        let channel = maker.channel.clone();
        let settings = WebViewExt::settings(&view).ok_or("Missing project settings")?;
        // Some site workarounds change the browser identity. The setter returns
        // no status, so check the view's settings before its first request.
        settings.set_enable_site_specific_quirks(false);
        if settings.enables_site_specific_quirks() {
            return Err("WebKit could not disable site-specific overrides. Use your default browser instead.".into());
        }
        if live {
            settings.set_user_agent_with_application_details(Some("QuireHut"), Some(env!("CARGO_PKG_VERSION")));
        }
        let downloads = live.then(|| Downloads::install(&view, id, channel.clone(), opener));
        settings.set_allow_file_access_from_file_urls(false);
        settings.set_allow_universal_access_from_file_urls(false);
        settings.set_allow_top_navigation_to_data_urls(false);
        settings.set_enable_developer_extras(false);
        settings.set_enable_media(live);
        settings.set_media_playback_requires_user_gesture(true);
        settings.set_enable_media_stream(false);
        settings.set_enable_webrtc(false);
        settings.set_enable_webgl(live);
        settings.set_enable_fullscreen(live);
        if live {
            let enter = channel.clone();
            view.connect_enter_fullscreen(move |_| {
                let _ = enter.send_event(Action::Fullscreen(id, true));
                false
            });
            let leave = channel.clone();
            view.connect_leave_fullscreen(move |_| {
                let _ = leave.send_event(Action::Fullscreen(id, false));
                false
            });
        }
        settings.set_javascript_can_access_clipboard(false);
        settings.set_javascript_can_open_windows_automatically(false);
        settings.set_allow_modal_dialogs(live);
        // Recent versions no longer support prefetching. Earlier versions
        // still expose the switch and must not perform speculative lookups.
        #[allow(deprecated)]
        settings.set_enable_dns_prefetching(false);
        view.drag_dest_unset();
        let touch = Touch::new();
        keys_gtk::watch(&view, id, channel.clone(), &touch);
        HELPERS.with(|_| ());
        let print = Rc::new(gtk::glib::WeakRef::new());
        let paper = print.clone();
        view.connect_print(move |_, operation| {
            paper.set(Some(operation));
            false
        });
        let pending = Rc::new(Cell::new(false));
        let queued = pending.clone();
        let events = channel.clone();
        let notify = move || {
            if !queued.replace(true) {
                let _ = events.send_event(Action::PageChanged(id));
            }
        };
        // The page in view. The address of the view can already name the next one while this one still runs.
        let committed = Rc::new(RefCell::new(None::<Url>));
        let arrived = Rc::new(Cell::new(false));
        // An empty pop-up gets no name, as any page that knows it can fill it.
        let page = committed.clone();
        let speaker = Rc::new(move || {
            let page = page.borrow();
            page.as_ref().and_then(Url::host_str).unwrap_or_default().to_owned()
        });
        // Report only intentional attempts. Never pass a rejected URL or
        // site-controlled message to the toolbar, history or external opener.
        let blocked = Rc::new(Cell::new(false));
        let flag = blocked.clone();
        let changed = notify.clone();
        let denied = move |page: &WebView, gesture: bool| {
            if live && gesture && page.is_drawable() && !flag.replace(true) {
                changed();
            }
        };
        let popup = denied.clone();
        let opener = maker.clone();
        let source = id;
        let files = downloads.clone();
        view.connect_create(move |page, action| {
            let wanted = action.request().and_then(|r| r.uri()).unwrap_or_default();
            let visit = Visit {
                main: true,
                popup: true,
                click: true,
            };
            // An empty address is a window that the page fills itself.
            let allowed = wanted.is_empty()
                || Url::parse(&wanted).is_ok_and(|u| matches!(decide(&u, visit), Verdict::Open | Verdict::Secure(_)));
            if !live || !allowed || !action.is_user_gesture() || !page.is_drawable() {
                popup(page, action.is_user_gesture());
                return None;
            }
            let id = NEXT.replace(NEXT.get() + 1);
            // A window without an address is filled by the page, so it is more than the way to a file.
            let files = files.as_ref().filter(|_| wanted.starts_with("http"));
            let session = Self::dress(opener.clone(), WebView::with_related_view(page), id, files).ok()?;
            let widget = session.view.clone().upcast();
            session.offer(source, false, !wanted.starts_with("http"));
            Some(widget)
        });
        let closes = channel.clone();
        let closed = Rc::new(Cell::new(false));
        let done = closed.clone();
        let close = move || {
            // WebKit and the question about unsaved changes may both say it.
            if !done.replace(true) {
                let _ = closes.send_event(Action::Engine(Event::Close(ViewId(id))));
            }
        };
        let left = close.clone();
        let opener = maker.clone();
        let page = view.downgrade();
        let beside = move |url: &Url| {
            let Some(context) = page.upgrade().and_then(|page| page.context()) else {
                return;
            };
            let other = NEXT.replace(NEXT.get() + 1);
            // A page of its own in the same profile. The two never know of each other.
            if let Ok(session) = Self::dress(opener.clone(), WebView::with_context(&context), other, None) {
                // The tab comes first. Nobody would hear of a load that begins before it.
                let view = session.view.clone();
                session.offer(id, true, false);
                view.load_uri(url.as_str());
            }
        };
        let links = live.then(|| Links::install(&view, id, channel.clone(), beside));
        let writing = super::super::selection::install(&view, channel.clone(), id, links.clone());
        let questions = Rc::new(Questions {
            channel: channel.clone(),
            last: Cell::default(),
            quiet: Cell::default(),
            waiting: RefCell::default(),
        });
        if let Some(profile) = &maker.profile {
            let profile = Rc::downgrade(profile);
            let context = view.context().ok_or("No WebKit context")?.downgrade();
            let asked = questions.clone();
            view.connect_authenticate(move |page, request| {
                // The guard never asks. A website that asks as if it were a proxy gets no answer.
                if request.is_for_proxy() {
                    request.cancel();
                    return true;
                }
                let realm = request.realm().unwrap_or_default().to_string();
                // The page that is still loading asks, and not the one in view.
                let site = request.host().unwrap_or_default().to_string();
                let waiting = Waiting::Password(request.clone(), profile.clone(), context.clone());
                asked.ask(page, id, site, Question::Password { realm }, waiting);
                true
            });
        } else if let Some(relay) = &maker.local {
            relay.install_auth(&view);
        }
        // Contract invariant (wry #1918): every request gets an answer here, never the default of the engine.
        // Camera and microphone stay off with WebRTC, because calls could go past the guard.
        let asked = questions.clone();
        let site = speaker.clone();
        view.connect_permission_request(move |page, request| {
            let kind = if request.is::<GeolocationPermissionRequest>() {
                Permission::Location
            } else if request.is::<NotificationPermissionRequest>() {
                Permission::Notifications
            } else {
                if live && request.is::<PointerLockPermissionRequest>() {
                    request.allow();
                } else {
                    request.deny();
                }
                return true;
            };
            if live {
                let waiting = Waiting::Permission(request.clone());
                asked.ask(page, id, site(), Question::Permission(kind), waiting);
            } else {
                request.deny();
            }
            true
        });
        let picker = if live {
            Some(Picker::install(&view, committed.clone()))
        } else {
            view.connect_run_file_chooser(|_, r| {
                r.cancel();
                true
            });
            None
        };
        let asked = questions.clone();
        let front = channel.clone();
        let parting = channel.clone();
        let guard = Guard::install(
            &view,
            committed.clone(),
            move |page, dialog| {
                let message = dialog.message().unwrap_or_default().chars().take(2000).collect();
                let ask = match dialog.dialog_type() {
                    ScriptDialogType::Alert => Question::Alert(message),
                    ScriptDialogType::Confirm => Question::Confirm(message),
                    ScriptDialogType::Prompt => Question::Prompt {
                        message,
                        default: dialog.prompt_get_default_text().unwrap_or_default().to_string(),
                    },
                    _ => return,
                };
                asked.ask(page, id, speaker(), ask, Waiting::Script(dialog.clone()));
            },
            move || {
                for step in ["select-tab", "close-tab"] {
                    let _ = front.send_event(Action::Reader(readers::Command::Tab(step, id)));
                }
            },
            left,
            move |asked| {
                let _ = parting.send_event(Action::Parting(id, asked));
            },
        );
        let outdated = guard.clone();
        view.connect_close(move |_| {
            // WebKit gives a page 50 ms to object and then says that it closed, also when the page was only busy.
            // So nobody listens while the page is asked, and `answered` decides.
            if outdated.closing.get().is_none() && !outdated.outdated() {
                close();
            }
        });
        // Only a site that the person allowed gets this far.
        view.connect_show_notification(move |_, _| !live);
        let origin = maker.start.clone();
        let transfers = downloads.clone();
        let clicks = links.clone();
        let upgraded = Rc::new(RefCell::new(Vec::<Url>::new()));
        let tries = upgraded.clone();
        let failed = Rc::new(Cell::new(None));
        let refused = failed.clone();
        let missed = Rc::new(RefCell::new(None));
        let site = missed.clone();
        let guard_of = maker.profile.clone();
        let hand = touch.clone();
        view.connect_decide_policy(move |page, decision, kind| {
            let mut gesture = false;
            let approved = match kind {
                PolicyDecisionType::NavigationAction | PolicyDecisionType::NewWindowAction => decision
                    .downcast_ref::<NavigationPolicyDecision>()
                    .and_then(|p| p.navigation_action())
                    .is_some_and(|mut action| {
                        gesture = action.is_user_gesture();
                        let form = action.request().and_then(|request| request.http_method());
                        hand.wish(
                            action.navigation_type() == NavigationType::BackForward,
                            form.as_deref() != Some("GET"),
                        );
                        if let Some(result) = clicks.as_ref().and_then(|c| c.modified(page, &mut action)) {
                            gesture &= matches!(result, LinkDecision::Block);
                            return false;
                        }
                        let uri = action.request().and_then(|request| request.uri());
                        uri.is_some_and(|uri| within(&origin, &uri))
                    }),
                PolicyDecisionType::Response => {
                    let response = decision.downcast_ref::<ResponsePolicyDecision>();
                    if let Some(policy) = response.filter(|policy| policy.is_main_frame_main_resource()) {
                        let method = policy.request().and_then(|request| request.http_method());
                        hand.answer(method.as_deref() == Some("GET"));
                    }
                    if let (Some(downloads), Some(policy)) = (&transfers, response) {
                        if downloads.response(policy) {
                            tries.take();
                            // An error without a page, which is also how the guard refuses a connection.
                            let error = policy.response().filter(|answer| answer.status_code() >= 400);
                            let error = error.filter(|_| live && policy.is_main_frame_main_resource());
                            if let Some(uri) = error.and_then(|answer| answer.uri()) {
                                let known = Url::parse(&uri)
                                    .ok()
                                    .and_then(|url| guard_of.as_ref()?.proxy.failure(&url));
                                refused.set(Some(known.unwrap_or(Failure::Other)));
                                site.replace(Url::parse(&uri).ok());
                            }
                            return true;
                        }
                    }
                    response.is_some_and(|policy| {
                        let Some(request) = policy.request().and_then(|r| r.uri()) else {
                            return false;
                        };
                        let Some(uri) = policy.response().and_then(|r| r.uri()) else {
                            return false;
                        };
                        if live && policy.is_main_frame_main_resource() {
                            // The guard lets no such answer through. This is for the day that it does.
                            if secure(&uri).is_some() {
                                refused.set(Some(Failure::NoSecureConnection));
                                site.replace(Url::parse(&uri).ok());
                                return false;
                            }
                        }
                        policy.is_mime_type_supported()
                            && within(&origin, &request)
                            && (uri == request || within(&origin, &uri))
                    })
                }
                _ => false,
            };
            if approved {
                decision.use_();
            } else {
                decision.ignore();
                denied(page, gesture);
            }
            true
        });
        if let Some(find) = view.find_controller() {
            let tx = channel.clone();
            find.connect_found_text(move |_, count| {
                let _ = tx.send_event(Action::Matches(id, Some(count)));
            });
            let tx = channel.clone();
            find.connect_failed_to_find_text(move |_| {
                let _ = tx.send_event(Action::Matches(id, Some(0)));
            });
        }
        let error = failed.clone();
        let visited = Rc::new(Cell::new(false));
        let record = visited.clone();
        let ready = committed.clone();
        let ever = arrived.clone();
        let tries = upgraded.clone();
        let changed = notify.clone();
        let active_picker = picker.clone();
        let active_guard = guard.clone();
        let files = downloads.clone();
        let warning = blocked.clone();
        let asked = questions.clone();
        // A response that becomes a download finishes without replacing the previous page.
        let new_document = Rc::new(Cell::new(false));
        let loaded = new_document.clone();
        let hand = touch.clone();
        view.connect_load_changed(move |page, event| {
            match event {
                webkit2gtk::LoadEvent::Started => {
                    hand.start();
                    loaded.set(false);
                    if let Some(picker) = &active_picker {
                        picker.cancel();
                    }
                    if let Some(find) = page.find_controller() {
                        find.search_finish();
                    }
                    warning.set(false);
                    asked.refuse_all();
                    asked.quiet.set(false);
                    error.set(None);
                    record.set(false);
                }
                webkit2gtk::LoadEvent::Committed => {
                    hand.arrive();
                    active_guard.stay();
                    if let Some(files) = &files {
                        files.settle();
                    }
                    tries.take();
                    // Show the origin that owns the visible document. The
                    // provisional URI can already name another site.
                    let url = arrival(page);
                    ever.set(ever.get() || url.is_some());
                    loaded.set(url.is_some());
                    ready.replace(url);
                }
                webkit2gtk::LoadEvent::Finished if error.get().is_none() => record.set(loaded.replace(false)),
                _ => {}
            }
            changed();
        });
        let error = failed.clone();
        let changed = notify.clone();
        let guard_of = maker.profile.clone();
        let site = missed.clone();
        let tries = upgraded.clone();
        view.connect_load_failed(move |page, _, address, failure| {
            new_document.set(false);
            // Cancelled by the person, by a newer address or because the answer became a download.
            if !failure.matches(webkit2gtk::PolicyError::FrameLoadInterruptedByPolicyChange)
                && !failure.matches(webkit2gtk::NetworkError::Cancelled)
            {
                let known = Url::parse(address)
                    .ok()
                    .and_then(|url| guard_of.as_ref()?.proxy.failure(&url));
                let mut reason = known.unwrap_or(Failure::Other);
                let mut tried = tries.take();
                // The guard refuses a page without encryption, so the encrypted one is tried. Sites that keep sending
                // it back have none. One more click on the same link is no such site.
                let again = reason == Failure::NoSecureConnection && tried.len() < MOST_UPGRADES;
                if let Some(url) = secure(address).filter(|_| again) {
                    tried.push(url.clone());
                    tries.replace(tried);
                    page.load_uri(url.as_str());
                    return true;
                }
                if reason == Failure::Other && tried.last().is_some_and(|url| url.as_str() == address) {
                    reason = Failure::NoSecureConnection;
                }
                error.set(Some(reason));
                site.replace(Url::parse(address).ok());
            }
            changed();
            true
        });
        // There is no way past a bad certificate.
        let error = failed.clone();
        let changed = notify.clone();
        let site = missed.clone();
        let tries = upgraded.clone();
        view.connect_load_failed_with_tls_errors(move |_, address, _, _| {
            tries.take();
            error.set(Some(Failure::Certificate));
            site.replace(Url::parse(address).ok());
            changed();
            true
        });
        let error = failed.clone();
        let changed = notify.clone();
        let asked = questions.clone();
        let site = missed.clone();
        view.connect_web_process_terminated(move |_, _| {
            asked.refuse_all();
            error.set(Some(Failure::Stopped));
            site.take();
            changed();
        });
        for property in ["title", "estimated-load-progress", "is-playing-audio"] {
            let changed = notify.clone();
            view.connect_notify_local(Some(property), move |_, _| changed());
        }
        let current = committed.clone();
        let files = downloads.clone();
        view.connect_uri_notify(move |page| {
            if let Some(url) = current_uri(page) {
                let same = current
                    .borrow()
                    .as_ref()
                    .is_some_and(|last| last.origin() == url.origin());
                if !page.is_loading() && same {
                    let place = |mut url: Url| {
                        url.set_fragment(None);
                        url
                    };
                    let last = current.replace(Some(url.clone()));
                    // Some websites go to another page without a new document.
                    let turned = last.map(place) != Some(place(url));
                    if let Some(files) = files.as_ref().filter(|_| turned) {
                        files.turn();
                    }
                }
            }
            notify()
        });
        maker.body.pack_start(&view, true, true, 0);
        Ok(Self {
            id,
            mode: maker.mode,
            view,
            writing,
            picker,
            guard,
            closed,
            links,
            downloads,
            questions,
            maker,
            failed,
            missed,
            blocked,
            committed,
            arrived,
            upgraded,
            visited,
            pending,
            darkened: RefCell::default(),
            touch,
            print,
        })
    }

    pub(in crate::browser) fn find(&self, command: &str) {
        use webkit2gtk::FindOptions;
        let Some(controller) = self.view.find_controller() else {
            return;
        };
        match command {
            "find-next" => controller.search_next(),
            "find-prev" => controller.search_previous(),
            "find-close" => {
                controller.search_finish();
                self.view.grab_focus();
            }
            _ => {
                if let Some(text) = command.strip_prefix("find:") {
                    controller.search(
                        text,
                        (FindOptions::CASE_INSENSITIVE | FindOptions::WRAP_AROUND).bits(),
                        u32::MAX,
                    );
                }
            }
        }
    }

    pub(in crate::browser) fn changed(&self) -> bool {
        self.pending.set(false);
        self.visited.replace(false)
    }
    pub(super) fn status(&self) -> Status {
        Status {
            url: self.committed.borrow().clone(),
            loading: self.view.is_loading(),
            back: self.view.can_go_back(),
            forward: self.view.can_go_forward(),
            failure: self.failed.get(),
            missed: self.missed.borrow().as_ref().and_then(Url::host_str).map(str::to_owned),
            blocked: self.blocked.get(),
            title: self.view.title().unwrap_or_default().chars().take(200).collect(),
            progress: self.view.estimated_load_progress(),
            playing: self.view.is_playing_audio(),
        }
    }
    /// WebKitGTK goes back to the page before when it reloads after a failure.
    fn retry(&self) -> Option<Url> {
        let reason = self.failed.get()?;
        self.missed
            .borrow()
            .clone()
            .filter(|_| !crate::browser::navigation::refused(reason))
    }
    pub(super) fn navigate(&self, step: Movement) {
        self.upgraded.take();
        if let (Movement::Reload | Movement::ReloadFresh, Some(url)) = (&step, self.retry()) {
            return self.view.load_uri(url.as_str());
        }
        match step {
            Movement::Back => self.view.go_back(),
            Movement::Forward => self.view.go_forward(),
            Movement::Reload => self.view.reload(),
            Movement::ReloadFresh => self.view.reload_bypass_cache(),
            // The dialog holds the window up until it closes. The menu needs a moment to go away first.
            Movement::Print => {
                let (view, print) = (self.view.clone(), self.print.clone());
                gtk::glib::timeout_add_local_once(Duration::from_millis(150), move || {
                    let window = view.toplevel().and_then(|w| w.downcast::<gtk::Window>().ok());
                    if view.is_drawable() {
                        let operation = PrintOperation::new(&view);
                        print.set(Some(&operation));
                        operation.run_dialog(window.as_ref());
                    }
                });
            }
            Movement::Stop => self.view.stop_loading(),
            Movement::Export(what) => {
                if let (Some(files), Some(url)) = (&self.downloads, &*self.committed.borrow()) {
                    files.export(what, &self.view.title().unwrap_or_default(), url);
                }
            }
        }
    }
    pub(super) fn mute(&self, value: bool) {
        self.view.set_is_muted(value);
    }
    pub(super) fn muted(&self) -> bool {
        self.view.is_muted()
    }

    pub(super) fn show(&self, visible: bool) {
        if self.view.is_visible() != visible {
            if !visible {
                self.guard.stay();
                self.questions.refuse_all();
                if let Some(picker) = &self.picker {
                    picker.cancel();
                }
                if let Some(find) = self.view.find_controller() {
                    find.search_finish();
                }
            }
            self.view.set_visible(visible);
        }
    }
    pub(super) fn zoom(&self, level: f64) {
        self.view.set_zoom_level(level);
    }
}

impl NativeSession for Session {
    fn mode(&self) -> SessionMode {
        self.mode
    }
    fn status(&self) -> Status {
        Session::status(self)
    }
    fn arrived(&self) -> bool {
        self.arrived.get()
    }
    fn navigate(&self, url: &Url) -> bool {
        if self.mode != SessionMode::PublicBrowse || !public_destination(url) {
            return false;
        }
        self.upgraded.take();
        self.view.load_uri(url.as_str());
        true
    }
    fn move_history(&self, step: Movement) {
        Session::navigate(self, step)
    }
    fn show(&self, visible: bool) {
        Session::show(self, visible)
    }
    fn reorder_in(&self, container: &gtk::Box, position: i32) {
        container.reorder_child(&self.view, position);
    }
    fn set_zoom(&self, level: f64) {
        Session::zoom(self, level)
    }
    fn set_darkened(&self, hosts: &[String]) {
        if *self.darkened.borrow() == hosts {
            return;
        }
        let Some(manager) = self.view.user_content_manager() else {
            return;
        };
        manager.remove_all_style_sheets();
        // An empty list of sites would mean every site.
        if !hosts.is_empty() {
            let sites: Vec<String> = hosts.iter().map(|host| format!("*://{host}/*")).collect();
            let sites: Vec<&str> = sites.iter().map(String::as_str).collect();
            manager.add_style_sheet(&UserStyleSheet::new(
                web_engine::DARK,
                UserContentInjectedFrames::TopFrame,
                UserStyleLevel::User,
                &sites,
                &[],
            ));
        }
        self.darkened.replace(hosts.to_vec());
    }
    fn set_muted(&self, muted: bool) {
        Session::mute(self, muted)
    }
    fn muted(&self) -> bool {
        Session::muted(self)
    }
    fn set_writing_enabled(&self, enabled: bool) {
        self.writing.set(enabled);
    }
    fn untouched(&self) -> bool {
        !self.touch.touched() && !HELPERS.with(Helpers::possible)
    }
    fn occupied(&self) -> bool {
        // A page in view can have a question, a window for files or the whole screen. `show` ends them when it goes.
        self.view.is_visible()
            || self.guard.asks()
            || self.guard.closing.get().is_some()
            || !self.questions.waiting.borrow().is_empty()
            || self.print.upgrade().is_some()
            || self.view.is_playing_audio()
            || self.view.is_loading()
            || self.failed.get().is_some()
            || self.downloading()
    }
    fn place(&self) -> Option<Place> {
        // Without the pages before it, a page cannot send a form again when a person goes back.
        if self.touch.sent() {
            return None;
        }
        Some(Rc::new(Asleep {
            state: self.view.session_state()?,
            touched: self.touch.touched(),
        }))
    }
    fn source(&self, done: Box<dyn FnOnce(Option<String>)>) {
        crate::browser::selection::source(&self.view, done);
    }
    fn quiet(&self) {
        self.questions.quiet.set(true);
        self.questions.refuse_all();
    }
    fn downloading(&self) -> bool {
        self.downloads.as_ref().is_some_and(|d| d.busy())
    }
    fn downloads(&self) -> serde_json::Value {
        self.downloads
            .as_ref()
            .map_or_else(|| serde_json::json!([]), |d| d.snapshot())
    }
    fn change_download(&self, id: u64, step: Step) {
        let Some(downloads) = &self.downloads else { return };
        match step {
            Step::Cancel => downloads.cancel(id),
            Step::Dismiss => downloads.dismiss(id),
            Step::Show => downloads.reveal(id),
            Step::Open => downloads.open(id),
        }
    }
    fn stop_downloads(&self) {
        if let Some(downloads) = &self.downloads {
            downloads.cancel_all();
        }
    }
    fn acknowledge_download(&self) {
        if let Some(downloads) = &self.downloads {
            downloads.acknowledge();
        }
    }
    fn find(&self, command: &str) {
        Session::find(self, command)
    }
    fn changed(&self) -> bool {
        Session::changed(self)
    }
    fn focus_content(&self) {
        self.view.grab_focus();
    }
    fn link_revision_current(&self, revision: u64) -> bool {
        self.links.as_ref().is_some_and(|l| l.current(revision))
    }
    fn read_site_selection(&self, serial: u64, proxy: EventLoopProxy<Action>) {
        crate::browser::selection::read(&self.view, serial, proxy);
    }
    fn close(&self) -> Closing {
        let gone =
            self.closed.get() || self.failed.get() == Some(Failure::Stopped) || self.committed.borrow().is_none();
        if self.mode != SessionMode::PublicBrowse || gone {
            return Closing::Free;
        }
        let asked = self.guard.closing.replace(Some(Instant::now()));
        if self.guard.asks() {
            return Closing::Prompted;
        }
        if let Some(since) = asked {
            self.guard.closing.set(asked);
            return if since.elapsed() < SILENT_AFTER {
                Closing::Asked
            } else {
                Closing::Silent
            };
        }
        self.view.try_close();
        // The page handles this after the request, so an answer means that it had nothing to ask.
        let (guard, now) = (Rc::downgrade(&self.guard), self.guard.closing.get());
        crate::browser::selection::after_all(&self.view, move || {
            if let Some(guard) = guard.upgrade() {
                guard.answered(now);
            }
        });
        Closing::Asked
    }
    fn stay(&self) {
        self.closed.set(false);
        self.guard.keep();
    }
    fn answer(&self, question: u64, answer: Answer) {
        // The words went into the toolbar, so no key in the page tells of them. A No can come from the application.
        if !matches!(answer, Answer::No) {
            self.touch.press();
        }
        self.questions.answer(question, answer);
    }
    fn finish_site_selection(&self, serial: u64, replacement: Option<String>, proxy: EventLoopProxy<Action>) {
        if replacement.is_some() {
            self.touch.press();
        }
        crate::browser::selection::finish(&self.view, serial, replacement, proxy);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.guard.stay();
        self.questions.refuse_all();
        if let Some(picker) = &self.picker {
            picker.cancel();
        }
        if let Some(downloads) = &self.downloads {
            downloads.cancel_all();
        }
        self.view.stop_loading();
        if let Some(container) = self.view.parent().and_then(|p| p.downcast::<gtk::Container>().ok()) {
            container.remove(&self.view);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_erasing_the_password_site_or_profile_ends_other_session_cookies() {
        let mut hosts = Some(HashSet::new());
        remember_auth(&mut hosts, "Login.Example.org.");
        let mut erase = Erase {
            site: Some("ample.org".into()),
            hours: None,
            kind: EraseKind::All,
        };
        assert!(!forget_passwords(&erase, &mut hosts));
        erase.site = Some("other.example.org".into());
        assert!(!forget_passwords(&erase, &mut hosts));
        erase.site = Some("example.org".into());
        assert!(forget_passwords(&erase, &mut hosts));
        assert!(!forget_passwords(&erase, &mut hosts));

        remember_auth(&mut hosts, "login_service.example.org");
        assert!(forget_passwords(&erase, &mut hosts));

        remember_auth(&mut hosts, "example.org");
        erase.site = None;
        erase.kind = EraseKind::Cache;
        assert!(!forget_passwords(&erase, &mut hosts));
        assert!(hosts.as_ref().unwrap().contains("example.org"));
        erase.kind = EraseKind::Cookies;
        assert!(forget_passwords(&erase, &mut hosts));
        assert!(hosts.unwrap().is_empty());
    }

    #[test]
    fn too_many_password_sites_never_leave_a_password_behind() {
        let mut hosts = Some(HashSet::new());
        for i in 0..MAX_HOSTS {
            remember_auth(&mut hosts, &format!("site{i}.org"));
        }
        remember_auth(&mut hosts, "site0.org");
        let erase = Erase {
            site: Some("extra.org".into()),
            hours: None,
            kind: EraseKind::All,
        };
        assert!(!forget_passwords(&erase, &mut hosts));
        remember_auth(&mut hosts, "extra.org");
        assert!(hosts.is_none());
        assert!(forget_passwords(&erase, &mut hosts));
        assert!(hosts.unwrap().is_empty());
    }

    #[test]
    fn sandbox_helpers_need_execute_permission() {
        let temp = tempfile::NamedTempFile::new().unwrap();
        assert!(sandbox_helper(&std::env::current_exe().unwrap()));
        assert!(!sandbox_helper(temp.path().parent().unwrap()));
        assert!(!sandbox_helper(temp.path()));
    }

    #[test]
    fn a_page_opens_ordinary_addresses_and_never_this_computer_or_the_network() {
        let origin = Url::parse("https://example.org/class").unwrap();
        for open in [
            "https://other.example.org/lesson?part=2",
            "https://www.google.com/search?q=backup+codes",
            "https://example.org/?ticket=sample&state=1",
            "https://example.org/wiki/Rust#History",
            "https://example.org/@name",
            "https://example.org/session",
            "https://example.org/commit/690d8a23690d8a23690d8a23690d8a23690d8a23",
            "https://other.example.org:8443/",
            "about:srcdoc",
        ] {
            assert!(within(&origin, open), "{open}");
        }
        for denied in [
            "http://localhost:8000/",
            "https://localhost/",
            "https://printer/",
            "https://nas.local/",
            "https://127.0.0.1/",
            "https://127.1/",
            "https://[::1]/",
            "https://192.168.1.1/",
            "file:///tmp/file",
            "qhcontrols://localhost/",
        ] {
            assert!(!within(&origin, denied), "{denied}");
        }
        assert_eq!(
            secure("http://example.org/a").unwrap().as_str(),
            "https://example.org/a"
        );
        assert!(secure("http://localhost:8000/").is_none());
    }

    #[test]
    fn only_same_project_navigation_is_allowed() {
        let origin = Url::parse("http://localhost:8000/class").unwrap();
        assert!(within(&origin, "http://localhost:8000/lesson"));
        for denied in [
            "http://localhost:8000/api/messages",
            "http://localhost:8000/call/run",
            "http://localhost:8000/%63all/run",
            "http://localhost:8001/",
            "https://localhost:8000/",
            "http://user@localhost:8000/",
            "http://127.0.0.1:8000/",
            "file:///tmp/file",
            "qhcontrols://localhost/",
            "tauri://localhost/",
            "blob:http://localhost:8000/id",
        ] {
            assert!(!within(&origin, denied));
        }
    }
}
