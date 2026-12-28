//! The interactive preview has no custom schemes, IPC or document handles.
//! A separate, ephemeral GTK context and a single-origin HTTP relay live and
//! die together. Builds without a verified backend expose no launch action.
use super::{Action, Host};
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
}
pub(super) enum Movement {
    Back,
    Forward,
    Reload,
    Stop,
}

pub(super) struct Project {
    pub start: Url,
    pub(super) session: native::Session,
}

impl Project {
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
