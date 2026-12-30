use super::{
    public_destination, public_navigation, BackendCapabilities, BackendError, Intent, IsolationMode, NativeSession,
    NativeSessionBackend, ProbeResult, SessionMode, SessionSpec, UnsupportedReason, MIN_WEBKITGTK_VERSION,
};
use crate::browser::project::{Movement, Status};
use crate::browser::{
    attachments::Picker,
    downloads::Downloads,
    keys_gtk,
    leave::Guard,
    link_gtk::{LinkDecision, Links},
    local_proxy::{permitted, LocalProxy},
    public_proxy::PublicProxy,
    reader, Action, Host, Result,
};
use gtk::prelude::*;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use tao::event_loop::EventLoopProxy;
use tauri::Url;
use webkit2gtk::{
    DownloadExt, FileChooserRequestExt, FindControllerExt, NavigationPolicyDecision, NavigationPolicyDecisionExt,
    NavigationType, NetworkProxyMode, NetworkProxySettings, PermissionRequestExt, PolicyDecisionExt,
    PolicyDecisionType, ResponsePolicyDecision, ResponsePolicyDecisionExt, SettingsExt, URIRequestExt, URIResponseExt,
    UserContentInjectedFrames, UserContentManagerExt, UserStyleLevel, UserStyleSheet, WebContext, WebContextExt,
    WebView, WebViewExt, WebsiteDataManagerExt,
};

/// Pictures and films are turned back, so they keep their colours.
const DARK: &str =
    "@media not (forced-colors:active){html{background:#fff;filter:invert(.9) hue-rotate(180deg)!important}
img,video{filter:invert(1) hue-rotate(180deg)!important}}";

pub(super) struct LinuxBackend;

impl LinuxBackend {
    const CAPABILITIES: BackendCapabilities = BackendCapabilities {
        ephemeral: true,
        isolated_persistent: false,
        local_project: true,
        public_browse: true,
        downloads: true,
        find_in_page: true,
        site_writing: true,
        mute: true,
        denies_media_permissions: true,
    };
}

fn sandbox_helper(path: &std::path::Path) -> bool {
    // Absolute paths make GLib check execute access without searching PATH.
    path.is_absolute() && path.is_file() && gtk::glib::find_program_in_path(path).is_some()
}

impl NativeSessionBackend for LinuxBackend {
    fn probe(&self, url: &Url) -> ProbeResult {
        if env!("QUIREHUT_BROWSER_MODE") != "live" {
            return ProbeResult::Unsupported(UnsupportedReason::SandboxUnavailable("Interactive browsing is off"));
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
                "WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS is set",
            ));
        }
        if !["/usr/bin/bwrap", "/usr/bin/xdg-dbus-proxy"]
            .iter()
            .all(|p| sandbox_helper(std::path::Path::new(p)))
        {
            return ProbeResult::Unsupported(UnsupportedReason::SandboxUnavailable(
                "bwrap or xdg-dbus-proxy is missing or not executable",
            ));
        }
        if !permitted(url) && public_destination(url).is_none() {
            return ProbeResult::Unsupported(UnsupportedReason::UrlNotPermitted);
        }
        ProbeResult::Supported(Self::CAPABILITIES)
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
        if spec.isolation != IsolationMode::Ephemeral {
            return Err(BackendError(
                "Persistent isolated profiles are not yet enabled on Linux.".into(),
            ));
        }
        let session = Session::open(host, &spec.url, proxy, spec.tab_id, spec.mode).map_err(BackendError::from)?;
        Ok(Box::new(session))
    }
}

pub(super) struct Session {
    mode: SessionMode,
    start: Url,
    search: Rc<SearchApproval>,
    pub(in crate::browser) view: WebView,
    pub(in crate::browser) writing: Rc<Cell<bool>>,
    picker: Option<Rc<Picker>>,
    guard: Rc<Guard>,
    pub(in crate::browser) links: Option<Rc<Links>>,
    pub(in crate::browser) downloads: Option<Rc<Downloads>>,
    _local: Option<LocalProxy>,
    _public: Option<PublicProxy>,
    failed: Rc<Cell<bool>>,
    blocked: Rc<Cell<bool>>,
    committed: Rc<RefCell<Option<Url>>>,
    visited: Rc<Cell<bool>>,
    origin_changed: Rc<Cell<bool>>,
    pending: Rc<Cell<bool>>,
    darkened: RefCell<Vec<String>>,
}

