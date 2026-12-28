//! The interactive preview has no custom schemes, IPC or document handles.
//! A separate, ephemeral GTK context and a single-origin HTTP relay live and
//! die together. Builds without a verified backend expose no launch action.
use super::Host;
use tauri::Url;

#[cfg(all(target_os = "linux", feature = "project-preview"))]
#[path = "project_gtk.rs"]
mod native;

#[cfg(not(all(target_os = "linux", feature = "project-preview")))]
mod native {
    use super::*;
    pub(super) struct Session;
    pub(super) fn supported(_: &Url) -> bool {
        false
    }
    impl Session {
        pub(super) fn open(_: &Host, _: &Url) -> super::super::Result<Self> {
            Err("Project sessions are unavailable on this build.".into())
        }
        pub(super) fn show(&self, _: bool) {}
        pub(super) fn zoom(&self, _: f64) {}
    }
}

pub(super) struct Project {
    pub start: Url,
    session: native::Session,
}

impl Project {
    pub fn supported(url: &Url) -> bool {
        native::supported(url)
    }
    pub fn open(host: &Host, url: &Url) -> super::Result<Self> {
        let session = native::Session::open(host, url)?;
        Ok(Self {
            start: url.clone(),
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
