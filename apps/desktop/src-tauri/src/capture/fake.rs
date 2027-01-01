//! A synthetic screen for debug builds, so the overlay can be tried without a system permission.
use super::engine::{self, Engine, Still};
use ff_core::capture::{CaptureAbility, CaptureSource, CaptureSourceKind, CaptureState, StillAsk};
use ff_core::{FfError, Result};

const WIDTH: u32 = 640;
const HEIGHT: u32 = 360;

#[derive(Debug, Default, Clone, Copy)]
pub struct Fake;

fn source() -> CaptureSource {
    CaptureSource {
        id: "fake-screen".into(),
        kind: CaptureSourceKind::Screen,
        name: "Fake screen".into(),
        width: WIDTH,
        height: HEIGHT,
        scale: 1.0,
        x: 0,
        y: 0,
    }
}

impl Engine for Fake {
    fn ability(&self) -> CaptureAbility {
        engine::ability(CaptureState::Yes, "ready")
    }

    fn stills(&self, ask: &StillAsk) -> Result<Vec<Still>> {
        if let Some(wanted) = &ask.source {
            if wanted != "fake-screen" {
                return Err(FfError::invalid("unknown capture source"));
            }
        }
        let mut full = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let red = (240..400).contains(&x) && (150..210).contains(&y);
                if red {
                    full.extend_from_slice(&[255, 0, 0, 255]);
                } else {
                    full.extend_from_slice(&[13, 92, 54, 255]);
                }
            }
        }
        let source = source();
        let Some(area) = &ask.area else {
            return Ok(vec![Still {
                source,
                width: WIDTH,
                height: HEIGHT,
                rgba: full,
            }]);
        };
        if !area.x.is_finite()
            || !area.y.is_finite()
            || !area.w.is_finite()
            || !area.h.is_finite()
            || area.w <= 0.0
            || area.h <= 0.0
        {
            return Err(FfError::invalid("the selected area is empty"));
        }
        let x = (area.x.max(0.0) as u32).min(WIDTH);
        let y = (area.y.max(0.0) as u32).min(HEIGHT);
        let w = (area.w as u32).min(WIDTH - x);
        let h = (area.h as u32).min(HEIGHT - y);
        if w == 0 || h == 0 {
            return Err(FfError::invalid("the selected area is empty"));
        }
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for row in y..y + h {
            let start = ((row * WIDTH + x) * 4) as usize;
            let end = start + (w * 4) as usize;
            rgba.extend_from_slice(&full[start..end]);
        }
        let mut cropped = source;
        cropped.kind = CaptureSourceKind::Area;
        cropped.width = w;
        cropped.height = h;
        cropped.x = x as i32;
        cropped.y = y as i32;
        Ok(vec![Still {
            source: cropped,
            width: w,
            height: h,
            rgba,
        }])
    }
}
