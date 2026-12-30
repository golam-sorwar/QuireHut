//! Screen pictures and recordings as plain data: what the computer allows, what was asked for,
//! and the tracks and edits of a take.
use crate::{Area, FfError, Operation, Result, Warning};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A recording never runs longer than four hours.
pub const MAX_RECORD_MS: u64 = 4 * 60 * 60 * 1000;
pub const MAX_POINTER_ENTRIES: usize = 2_000_000;
pub const MAX_MARKS: usize = 500;
pub const MAX_ZOOMS: usize = 1_000;
pub const MAX_STEPS: usize = 200;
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
impl CaptureAbility {
    fn fits(&self) -> bool {
        self.reason.len() <= 80 && !self.reason.chars().any(char::is_control)
    }
}

/// What this computer can capture right now and its largest frame.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct CaptureAbilities {
    pub screens: CaptureAbility,
    pub windows: CaptureAbility,
    pub area: CaptureAbility,
    pub computer_sound: CaptureAbility,
    pub microphone: CaptureAbility,
    pub camera: CaptureAbility,
    pub separate_pointer: CaptureAbility,
    pub clicks: CaptureAbility,
    pub keys: CaptureAbility,
    pub hide_own_windows: CaptureAbility,
    pub shortcuts: CaptureAbility,
    pub scroll: CaptureAbility,
    pub most_fps: u32,
    pub most_height: u32,
}
impl CaptureAbilities {
    pub fn check(&self) -> Result<()> {
        let all = [
            &self.screens,
            &self.windows,
            &self.area,
            &self.computer_sound,
            &self.microphone,
            &self.camera,
            &self.separate_pointer,
            &self.clicks,
            &self.keys,
            &self.hide_own_windows,
            &self.shortcuts,
            &self.scroll,
        ];
        if all.iter().all(|a| a.fits()) && self.most_fps <= 240 && self.most_height <= 100_000 {
            Ok(())
        } else {
            Err(FfError::invalid("a capture ability is out of range"))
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

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct SoundDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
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
pub enum PointerMode {
    #[default]
    Drawn,
    Separate,
    None,
}

/// A recording request. `stopAfter` is in milliseconds and zero leaves it to the person.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct RecordAsk {
    pub source: Option<String>,
    pub area: Option<Area>,
    pub preset: String,
    pub fps: u32,
    pub quality: String,
    pub microphone: bool,
    pub computer_sound: bool,
    pub camera: bool,
    pub pointer: PointerMode,
    pub clicks: bool,
    pub keys: bool,
    pub countdown: u32,
    pub stop_after: u64,
    pub sound_only: bool,
}
impl Default for RecordAsk {
    fn default() -> Self {
        Self {
            source: None,
            area: None,
            preset: "native".into(),
            fps: 30,
            quality: "high".into(),
            microphone: false,
            computer_sound: false,
            camera: false,
            pointer: PointerMode::Drawn,
            clicks: true,
            keys: false,
            countdown: 3,
            stop_after: 0,
            sound_only: false,
        }
    }
}
impl RecordAsk {
    pub fn check(&self) -> Result<()> {
        let fits = short(&self.preset, 80)
            && short(&self.quality, 80)
            && (1..=240).contains(&self.fps)
            && self.countdown <= 60
            && self.stop_after <= MAX_RECORD_MS
            && self.area.as_ref().is_none_or(area_fits)
            && self.source.as_ref().is_none_or(|s| short(s, 300));
        if fits {
            Ok(())
        } else {
            Err(FfError::invalid("the recording request is out of range"))
        }
    }
}

/// What the recording window shows while a take is running.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct RecordState {
    pub phase: String,
    pub elapsed_ms: u64,
    pub dropped_frames: u64,
    pub microphone_level: f32,
    pub computer_level: f32,
    pub bytes: u64,
    pub free_bytes: u64,
    pub warnings: Vec<Warning>,
}
impl RecordState {
    pub fn check(&self) -> Result<()> {
        let fits = short(&self.phase, 40)
            && self.elapsed_ms <= MAX_RECORD_MS
            && self.microphone_level.is_finite()
            && self.computer_level.is_finite()
            && (0.0..=1.0).contains(&self.microphone_level)
            && (0.0..=1.0).contains(&self.computer_level)
            && self.warnings.len() <= 100;
        if fits {
            Ok(())
        } else {
            Err(FfError::invalid("the recording state is out of range"))
        }
    }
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

/// A pointer sample. `x` and `y` are fractions of the frame from the top left.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct PointerEntry {
    pub ms: u64,
    pub x: f32,
    pub y: f32,
    pub shown: bool,
    pub shape: String,
    pub pressed: bool,
}
impl PointerEntry {
    fn fits(&self) -> bool {
        self.ms <= MAX_RECORD_MS
            && self.x.is_finite()
            && self.y.is_finite()
            && (0.0..=1.0).contains(&self.x)
            && (0.0..=1.0).contains(&self.y)
            && short(&self.shape, 40)
    }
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

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct StudioCut {
    pub start_ms: u64,
    pub end_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct StudioSpeed {
    pub start_ms: u64,
    pub end_ms: u64,
    pub speed: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct StudioZoom {
    pub start_ms: u64,
    pub end_ms: u64,
    pub x: f32,
    pub y: f32,
    pub scale: f32,
}
impl Default for StudioZoom {
    fn default() -> Self {
        Self {
            start_ms: 0,
            end_ms: 0,
            x: 0.5,
            y: 0.5,
            scale: 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct KeyEntry {
    pub ms: u64,
    pub text: String,
    pub shown: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct StudioCamera {
    pub enabled: bool,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub shape: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct StudioText {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub colour: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct StudioCover {
    pub start_ms: u64,
    pub end_ms: u64,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub colour: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct StudioSubtitle {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct StudioSound {
    pub microphone: f32,
    pub computer: f32,
}

/// Edits made in the recording studio.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct StudioPlan {
    pub version: u32,
    pub cuts: Vec<StudioCut>,
    pub speeds: Vec<StudioSpeed>,
    pub zooms: Vec<StudioZoom>,
    pub pointer: Vec<PointerEntry>,
    pub keys: Vec<KeyEntry>,
    pub camera: StudioCamera,
    pub background: String,
    pub shape: String,
    pub texts: Vec<StudioText>,
    pub covers: Vec<StudioCover>,
    pub subtitles: Vec<StudioSubtitle>,
    pub sound: StudioSound,
}
impl Default for StudioPlan {
    fn default() -> Self {
        Self {
            version: 1,
            cuts: Vec::new(),
            speeds: Vec::new(),
            zooms: Vec::new(),
            pointer: Vec::new(),
            keys: Vec::new(),
            camera: StudioCamera::default(),
            background: String::new(),
            shape: String::new(),
            texts: Vec::new(),
            covers: Vec::new(),
            subtitles: Vec::new(),
            sound: StudioSound::default(),
        }
    }
}
impl StudioPlan {
    pub fn check(&self) -> Result<()> {
        let time = |s: u64, e: u64| s <= e && e <= MAX_RECORD_MS;
        let fits = self.zooms.len() <= MAX_ZOOMS
            && self.pointer.len() <= MAX_POINTER_ENTRIES
            && self.cuts.iter().all(|c| time(c.start_ms, c.end_ms))
            && self
                .speeds
                .iter()
                .all(|s| time(s.start_ms, s.end_ms) && s.speed.is_finite() && (0.05..=100.0).contains(&s.speed))
            && self.zooms.iter().all(|z| {
                time(z.start_ms, z.end_ms)
                    && z.x.is_finite()
                    && z.y.is_finite()
                    && (0.0..=1.0).contains(&z.x)
                    && (0.0..=1.0).contains(&z.y)
                    && z.scale.is_finite()
                    && (1.0..=100.0).contains(&z.scale)
            })
            && self.pointer.iter().all(PointerEntry::fits)
            && self.keys.iter().all(|k| k.ms <= MAX_RECORD_MS && short(&k.text, 40))
            && short(&self.camera.shape, 40)
            && short(&self.background, 300)
            && short(&self.shape, 40)
            && self
                .texts
                .iter()
                .all(|t| time(t.start_ms, t.end_ms) && t.text.len() <= 2000 && short(&t.colour, 40))
            && self
                .covers
                .iter()
                .all(|c| time(c.start_ms, c.end_ms) && short(&c.colour, 40))
            && self
                .subtitles
                .iter()
                .all(|s| time(s.start_ms, s.end_ms) && s.text.len() <= 2000)
            && self.sound.microphone.is_finite()
            && self.sound.computer.is_finite()
            && (0.0..=2.0).contains(&self.sound.microphone)
            && (0.0..=2.0).contains(&self.sound.computer);
        if fits {
            Ok(())
        } else {
            Err(FfError::invalid("the studio plan is out of range"))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct GuideStep {
    pub take: String,
    pub x: f32,
    pub y: f32,
    pub heading: String,
    pub text: String,
}

/// A written guide that points at places in takes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct GuidePlan {
    pub version: u32,
    pub title: String,
    pub steps: Vec<GuideStep>,
}
impl Default for GuidePlan {
    fn default() -> Self {
        Self {
            version: 1,
            title: String::new(),
            steps: Vec::new(),
        }
    }
}
impl GuidePlan {
    pub fn check(&self) -> Result<()> {
        let fits = self.steps.len() <= MAX_STEPS
            && self.title.len() <= 200
            && self.steps.iter().all(|s| {
                short(&s.take, 300)
                    && short(&s.heading, 200)
                    && s.text.len() <= 2000
                    && s.x.is_finite()
                    && s.y.is_finite()
            });
        if fits {
            Ok(())
        } else {
            Err(FfError::invalid("the guide plan is out of range"))
        }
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum NativeCapture {
    #[default]
    Auto,
    Off,
}

/// Capture preferences that stay on this computer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct CaptureSettings {
    pub native: NativeCapture,
    pub copy: bool,
    pub card: bool,
    pub marks: bool,
    pub save_folder: String,
    pub name_pattern: String,
    pub format: String,
    pub card_corner: String,
    pub card_seconds: u32,
    pub keys: bool,
    pub clean_after_days: u32,
    pub search_text: bool,
    pub store_titles: bool,
    pub last_minutes: u32,
    pub microphone: String,
    pub computer_sound: String,
    pub camera: String,
}
impl Default for CaptureSettings {
    fn default() -> Self {
        Self {
            native: NativeCapture::Auto,
            copy: true,
            card: true,
            marks: true,
            save_folder: String::new(),
            name_pattern: "{date} {time}".into(),
            format: "png".into(),
            card_corner: "bottom-right".into(),
            card_seconds: 5,
            keys: false,
            clean_after_days: 0,
            search_text: false,
            store_titles: true,
            last_minutes: 30,
            microphone: String::new(),
            computer_sound: String::new(),
            camera: String::new(),
        }
    }
}
impl CaptureSettings {
    pub fn check(&self) -> Result<()> {
        let fits = short(&self.save_folder, 1024)
            && short(&self.name_pattern, 120)
            && short(&self.format, 20)
            && short(&self.card_corner, 40)
            && self.card_seconds <= 60
            && self.clean_after_days <= 3650
            && self.last_minutes <= 60 * 24 * 365
            && short(&self.microphone, 300)
            && short(&self.computer_sound, 300)
            && short(&self.camera, 300);
        if fits {
            Ok(())
        } else {
            Err(FfError::invalid("a capture setting is out of range"))
        }
    }
}

fn short(text: &str, limit: usize) -> bool {
    text.len() <= limit && !text.chars().any(char::is_control)
}

fn area_fits(a: &Area) -> bool {
    [a.x, a.y, a.w, a.h].iter().all(|v| v.is_finite())
        && a.w >= 0.0
        && a.h >= 0.0
        && a.w <= 100_000.0
        && a.h <= 100_000.0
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
        round(ability.clone());
        round(CaptureAbilities {
            screens: ability.clone(),
            most_fps: 60,
            most_height: 2160,
            ..Default::default()
        });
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
        round(SoundDevice {
            id: "mic-1".into(),
            name: "Microphone".into(),
            is_default: true,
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
        round(RecordAsk::default());
        round(PointerMode::Separate);
        round(RecordState {
            phase: "recording".into(),
            elapsed_ms: 1500,
            dropped_frames: 2,
            microphone_level: 0.5,
            computer_level: 0.25,
            bytes: 1000,
            free_bytes: 2000,
            warnings: vec![Warning::new("quiet", "the microphone is quiet")],
        });
        round(TakePart {
            kind: TakePartKind::Screen,
            file: "take-screen".into(),
            start_ms: 0,
            duration_ms: 1500,
        });
        round(PointerEntry {
            ms: 10,
            x: 0.25,
            y: 0.75,
            shown: true,
            shape: "arrow".into(),
            pressed: false,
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
        round(StudioPlan::default());
        round(GuidePlan {
            version: 1,
            title: "Guide".into(),
            steps: vec![GuideStep {
                take: "take-1".into(),
                x: 0.5,
                y: 0.5,
                heading: "Start".into(),
                text: "Click here".into(),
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
        let mut ask = RecordAsk::default();
        ask.check().unwrap();
        ask.stop_after = MAX_RECORD_MS + 1;
        assert!(ask.check().is_err());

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

        let mut studio = StudioPlan {
            zooms: vec![StudioZoom::default(); MAX_ZOOMS + 1],
            ..Default::default()
        };
        assert!(studio.check().is_err());
        studio.zooms = vec![StudioZoom::default(); MAX_ZOOMS];
        assert!(studio.check().is_ok());
        studio.pointer = vec![PointerEntry::default(); MAX_POINTER_ENTRIES + 1];
        assert!(studio.check().is_err());

        let mut guide = GuidePlan {
            steps: vec![GuideStep::default(); MAX_STEPS + 1],
            ..Default::default()
        };
        assert!(guide.check().is_err());
        guide.steps.pop();
        assert!(guide.check().is_ok());

        let mut details = TakeDetails {
            tags: vec!["tag".into(); MAX_TAGS + 1],
            ..Default::default()
        };
        assert!(details.check().is_err());
        details.tags.pop();
        assert!(details.check().is_ok());
    }
}
