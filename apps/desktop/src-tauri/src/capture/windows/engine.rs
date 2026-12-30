//! Windows capture engine. Stills and source lists use Windows Graphics Capture and Desktop Duplication.
use super::super::engine::{self, Engine, Running, Still};
use ff_core::capture::{
    CaptureAbilities, CaptureAbility, CaptureSource, CaptureState, RecordAsk, SoundDevice, StillAsk,
};
use ff_core::{FfError, Result};
use std::path::Path;

pub struct WindowsEngine;

fn no() -> CaptureAbility {
    engine::ability(CaptureState::No, "not yet")
}

impl Engine for WindowsEngine {
    fn abilities(&self) -> CaptureAbilities {
        let shots = super::still::ability();
        CaptureAbilities {
            screens: shots.clone(),
            windows: shots.clone(),
            area: shots,
            computer_sound: no(),
            microphone: no(),
            camera: no(),
            separate_pointer: no(),
            clicks: no(),
            keys: no(),
            hide_own_windows: super::still::ability(),
            shortcuts: no(),
            scroll: no(),
            most_fps: 0,
            most_height: 0,
        }
    }

    fn sources(&self) -> Result<Vec<CaptureSource>> {
        super::still::sources()
    }

    fn microphones(&self) -> Result<Vec<SoundDevice>> {
        Err(FfError::invalid("microphone capture is not available yet"))
    }

    fn stills(&self, ask: &StillAsk) -> Result<Vec<Still>> {
        super::still::capture_still(ask)
    }

    fn record(&self, _ask: &RecordAsk, _folder: &Path) -> Result<Box<dyn Running>> {
        Err(FfError::invalid("screen recording is not available yet"))
    }
}
