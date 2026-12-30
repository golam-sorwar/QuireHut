//! Windows screen pictures through Windows Graphics Capture and Desktop Duplication.
use super::super::engine::{Engine, Still};
use ff_core::capture::{CaptureAbility, StillAsk};
use ff_core::Result;

pub struct WindowsEngine;

impl Engine for WindowsEngine {
    fn ability(&self) -> CaptureAbility {
        super::still::ability()
    }

    fn stills(&self, ask: &StillAsk) -> Result<Vec<Still>> {
        super::still::capture_still(ask)
    }
}
