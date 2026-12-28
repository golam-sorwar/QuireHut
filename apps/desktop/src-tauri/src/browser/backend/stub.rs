//! Fail-closed fallback backend when no verified native isolation backend is compiled.
use super::{
    BackendError, NativeSession, NativeSessionBackend, ProbeResult, SessionSpec, UnsupportedReason,
};
use crate::browser::{Action, Host};
use tao::event_loop::EventLoopProxy;
use tauri::Url;

pub(super) struct StubBackend;

impl NativeSessionBackend for StubBackend {
    fn probe(&self, _url: &Url) -> ProbeResult {
        ProbeResult::Unsupported(UnsupportedReason::PlatformUnsupported)
    }

    fn open(
        &self,
        _host: &Host,
        _spec: SessionSpec,
        _proxy: EventLoopProxy<Action>,
    ) -> std::result::Result<Box<dyn NativeSession>, BackendError> {
        Err(BackendError("Project sessions are unavailable on this build.".into()))
    }
}
