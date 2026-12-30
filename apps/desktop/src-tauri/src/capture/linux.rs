//! Linux capture engine. Stills use the Wayland portal or X11; recording is not available yet.
use super::engine::{self, Engine, Running, Still};
use ff_core::capture::{
    CaptureAbilities, CaptureAbility, CaptureSource, CaptureState, RecordAsk, SoundDevice, StillAsk,
};
use ff_core::{FfError, Result};
use std::path::Path;

mod still;

pub struct LinuxEngine;

fn no() -> CaptureAbility {
    engine::ability(CaptureState::No, "not yet")
}

impl Engine for LinuxEngine {
    fn abilities(&self) -> CaptureAbilities {
        let shots = still::abilities();
        CaptureAbilities {
            screens: shots.screens,
            windows: shots.windows,
            area: shots.area,
            computer_sound: no(),
            microphone: no(),
            camera: no(),
            separate_pointer: no(),
            clicks: no(),
            keys: no(),
            hide_own_windows: shots.hide_own_windows,
            shortcuts: no(),
            scroll: no(),
            most_fps: 0,
            most_height: 0,
        }
    }

    fn sources(&self) -> Result<Vec<CaptureSource>> {
        still::sources()
    }

    fn microphones(&self) -> Result<Vec<SoundDevice>> {
        Err(FfError::invalid("microphone capture is not available yet"))
    }

    fn stills(&self, ask: &StillAsk) -> Result<Vec<Still>> {
        still::capture_still(ask)
    }

    fn record(&self, _ask: &RecordAsk, _folder: &Path) -> Result<Box<dyn Running>> {
        Err(FfError::invalid("screen recording is not available yet"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn linux_engine_implements_the_capture_contract() {
        let engine: Arc<dyn Engine> = Arc::new(LinuxEngine);
        let _ = engine.abilities();
    }
}
