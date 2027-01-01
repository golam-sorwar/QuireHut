//! A film project: clips, titles and sounds as plain data.
use crate::{Adjust, FfError, Result};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub const VERSION: u32 = 1;
pub const MAX_CLIPS: usize = 200;
pub const MAX_TITLES: usize = 200;
pub const MAX_OVERLAYS: usize = 50;
pub const MAX_SOUNDS: usize = 20;
pub const MAX_MS: u64 = 4 * 60 * 60 * 1000;
pub const MAX_SIDE: u32 = 4096;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
#[ts(export, optional_fields)]
pub struct Film {
    pub version: u32,
    pub width: u32,
    pub height: u32,
    pub fps: f32,
    #[serde(default)]
    pub clips: Vec<Clip>,
    #[serde(default)]
    pub titles: Vec<Title>,
    #[serde(default)]
    pub overlays: Vec<Overlay>,
    #[serde(default)]
    pub sounds: Vec<Sound>,
    #[serde(default)]
    pub subtitles: Vec<Subtitle>,
    #[serde(default)]
    pub loud: bool,
}

impl Default for Film {
    fn default() -> Self {
        Self {
            version: VERSION,
            width: 1920,
            height: 1080,
            fps: 30.0,
            clips: vec![],
            titles: vec![],
            overlays: vec![],
            sounds: vec![],
            subtitles: vec![],
            loud: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
#[ts(export, optional_fields)]
pub struct Clip {
    /// The number of a file of the job.
    pub input: u32,
    pub from: u64,
    pub to: u64,
    #[serde(default = "one")]
    #[ts(as = "Option<_>")]
    pub speed: f32,
    #[serde(default = "one")]
    #[ts(as = "Option<_>")]
    pub volume: f32,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub deshake: bool,
    #[serde(default)]
    pub look: Adjust,
    #[serde(default)]
    pub crop: Option<FilmCrop>,
    #[serde(default)]
    pub fit: Fit,
    #[serde(default)]
    pub crop_position: CropPosition,
    #[serde(default)]
    pub turn: u16,
    #[serde(default)]
    pub into: Transition,
}

impl Default for Clip {
    fn default() -> Self {
        Self {
            input: 0,
            from: 0,
            to: 0,
            speed: 1.0,
            volume: 1.0,
            muted: false,
            deshake: false,
            look: Adjust::default(),
            crop: None,
            fit: Fit::Contain,
            crop_position: CropPosition::Center,
            turn: 0,
            into: Transition::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct FilmCrop {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Fit {
    #[default]
    Contain,
    Cover,
    Fill,
    Blur,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CropPosition {
    #[default]
    Center,
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
#[ts(export, optional_fields)]
pub struct Transition {
    pub kind: TransitionKind,
    /// Seconds.
    #[serde(default)]
    #[ts(as = "Option<_>")]
    pub seconds: f32,
}

impl Default for Transition {
    fn default() -> Self {
        Self {
            kind: TransitionKind::None,
            seconds: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum TransitionKind {
    #[default]
    None,
    Fade,
    Dissolve,
    Slide,
    Wipe,
    Black,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
#[ts(export, optional_fields)]
pub struct Title {
    pub text: String,
    pub from: u64,
    pub to: u64,
    pub place: Place,
    #[serde(default = "title_size")]
    #[ts(as = "Option<_>")]
    pub size: f32,
    #[serde(default = "white")]
    #[ts(as = "Option<_>")]
    pub colour: String,
    #[serde(default)]
    pub background: Option<String>,
    pub kind: TitleKind,
}

impl Default for Title {
    fn default() -> Self {
        Self {
            text: String::new(),
            from: 0,
            to: 0,
            place: Place::Center,
            size: 48.0,
            colour: "#ffffff".into(),
            background: None,
            kind: TitleKind::Plain,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum TitleKind {
    #[default]
    Plain,
    Lower,
    Big,
    Motion,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Place {
    Top,
    #[default]
    Center,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
#[ts(export, optional_fields)]
pub struct Overlay {
    /// The number of a file of the job.
    pub input: u32,
    pub from: u64,
    pub to: u64,
    pub place: Place,
    #[serde(default = "overlay_width")]
    #[ts(as = "Option<_>")]
    pub width: f32,
    #[serde(default = "one")]
    #[ts(as = "Option<_>")]
    pub opacity: f32,
}

impl Default for Overlay {
    fn default() -> Self {
        Self {
            input: 0,
            from: 0,
            to: 0,
            place: Place::TopRight,
            width: 25.0,
            opacity: 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
#[ts(export, optional_fields)]
pub struct Sound {
    /// The number of a file of the job.
    pub input: u32,
    pub from: u64,
    pub to: u64,
    /// Where on the film this sound starts.
    pub at: u64,
    #[serde(default = "one")]
    #[ts(as = "Option<_>")]
    pub volume: f32,
    #[serde(default)]
    #[ts(as = "Option<_>")]
    pub fade_in: u64,
    #[serde(default)]
    #[ts(as = "Option<_>")]
    pub fade_out: u64,
    #[serde(default)]
    pub duck: bool,
    #[serde(default)]
    pub repeat: bool,
    #[serde(default)]
    pub loud: bool,
}

impl Default for Sound {
    fn default() -> Self {
        Self {
            input: 0,
            from: 0,
            to: 0,
            at: 0,
            volume: 1.0,
            fade_in: 0,
            fade_out: 0,
            duck: false,
            repeat: false,
            loud: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
#[ts(export, optional_fields)]
pub struct Subtitle {
    pub text: String,
    pub from: u64,
    pub to: u64,
}

impl Default for Subtitle {
    fn default() -> Self {
        Self {
            text: String::new(),
            from: 0,
            to: 0,
        }
    }
}

/// A saved project: names and digests, not full paths.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct FilmProject {
    pub version: u32,
    pub film: Film,
    pub files: Vec<FilmFile>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct FilmFile {
    pub name: String,
    pub digest: String,
}

fn one() -> f32 {
    1.0
}
fn title_size() -> f32 {
    48.0
}
fn overlay_width() -> f32 {
    25.0
}
fn white() -> String {
    "#ffffff".into()
}

fn bad(detail: impl Into<String>) -> FfError {
    FfError::unsupported(detail)
}

impl Film {
    pub fn check(&self) -> Result<()> {
        if self.version == 0 || self.version > VERSION {
            return Err(bad(format!("film version {} is not supported", self.version)));
        }
        if self.width == 0 || self.height == 0 || self.width > MAX_SIDE || self.height > MAX_SIDE {
            return Err(bad(format!(
                "film size {}x{} is not supported",
                self.width, self.height
            )));
        }
        if !self.fps.is_finite() || self.fps <= 0.0 || self.fps > 240.0 {
            return Err(bad(format!("film fps {} is not supported", self.fps)));
        }
        if self.clips.len() > MAX_CLIPS {
            return Err(bad(format!("too many clips: {}", self.clips.len())));
        }
        if self.titles.len() > MAX_TITLES {
            return Err(bad(format!("too many titles: {}", self.titles.len())));
        }
        if self.overlays.len() > MAX_OVERLAYS {
            return Err(bad(format!("too many overlays: {}", self.overlays.len())));
        }
        if self.sounds.len() > MAX_SOUNDS {
            return Err(bad(format!("too many sounds: {}", self.sounds.len())));
        }
        if self.subtitles.len() > MAX_TITLES {
            return Err(bad(format!("too many subtitles: {}", self.subtitles.len())));
        }
        let mut total: u64 = 0;
        for (i, clip) in self.clips.iter().enumerate() {
            if clip.to < clip.from {
                return Err(bad(format!("clip {i} ends before it starts")));
            }
            let dur = clip.to - clip.from;
            if dur > MAX_MS {
                return Err(bad(format!("clip {i} is too long")));
            }
            if !clip.speed.is_finite() || clip.speed <= 0.0 || clip.speed > 100.0 {
                return Err(bad(format!("clip {i} speed is not supported")));
            }
            if !clip.volume.is_finite() || clip.volume < 0.0 || clip.volume > 10.0 {
                return Err(bad(format!("clip {i} volume is not supported")));
            }
            if let Some(c) = clip.crop {
                if c.width == 0 || c.height == 0 {
                    return Err(bad(format!("clip {i} crop is empty")));
                }
            }
            let played = (dur as f64 / clip.speed as f64).round() as u64;
            total = total.saturating_add(played);
            if total > MAX_MS {
                return Err(bad("the film is too long"));
            }
        }
        for i in 0..self.clips.len() {
            let t = &self.clips[i].into;
            if t.kind == TransitionKind::None || t.seconds <= 0.0 {
                continue;
            }
            if !t.seconds.is_finite() || t.seconds > (MAX_MS as f32 / 1000.0) {
                return Err(bad(format!("clip {i} transition is not supported")));
            }
            let ms = (t.seconds * 1000.0).round() as u64;
            let a = clip_dur(&self.clips[i]);
            if ms * 2 >= a.max(1) {
                return Err(bad(format!("clip {i} transition is too long")));
            }
            if let Some(next) = self.clips.get(i + 1) {
                let b = clip_dur(next);
                if ms * 2 >= b.max(1) {
                    return Err(bad(format!("clip {i} transition is too long")));
                }
            }
        }
        for (i, t) in self.titles.iter().enumerate() {
            check_span(i, "title", t.from, t.to)?;
            if t.text.chars().count() > 2000 {
                return Err(bad(format!("title {i} is too long")));
            }
            if !t.size.is_finite() || t.size <= 0.0 || t.size > 1000.0 {
                return Err(bad(format!("title {i} size is not supported")));
            }
        }
        for (i, o) in self.overlays.iter().enumerate() {
            check_span(i, "overlay", o.from, o.to)?;
            if !o.width.is_finite() || o.width <= 0.0 || o.width > 100.0 {
                return Err(bad(format!("overlay {i} width is not supported")));
            }
            if !o.opacity.is_finite() || o.opacity < 0.0 || o.opacity > 1.0 {
                return Err(bad(format!("overlay {i} opacity is not supported")));
            }
        }
        for (i, s) in self.sounds.iter().enumerate() {
            check_span(i, "sound", s.from, s.to)?;
            if s.at > MAX_MS {
                return Err(bad(format!("sound {i} position is not supported")));
            }
            if !s.volume.is_finite() || s.volume < 0.0 || s.volume > 10.0 {
                return Err(bad(format!("sound {i} volume is not supported")));
            }
            if s.fade_in > MAX_MS || s.fade_out > MAX_MS {
                return Err(bad(format!("sound {i} fade is not supported")));
            }
        }
        for (i, s) in self.subtitles.iter().enumerate() {
            check_span(i, "subtitle", s.from, s.to)?;
            if s.text.chars().count() > 2000 {
                return Err(bad(format!("subtitle {i} is too long")));
            }
        }
        Ok(())
    }
}

fn clip_dur(c: &Clip) -> u64 {
    let dur = c.to.saturating_sub(c.from);
    (dur as f64 / c.speed.max(0.001) as f64).round() as u64
}

fn check_span(i: usize, kind: &str, from: u64, to: u64) -> Result<()> {
    if to < from {
        return Err(bad(format!("{kind} {i} ends before it starts")));
    }
    if to > MAX_MS || from > MAX_MS {
        return Err(bad(format!("{kind} {i} is outside the film")));
    }
    Ok(())
}

impl FilmProject {
    pub fn check(&self) -> Result<()> {
        if self.version == 0 || self.version > VERSION {
            return Err(bad(format!("film version {} is not supported", self.version)));
        }
        self.film.check()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Film {
        Film {
            clips: vec![Clip {
                from: 0,
                to: 1000,
                ..Clip::default()
            }],
            ..Film::default()
        }
    }

    #[test]
    fn accepts_a_normal_film() {
        base().check().unwrap();
    }

    #[test]
    fn rejects_too_many_clips() {
        let mut film = base();
        film.clips = (0..MAX_CLIPS + 1)
            .map(|_| Clip {
                from: 0,
                to: 100,
                ..Clip::default()
            })
            .collect();
        let err = film.check().unwrap_err().to_string();
        assert!(err.contains("too many clips"), "{err}");
    }

    #[test]
    fn rejects_too_many_titles() {
        let mut film = base();
        film.titles = (0..MAX_TITLES + 1)
            .map(|_| Title {
                text: "t".into(),
                from: 0,
                to: 100,
                ..Title::default()
            })
            .collect();
        let err = film.check().unwrap_err().to_string();
        assert!(err.contains("too many titles"), "{err}");
    }

    #[test]
    fn rejects_too_many_overlays() {
        let mut film = base();
        film.overlays = (0..MAX_OVERLAYS + 1)
            .map(|_| Overlay {
                from: 0,
                to: 100,
                ..Overlay::default()
            })
            .collect();
        let err = film.check().unwrap_err().to_string();
        assert!(err.contains("too many overlays"), "{err}");
    }

    #[test]
    fn rejects_too_many_sounds() {
        let mut film = base();
        film.sounds = (0..MAX_SOUNDS + 1)
            .map(|_| Sound {
                from: 0,
                to: 100,
                ..Sound::default()
            })
            .collect();
        let err = film.check().unwrap_err().to_string();
        assert!(err.contains("too many sounds"), "{err}");
    }

    #[test]
    fn rejects_a_film_longer_than_four_hours() {
        let mut film = base();
        film.clips = vec![Clip {
            from: 0,
            to: MAX_MS + 1,
            ..Clip::default()
        }];
        let err = film.check().unwrap_err().to_string();
        assert!(err.contains("too long"), "{err}");
    }

    #[test]
    fn rejects_a_side_larger_than_4096() {
        let mut film = base();
        film.width = MAX_SIDE + 1;
        let err = film.check().unwrap_err().to_string();
        assert!(err.contains("not supported"), "{err}");
    }

    #[test]
    fn rejects_a_transition_longer_than_half_of_a_neighbour() {
        let mut film = base();
        film.clips = vec![
            Clip {
                from: 0,
                to: 1000,
                into: Transition {
                    kind: TransitionKind::Fade,
                    seconds: 0.6,
                },
                ..Clip::default()
            },
            Clip {
                from: 0,
                to: 1000,
                ..Clip::default()
            },
        ];
        let err = film.check().unwrap_err().to_string();
        assert!(err.contains("transition"), "{err}");
    }

    #[test]
    fn saves_and_reads_a_project() {
        let project = FilmProject {
            version: VERSION,
            film: base(),
            files: vec![FilmFile {
                name: "a.mp4".into(),
                digest: "abc".into(),
            }],
        };
        let text = serde_json::to_string(&project).unwrap();
        let back: FilmProject = serde_json::from_str(&text).unwrap();
        assert_eq!(back, project);
    }

    #[test]
    fn rejects_an_unknown_newer_version() {
        let mut film = base();
        film.version = VERSION + 1;
        let err = film.check().unwrap_err().to_string();
        assert!(err.contains("not supported"), "{err}");
    }

    #[test]
    fn clip_crop_position_defaults_for_old_projects() {
        let json = r#"{"input":0,"from":0,"to":1000}"#;
        let clip: Clip = serde_json::from_str(json).unwrap();
        assert_eq!(clip.fit, Fit::Contain);
        assert_eq!(clip.crop_position, CropPosition::Center);
    }

    #[test]
    fn clip_fit_accepts_blur() {
        let json = r#"{"input":0,"from":0,"to":1000,"fit":"blur","cropPosition":"top"}"#;
        let clip: Clip = serde_json::from_str(json).unwrap();
        assert_eq!(clip.fit, Fit::Blur);
        assert_eq!(clip.crop_position, CropPosition::Top);
    }
}
