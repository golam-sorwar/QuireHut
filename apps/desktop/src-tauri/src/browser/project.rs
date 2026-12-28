//! Interactive session facade owning a UI-thread-bound `Box<dyn NativeSession>`.
//! Platform-specific engine logic lives behind `browser::backend`.
#[cfg(any(test, all(target_os = "linux", feature = "project-preview")))]
use super::backend::IsolationMode;
use super::{
    backend::{self, NativeSession, SessionMode, SessionSpec},
    library, reader, Action, Host,
};
use tao::event_loop::EventLoopProxy;
use tauri::Url;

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
    session: Box<dyn NativeSession>,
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
    #[cfg(feature = "project-preview")]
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
        self.session.navigate(url)
    }

    pub fn supported(url: &Url) -> bool {
        backend::active().probe(url).is_supported()
    }

    pub fn enable_writing(&self, enabled: bool) {
        self.session.set_writing_enabled(enabled);
    }

    pub fn downloading(&self) -> bool {
        self.session.downloading()
    }

    pub fn download(&self) -> serde_json::Value {
        self.session.download_snapshot()
    }

    #[cfg(feature = "project-preview")]
    pub fn cancel_download(&self, id: u64) {
        self.session.cancel_download(id);
    }

    #[cfg(feature = "project-preview")]
    pub fn dismiss_download(&self, id: u64) {
        self.session.dismiss_download(id);
    }

    #[cfg(feature = "project-preview")]
    pub fn acknowledge_download(&self) {
        self.session.acknowledge_download();
    }

    #[cfg(feature = "project-preview")]
    pub fn find(&self, command: &str) {
        self.session.find(command);
    }

    #[cfg(feature = "project-preview")]
    pub fn take_origin_change(&self) -> bool {
        self.session.take_origin_change()
    }

    #[cfg(feature = "project-preview")]
    pub fn changed(&self) -> bool {
        self.session.changed()
    }

    #[cfg(feature = "project-preview")]
    pub fn focus_content(&self) {
        self.session.focus_content();
    }

    #[cfg(feature = "project-preview")]
    pub fn link_revision_current(&self, revision: u64) -> bool {
        self.session.link_revision_current(revision)
    }

    #[cfg(feature = "project-preview")]
    pub fn read_site_selection(&self, serial: u64, proxy: EventLoopProxy<Action>) {
        self.session.read_site_selection(serial, proxy);
    }

    #[cfg(feature = "project-preview")]
    pub fn finish_site_selection(&self, serial: u64, replacement: Option<String>, proxy: EventLoopProxy<Action>) {
        self.session.finish_site_selection(serial, replacement, proxy);
    }

    pub fn live(&self) -> bool {
        self.session.live()
    }

    pub fn status(&self) -> Status {
        self.session.status()
    }

    pub fn navigate(&self, step: Movement) {
        self.session.move_history(step);
    }

    pub fn darken(&self, hosts: &[String]) {
        self.session.set_darkened(hosts);
    }

    pub fn mute(&self, muted: bool) {
        self.session.set_muted(muted);
    }

    pub fn muted(&self) -> bool {
        self.session.muted()
    }

    pub fn origin(&self) -> String {
        self.session.origin()
    }

    pub fn open(host: &Host, url: &Url, proxy: EventLoopProxy<Action>, id: u64) -> super::Result<Self> {
        // Only the Linux preview backend tags its native session with the tab id.
        #[cfg(not(all(target_os = "linux", feature = "project-preview")))]
        let _ = id;
        let mode = if url.scheme() == "https" {
            SessionMode::PublicBrowse
        } else {
            SessionMode::LocalProject
        };
        let spec = SessionSpec {
            #[cfg(all(target_os = "linux", feature = "project-preview"))]
            tab_id: id,
            url: url.clone(),
            mode,
            #[cfg(any(test, all(target_os = "linux", feature = "project-preview")))]
            isolation: IsolationMode::Ephemeral,
        };
        let session = backend::active().open(host, spec, proxy)?;
        Ok(Self {
            start: url.join("/")?,
            session,
        })
    }

    pub fn show(&self, visible: bool) {
        self.session.show(visible);
    }

    #[cfg(not(target_os = "linux"))]
    pub fn set_bounds(&self, rect: wry::Rect) -> super::Result<()> {
        self.session.set_bounds(rect).map_err(Into::into)
    }

    #[cfg(target_os = "linux")]
    pub fn reorder_in(&self, container: &gtk::Box, position: i32) {
        self.session.reorder_in(container, position);
    }

    pub fn zoom(&self, level: f64) {
        self.session.set_zoom(level);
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
        #[cfg(feature = "project-preview")]
        {
            let next = local.join("/two?role=1#x").unwrap();
            assert_eq!(route(&local, &next).unwrap().as_str(), "http://localhost:8089/two");
        }
    }
}
