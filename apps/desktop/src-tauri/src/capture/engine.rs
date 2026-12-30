//! The boundary to the system's own screen pictures, and what it returns.
use ff_core::capture::{CaptureAbility, CaptureSource, CaptureState, StillAsk};
use ff_core::Result;
use serde::Serialize;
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
    /// Whether pictures of the screens are possible, with a reason when they are not.
    fn ability(&self) -> CaptureAbility;
    fn stills(&self, ask: &StillAsk) -> Result<Vec<Still>>;
}

pub(crate) fn ability(state: CaptureState, reason: &str) -> CaptureAbility {
    CaptureAbility {
        state,
        reason: reason.into(),
    }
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
