use super::super::{
    attachments::Picker,
    downloads::Downloads,
    leave::Guard,
    link_gtk::{LinkDecision, Links},
    local_proxy::{permitted, LocalProxy},
    public_proxy::PublicProxy,
    reader, Action, Host, Result,
};
use super::{Movement, Status};
use gtk::prelude::*;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use tao::event_loop::EventLoopProxy;
use tauri::Url;
use webkit2gtk::{
    DownloadExt, FileChooserRequestExt, FindControllerExt, NavigationPolicyDecision, NavigationPolicyDecisionExt,
    NetworkProxyMode, NetworkProxySettings, PermissionRequestExt, PolicyDecisionExt, PolicyDecisionType,
    ResponsePolicyDecision, ResponsePolicyDecisionExt, SettingsExt, URIRequestExt, WebContext, WebContextExt, WebView,
    WebViewExt, WebsiteDataManagerExt,
};

pub(in crate::browser) struct Session {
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
}

pub(super) fn supported(url: &Url) -> bool {
    // Waiting for a native Save dialog in decide-destination and evaluating
    // scripts in the named selection world both require WebKitGTK 2.40.
    // SAFETY: these version getters have no parameters or initialization
    // preconditions and return the version of the linked system library.
    let version = unsafe {
        (
            webkit2gtk::ffi::webkit_get_major_version(),
            webkit2gtk::ffi::webkit_get_minor_version(),
        )
    };
    version >= (2, 40)
        && (permitted(url) || reader::allowed(url))
        && std::env::var_os("WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS").is_none()
        && ["/usr/bin/bwrap", "/usr/bin/xdg-dbus-proxy"]
            .iter()
            .all(|p| std::path::Path::new(p).is_file())
}

fn within(origin: &Url, uri: &str) -> bool {
    Url::parse(uri).is_ok_and(|url| {
        if origin.scheme() == "https" {
            return reader::allowed(&url);
        }
        url.scheme() == "http"
            && url.origin() == origin.origin()
            && url.username().is_empty()
            && url.password().is_none()
    })
}

fn current_uri(page: &WebView) -> Option<Url> {
    page.uri()
        .and_then(|u| Url::parse(&u).ok())
        .filter(|u| reader::allowed(u) || permitted(u))
}

impl Session {
    pub(super) fn open(host: &Host, url: &Url, channel: EventLoopProxy<Action>, id: u64) -> Result<Self> {
        if !supported(url) {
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
        let live = reader::allowed(url);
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
        let downloads = if live {
            Some(Downloads::install(&context, &view, id, channel.clone()))
        } else {
            context.connect_download_started(|_, d| d.cancel());
            None
        };
        let settings = WebViewExt::settings(&view).ok_or("Missing project settings")?;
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
        // Only native keystrokes may leave the page. Never forward a script's
        // KeyboardEvent or arbitrary text from an input.
        let shortcuts = channel.clone();
        view.connect_key_press_event(move |page, event| {
            use gtk::{gdk::ModifierType, glib::Propagation};
            let mods = event.state();
            if !mods.contains(ModifierType::CONTROL_MASK)
                || mods.intersects(ModifierType::MOD1_MASK | ModifierType::SUPER_MASK)
            {
                return Propagation::Proceed;
            }
            let shift = mods.contains(ModifierType::SHIFT_MASK);
            let Some(key) = event.keyval().to_lower().to_unicode() else {
                return Propagation::Proceed;
            };
            if key == 'z' {
                page.execute_editing_command(if shift { "Redo" } else { "Undo" });
                return Propagation::Stop;
            }
            if (if shift { "apt+\t" } else { "tfhlkwdr0123456789-=+\t" }).contains(key) {
                let _ = shortcuts.send_event(Action::Shortcut(id, key, shift));
                return Propagation::Stop;
            }
            Propagation::Proceed
        });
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
        let origin = url.clone();
        let transfers = downloads.clone();
        let clicks = links.clone();
        view.connect_decide_policy(move |page, decision, kind| {
            let mut gesture = false;
            let request = match kind {
                PolicyDecisionType::NavigationAction | PolicyDecisionType::NewWindowAction => decision
                    .downcast_ref::<NavigationPolicyDecision>()
                    .and_then(|p| p.navigation_action())
                    .and_then(|mut action| {
                        gesture = action.is_user_gesture();
                        if let Some(result) = clicks.as_ref().and_then(|c| c.modified(page, &mut action)) {
                            gesture &= matches!(result, LinkDecision::Block);
                            return None;
                        }
                        if kind == PolicyDecisionType::NewWindowAction {
                            return None;
                        }
                        if let Some(downloads) = &transfers {
                            downloads.navigation(page, &mut action);
                        }
                        action.request()
                    }),
                PolicyDecisionType::Response => {
                    let response = decision.downcast_ref::<ResponsePolicyDecision>();
                    if let (Some(downloads), Some(policy)) = (&transfers, response) {
                        if downloads.response(page, policy) {
                            return true;
                        }
                    }
                    response
                        .filter(|p| p.is_mime_type_supported())
                        .and_then(|p| p.request())
                }
                _ => None,
            };
            if request.and_then(|r| r.uri()).is_some_and(|uri| within(&origin, &uri)) {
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
        view.connect_load_changed(move |page, event| {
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
        host.body.pack_start(&view, true, true, 0);
        view.load_uri(url.as_str());
        Ok(Self {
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
        match step {
            Movement::Back => self.view.go_back(),
            Movement::Forward => self.view.go_forward(),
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

impl Drop for Session {
    fn drop(&mut self) {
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
    fn only_same_project_navigation_is_allowed() {
        let origin = Url::parse("http://localhost:8000/class").unwrap();
        assert!(within(&origin, "http://localhost:8000/lesson"));
        for denied in [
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
