//! macOS capture engine. Screenshots use the system tool; recording is not part of it yet.
use super::super::engine::{self, Engine, Running, Still};
use ff_core::capture::{
    CaptureAbilities, CaptureAbility, CaptureSource, CaptureState, RecordAsk, SoundDevice, StillAsk,
};
use ff_core::{FfError, Result};
use std::path::Path;

pub struct MacEngine;

fn screenshot_tool() -> bool {
    Path::new("/usr/sbin/screencapture").is_file()
}

fn shots() -> CaptureAbility {
    if screenshot_tool() {
        engine::ability(CaptureState::Yes, "ready")
    } else {
        engine::ability(CaptureState::No, "missing")
    }
}

fn no() -> CaptureAbility {
    engine::ability(CaptureState::No, "not yet")
}

impl Engine for MacEngine {
    fn abilities(&self) -> CaptureAbilities {
        let shot = shots();
        CaptureAbilities {
            screens: shot.clone(),
            windows: shot.clone(),
            area: shot,
            computer_sound: no(),
            microphone: no(),
            camera: no(),
            separate_pointer: no(),
            clicks: no(),
            keys: no(),
            hide_own_windows: shots(),
            shortcuts: no(),
            scroll: no(),
            most_fps: 0,
            most_height: 0,
        }
    }

    fn sources(&self) -> Result<Vec<CaptureSource>> {
        Err(FfError::invalid("the screen list is not available yet"))
    }

    fn microphones(&self) -> Result<Vec<SoundDevice>> {
        Err(FfError::invalid("microphone capture is not available yet"))
    }

    fn stills(&self, ask: &StillAsk) -> Result<Vec<Still>> {
        if !screenshot_tool() {
            return Err(FfError::invalid("screencapture is not available"));
        }
        super::still::capture_still(ask)
    }

    fn record(&self, _ask: &RecordAsk, _folder: &Path) -> Result<Box<dyn Running>> {
        Err(FfError::invalid("screen recording is not available yet"))
    }
}
