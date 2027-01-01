//! Linux screen pictures through the Wayland portal or X11.
use super::engine::{Engine, Still};
use ff_core::capture::{CaptureAbility, StillAsk};
use ff_core::Result;

mod still;

pub struct LinuxEngine;

impl Engine for LinuxEngine {
    fn ability(&self) -> CaptureAbility {
        still::ability()
    }

    fn stills(&self, ask: &StillAsk) -> Result<Vec<Still>> {
        still::capture_still(ask)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn linux_engine_implements_the_capture_contract() {
        let engine: Arc<dyn Engine> = Arc::new(LinuxEngine);
        let _ = engine.ability();
    }
}