// Only a reviewed load_uri may start a sensitive search. WebKit asks twice:
// once before sending the request and again before showing its response.
#[derive(Default)]
struct SearchApproval {
    request: Cell<Option<Url>>,
    response: Cell<Option<Url>>,
}

impl SearchApproval {
    fn reviewed_load(&self, url: &Url) -> bool {
        self.clear();
        let Some(intent) = public_destination(url) else {
            return false;
        };
        if let Intent::Search(url) = intent {
            self.request.set(Some(url));
        }
        true
    }

    fn clear(&self) {
        self.request.set(None);
        self.response.set(None);
    }

    fn action(&self, uri: &str, method: Option<&str>, kind: NavigationType, redirect: bool) -> bool {
        self.response.set(None);
        let Some(url) = self.request.take() else { return false };
        if redirect || kind != NavigationType::Other || method != Some("GET") || uri != url.as_str() {
            return false;
        }
        self.response.set(Some(url));
        true
    }

    fn response(&self, request: &str, response: &str, main: bool) -> bool {
        main && self
            .response
            .take()
            .is_some_and(|url| request == url.as_str() && response == request)
    }
}

fn within(origin: &Url, uri: &str) -> bool {
    uri.len() <= 4096
        && Url::parse(uri).is_ok_and(|url| match origin.scheme() {
            "https" => public_navigation(&url),
            "http" => url.origin() == origin.origin() && permitted(&url),
            _ => false,
        })
}

// A same-document change can contain a sign-in fragment. Report the actual
// location for handoff checks; this is not permission to navigate to it.
fn current_uri(page: &WebView) -> Option<Url> {
    page.uri()
        .and_then(|u| Url::parse(&u).ok())
        .filter(|u| reader::allowed(u) || permitted(u))
}

