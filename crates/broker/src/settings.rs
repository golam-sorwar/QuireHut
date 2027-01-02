//! Settings, recipes and folder rules as small private JSON files.
use crate::{command::Sides, print::PrintOptions};
use ff_core::{
    capture::CaptureSettings,
    recipe::{Conflict, Recipe},
    Anchor, FfError, OcrProfile, PrintSetup, ResizeMode, Resource, Result,
};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use ts_rs::TS;

macro_rules! choice { ($n:ident { $f:ident $(, $r:ident)* }) => {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
    #[serde(rename_all = "lowercase")]
    #[ts(export)]
    pub enum $n { #[default] $f $(, $r)* }
}; }
choice!(Theme {
    System,
    Light,
    Dark,
    Contrast
});
choice!(Motion { System, Reduced, Full });
choice!(LengthUnit { Mm, Cm, In });

/// A size a person uses often, with how a picture of another shape is made to fit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, optional_fields)]
pub struct SavedSize {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub ppi: Option<f32>,
    #[serde(default)]
    pub mode: ResizeMode,
    #[serde(default)]
    pub anchor: Anchor,
    pub background: Option<String>,
    /// What a place that takes the picture asks for besides its size.
    pub format: Option<ff_core::ImageFormat>,
    pub max_bytes: Option<u64>,
    pub lossless: Option<bool>,
    pub policy: Option<ff_core::MetadataPolicy>,
}
impl SavedSize {
    fn fits(&self) -> bool {
        let side = |v| (1..=65_000).contains(&v);
        let named = !self.name.trim().is_empty() && self.name.len() <= 80 && !self.name.chars().any(char::is_control);
        named
            && side(self.width)
            && side(self.height)
            && self.ppi.is_none_or(|p| (1.0..=10_000.0).contains(&p))
            && (self.lossless != Some(true)
                || (self.format == Some(ff_core::ImageFormat::Webp) && self.max_bytes.is_none()))
            && self.max_bytes.is_none_or(|n| (1_000..=1 << 40).contains(&n))
            && self.background.as_ref().is_none_or(|b| b.len() <= 9)
    }
}

/// A photo look kept under a name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SavedLook {
    pub name: String,
    pub adjust: ff_core::Adjust,
}
impl SavedLook {
    fn fits(&self) -> bool {
        let named =
            !self.name.trim().is_empty() && self.name.chars().count() <= 80 && !self.name.chars().any(char::is_control);
        named && adjust_fits(&self.adjust)
    }
}

fn adjust_fits(a: &ff_core::Adjust) -> bool {
    [
        a.exposure,
        a.brightness,
        a.contrast,
        a.saturation,
        a.vibrance,
        a.temperature,
        a.tint,
        a.black,
        a.gamma.unwrap_or(1.0),
        a.blur,
        a.sharpen,
        a.denoise,
        a.highlights,
        a.shadows,
        a.whites,
        a.blacks,
        a.clarity,
        a.vignette,
        a.fade,
        a.grain,
    ]
    .into_iter()
    .all(f32::is_finite)
        && a.white.unwrap_or(255.0).is_finite()
        && [
            a.curve.as_slice(),
            a.curve_red.as_slice(),
            a.curve_green.as_slice(),
            a.curve_blue.as_slice(),
        ]
        .into_iter()
        .all(|c| {
            c.len() <= 64
                && c.iter().all(|p| {
                    p.x.is_finite() && p.y.is_finite() && (0.0..=1.0).contains(&p.x) && (0.0..=1.0).contains(&p.y)
                })
        })
}

/// A way of printing kept under a name. Pages, copies and the printer are chosen each time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SavedPrint {
    pub name: String,
    pub setup: PrintSetup,
    #[serde(default)]
    pub sides: Sides,
    #[serde(default)]
    pub options: PrintOptions,
}
impl SavedPrint {
    fn fits(&self) -> bool {
        let short = |t: &str| t.len() <= 80 && !t.chars().any(char::is_control);
        !self.name.trim().is_empty()
            && short(&self.name)
            && self.setup.pages.len() <= 200
            && [&self.options.paper, &self.options.tray]
                .into_iter()
                .flatten()
                .all(|t| short(t))
    }
}

/// Keep counts and names out of the history, including in incomplete reviews.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CareTotals {
    pub at: u64,
    pub caches: Option<u64>,
    pub browser: Option<u64>,
    pub held: Option<u64>,
}

