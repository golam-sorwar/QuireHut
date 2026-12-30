//! Screen pictures as plain data: what the computer allows, what was asked for, and what belongs to a take.
use crate::{Area, FfError, Operation, Result};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A recording never runs longer than four hours.
pub const MAX_RECORD_MS: u64 = 4 * 60 * 60 * 1000;
pub const MAX_MARKS: usize = 500;
pub const MAX_TAGS: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum CaptureState {
    Yes,
    No,
    #[default]
    Ask,
}

/// One thing the computer may or may not allow, with a short reason code or `none`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct CaptureAbility {
    pub state: CaptureState,
    pub reason: String,
}
impl Default for CaptureAbility {
    fn default() -> Self {
        Self {
            state: CaptureState::Ask,
            reason: "none".into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum CaptureSourceKind {
    #[default]
    Screen,
    Window,
    Area,
}

/// A screen, window or area offered for capture. Sizes and positions are real pixels.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct CaptureSource {
    pub id: String,
    pub kind: CaptureSourceKind,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub x: i32,
    pub y: i32,
}
impl CaptureSource {
    pub fn check(&self) -> Result<()> {
        let fits = short(&self.id, 300)
            && short(&self.name, 300)
            && self.width <= 100_000
            && self.height <= 100_000
            && self.scale.is_finite()
            && (0.1..=20.0).contains(&self.scale)
            && self.x.unsigned_abs() <= 1_000_000
            && self.y.unsigned_abs() <= 1_000_000;
        if fits {
            Ok(())
        } else {
            Err(FfError::invalid("the capture source is out of range"))
        }
    }
}

/// A screen picture request. A missing source means all screens.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct StillAsk {
    pub source: Option<String>,
    pub area: Option<Area>,
    pub pointer: bool,
    pub shadow: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum TakePartKind {
    #[default]
    Screen,
    Microphone,
    Computer,
    Camera,
    Pointer,
    Keys,
}

/// One file belonging to a take. `file` is a handle, never a path.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct TakePart {
    pub kind: TakePartKind,
    pub file: String,
    pub start_ms: u64,
    pub duration_ms: u64,
}

/// Picture marks made on a still capture. `width` and `height` record the exact pixel
/// dimensions of the original picture the marks were placed against.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct MarkPlan {
    pub version: u32,
    pub width: u32,
    pub height: u32,
    pub operations: Vec<Operation>,
}
impl MarkPlan {
    pub fn check(&self) -> Result<()> {
        if self.operations.len() > MAX_MARKS {
            return Err(FfError::invalid("too many marks"));
        }
        if !self.operations.is_empty() && (self.width == 0 || self.height == 0) {
            return Err(FfError::invalid("marks are missing picture dimensions"));
        }
        Ok(())
    }
}

/// Details a person gave a take.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct TakeDetails {
    pub version: u32,
    pub title: String,
    pub tags: Vec<String>,
    pub favourite: bool,
    pub source: String,
}
impl TakeDetails {
    pub fn check(&self) -> Result<()> {
        let fits = self.tags.len() <= MAX_TAGS
            && self.title.len() <= 200
            && short(&self.source, 300)
            && self.tags.iter().all(|t| short(t, 80));
        if fits {
            Ok(())
        } else {
            Err(FfError::invalid("the take details are out of range"))
        }
    }
}

/// When the screen overlay is used. `Auto` turns it on only where it has been tested.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum NativeCapture {
    #[default]
    Auto,
    On,
    Off,
}
impl NativeCapture {
    pub fn overlay(self, mac: bool) -> bool {
        match self {
            Self::Auto => mac,
            Self::On => true,
            Self::Off => false,
        }
    }
}

/// Capture preferences that stay on this computer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct CaptureSettings {
    pub native: NativeCapture,
    pub card: bool,
    pub card_corner: String,
    pub card_seconds: u32,
    pub clean_after_days: u32,
    pub search_text: bool,
    pub store_titles: bool,
}
impl Default for CaptureSettings {
    fn default() -> Self {
        Self {
            native: NativeCapture::Auto,
            card: true,
            card_corner: "bottom-right".into(),
            card_seconds: 5,
            clean_after_days: 0,
            search_text: false,
            store_titles: true,
        }
    }
}
impl CaptureSettings {
    pub fn check(&self) -> Result<()> {
        if short(&self.card_corner, 40) && self.card_seconds <= 60 && self.clean_after_days <= 3650 {
            Ok(())
        } else {
            Err(FfError::invalid("a capture setting is out of range"))
        }
    }
}

fn short(text: &str, limit: usize) -> bool {
    text.len() <= limit && !text.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round<T: Serialize + for<'de> Deserialize<'de> + PartialEq + std::fmt::Debug>(value: T) {
        let text = serde_json::to_string(&value).unwrap();
        assert_eq!(serde_json::from_str::<T>(&text).unwrap(), value);
    }

    #[test]
    fn every_capture_type_survives_saving_and_reading() {
        let ability = CaptureAbility {
            state: CaptureState::Yes,
            reason: "granted".into(),
        };
        round(CaptureState::Ask);
        round(ability);
        round(CaptureSource {
            id: "screen-1".into(),
            kind: CaptureSourceKind::Screen,
            name: "Built-in".into(),
            width: 3024,
            height: 1964,
            scale: 2.0,
            x: -100,
            y: 20,
        });
        round(StillAsk {
            source: Some("screen-1".into()),
            area: Some(Area {
                x: 1.0,
                y: 2.0,
                w: 30.0,
                h: 40.0,
            }),
            pointer: true,
            shadow: false,
        });
        round(TakePart {
            kind: TakePartKind::Screen,
            file: "take-screen".into(),
            start_ms: 0,
            duration_ms: 1500,
        });
        round(MarkPlan {
            version: 1,
            width: 100,
            height: 80,
            operations: vec![Operation::Crop {
                x: 0,
                y: 0,
                width: 10,
                height: 10,
            }],
        });
        round(TakeDetails {
            version: 1,
            title: "Take".into(),
            tags: vec!["demo".into()],
            favourite: true,
            source: "status".into(),
        });
        round(CaptureSettings::default());
    }

    #[test]
    fn each_capture_limit_is_refused() {
        let mut mark = MarkPlan {
            operations: vec![
                Operation::Crop {
                    x: 0,
                    y: 0,
                    width: 1,
                    height: 1,
                };
                MAX_MARKS + 1
            ],
            ..Default::default()
        };
        assert!(mark.check().is_err());
        mark.operations.pop();
        assert!(mark.check().is_err(), "marks without width/height must be refused");
        mark.width = 100;
        mark.height = 80;
        assert!(mark.check().is_ok());

        let mut details = TakeDetails {
            tags: vec!["tag".into(); MAX_TAGS + 1],
            ..Default::default()
        };
        assert!(details.check().is_err());
        details.tags.pop();
        assert!(details.check().is_ok());
    }

    #[test]
    fn the_screen_overlay_is_on_by_itself_only_on_a_mac() {
        assert!(NativeCapture::Auto.overlay(true));
        assert!(!NativeCapture::Auto.overlay(false));
        assert!(NativeCapture::On.overlay(false));
        assert!(!NativeCapture::Off.overlay(true));
    }
}
