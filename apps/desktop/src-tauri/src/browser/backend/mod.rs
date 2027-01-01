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
    address::{classify, Intent},
    project::{Movement, Status},
    Action, Host,
};
use std::fmt;
use tao::event_loop::EventLoopProxy;
use tauri::Url;

#[cfg(all(any(target_os = "macos", windows), feature = "project-preview"))]
mod engine;
#[cfg(all(any(target_os = "macos", windows), feature = "project-preview"))]
pub(super) use engine::prepare;
#[cfg(all(target_os = "linux", feature = "project-preview"))]
mod linux;
#[cfg(any(test, not(feature = "project-preview")))]
mod stub;

/// Minimum WebView2 runtime version required for fail-closed per-tab isolation on Windows.
#[cfg(any(test, windows))]
pub const MIN_WEBVIEW2_VERSION: (u32, u32, u32, u32) = (101, 0, 1210, 39);

/// Minimum WebKitGTK version required for named-world selection and native Save dialogs on Linux.
#[cfg(target_os = "linux")]
pub const MIN_WEBKITGTK_VERSION: (u32, u32) = (2, 40);

/// Like the Standard installer, accept only four canonical decimal Windows
/// version fields. A channel suffix is not evidence of a stable runtime.
#[cfg(any(test, windows))]
fn webview2_version_supported(version: &str) -> bool {
    let Some([a, b, c, d]) = version_parts(version) else {
        return false;
    };
    [a, b, c, d].into_iter().all(|part| u16::try_from(part).is_ok())
        && !version.split('.').any(|part| part.len() > 1 && part.starts_with('0'))
        && (a, b, c, d) >= MIN_WEBVIEW2_VERSION
}

#[cfg(any(target_os = "linux", windows, test))]
fn version_parts<const N: usize>(version: &str) -> Option<[u32; N]> {
    let mut parts = version.split('.');
    let mut numbers = [0; N];
    for number in &mut numbers {
        let part = parts.next()?;
        if !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *number = part.parse().ok()?;
    }
    parts.next().is_none().then_some(numbers)
}

