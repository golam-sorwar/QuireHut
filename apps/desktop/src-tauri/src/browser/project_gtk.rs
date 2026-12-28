use super::super::{
    local_proxy::{permitted, LocalProxy},
    Host, Result,
};
use gtk::prelude::*;
use tauri::Url;
use webkit2gtk::{
    AuthenticationRequestExt, DownloadExt, FileChooserRequestExt, NavigationPolicyDecision,
    NavigationPolicyDecisionExt, NetworkProxyMode, NetworkProxySettings, PermissionRequestExt, PolicyDecisionExt,
    PolicyDecisionType, ResponsePolicyDecision, ResponsePolicyDecisionExt, SettingsExt, URIRequestExt, WebContext,
    WebContextExt, WebView, WebViewExt, WebsiteDataManagerExt,
};

pub(super) struct Session {
    view: WebView,
    _relay: LocalProxy,
}

pub(super) fn supported(url: &Url) -> bool {
    permitted(url)
        && std::env::var_os("WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS").is_none()
        && ["/usr/bin/bwrap", "/usr/bin/xdg-dbus-proxy"]
            .iter()
            .all(|p| std::path::Path::new(p).is_file())
}

fn within(origin: &Url, uri: &str) -> bool {
    Url::parse(uri).is_ok_and(|url| {
        url.scheme() == "http"
            && url.origin() == origin.origin()
            && url.username().is_empty()
            && url.password().is_none()
    })
}

impl Session {
    pub(super) fn open(host: &Host, url: &Url) -> Result<Self> {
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
        let relay = LocalProxy::start(url)?;
        let mut proxy = NetworkProxySettings::new(Some(&relay.address()), &[]);
        manager.set_network_proxy_settings(NetworkProxyMode::Custom, Some(&mut proxy));
        context.connect_download_started(|_, d| d.cancel());
        let view = WebView::with_context(&context);
        let settings = WebViewExt::settings(&view).ok_or("Missing project settings")?;
        settings.set_allow_file_access_from_file_urls(false);
        settings.set_allow_universal_access_from_file_urls(false);
        settings.set_allow_top_navigation_to_data_urls(false);
        settings.set_enable_developer_extras(false);
        settings.set_enable_media(false);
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
        view.connect_create(|_, _| None);
        view.connect_enter_fullscreen(|_| true);
        view.connect_context_menu(|_, _, _, _| true);
        view.connect_authenticate(|_, r| {
            r.cancel();
            true
        });
        view.connect_permission_request(|_, r| {
            r.deny();
            true
        });
        view.connect_run_file_chooser(|_, r| {
            r.cancel();
            true
        });
        view.connect_script_dialog(|_, _| true);
        view.connect_show_notification(|_, _| true);
        let origin = url.clone();
        view.connect_decide_policy(move |_, decision, kind| {
            let request = match kind {
                PolicyDecisionType::NavigationAction => decision
                    .downcast_ref::<NavigationPolicyDecision>()
                    .and_then(|p| p.navigation_action())
                    .and_then(|action| action.request()),
                PolicyDecisionType::Response => decision
                    .downcast_ref::<ResponsePolicyDecision>()
                    .filter(|p| p.is_mime_type_supported())
                    .and_then(|p| p.request()),
                _ => None,
            };
            if request.and_then(|r| r.uri()).is_some_and(|uri| within(&origin, &uri)) {
                decision.use_();
            } else {
                decision.ignore();
            }
            true
        });
        host.body.pack_start(&view, true, true, 0);
        view.load_uri(url.as_str());
        Ok(Self { view, _relay: relay })
    }

    pub(super) fn show(&self, visible: bool) {
        self.view.set_visible(visible);
    }
    pub(super) fn zoom(&self, level: f64) {
        self.view.set_zoom_level(level);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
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