impl CareTotals {
    fn fits(&self) -> bool {
        (1..=8_640_000_000_000_000).contains(&self.at)
            && [self.caches, self.browser, self.held]
                .iter()
                .all(|n| n.is_none_or(|v| v < 1 << 53))
    }
}

fn source_label(label: &str) -> bool {
    if matches!(
        label,
        "Firefox"
            | "npm downloads"
            | "pip downloads"
            | "Homebrew downloads"
            | "Cargo downloads"
            | "Composer downloads"
            | "Go module downloads"
            | "VS Code · compiled scripts"
            | "VSCodium · compiled scripts"
            | "Python · compiled modules"
            | "Rust · incremental builds"
            | "Cursor · compiled scripts"
            | "Windsurf · compiled scripts"
            | "Exact copy"
            | "Old installers"
            | "Project builds"
    ) || label.starts_with("Project builds · ")
        || crate::system_care::cleanup::known_label(label)
        || crate::system_care::cleanup::rule_known(label)
    {
        return true;
    }
    let Some((app, profile)) = label.split_once(" · ") else {
        return false;
    };
    if app == "Thumbnail cache" {
        return matches!(profile, "normal" | "large" | "x-large" | "xx-large");
    }
    matches!(app, "Chrome" | "Chromium" | "Brave" | "Edge" | "Vivaldi")
        // A profile can have any name. It is shown, never used as a place.
        && !profile.is_empty()
        && !profile.contains(['/', '\\'])
        && !profile.chars().any(char::is_control)
}

/// Versions up to 1.5 know only these browser profiles and count bytes. They drop every setting when they meet
/// another label.
fn later_label(label: &str) -> bool {
    label.len() > 100
        || label.split_once(" · ").is_some_and(|(app, profile)| {
            matches!(app, "Chrome" | "Chromium" | "Brave" | "Edge" | "Vivaldi")
                && profile != "Default"
                && profile
                    .strip_prefix("Profile ")
                    .is_none_or(|id| id.parse::<u16>().is_err())
        })
}

/// Only explicitly saved totals. No names, folder identifiers or paths.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SavedSpaceReading {
    pub at: u64,
    pub logical: u64,
    pub free: Option<u64>,
    pub files: u32,
    pub recursive: bool,
}

