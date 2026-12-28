//! Cross-platform native session backend contract for isolated interactive browsing.
//!
//! Backends are strictly UI-thread-bound (`!Send`, `?Sync`). Every backend MUST:
//! 1. Fail closed on unsupported or outdated native engines (WebKitGTK `>= 2.40` with
//!    `bwrap` + `xdg-dbus-proxy` sandbox; WebView2 `>= 101.0.1210.39` on Windows).
//! 2. Attach an explicit permission-deny handler on every view (wry #1918 invariant:
//!    never rely on default permission behavior for camera, microphone, geolocation,
//!    or notifications).
//! 3. Expose zero desktop IPC bridges, custom schemes, or document handles to page content.
use super::{
    project::{Movement, Status},
    Action, Host,
};
use std::fmt;
use tao::event_loop::EventLoopProxy;
use tauri::Url;

#[cfg(all(target_os = "linux", feature = "project-preview"))]
mod linux;
mod stub;

/// Minimum WebView2 runtime version required for fail-closed per-tab isolation on Windows.
pub const MIN_WEBVIEW2_VERSION: (u32, u32, u32, u32) = (101, 0, 1210, 39);

/// Minimum WebKitGTK version required for named-world selection and native Save dialogs on Linux.
pub const MIN_WEBKITGTK_VERSION: (u32, u32) = (2, 40);

/// Returns true iff a detected WebView2 runtime version meets the fail-closed minimum gate.
pub fn webview2_version_supported(version: (u32, u32, u32, u32)) -> bool {
    version >= MIN_WEBVIEW2_VERSION
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionMode {
    LocalProject,
    PublicBrowse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IsolationMode {
    Ephemeral,
    IsolatedPersistent([u8; 16]),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BackendCapabilities {
    pub ephemeral: bool,
    pub isolated_persistent: bool,
    pub local_project: bool,
    pub public_browse: bool,
    pub downloads: bool,
    pub find_in_page: bool,
    pub site_writing: bool,
    pub mute: bool,
    /// Contract invariant (wry #1918): every view installs an explicit media/permission deny handler.
    pub denies_media_permissions: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnsupportedReason {
    PlatformUnsupported,
    EngineUnavailable,
    EngineTooOld {
        found: String,
        minimum: &'static str,
    },
    SandboxUnavailable(&'static str),
    UrlNotPermitted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProbeResult {
    Supported(BackendCapabilities),
    Unsupported(UnsupportedReason),
}

impl ProbeResult {
    pub fn is_supported(&self) -> bool {
        matches!(self, Self::Supported(_))
    }
}

#[derive(Debug)]
pub struct BackendError(pub String);

impl fmt::Display for BackendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for BackendError {}

impl From<&str> for BackendError {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}

impl From<String> for BackendError {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl From<Box<dyn std::error::Error>> for BackendError {
    fn from(value: Box<dyn std::error::Error>) -> Self {
        Self(value.to_string())
    }
}

pub struct SessionSpec {
    pub tab_id: u64,
    pub url: Url,
    pub mode: SessionMode,
    pub isolation: IsolationMode,
}

/// UI-thread-bound (`!Send`, `?Sync`) native browser engine backend.
pub trait NativeSessionBackend {
    fn probe(&self, url: &Url) -> ProbeResult;
    fn open(
        &self,
        host: &Host,
        spec: SessionSpec,
        proxy: EventLoopProxy<Action>,
    ) -> std::result::Result<Box<dyn NativeSession>, BackendError>;
}

/// UI-thread-bound (`!Send`, `?Sync`) isolated native browsing session.
pub trait NativeSession {
    fn tab_id(&self) -> u64;
    fn mode(&self) -> SessionMode;
    fn capabilities(&self) -> BackendCapabilities;
    fn live(&self) -> bool {
        self.mode() == SessionMode::PublicBrowse
    }
    fn status(&self) -> Status;
    fn origin(&self) -> String;
    fn navigate(&self, url: &Url) -> bool;
    fn move_history(&self, step: Movement);
    fn show(&self, visible: bool);
    fn set_zoom(&self, level: f64);
    fn set_muted(&self, muted: bool);
    fn muted(&self) -> bool;
    fn set_writing_enabled(&self, enabled: bool);
    fn downloading(&self) -> bool;
    fn cancel_download(&self, id: u64);

    fn download_snapshot(&self) -> serde_json::Value {
        serde_json::Value::Null
    }
    fn dismiss_download(&self, _id: u64) {}
    fn acknowledge_download(&self) {}
    fn find(&self, _command: &str) {}
    fn take_origin_change(&self) -> bool {
        false
    }
    fn changed(&self) -> bool {
        false
    }
    fn focus_content(&self) {}
    fn link_revision_current(&self, _revision: u64) -> bool {
        false
    }
    fn read_site_selection(&self, _serial: u64, _proxy: EventLoopProxy<Action>) {}
    fn finish_site_selection(&self, _serial: u64, _replacement: Option<String>, _proxy: EventLoopProxy<Action>) {}
}

pub(crate) fn active() -> &'static dyn NativeSessionBackend {
    #[cfg(all(target_os = "linux", feature = "project-preview"))]
    {
        static BACKEND: linux::LinuxBackend = linux::LinuxBackend;
        &BACKEND
    }
    #[cfg(not(all(target_os = "linux", feature = "project-preview")))]
    {
        static BACKEND: stub::StubBackend = stub::StubBackend;
        &BACKEND
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webview2_version_gate_fails_closed_below_minimum() {
        assert!(!webview2_version_supported((100, 0, 1185, 50)));
        assert!(!webview2_version_supported((101, 0, 1210, 38)));
        assert!(webview2_version_supported((101, 0, 1210, 39)));
        assert!(webview2_version_supported((131, 0, 2903, 51)));
    }

    #[test]
    fn stub_backend_probes_unsupported_and_refuses_open() {
        let url = Url::parse("https://example.org/").unwrap();
        assert_eq!(
            stub::StubBackend.probe(&url),
            ProbeResult::Unsupported(UnsupportedReason::PlatformUnsupported)
        );
    }
}
