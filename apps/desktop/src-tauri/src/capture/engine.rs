//! The system capture engine boundary and the pieces it returns.
use ff_core::capture::{
    CaptureAbilities, CaptureAbility, CaptureSource, CaptureState, RecordAsk, RecordState, SoundDevice, StillAsk,
    TakePart,
};
use ff_core::Result;
use serde::Serialize;
use std::path::Path;
use std::sync::Arc;

/// One decoded screen picture. `rgba` holds four bytes per pixel.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Still {
    pub source: CaptureSource,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// What the system can capture right now.
pub trait Engine: Send + Sync {
    fn abilities(&self) -> CaptureAbilities;
    fn sources(&self) -> Result<Vec<CaptureSource>>;
    fn microphones(&self) -> Result<Vec<SoundDevice>>;
    fn stills(&self, ask: &StillAsk) -> Result<Vec<Still>>;
    fn record(&self, ask: &RecordAsk, folder: &Path) -> Result<Box<dyn Running>>;
}

/// One recording that a capture engine is writing into a take folder.
pub trait Running: Send {
    fn state(&self) -> RecordState;
    fn pause(&mut self, on: bool) -> Result<()>;
    fn mute(&mut self, on: bool) -> Result<()>;
    fn stop(self: Box<Self>) -> Result<Vec<TakePart>>;
    fn cancel(self: Box<Self>);
}

pub(crate) fn ability(state: CaptureState, reason: &str) -> CaptureAbility {
    CaptureAbility {
        state,
        reason: reason.into(),
    }
}

#[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
pub(crate) fn no_abilities() -> CaptureAbilities {
    let no = || ability(CaptureState::No, "not yet");
    CaptureAbilities {
        screens: no(),
        windows: no(),
        area: no(),
        computer_sound: no(),
        microphone: no(),
        camera: no(),
        separate_pointer: no(),
        clicks: no(),
        keys: no(),
        hide_own_windows: no(),
        shortcuts: no(),
        scroll: no(),
        most_fps: 0,
        most_height: 0,
    }
}

#[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
pub(crate) fn not_available(what: &str) -> ff_core::FfError {
    ff_core::FfError::invalid(format!("{what} is not available yet"))
}

/// The engine for this system, or the synthetic one selected only in debug builds.
pub fn current() -> Arc<dyn Engine> {
    #[cfg(debug_assertions)]
    if std::env::var("FF_CAPTURE_FAKE").as_deref() == Ok("1") {
        return Arc::new(crate::capture::fake::Fake);
    }
    #[cfg(target_os = "macos")]
    return Arc::new(crate::capture::mac::engine::MacEngine);
    #[cfg(target_os = "windows")]
    return Arc::new(crate::capture::windows::WindowsEngine);
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    return Arc::new(crate::capture::linux::LinuxEngine);
}
