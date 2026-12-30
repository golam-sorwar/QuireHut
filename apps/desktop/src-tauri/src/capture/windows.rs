//! Windows capture engine. Every native part says no until it exists.
use super::engine::{self, Engine, Running, Still};
use ff_core::capture::{CaptureAbilities, CaptureSource, RecordAsk, SoundDevice, StillAsk};
use ff_core::Result;
use std::path::Path;

pub struct WindowsEngine;

impl Engine for WindowsEngine {
    fn abilities(&self) -> CaptureAbilities {
        engine::no_abilities()
    }

    fn sources(&self) -> Result<Vec<CaptureSource>> {
        Err(engine::not_available("screen sources"))
    }

    fn microphones(&self) -> Result<Vec<SoundDevice>> {
        Err(engine::not_available("microphone capture"))
    }

    fn stills(&self, _ask: &StillAsk) -> Result<Vec<Still>> {
        Err(engine::not_available("native screenshots"))
    }

    fn record(&self, _ask: &RecordAsk, _folder: &Path) -> Result<Box<dyn Running>> {
        Err(engine::not_available("screen recording"))
    }
}