impl SavedSpaceReading {
    fn fits(&self) -> bool {
        self.at > 0
            && self.at <= 8_640_000_000_000_000
            && self.logical < (1 << 53)
            && self.free.is_none_or(|n| n < (1 << 53))
            && self.files <= 1_000_000
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Settings {
    #[serde(default)]
    pub care_readings: Vec<SavedSpaceReading>,
    pub care_ignored: Vec<String>,
    pub keep_care_totals: bool,
    pub care_totals: Vec<CareTotals>,
    pub theme: Theme,
    pub motion: Motion,
    pub language: String,
    pub units: LengthUnit,
    pub resource: Resource,
    pub conflict: Conflict,
    /// The list of opened and saved files stays on this computer and can be cleared at any time.
    pub keep_recents: bool,
    /// Keeps the list of unsaved edits until a document is saved or closed, so a crash loses nothing.
    pub keep_unsaved: bool,
    pub check_updates: bool,
    pub download_updates: bool,
    pub favourites: Vec<String>,
    /// Name written on new comments.
    pub author: String,
    /// Command name to key combination, only for changed shortcuts.
    pub shortcuts: BTreeMap<String, String>,
    pub sidebar_collapsed: bool,
    /// Languages offered first when text is recognised. One that is not installed stays chosen.
    pub ocr_languages: Vec<String>,
    /// Picture sizes kept under a name.
    pub sizes: Vec<SavedSize>,
    /// Photo looks kept under a name.
    #[serde(default)]
    pub looks: Vec<SavedLook>,
    /// Ways of printing kept under a name.
    pub prints: Vec<SavedPrint>,
    pub ocr_favourites: Vec<String>,
    pub ocr_recent: Vec<String>,
    pub ocr_profile: OcrProfile,
    pub clip_email: ClipLimit,
    pub clip_messaging: ClipLimit,
    pub markdown: MarkdownView,
    pub capture: CaptureSettings,
    /// Sidebar shortcuts. Nothing is pinned unless the person chooses it.
    #[serde(default)]
    pub pins: Vec<String>,
    /// `kept` is an older Home. `fresh` is a profile created with the newer shortcuts.
    #[serde(default = "kept_home")]
    pub home_set: String,
    #[serde(default)]
    pub spreadsheet_name_seen: bool,
    /// Shows a short suggestion after several files of one kind are opened.
    #[serde(default = "default_true")]
    pub suggest_open_actions: bool,
    /// Only a new profile has not seen the welcome. A file without this entry comes from an earlier version.
    #[serde(default = "seen")]
    pub welcome_seen: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub care_warning_choice: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub care_login_reminder: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub care_folder_choice: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub care_protected_choice: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub care_auto_release_days: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub care_save_map: Option<bool>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            care_readings: Vec::new(),
            care_ignored: Vec::new(),
            care_warning_choice: None,
            care_login_reminder: None,
            care_folder_choice: None,
            care_protected_choice: None,
            care_auto_release_days: None,
            care_save_map: None,
            keep_care_totals: false,
            care_totals: Vec::new(),
            theme: Theme::System,
            motion: Motion::System,
            language: "en".into(),
            units: LengthUnit::Mm,
            resource: Resource::Auto,
            conflict: Conflict::Number,
            keep_recents: true,
            keep_unsaved: true,
            check_updates: false,
            download_updates: false,
            favourites: [
                "edit-pdf",
                "merge",
                "compress-pdf",
                "resize-image",
                "compress-image",
                "convert",
            ]
            .map(String::from)
            .to_vec(),
            author: "Reviewer".into(),
            shortcuts: BTreeMap::new(),
            sidebar_collapsed: false,
            ocr_languages: vec!["eng".into()],
            sizes: vec![],
            looks: vec![],
            prints: vec![],
            ocr_favourites: vec![],
            ocr_recent: vec![],
            ocr_profile: OcrProfile::Any,
            clip_email: ClipLimit {
                bytes: Some(20_000_000),
                height: 480,
            },
            clip_messaging: ClipLimit {
                bytes: Some(16_000_000),
                height: 720,
            },
            markdown: MarkdownView::default(),
            capture: CaptureSettings::default(),
            pins: Vec::new(),
            home_set: "fresh".into(),
            spreadsheet_name_seen: true,
            suggest_open_actions: true,
            welcome_seen: false,
        }
    }
}

fn seen() -> bool {
    true
}
fn kept_home() -> String {
    "kept".into()
}
fn default_true() -> bool {
    true
}
/// How Markdown documents are shown, as last chosen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct MarkdownView {
    /// `read`, `source`, `split` or `print`.
    pub mode: String,
    /// Height of the letters in pixels.
    pub size: f32,
    /// Lines per height of the letters.
    pub leading: f32,
    /// Longest line in letters. Zero uses the whole width.
    pub width: u32,
    pub side: bool,
    pub typewriter: bool,
    pub focus: bool,
}
impl Default for MarkdownView {
    fn default() -> Self {
        Self {
            mode: "split".into(),
            size: 15.0,
            leading: 1.6,
            width: 80,
            side: true,
            typewriter: false,
            focus: false,
        }
    }
}
impl MarkdownView {
    fn fits(&self) -> bool {
        ["read", "source", "split", "print"].contains(&self.mode.as_str())
            && (8.0..=40.0).contains(&self.size)
            && (1.0..=3.0).contains(&self.leading)
            && self.width <= 400
    }
}
/// What a video for one purpose may measure, as last chosen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClipLimit {
    /// No limit when missing.
    #[ts(type = "number | null")]
    pub bytes: Option<u64>,
    pub height: u32,
}
impl ClipLimit {
    fn fits(&self) -> bool {
        (2..=16_384).contains(&self.height) && self.bytes.is_none_or(|b| (1000..=1 << 50).contains(&b))
    }
}

