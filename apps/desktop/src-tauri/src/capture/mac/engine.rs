//! macOS capture engine. Screenshots use ScreenCaptureKit, with the system tool for older systems.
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
    super::still::ability_for(
        super::still::backend(),
        super::still::application_authorized(),
        screenshot_tool(),
    )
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
