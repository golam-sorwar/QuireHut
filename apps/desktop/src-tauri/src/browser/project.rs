//! The interactive preview has no custom schemes, IPC or document handles.
//! A separate, ephemeral GTK context and a single-origin HTTP relay live and
//! die together. Builds without a verified backend expose no launch action.
use super::{library, reader, Action, Host};
use tao::event_loop::EventLoopProxy;
use tauri::Url;

#[cfg(all(target_os = "linux", feature = "project-preview"))]
#[path = "project_gtk.rs"]
mod native;

#[cfg(not(all(target_os = "linux", feature = "project-preview")))]
mod native {
    use super::*;
    pub(in crate::browser) struct Session;
    pub(super) fn supported(_: &Url) -> bool {
        false
    }
    impl Session {
        pub(super) fn open(_: &Host, _: &Url, _: EventLoopProxy<Action>, _: u64) -> super::super::Result<Self> {
            Err("Project sessions are unavailable on this build.".into())
        }
        pub(super) fn status(&self) -> Status {
            Status::default()
        }
        pub(super) fn navigate(&self, _: Movement) {}
        pub(super) fn mute(&self, _: bool) {}
        pub(super) fn muted(&self) -> bool {
            false
        }
        pub(super) fn show(&self, _: bool) {}
        pub(super) fn zoom(&self, _: f64) {}
    }
}

#[derive(Default)]
pub(super) struct Status {
    pub url: Option<Url>,
    pub loading: bool,
    pub back: bool,
    pub forward: bool,
    pub failed: bool,
    pub blocked: bool,
}
pub(super) enum Movement {
    Back,
    Forward,
    Reload,
    Stop,
}

pub(super) struct Project {
    start: Url,
    pub(super) session: native::Session,
}

// New sessions propose only a safe route from the committed document.
// Keep session-bearing queries, fragments and opaque paths in the source.
fn route(start: &Url, current: &Url) -> Option<Url> {
    let mut address = current.clone();
    address.set_query(None);
    address.set_fragment(None);
    if address.path_segments()?.any(library::opaque) {
        address.set_path("/");
    }
    if start.scheme() == "https" {
        return library::clean(&address);
    }
    #[cfg(all(target_os = "linux", feature = "project-preview"))]
    if address.origin() == start.origin() && super::local_proxy::permitted(&address) {
        return Some(address);
    }
    None
}

impl Project {
    pub fn duplicate_url(&self) -> Option<Url> {
        route(&self.start, &self.status().url?)
    }
    pub fn browse(&self, url: &Url) -> bool {
        if !self.live() || !reader::allowed(url) {
            return false;
        }
        #[cfg(all(target_os = "linux", feature = "project-preview"))]
        {
            use webkit2gtk::WebViewExt;
            self.session.view.load_uri(url.as_str());
            true
        }
        #[cfg(not(all(target_os = "linux", feature = "project-preview")))]
        {
            false
        }
    }

    pub fn supported(url: &Url) -> bool {
        native::supported(url)
    }
    pub fn enable_writing(&self, enabled: bool) {
        #[cfg(all(target_os = "linux", feature = "project-preview"))]
        self.session.writing.set(enabled);
        #[cfg(not(all(target_os = "linux", feature = "project-preview")))]
        let _ = enabled;
    }
    pub fn downloading(&self) -> bool {
        #[cfg(all(target_os = "linux", feature = "project-preview"))]
        {
            self.session.downloads.as_ref().is_some_and(|d| d.busy())
        }
        #[cfg(not(all(target_os = "linux", feature = "project-preview")))]
        {
            false
        }
    }
    pub fn download(&self) -> serde_json::Value {
        #[cfg(all(target_os = "linux", feature = "project-preview"))]
        if let Some(downloads) = &self.session.downloads {
            return downloads.snapshot();
        }
        serde_json::Value::Null
    }
    pub fn live(&self) -> bool {
        self.start.scheme() == "https"
    }
    pub fn status(&self) -> Status {
        self.session.status()
    }
    pub fn navigate(&self, step: Movement) {
        self.session.navigate(step)
    }
    pub fn mute(&self, muted: bool) {
        self.session.mute(muted)
    }
    pub fn muted(&self) -> bool {
        self.session.muted()
    }
    pub fn origin(&self) -> String {
        self.status()
            .url
            .as_ref()
            .unwrap_or(&self.start)
            .origin()
            .ascii_serialization()
    }
    pub fn open(host: &Host, url: &Url, proxy: EventLoopProxy<Action>, id: u64) -> super::Result<Self> {
        let session = native::Session::open(host, url, proxy, id)?;
        Ok(Self {
            start: url.join("/")?,
            session,
        })
    }
    pub fn show(&self, visible: bool) {
        self.session.show(visible)
    }
    pub fn zoom(&self, level: f64) {
        self.session.zoom(level)
    }
}

#[cfg(test)]
mod route_tests {
    use super::*;
    #[test]
    fn new_sessions_use_the_committed_route_without_replaying_secrets() {
        let start = Url::parse("https://example.org/first").unwrap();
        let now = Url::parse("https://other.example.org/inbox?view=mine#message").unwrap();
        assert_eq!(route(&start, &now).unwrap().as_str(), "https://other.example.org/inbox");
        let token = now.join("/reset/ticket").unwrap();
        assert_eq!(route(&start, &token).unwrap().as_str(), "https://other.example.org/");
        let local = Url::parse("http://localhost:8089/class").unwrap();
        assert!(route(&start, &local).is_none());
        assert!(route(&local, &now).is_none());
        assert!(route(&local, &Url::parse("http://localhost:8090/").unwrap()).is_none());
        #[cfg(all(target_os = "linux", feature = "project-preview"))]
        {
            let next = local.join("/two?role=1#x").unwrap();
            assert_eq!(route(&local, &next).unwrap().as_str(), "http://localhost:8089/two");
        }
    }
}