impl Settings {
    pub fn check(&self) -> Result<()> {
        // Each list has room of its own, so one can't push out what the other holds.
        let later = self.care_ignored.iter().filter(|s| later_label(s)).count();
        let ok = later <= 100
            && self.care_ignored.len() - later <= 100
            && self
                .care_ignored
                .iter()
                .all(|s| s.chars().count() <= 100 && source_label(s))
            && self.care_auto_release_days.is_none_or(|d| matches!(d, 7 | 30))
            && self.care_totals.len() <= 24
            && self.care_totals.iter().all(CareTotals::fits)
            && self.care_readings.len() <= 12
            && self.care_readings.iter().all(SavedSpaceReading::fits)
            && self.author.len() <= 80
            && !self.author.chars().any(char::is_control)
            && self.favourites.len() <= 1000
            && self.shortcuts.len() <= 100
            && self.sizes.len() <= 100
            && self.sizes.iter().all(SavedSize::fits)
            && self.looks.len() <= 100
            && self.looks.iter().all(SavedLook::fits)
            && self.clip_email.fits()
            && self.clip_messaging.fits()
            && self.markdown.fits()
            && self.prints.len() <= 100
            && self.prints.iter().all(SavedPrint::fits)
            && self.language.len() <= 12
            && matches!(self.home_set.as_str(), "kept" | "fresh")
            && self.pins.len() <= 40
            && self
                .pins
                .iter()
                .all(|id| (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
            && [&self.ocr_languages, &self.ocr_favourites, &self.ocr_recent]
                .iter()
                .all(|l| l.len() <= 400 && l.iter().all(|i| ff_core::languages::valid_id(i)));
        if ok {
            self.capture.check()?;
            Ok(())
        } else {
            Err(FfError::invalid("a setting is out of range"))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SavedRecipe {
    pub name: String,
    pub recipe: Recipe,
}

/// Applies a recipe to files that appear in a folder. Always off until switched on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WatchRule {
    /// Empty for a new rule.
    pub id: String,
    pub name: String,
    pub recipe: String,
    pub enabled: bool,
    /// Also looks in folders inside the folder.
    #[serde(default)]
    pub recursive: bool,
    /// Folder grants when saving; display names when listing.
    pub source: String,
    pub target: String,
}

/// Newer versions may know other preferences. Keep those on disk and out of the page.
#[derive(Deserialize, Serialize)]
struct Preferences {
    #[serde(flatten)]
    known: Settings,
    #[serde(flatten)]
    extra: BTreeMap<String, serde_json::Value>,
}

/// Holds the exceptions that earlier versions refuse. 1.4 and 1.5 keep a name they do not know, older ones drop it.
const LATER: &str = "careIgnoredLater";

/// The saved choices, or nothing when the file is missing or damaged.
pub(crate) fn preferences(path: &Path) -> Option<Settings> {
    let Preferences { mut known, mut extra } = read(path)?;
    let later = extra
        .remove(LATER)
        .and_then(|v| serde_json::from_value::<Vec<String>>(v).ok());
    for label in later.unwrap_or_default().into_iter().take(100) {
        // One bad entry must not cost every other setting.
        let fits = later_label(&label) && label.chars().count() <= 100 && source_label(&label);
        if fits && !known.care_ignored.contains(&label) {
            known.care_ignored.push(label);
        }
    }
    known.check().ok()?;
    Some(known)
}

/// The choices a start begins with. A damaged file still shows that the application is not new here.
pub(crate) fn at_start(path: &Path) -> Settings {
    preferences(path).unwrap_or_else(|| Settings {
        welcome_seen: path.exists(),
        ..Settings::default()
    })
}

pub(crate) fn save_preferences(path: &Path, settings: &Settings) -> Result<()> {
    let mut extra = if path.try_exists()? {
        let old: Preferences = read(path).ok_or_else(|| FfError::damaged("settings"))?;
        old.known.check()?;
        old.extra
    } else {
        BTreeMap::new()
    };
    let mut known = settings.clone();
    let (later, earlier): (Vec<_>, _) = known.care_ignored.into_iter().partition(|label| later_label(label));
    known.care_ignored = earlier;
    extra.remove(LATER);
    if !later.is_empty() {
        extra.insert(LATER.into(), later.into());
    }
    let bytes = serde_json::to_vec_pretty(&Preferences { known, extra }).map_err(|_| FfError::invalid("settings"))?;
    if bytes.len() > 4 << 20 {
        return Err(FfError::invalid("settings too large"));
    }
    write_with(path, |file| Ok(file.write_all(&bytes)?))
}

/// Replaces a file completely or not at all.
pub fn write(path: &Path, value: &impl Serialize) -> Result<()> {
    write_with(path, |f| {
        f.write_all(&serde_json::to_vec_pretty(value).map_err(|_| FfError::invalid("settings"))?)?;
        Ok(())
    })
}
/// Let larger private files stream into the same atomic replacement.
pub(crate) fn write_with(path: &Path, put: impl FnOnce(&mut fs::File) -> Result<()>) -> Result<()> {
    let dir = path.parent().ok_or_else(|| FfError::invalid("settings folder"))?;
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".{}.tmp", ff_jobs::id()));
    let r = (|| -> Result<()> {
        let mut o = fs::OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        let mut f = o.open(&tmp)?;
        put(&mut f)?;
        f.sync_all()?;
        fs::rename(&tmp, path)?;
        Ok(())
    })();
    if r.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    r
}
pub fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    read_up_to(path, 4 << 20)
}
pub fn read_up_to<T: DeserializeOwned>(path: &Path, limit: u64) -> Option<T> {
    let m = fs::metadata(path).ok()?;
    if m.len() > limit {
        return None;
    }
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

/// Recipe names become file names, so only plain portable ones are allowed.
pub fn recipe_path(config: &Path, name: &str) -> Result<PathBuf> {
    let n = name.trim();
    if n.is_empty() || n.len() > 80 || ff_export::sanitise(n) != n || n.contains('.') {
        return Err(FfError::invalid("use a short name without special characters"));
    }
    Ok(config.join("recipes").join(format!("{n}.json")))
}
pub fn recipes(config: &Path) -> (Vec<SavedRecipe>, Vec<String>) {
    let (mut good, mut bad) = (vec![], vec![]);
    for e in fs::read_dir(config.join("recipes")).into_iter().flatten().flatten() {
        let p = e.path();
        if p.extension().is_none_or(|x| x != "json") {
            continue;
        }
        let name = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        match fs::read_to_string(&p).ok().and_then(|s| Recipe::parse(&s).ok()) {
            Some(recipe) => good.push(SavedRecipe { name, recipe }),
            None => bad.push(name),
        }
    }
    good.sort_by(|a, b| crate::natural(&a.name, &b.name));
    (good, bad)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn computer_care_reopens_legacy_settings_and_saved_history() {
        let config = tempfile::tempdir().unwrap();
        let path = config.path().join("settings.json");
        // Persisted before the display-name change and the new folder choice.
        let legacy = serde_json::json!({
            "pins": ["system-care"],
            "favourites": ["system-care"],
            "careIgnored": ["Firefox", "Cargo downloads"],
            "careLoginReminder": true,
            "careWarningChoice": false,
            "keepCareTotals": true,
            "careTotals": [{"at": 500, "caches": null, "browser": 0, "held": 42}],
            "careReadings": [{"at": 501, "logical": 781, "free": 360, "files": 4, "recursive": true}]
        });
        write(&path, &legacy).unwrap();
        let mut settings: Settings = read(&path).unwrap();
        settings.check().unwrap();
        assert_eq!(settings.care_folder_choice, None);
        settings.care_folder_choice = Some(false);
        write(&path, &settings).unwrap();
        assert_eq!(read::<Settings>(&path).unwrap(), settings);
        let saved: serde_json::Value = read(&path).unwrap();
        for (key, value) in legacy.as_object().unwrap() {
            assert_eq!(saved.get(key), Some(value), "{key} must survive a settings edit");
        }
    }

    #[test]
    fn computer_care_finds_pre_rename_safety_net_receipts() {
        use crate::system_care::cleanup::Cleanup;
        use ff_export::{transfer::Root, Identity};
        let config = tempfile::tempdir().unwrap();
        let root = config.path().join("system-care");
        let mut private = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            private.mode(0o700);
        }
        let batch = ff_jobs::id();
        let dir = root.join(&batch);
        private.recursive(true).create(&dir).unwrap();
        let id = ff_jobs::id();
        let held = dir.join(&id);
        fs::write(&held, b"thumbnail").unwrap();
        // Keep the historical on-disk keys independent of the current receipt serializer.
        let receipt = serde_json::json!({
            "when": 530,
            "picks": [{
                "id": id, "kind": "Thumbnail", "source": "Thumbnails", "keeper": null,
                "target": {
                    "leaf": "original.png", "parent": Root::new(config.path()).unwrap(),
                    "identity": Identity::of(&held).unwrap()
                }
            }]
        });
        write(&dir.join("receipt.json"), &receipt).unwrap();
        let recovery = Cleanup::default().recovery(config.path()).unwrap();
        let report = serde_json::to_value(recovery).unwrap();
        assert_eq!(report["unavailable"], 0);
        assert_eq!(report["batches"][0]["batch"], batch);
        assert_eq!(report["batches"][0]["items"][0]["id"], id);
        assert_eq!(fs::read(held).unwrap(), b"thumbnail");
    }

    #[test]
    fn an_exception_for_any_profile_name_leaves_settings_that_an_earlier_version_accepts() {
        let config = tempfile::tempdir().unwrap();
        let path = config.path().join("settings.json");
        let long = format!("Chrome · {}", "家".repeat(40));
        let project = format!("Project builds · {}", "家".repeat(40));
        let earlier = ["Firefox", "Chrome · Default", "Edge · Profile 12"];
        let settings = Settings {
            care_ignored: earlier
                .iter()
                .map(|s| s.to_string())
                .chain(["Chromium · Work · Snap".into(), long, project])
                .collect(),
            keep_recents: false,
            ..Default::default()
        };
        settings.check().unwrap();
        save_preferences(&path, &settings).unwrap();
        // Version 1.5 refuses the whole file for a profile that is neither Default nor numbered, or above 100 bytes.
        let raw: serde_json::Value = read(&path).unwrap();
        assert_eq!(raw["careIgnored"], serde_json::json!(earlier));
        assert_eq!(preferences(&path).unwrap(), settings);
        save_preferences(&path, &settings).unwrap();
        assert_eq!(preferences(&path).unwrap(), settings);
        save_preferences(&path, &Settings::default()).unwrap();
        assert_eq!(preferences(&path).unwrap(), Settings::default());
        // A full list from an earlier version does not push out the others.
        let full = |from: usize| (from..from + 100).map(|n| format!("Chrome · Profile {n}"));
        let mut both = Settings {
            care_ignored: full(1).chain(["Chrome · Work".into()]).collect(),
            ..Default::default()
        };
        save_preferences(&path, &both).unwrap();
        assert_eq!(preferences(&path).unwrap(), both);
        both.care_ignored.push("Chrome · Profile 101".into());
        assert!(both.check().is_err());
    }

    #[test]
    fn care_preferences_do_not_accept_paths_or_unbounded_history() {
        let mut s = Settings::default();
        assert!(s.care_warning_choice.is_none());
        s.care_warning_choice = Some(false);
        assert_eq!(s.care_login_reminder, None);
        s.care_login_reminder = Some(true);
        assert!(s.care_folder_choice.is_none());
        s.care_folder_choice = Some(false);
        let reopened: Settings = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
        assert_eq!(reopened.care_warning_choice, Some(false));
        assert_eq!(reopened.care_login_reminder, Some(true));
        assert_eq!(reopened.care_folder_choice, Some(false));
        assert!(!s.keep_care_totals && s.care_totals.is_empty() && s.care_ignored.is_empty());
        s.care_ignored = vec![
            "Firefox".into(),
            "Edge · Profile 1".into(),
            "Chromium · Work · Snap".into(),
            "Cargo downloads".into(),
        ];
        s.care_totals = vec![
            CareTotals {
                at: 50,
                caches: None,
                browser: Some(0),
                held: Some(130)
            };
            24
        ];
        assert!(s.check().is_ok());
        s.care_ignored.push("Chrome · Profile 1/Private".into());
        assert!(s.check().is_err());
        s.care_ignored.pop();
        s.care_totals.push(s.care_totals[0].clone());
        assert!(s.check().is_err());
    }
    #[test]
    fn only_a_small_set_of_measured_totals_can_be_saved() {
        let reading = SavedSpaceReading {
            at: 1,
            logical: 20,
            free: None,
            files: 1,
            recursive: true,
        };
        let mut settings = Settings {
            care_readings: vec![reading.clone(); 12],
            ..Default::default()
        };
        assert!(settings.check().is_ok());
        let stored = serde_json::to_vec(&settings).unwrap();
        assert_eq!(serde_json::from_slice::<Settings>(&stored).unwrap(), settings);
        settings.care_readings.push(reading);
        assert!(settings.check().is_err());
        settings.care_readings.truncate(1);
        settings.care_readings[0].logical = 1 << 53;
        assert!(settings.check().is_err());
        let old: Settings = serde_json::from_str("{}").unwrap();
        assert!(old.care_readings.is_empty());
    }
    #[test]
    fn settings_of_earlier_versions_still_load() {
        let old = r#"{"theme":"dark","author":"R","sizes":[{"name":"Shop","width":600,"height":400}]}"#;
        let s: Settings = serde_json::from_str(old).unwrap();
        assert!(s.check().is_ok() && s.prints.is_empty());
        assert_eq!((s.theme, s.sizes.len(), s.keep_recents), (Theme::Dark, 1, true));
        assert!(!s.check_updates && !s.download_updates);
        let opted_in = Settings {
            check_updates: true,
            download_updates: true,
            ..s.clone()
        };
        let restored: Settings = serde_json::from_slice(&serde_json::to_vec(&opted_in).unwrap()).unwrap();
        assert_eq!(restored, opted_in);
        assert_eq!(s.home_set, "kept");
        assert!(!s.spreadsheet_name_seen);
        assert!(Settings::default().spreadsheet_name_seen);
        assert!(s.welcome_seen && !Settings::default().welcome_seen);
        assert!(s.pins.is_empty());
        assert_eq!(Settings::default().home_set, "fresh");
        assert!(Settings::default().pins.is_empty());
    }
    #[test]
    fn only_a_profile_without_a_settings_file_is_new() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        assert!(!at_start(&path).welcome_seen);
        fs::write(&path, "{").unwrap();
        assert!(at_start(&path).welcome_seen);
    }
    #[test]
    fn an_old_settings_file_opens_with_default_capture_settings() {
        let old: Settings = serde_json::from_str(r#"{"theme":"dark","markdown":{"mode":"source"}}"#).unwrap();
        assert_eq!(old.capture, ff_core::capture::CaptureSettings::default());
        assert!(old.check().is_ok());
        let mut changed = old.clone();
        changed.capture.native = ff_core::capture::NativeCapture::Off;
        changed.capture.card_seconds = 9;
        let reopened: Settings = serde_json::from_slice(&serde_json::to_vec(&changed).unwrap()).unwrap();
        assert_eq!(reopened, changed);
        assert!(reopened.check().is_ok());
        changed.capture.card_corner = "\n".into();
        assert!(changed.check().is_err());
    }
    #[test]
    fn a_way_of_printing_is_kept_whole() {
        let p = r#"{"name":"Office","setup":{"paper":[595.28,841.89],"columns":2,"grey":true},"sides":"long-edge","options":{"tray":"Tray2","quality":"draft"}}"#;
        let mut s = Settings {
            prints: vec![serde_json::from_str(p).unwrap()],
            ..Default::default()
        };
        assert!(s.check().is_ok());
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
        assert_eq!(
            (back.prints[0].sides, back.prints[0].setup.columns),
            (Sides::LongEdge, 2)
        );
        s.prints[0].name = "\n".into();
        assert!(s.check().is_err());
    }
}

#[test]
fn saved_webp_sizes_keep_lossless_separate_from_a_byte_limit() {
    let old = serde_json::json!({"name":"card", "width":600,"height":600,"format":"webp"});
    let mut value = old.clone();
    value["lossless"] = true.into();
    let size: SavedSize = serde_json::from_value(value).unwrap();
    assert!(size.fits());
    assert_eq!(serde_json::to_value(&size).unwrap()["lossless"], true);
    let mut mixed = serde_json::to_value(&size).unwrap();
    mixed["maxBytes"] = 40000.into();
    assert!(!serde_json::from_value::<SavedSize>(mixed).unwrap().fits());
    assert!(serde_json::from_value::<SavedSize>(old).unwrap().fits());
}

#[test]
fn saved_looks_round_trip_after_restart() {
    let mut s = Settings::default();
    s.looks.push(SavedLook {
        name: "My warm look".into(),
        adjust: ff_core::Adjust {
            temperature: 22.0,
            contrast: 8.0,
            ..Default::default()
        },
    });
    assert!(s.check().is_ok());
    let json = serde_json::to_string(&s).unwrap();
    let back: Settings = serde_json::from_str(&json).unwrap();
    assert_eq!(back.looks.len(), 1);
    assert_eq!(back.looks[0].name, "My warm look");
    assert_eq!(back.looks[0].adjust.temperature, 22.0);

    let old: Settings = serde_json::from_str(r#"{"language":"en"}"#).unwrap();
    assert!(old.looks.is_empty());
}
