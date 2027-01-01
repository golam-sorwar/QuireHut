//! Fail-closed fallback backend when no verified native isolation backend is compiled.
use super::{BackendError, NativeSession, NativeSessionBackend, ProbeResult, SessionSpec, UnsupportedReason};
use crate::browser::{Action, Host};
use tao::event_loop::EventLoopProxy;
use tauri::Url;

pub(super) struct StubBackend;

impl StubBackend {
    pub(super) fn refuse_open(&self, spec: &SessionSpec) -> std::result::Result<Box<dyn NativeSession>, BackendError> {
        spec.validate()?;
        Err(BackendError("Project sessions are unavailable on this build.".into()))
    }
}

impl NativeSessionBackend for StubBackend {
    fn probe(&self, _url: &Url) -> ProbeResult {
        ProbeResult::Unsupported(UnsupportedReason::PlatformUnsupported)
    }

    fn open(
        &self,
        _host: &Host,
        spec: SessionSpec,
        _proxy: EventLoopProxy<Action>,
    ) -> std::result::Result<Box<dyn NativeSession>, BackendError> {
        self.refuse_open(&spec)
    }

    #[cfg(feature = "project-preview")]
    fn site_data(
        &self,
        _session: std::rc::Rc<crate::browser::profiles::Session>,
        _data: &std::path::Path,
        _host: String,
        done: Box<dyn FnOnce(Option<String>)>,
    ) {
        done(None);
    }

    #[cfg(feature = "project-preview")]
    fn erase(
        &self,
        _session: std::rc::Rc<crate::browser::profiles::Session>,
        _data: &std::path::Path,
        _scope: web_engine::Erase,
        done: Box<dyn FnOnce(bool)>,
    ) {
        done(false);
    }

    #[cfg(feature = "project-preview")]
    fn adopt(&self, _view: u64) -> Option<Box<dyn NativeSession>> {
        None
    }
}
