//! macOS screen pictures through ScreenCaptureKit, with the system tool for older systems.
use super::super::engine::{Engine, Still};
use ff_core::capture::{CaptureAbility, StillAsk};
use ff_core::Result;
use std::path::Path;

pub struct MacEngine;

impl Engine for MacEngine {
    fn ability(&self) -> CaptureAbility {
        super::still::ability_for(
            super::still::backend(),
            super::still::application_authorized(),
            Path::new("/usr/sbin/screencapture").is_file(),
        )
    }

    fn stills(&self, ask: &StillAsk) -> Result<Vec<Still>> {
        super::still::capture_still(ask)
    }
}