/// Whether this system can show the window of the Browser. Websites need more than that.
pub(crate) fn available() -> bool {
    if env!("QUIREHUT_BROWSER_MODE") == "off" {
        return false;
    }
    #[cfg(target_os = "linux")]
    {
        wry::webview_version()
            .ok()
            .and_then(|v| version_parts(&v))
            .is_some_and(|[major, minor, _]| (major, minor) >= MIN_WEBKITGTK_VERSION)
    }
    #[cfg(windows)]
    {
        wry::webview_version().is_ok_and(|version| webview2_version_supported(&version))
    }
    #[cfg(target_os = "macos")]
    {
        wry::webview_version().is_ok()
    }
    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    {
        false
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionMode {
    LocalProject,
    PublicBrowse,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnsupportedReason {
    #[cfg(any(test, not(feature = "project-preview")))]
    PlatformUnsupported,
    #[cfg(all(target_os = "linux", feature = "project-preview"))]
    EngineTooOld { found: String, minimum: &'static str },
    #[cfg(all(target_os = "linux", feature = "project-preview"))]
    SandboxUnavailable(&'static str),
    #[cfg(feature = "project-preview")]
    UrlNotPermitted,
    /// The reason of the engine, as a sentence for the person.
    #[cfg(all(any(target_os = "macos", windows), feature = "project-preview"))]
    Engine(&'static str),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProbeResult {
    #[cfg(feature = "project-preview")]
    Supported,
    Unsupported(UnsupportedReason),
}

impl ProbeResult {
    /// What is missing, as a sentence for the person.
    pub fn problem(&self) -> Option<&'static str> {
        let reason = match self {
            #[cfg(feature = "project-preview")]
            Self::Supported => return None,
            Self::Unsupported(reason) => reason,
        };
        Some(match reason {
            #[cfg(any(test, not(feature = "project-preview")))]
            UnsupportedReason::PlatformUnsupported => {
                "QuireHut can’t show websites on this system yet. Your default browser opens them."
            }
            #[cfg(all(target_os = "linux", feature = "project-preview"))]
            UnsupportedReason::EngineTooOld { .. } => {
                "Websites need WebKitGTK 2.40 or newer. Update your system, then open Browser again."
            }
            #[cfg(all(target_os = "linux", feature = "project-preview"))]
            UnsupportedReason::SandboxUnavailable(why) => why,
            #[cfg(feature = "project-preview")]
            UnsupportedReason::UrlNotPermitted => "This address doesn’t open here.",
            #[cfg(all(any(target_os = "macos", windows), feature = "project-preview"))]
            UnsupportedReason::Engine(why) => why,
        })
    }

    pub fn is_supported(&self) -> bool {
        #[cfg(feature = "project-preview")]
        {
            matches!(self, Self::Supported)
        }
        #[cfg(not(feature = "project-preview"))]
        {
            false
        }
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
    #[cfg(feature = "project-preview")]
    pub tab_id: u64,
    pub url: Url,
    /// Where a page that was asleep goes back to.
    #[cfg(feature = "project-preview")]
    pub place: Option<web_engine::Place>,
    pub mode: SessionMode,
    /// The profile of a website. A local project has none, because it keeps nothing.
    #[cfg(feature = "project-preview")]
    pub profile: Option<std::rc::Rc<super::profiles::Session>>,
    /// Where kept profiles have their engine data.
    #[cfg(feature = "project-preview")]
    pub data: std::path::PathBuf,
}

fn valid_local_project_path(path: &str) -> bool {
    path.starts_with('/')
        && !path.contains(['%', '\\'])
        && !path.contains("//")
        && !path.split('/').any(|s| matches!(s, "." | ".."))
        && !matches!(
            path[1..]
                .split('/')
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str(),
            "call" | "take" | "events" | "shell" | "drop" | "log" | "open" | "ffmedia" | "clip"
        )
}

/// Whether a website may open as the page of a tab.
pub(super) fn public_destination(url: &Url) -> bool {
    use web_engine::site_policy::{decide, Verdict, Visit};
    let visit = Visit {
        main: true,
        ..Visit::default()
    };
    decide(url, visit) == Verdict::Open
}

impl SessionSpec {
    /// Centralized fail-closed validation called by every `NativeSessionBackend::open`.
    pub(crate) fn validate(&self) -> std::result::Result<(), BackendError> {
        if !self.url.username().is_empty() || self.url.password().is_some() {
            return Err(BackendError(
                "Session URL must not contain embedded credentials.".into(),
            ));
        }
        #[cfg(feature = "project-preview")]
        if self.profile.is_some() != (self.mode == SessionMode::PublicBrowse) {
            return Err(BackendError("Only a website belongs to a profile.".into()));
        }
        match self.mode {
            SessionMode::LocalProject => {
                let ok = self.url.scheme() == "http"
                    && matches!(self.url.host_str(), Some("127.0.0.1" | "localhost"))
                    && matches!(self.url.port(), Some(p) if p >= 1024 && p != 4801)
                    && valid_local_project_path(self.url.path())
                    && matches!(classify(self.url.as_str(), ""), Intent::External(_));
                if !ok {
                    return Err(BackendError("URL is not a permitted local project origin.".into()));
                }
            }
            SessionMode::PublicBrowse => {
                if !public_destination(&self.url) {
                    return Err(BackendError("URL is not a permitted public HTTPS destination.".into()));
                }
            }
        }
        Ok(())
    }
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
    /// Looks up the name to confirm while the profile's pages are still open.
    #[cfg(feature = "project-preview")]
    fn site_data(
        &self,
        session: std::rc::Rc<super::profiles::Session>,
        data: &std::path::Path,
        host: String,
        done: Box<dyn FnOnce(Option<String>)>,
    );
    /// Removes the selected website data after the profile's pages have closed.
    #[cfg(feature = "project-preview")]
    fn erase(
        &self,
        session: std::rc::Rc<super::profiles::Session>,
        data: &std::path::Path,
        scope: web_engine::Erase,
        done: Box<dyn FnOnce(bool)>,
    );
    /// Takes over a view that the engine made for a pop-up, while it still waits.
    #[cfg(feature = "project-preview")]
    fn adopt(&self, view: u64) -> Option<Box<dyn NativeSession>>;
}

/// UI-thread-bound (`!Send`, `?Sync`) isolated native browsing session.
/// Each adapter must handle every operation, including refusal and cancellation.
pub trait NativeSession {
    fn mode(&self) -> SessionMode;
    fn status(&self) -> Status;
    /// Whether a website was ever in view here. From then on, a page without an address has none.
    fn arrived(&self) -> bool;
    fn navigate(&self, url: &Url) -> bool;
    fn move_history(&self, step: Movement);
    fn show(&self, visible: bool);
    #[cfg(not(target_os = "linux"))]
    fn set_bounds(&self, rect: wry::Rect) -> std::result::Result<(), BackendError>;
    fn set_zoom(&self, level: f64);
    /// Darkens pages of these sites, now and after each navigation.
    fn set_darkened(&self, hosts: &[String]);
    fn set_muted(&self, muted: bool);
    fn muted(&self) -> bool;
    fn set_writing_enabled(&self, enabled: bool);
    /// The same as in `web_engine::EngineView`. Without an answer of the engine a page never sleeps by itself.
    fn untouched(&self) -> bool {
        false
    }
    fn occupied(&self) -> bool {
        true
    }
    fn place(&self) -> Option<web_engine::Place> {
        None
    }
    /// The HTML of the page as it is now, once. Nothing when it is too long or cannot be read.
    fn source(&self, done: Box<dyn FnOnce(Option<String>)>);
    /// Refuses every question of this page until it loads another one.
    #[cfg(feature = "project-preview")]
    fn quiet(&self);
    fn downloading(&self) -> bool;
    /// The files of this tab, oldest first.
    fn downloads(&self) -> serde_json::Value;
    #[cfg(feature = "project-preview")]
    fn change_download(&self, id: u64, step: super::download_item::Step);
    /// None is busy afterwards, even when the engine takes a moment.
    #[cfg(feature = "project-preview")]
    fn stop_downloads(&self);
    #[cfg(feature = "project-preview")]
    fn acknowledge_download(&self);
    #[cfg(feature = "project-preview")]
    fn find(&self, command: &str);
    #[cfg(feature = "project-preview")]
    fn changed(&self) -> bool;
    #[cfg(feature = "project-preview")]
    fn focus_content(&self);
    #[cfg(feature = "project-preview")]
    fn link_revision_current(&self, revision: u64) -> bool;
    /// Asks the page whether its tab may close. It then closes by `Event::Close`.
    #[cfg(feature = "project-preview")]
    fn close(&self) -> web_engine::Closing;
    /// The tab stays open after all. The page is asked again the next time.
    #[cfg(feature = "project-preview")]
    fn stay(&self);
    /// Answers a question of the page. Nothing happens when the page no longer waits for it.
    #[cfg(feature = "project-preview")]
    fn answer(&self, question: u64, answer: web_engine::Answer);
    #[cfg(feature = "project-preview")]
    fn read_site_selection(&self, serial: u64, proxy: EventLoopProxy<Action>);
    #[cfg(feature = "project-preview")]
    fn finish_site_selection(&self, serial: u64, replacement: Option<String>, proxy: EventLoopProxy<Action>);
    #[cfg(target_os = "linux")]
    fn reorder_in(&self, container: &gtk::Box, position: i32);
}

impl dyn NativeSession {
    // An adapter cannot promote a local project to public browsing.
    pub fn live(&self) -> bool {
        self.mode() == SessionMode::PublicBrowse
    }
}

pub(crate) fn active() -> &'static dyn NativeSessionBackend {
    #[cfg(all(target_os = "linux", feature = "project-preview"))]
    {
        static BACKEND: linux::LinuxBackend = linux::LinuxBackend;
        &BACKEND
    }
    #[cfg(all(any(target_os = "macos", windows), feature = "project-preview"))]
    {
        static BACKEND: engine::EngineBackend = engine::EngineBackend;
        &BACKEND
    }
    #[cfg(not(feature = "project-preview"))]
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
        assert_eq!(version_parts("101.0.1210.39"), Some([101, 0, 1210, 39]));
        for invalid in [
            "",
            "101.0.1210",
            "101.0.1210.39 beta",
            "101.0.1210.39.1",
            "101.+0.1210.39",
        ] {
            assert_eq!(version_parts::<4>(invalid), None);
            assert!(!webview2_version_supported(invalid));
        }
        assert!(!webview2_version_supported("100.0.1185.50"));
        assert!(!webview2_version_supported("101.0.1210.38"));
        assert!(webview2_version_supported("101.0.1210.39"));
        assert!(webview2_version_supported("131.0.2903.51"));
    }

    #[test]
    fn webview2_rejects_noncanonical_or_oversized_fields_even_above_the_minimum() {
        for invalid in [
            "0101.0.1210.39",
            "145.00.1000.0",
            "145.0.01000.0",
            "145.0.1000.00",
            "65536.0.0.0",
            "145.65536.1000.0",
            "145.0.65536.0",
            "145.0.1000.65536",
            "145.0.1000.4294967296",
        ] {
            assert!(!webview2_version_supported(invalid), "{invalid}");
        }
        assert!(webview2_version_supported("65535.65535.65535.65535"));
    }

    #[cfg(feature = "project-preview")]
    fn profile(mode: SessionMode) -> Option<std::rc::Rc<crate::browser::profiles::Session>> {
        (mode == SessionMode::PublicBrowse)
            .then(|| crate::browser::profiles::Profiles::new(None).enter_private().unwrap())
    }

    #[test]
    fn session_spec_validate_enforces_mode_and_url_invariants() {
        let valid_local = SessionSpec {
            #[cfg(feature = "project-preview")]
            tab_id: 1,
            url: Url::parse("http://localhost:3000/app").unwrap(),
            #[cfg(feature = "project-preview")]
            place: None,
            mode: SessionMode::LocalProject,
            #[cfg(feature = "project-preview")]
            profile: None,
            #[cfg(feature = "project-preview")]
            data: Default::default(),
        };
        assert!(valid_local.validate().is_ok());

        let valid_public = SessionSpec {
            #[cfg(feature = "project-preview")]
            tab_id: 2,
            url: Url::parse("https://example.org/docs").unwrap(),
            #[cfg(feature = "project-preview")]
            place: None,
            mode: SessionMode::PublicBrowse,
            #[cfg(feature = "project-preview")]
            profile: profile(SessionMode::PublicBrowse),
            #[cfg(feature = "project-preview")]
            data: Default::default(),
        };
        assert!(valid_public.validate().is_ok());

        // Mismatched mode/URL
        assert!(SessionSpec {
            mode: SessionMode::LocalProject,
            ..valid_public
        }
        .validate()
        .is_err());
        assert!(SessionSpec {
            mode: SessionMode::PublicBrowse,
            ..valid_local
        }
        .validate()
        .is_err());

        // A website without a profile would have no guard of its own.
        #[cfg(feature = "project-preview")]
        assert!(SessionSpec {
            tab_id: 5,
            url: Url::parse("https://example.org/docs").unwrap(),
            #[cfg(feature = "project-preview")]
            place: None,
            mode: SessionMode::PublicBrowse,
            profile: None,
            data: Default::default(),
        }
        .validate()
        .is_err());

        // Non-promotable URLs and credentials
        for bad in [
            ("http://localhost:4801/", SessionMode::LocalProject),
            ("http://localhost:3000/call/run", SessionMode::LocalProject),
            ("http://localhost:3000/%2e%2e/secret", SessionMode::LocalProject),
            ("http://example.org/", SessionMode::PublicBrowse),
            ("https://127.0.0.1:8443/", SessionMode::PublicBrowse),
            ("https://user:pass@example.org/", SessionMode::PublicBrowse),
            ("file:///etc/passwd", SessionMode::PublicBrowse),
        ] {
            let spec = SessionSpec {
                #[cfg(feature = "project-preview")]
                tab_id: 3,
                url: Url::parse(bad.0).unwrap(),
                #[cfg(feature = "project-preview")]
                place: None,
                mode: bad.1,
                #[cfg(feature = "project-preview")]
                profile: profile(bad.1),
                #[cfg(feature = "project-preview")]
                data: Default::default(),
            };
            assert!(spec.validate().is_err(), "expected validation failure for {}", bad.0);
        }
    }

    #[test]
    fn stub_backend_probes_unsupported_and_refuses_open() {
        let url = Url::parse("https://example.org/").unwrap();
        assert_eq!(
            stub::StubBackend.probe(&url),
            ProbeResult::Unsupported(UnsupportedReason::PlatformUnsupported)
        );
        let valid = SessionSpec {
            #[cfg(feature = "project-preview")]
            tab_id: 1,
            url,
            #[cfg(feature = "project-preview")]
            place: None,
            mode: SessionMode::PublicBrowse,
            #[cfg(feature = "project-preview")]
            profile: profile(SessionMode::PublicBrowse),
            #[cfg(feature = "project-preview")]
            data: Default::default(),
        };
        let err = stub::StubBackend.refuse_open(&valid).err().unwrap();
        assert!(err.to_string().contains("unavailable"));

        let invalid = SessionSpec {
            #[cfg(feature = "project-preview")]
            tab_id: 2,
            url: Url::parse("http://localhost:3000/").unwrap(),
            #[cfg(feature = "project-preview")]
            place: None,
            mode: SessionMode::PublicBrowse,
            #[cfg(feature = "project-preview")]
            profile: profile(SessionMode::PublicBrowse),
            #[cfg(feature = "project-preview")]
            data: Default::default(),
        };
        let invalid_err = stub::StubBackend.refuse_open(&invalid).err().unwrap();
        assert!(invalid_err.to_string().contains("not a permitted"));
    }
}