impl Session {
    fn open(host: &Host, url: &Url, channel: EventLoopProxy<Action>, id: u64, mode: SessionMode) -> Result<Self> {
        if !LinuxBackend.probe(url).is_supported() {
            return Err("The project sandbox is unavailable.".into());
        }
        let context = WebContext::new_ephemeral();
        context.set_sandbox_enabled(true);
        if !context.is_sandbox_enabled() || !context.is_ephemeral() {
            return Err("This project needs a temporary sandboxed profile.".into());
        }
        let manager = context
            .website_data_manager()
            .ok_or("No temporary WebKit data manager")?;
        let live = mode == SessionMode::PublicBrowse;
        let local = (!live).then(|| LocalProxy::start(url)).transpose()?;
        let public = live.then(PublicProxy::start).transpose()?;
        let endpoint = local
            .as_ref()
            .map(LocalProxy::address)
            .or_else(|| public.as_ref().map(PublicProxy::address))
            .ok_or("Missing network profile")?;
        let mut proxy = NetworkProxySettings::new(Some(&endpoint), &[]);
        manager.set_network_proxy_settings(NetworkProxyMode::Custom, Some(&mut proxy));
        let view = WebView::with_context(&context);
        let settings = WebViewExt::settings(&view).ok_or("Missing project settings")?;
        // Some site workarounds change the browser identity. The setter returns
        // no status, so check the view's settings before its first request.
        settings.set_enable_site_specific_quirks(false);
        if settings.enables_site_specific_quirks() {
            return Err("WebKit could not disable site-specific overrides. Use your default browser instead.".into());
        }
        let downloads = if live {
            Some(Downloads::install(&context, &view, id, channel.clone()))
        } else {
            context.connect_download_started(|_, d| d.cancel());
            None
        };
        settings.set_allow_file_access_from_file_urls(false);
        settings.set_allow_universal_access_from_file_urls(false);
        settings.set_allow_top_navigation_to_data_urls(false);
        settings.set_enable_developer_extras(false);
        settings.set_enable_media(live);
        settings.set_media_playback_requires_user_gesture(true);
        settings.set_enable_media_stream(false);
        settings.set_enable_webrtc(false);
        settings.set_enable_webgl(false);
        settings.set_enable_fullscreen(false);
        settings.set_javascript_can_access_clipboard(false);
        settings.set_javascript_can_open_windows_automatically(false);
        settings.set_allow_modal_dialogs(false);
        // Recent versions no longer support prefetching. Earlier versions
        // still expose the switch and must not perform speculative lookups.
        #[allow(deprecated)]
        settings.set_enable_dns_prefetching(false);
        view.drag_dest_unset();
        keys_gtk::watch(&view, id, channel.clone());
        let pending = Rc::new(Cell::new(false));
        let queued = pending.clone();
        let events = channel.clone();
        let notify = move || {
            if !queued.replace(true) {
                let _ = events.send_event(Action::PageChanged(id));
            }
        };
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
        view.connect_create(move |page, action| {
            popup(page, action.is_user_gesture());
            None
        });
        view.connect_enter_fullscreen(|_| true);
        let links = live.then(|| Links::install(&view, id, channel.clone()));
        let writing = super::super::selection::install(&view, channel.clone(), id, links.clone());
        if let Some(relay) = &public {
            relay.install_auth(&view);
        } else if let Some(relay) = &local {
            relay.install_auth(&view);
        }
        // Contract invariant (wry #1918): explicitly deny all media/device/notification permissions.
        view.connect_permission_request(|_, r| {
            r.deny();
            true
        });
        let picker = if live {
            Some(Picker::install(&view))
        } else {
            view.connect_run_file_chooser(|_, r| {
                r.cancel();
                true
            });
            None
        };
        let guard = Guard::install(&view);
        view.connect_show_notification(|_, _| true);
        let start = url.join("/")?;
        let origin = start.clone();
        let search = Rc::new(SearchApproval::default());
        let approval = search.clone();
        let transfers = downloads.clone();
        let clicks = links.clone();
        view.connect_decide_policy(move |page, decision, kind| {
            let mut gesture = false;
            let approved = match kind {
                PolicyDecisionType::NavigationAction | PolicyDecisionType::NewWindowAction => decision
                    .downcast_ref::<NavigationPolicyDecision>()
                    .and_then(|p| p.navigation_action())
                    .is_some_and(|mut action| {
                        gesture = action.is_user_gesture();
                        if let Some(result) = clicks.as_ref().and_then(|c| c.modified(page, &mut action)) {
                            gesture &= matches!(result, LinkDecision::Block);
                            return false;
                        }
                        if kind == PolicyDecisionType::NewWindowAction {
                            return false;
                        }
                        // Direct clicks check the full attachment address before
                        // removing a fragment. Ordinary navigation never does.
                        let Some(request) = action.request() else { return false };
                        let Some(uri) = request.uri() else { return false };
                        let method = request.http_method();
                        let download = transfers
                            .as_ref()
                            .is_some_and(|d| d.navigation(page, &mut action, &uri, method.as_deref()));
                        let reviewed =
                            approval.action(&uri, method.as_deref(), action.navigation_type(), action.is_redirect());
                        reviewed || download || within(&origin, &uri)
                    }),
                PolicyDecisionType::Response => {
                    let response = decision.downcast_ref::<ResponsePolicyDecision>();
                    if let (Some(downloads), Some(policy)) = (&transfers, response) {
                        if downloads.response(page, policy) {
                            approval.clear();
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
                        let reviewed = approval.response(&request, &uri, policy.is_main_frame_main_resource());
                        policy.is_mime_type_supported()
                            && (reviewed || within(&origin, &request) && (uri == request || within(&origin, &uri)))
                    })
                }
                _ => false,
            };
            if approved {
                decision.use_();
            } else {
                approval.clear();
                // Retire any unspent click without cancelling an ongoing save.
                let retire = kind == PolicyDecisionType::NavigationAction
                    || decision
                        .downcast_ref::<ResponsePolicyDecision>()
                        .is_some_and(|p| p.is_main_frame_main_resource());
                if let Some(downloads) = transfers.as_ref().filter(|d| retire && !d.busy()) {
                    downloads.hide();
                }
                decision.ignore();
                denied(page, gesture);
            }
            true
        });
        if let Some(find) = view.find_controller() {
            let tx = channel.clone();
            find.connect_found_text(move |_, count| {
                let _ = tx.send_event(Action::Matches(id, count));
            });
            let tx = channel.clone();
            find.connect_failed_to_find_text(move |_| {
                let _ = tx.send_event(Action::Matches(id, 0));
            });
        }
        let failed = Rc::new(Cell::new(false));
        let error = failed.clone();
        let committed = Rc::new(RefCell::new(None));
        let visited = Rc::new(Cell::new(false));
        let record = visited.clone();
        let origin_changed = Rc::new(Cell::new(false));
        let redirected = origin_changed.clone();
        let ready = committed.clone();
        let changed = notify.clone();
        let active_picker = picker.clone();
        let active_guard = guard.clone();
        let warning = blocked.clone();
        let approval = search.clone();
        view.connect_load_changed(move |page, event| {
            if event != webkit2gtk::LoadEvent::Started {
                approval.clear();
            }
            match event {
                webkit2gtk::LoadEvent::Started => {
                    if let Some(picker) = &active_picker {
                        picker.cancel();
                    }
                    if let Some(find) = page.find_controller() {
                        find.search_finish();
                    }
                    warning.set(false);
                    error.set(false);
                    record.set(false);
                }
                webkit2gtk::LoadEvent::Committed => {
                    active_guard.stay();
                    // Show the origin that owns the visible document. The
                    // provisional URI can already name another site.
                    let next = current_uri(page);
                    let previous = ready.replace(next.clone());
                    if previous.as_ref().map(Url::origin) != next.as_ref().map(Url::origin) {
                        redirected.set(true);
                    }
                }
                webkit2gtk::LoadEvent::Finished if !error.get() => record.set(true),
                _ => {}
            }
            changed();
        });
        let error = failed.clone();
        let changed = notify.clone();
        view.connect_load_failed(move |_, _, _, failure| {
            if failure.matches(webkit2gtk::PolicyError::FrameLoadInterruptedByPolicyChange) {
                changed();
                return true;
            }
            error.set(true);
            changed();
            true
        });
        let current = committed.clone();
        view.connect_uri_notify(move |page| {
            if let Some(url) = current_uri(page) {
                let same = current
                    .borrow()
                    .as_ref()
                    .is_some_and(|last| last.origin() == url.origin());
                if !page.is_loading() && same {
                    current.replace(Some(url));
                }
            }
            notify()
        });
        if live && !search.reviewed_load(url) {
            return Err("This destination is unavailable.".into());
        }
        host.body.pack_start(&view, true, true, 0);
        view.load_uri(url.as_str());
        Ok(Self {
            mode,
            start,
            search,
            view,
            writing,
            picker,
            guard,
            links,
            downloads,
            _local: local,
            _public: public,
            failed,
            blocked,
            committed,
            visited,
            origin_changed,
            pending,
            darkened: RefCell::default(),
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

    pub(in crate::browser) fn take_origin_change(&self) -> bool {
        self.origin_changed.replace(false)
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
            failed: self.failed.get(),
            blocked: self.blocked.get(),
        }
    }
    pub(super) fn navigate(&self, step: Movement) {
        self.search.clear();
        match step {
            Movement::Back => self.view.go_back(),
            Movement::Forward => self.view.go_forward(),
            // A script can rewrite its current URL without a new load. Reload
            // is not a destination review, even when the toolbar requested it.
            Movement::Reload
                if self.mode == SessionMode::PublicBrowse
                    && !self.view.uri().is_some_and(|uri| within(&self.start, &uri)) =>
            {
                self.blocked.set(true)
            }
            Movement::Reload => self.view.reload(),
            Movement::Stop => self.view.stop_loading(),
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
                self.search.clear();
                self.guard.stay();
                if let Some(downloads) = &self.downloads {
                    downloads.hide();
                }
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
    fn origin(&self) -> String {
        self.status()
            .url
            .as_ref()
            .unwrap_or(&self.start)
            .origin()
            .ascii_serialization()
    }
    fn navigate(&self, url: &Url) -> bool {
        if self.mode != SessionMode::PublicBrowse || !self.search.reviewed_load(url) {
            return false;
        }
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
                DARK,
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
    fn downloading(&self) -> bool {
        self.downloads.as_ref().is_some_and(|d| d.busy())
    }
    fn cancel_download(&self, _id: u64) {
        if let Some(downloads) = &self.downloads {
            downloads.cancel();
        }
    }
    fn download_snapshot(&self) -> serde_json::Value {
        self.downloads
            .as_ref()
            .map_or(serde_json::Value::Null, |d| d.snapshot())
    }
    fn dismiss_download(&self, _id: u64) {
        if let Some(downloads) = &self.downloads {
            downloads.dismiss();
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
    fn take_origin_change(&self) -> bool {
        Session::take_origin_change(self)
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
    fn finish_site_selection(&self, serial: u64, replacement: Option<String>, proxy: EventLoopProxy<Action>) {
        crate::browser::selection::finish(&self.view, serial, replacement, proxy);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.search.clear();
        self.guard.stay();
        if let Some(picker) = &self.picker {
            picker.cancel();
        }
        if let Some(downloads) = &self.downloads {
            downloads.cancel();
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
    fn sandbox_helpers_need_execute_permission() {
        let temp = tempfile::NamedTempFile::new().unwrap();
        assert!(sandbox_helper(&std::env::current_exe().unwrap()));
        assert!(!sandbox_helper(temp.path().parent().unwrap()));
        assert!(!sandbox_helper(temp.path()));
    }

    #[test]
    fn public_navigation_and_redirects_must_pass_the_opening_checks() {
        let origin = Url::parse("https://example.org/class").unwrap();
        assert!(within(&origin, "https://other.example.org/lesson?part=2"));
        assert!(within(&origin, "https://www.google.com/search?q=class+notes"));
        for denied in [
            "https://www.google.com/search?q=backup+codes",
            "https://www.google.com/search?lang=en&q=backup+codes",
            "https://www.google.com/search?%71=backup+codes",
            "https://example.org/?ticket=sample",
            "https://example.org/?%73tate=sample",
            "https://example.org/#private",
            "https://user@example.org/",
            "https://other.example.org:8443/",
            "http://localhost:8000/",
            "https://127.0.0.1/",
            "file:///tmp/file",
            "qhcontrols://localhost/",
        ] {
            assert!(!within(&origin, denied), "{denied}");
        }
    }

    #[test]
    fn a_reviewed_search_allows_one_exact_request_and_main_response() {
        let url = Url::parse("https://www.google.com/search?q=backup+codes").unwrap();
        let other = "https://www.google.com/search?q=recovery+phrase";
        let uri = url.as_str();
        let approval = SearchApproval::default();
        let load = || approval.action(uri, Some("GET"), NavigationType::Other, false);
        assert!(!load());
        assert!(approval.reviewed_load(&url));
        assert!(load());
        assert!(!approval.response(uri, uri, false));
        assert!(approval.response(uri, uri, true));
        assert!(!approval.response(uri, uri, true));
        assert!(!load());
        for (request, method, kind, redirect) in [
            (other, "GET", NavigationType::Other, false),
            (uri, "POST", NavigationType::Other, false),
            (uri, "GET", NavigationType::Other, true),
            (uri, "GET", NavigationType::LinkClicked, false),
            (uri, "GET", NavigationType::Reload, false),
            (uri, "GET", NavigationType::BackForward, false),
        ] {
            assert!(approval.reviewed_load(&url));
            assert!(!approval.action(request, Some(method), kind, redirect));
            assert!(!load());
            assert!(!approval.response(uri, uri, true));
        }
        assert!(approval.reviewed_load(&url));
        assert!(load());
        assert!(!approval.response(uri, other, true));
        assert!(!approval.response(uri, uri, true));
        assert!(approval.reviewed_load(&url));
        assert!(load());
        assert!(!load());
        assert!(!approval.response(uri, uri, true));
        assert!(approval.reviewed_load(&url));
        approval.clear();
        assert!(!load());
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
