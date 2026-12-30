//! Shared capture session state.
use super::engine::{current, Engine};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};

/// Authoritative capture session snapshot shared across the main window, floating controller,
/// native menu bar and system tray.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureSessionState {
    #[serde(default)]
    pub session_id: String,
    pub phase: String,
    pub elapsed_ms: u64,
    pub bytes: u64,
    pub mic_on: bool,
    pub mic_muted: bool,
    pub computer_audio: String,
    pub camera_on: bool,
    pub draw_mode: bool,
    pub source_label: String,
    pub controller_open: bool,
    pub excluded_from_capture: bool,
    #[serde(default)]
    pub protection_applied: bool,
}

pub struct CaptureSession {
    pub state: Mutex<CaptureSessionState>,
    engine: Arc<dyn Engine>,
}

impl Default for CaptureSession {
    fn default() -> Self {
        Self {
            state: Mutex::new(CaptureSessionState::default()),
            engine: current(),
        }
    }
}

impl CaptureSession {
    pub(super) fn engine(&self) -> Arc<dyn Engine> {
        self.engine.clone()
    }

    pub fn snapshot(&self) -> CaptureSessionState {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fractional_elapsed_ms_is_rejected_and_a_whole_number_is_kept() {
        assert!(serde_json::from_str::<CaptureSessionState>(r#"{"elapsedMs": 1.5}"#).is_err());
        assert!(serde_json::from_str::<CaptureSessionState>(r#"{"elapsedMs": -1}"#).is_err());
        let kept: CaptureSessionState = serde_json::from_str(
            r#"{"sessionId":"s","phase":"recording","elapsedMs":1500,"bytes":12,"micOn":true,"micMuted":false,"computerAudio":"off","cameraOn":false,"drawMode":false,"sourceLabel":"Window","controllerOpen":true,"excludedFromCapture":false}"#,
        )
        .unwrap();
        assert_eq!(kept.elapsed_ms, 1500);
        assert_eq!(kept.phase, "recording");
    }
}
