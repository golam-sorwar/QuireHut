//! Screen pictures and recordings that the window or native capture made. They arrive in pieces or
//! independently playable segments, keep a versioned per-take manifest for crash recovery, assemble
//! multi-segment takes via the offline media pipeline before preview/save/copy, and are saved like
//! every other result. The window never sees where they are kept.
use crate::{store::missing, Broker, Visit};
use ff_core::{
    capture::{GuidePlan, MarkPlan, StudioPlan, TakeDetails, TakePart, MAX_RECORD_MS},
    protocol::{Answer, Ask, Input},
    recipe::Conflict,
    FfError, Result, Secret,
};
use ff_export::{publish, Outcome};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command as ProcessCommand,
    time::{SystemTime, UNIX_EPOCH},
};

/// Largest piece taken at once, so that neither side holds much of a recording.
const PIECE: usize = 8 << 20;
const PICTURE: u64 = 256 << 20;
/// Soft segment boundary for recoverable multi-segment recordings.
const SEGMENT_LIMIT: u64 = 512 << 20;
/// Upper bound when free disk space cannot be queried. Actual limit is bounded by free space minus SPARE.
const FALLBACK_RECORDING_LIMIT: u64 = 128 << 30;
/// Disk space that a recording never uses up.
const SPARE: u64 = 200 << 20;

/// Whether a segment can be published. Unverified is not a success.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Playable,
    Unusable,
    Unverified,
}
const MANIFEST_SCHEMA: u32 = 2;
/// Largest note file a take keeps beside its manifest.
const NOTE_LIMIT: u64 = 4 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoteKind {
    Parts,
    Details,
    Marks,
    Studio,
    Guide,
    Words,
    Preview,
}
impl NoteKind {
    fn parse(kind: &str) -> Result<Self> {
        match kind {
            "parts" | "parts.json" => Ok(Self::Parts),
            "details" | "details.json" => Ok(Self::Details),
            "marks" | "marks.json" => Ok(Self::Marks),
            "studio" | "studio.json" => Ok(Self::Studio),
            "guide" | "guide.json" => Ok(Self::Guide),
            "words" | "words.json" => Ok(Self::Words),
            "preview" | "preview.webp" => Ok(Self::Preview),
            _ => Err(FfError::invalid("unknown take file")),
        }
    }
    fn filename(self) -> &'static str {
        match self {
            Self::Parts => "parts.json",
            Self::Details => "details.json",
            Self::Marks => "marks.json",
            Self::Studio => "studio.json",
            Self::Guide => "guide.json",
            Self::Words => "words.json",
            Self::Preview => "preview.webp",
        }
    }
}

fn made_from(kind: &str) -> Result<Made> {
    match kind {
        "png" => Ok(Made::Png),
        "mp4" => Ok(Made::Mp4),
        "webm" => Ok(Made::Webm),
        _ => Err(FfError::invalid("capture kind")),
    }
}

fn plain_handle(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 200
        && !text.chars().any(char::is_control)
        && !text.contains('/')
        && !text.contains('\\')
        && !text.contains("..")
}

fn check_parts(parts: &[TakePart]) -> Result<()> {
    let fits = parts.len() <= 256
        && parts.iter().all(|p| {
            plain_handle(&p.file)
                && p.start_ms <= MAX_RECORD_MS
                && p.duration_ms <= MAX_RECORD_MS
                && p.start_ms
                    .checked_add(p.duration_ms)
                    .is_some_and(|end| end <= MAX_RECORD_MS)
        });
    if fits {
        Ok(())
    } else {
        Err(FfError::invalid("the take parts are out of range"))
    }
}

fn valid_words(value: &serde_json::Value) -> bool {
    let words = match value {
        serde_json::Value::Array(words) => words,
        serde_json::Value::Object(map) => match map.get("words") {
            Some(serde_json::Value::Array(words)) => words,
            _ => return false,
        },
        _ => return false,
    };
    words.iter().all(|word| match word {
        serde_json::Value::String(text) => text.len() <= 2000,
        serde_json::Value::Object(map) => map
            .get("text")
            .and_then(|t| t.as_str())
            .is_some_and(|text| text.len() <= 2000),
        _ => false,
    })
}

fn check_note(kind: NoteKind, body: &[u8]) -> Result<()> {
    let bad = || FfError::invalid("the take file is not valid");
    match kind {
        NoteKind::Parts => {
            let parts: Vec<TakePart> = serde_json::from_slice(body).map_err(|_| bad())?;
            check_parts(&parts)?;
        }
        NoteKind::Details => {
            let details: TakeDetails = serde_json::from_slice(body).map_err(|_| bad())?;
            details.check()?;
        }
        NoteKind::Marks => {
            let marks: MarkPlan = serde_json::from_slice(body).map_err(|_| bad())?;
            marks.check()?;
        }
        NoteKind::Studio => {
            let studio: StudioPlan = serde_json::from_slice(body).map_err(|_| bad())?;
            studio.check()?;
        }
        NoteKind::Guide => {
            let guide: GuidePlan = serde_json::from_slice(body).map_err(|_| bad())?;
            guide.check()?;
        }
        NoteKind::Words => {
            let value: serde_json::Value = serde_json::from_slice(body).map_err(|_| bad())?;
            if !valid_words(&value) {
                return Err(bad());
            }
        }
        NoteKind::Preview => {
            if body.len() < 12 || &body[..4] != b"RIFF" || &body[8..12] != b"WEBP" {
                return Err(FfError::damaged("the take preview is not a picture"));
            }
        }
    }
    Ok(())
}

fn write_note(folder: &Path, kind: NoteKind, body: &[u8]) -> Result<()> {
    if body.len() as u64 > NOTE_LIMIT {
        return Err(FfError::invalid("the take file is too large"));
    }
    check_note(kind, body)?;
    crate::settings::write_with(&folder.join(kind.filename()), |f| {
        f.write_all(body)?;
        Ok(())
    })
}

fn note_bytes(folder: &Path, kind: NoteKind) -> Option<Vec<u8>> {
    let path = folder.join(kind.filename());
    let meta = fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > NOTE_LIMIT {
        return None;
    }
    fs::read(path).ok()
}

fn note_json<T: serde::de::DeserializeOwned>(folder: &Path, kind: NoteKind) -> Option<T> {
    let bytes = note_bytes(folder, kind)?;
    serde_json::from_slice(&bytes).ok()
}

/// Whether a take has stored words, without reading them for a listing.
fn has_words(folder: &Path) -> bool {
    let path = folder.join(NoteKind::Words.filename());
    fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() > 1 && m.len() <= NOTE_LIMIT)
}

/// Whether a take has a whole stored preview, without reading the whole file for a listing.
fn has_preview(folder: &Path) -> bool {
    let path = folder.join(NoteKind::Preview.filename());
    let Ok(meta) = fs::metadata(&path) else {
        return false;
    };
    if !meta.is_file() || !(12..=NOTE_LIMIT).contains(&meta.len()) {
        return false;
    }
    let mut head = [0u8; 12];
    fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok()
        && &head[..4] == b"RIFF"
        && &head[8..12] == b"WEBP"
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Made {
    Png,
    Webm,
    Mp4,
}
impl Made {
    const ALL: [Self; 3] = [Self::Png, Self::Webm, Self::Mp4];
    fn name(self) -> &'static str {
        match self {
            Self::Png => "Screen picture.png",
            Self::Webm => "Screen recording.webm",
            Self::Mp4 => "Screen recording.mp4",
        }
    }
    fn ext(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Webm => "webm",
            Self::Mp4 => "mp4",
        }
    }
    fn kind(self) -> &'static str {
        match self {
            Self::Png => "screenshot",
            Self::Webm | Self::Mp4 => "recording",
        }
    }
    fn segment_name(self, index: u32) -> String {
        if index == 0 {
            self.name().to_owned()
        } else {
            format!("segment-{index:04}.{}", self.ext())
        }
    }
    fn assembled_name(self) -> String {
        format!("assembled.{}", self.ext())
    }
    fn most(self, free: Option<u64>) -> u64 {
        match self {
            Self::Png => PICTURE,
            Self::Webm | Self::Mp4 => match free {
                Some(avail) => avail.saturating_sub(SPARE),
                None => FALLBACK_RECORDING_LIMIT,
            },
        }
    }
    /// Whether these are the first bytes of such a file.
    fn begins(self, b: &[u8]) -> bool {
        match self {
            Self::Png => b.starts_with(b"\x89PNG\r\n\x1a\n"),
            Self::Webm => b.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]),
            Self::Mp4 => b.get(4..8) == Some(b"ftyp"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SegmentRecord {
    index: u32,
    filename: String,
    bytes: u64,
    complete: bool,
    created_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TakeManifest {
    #[serde(default = "default_schema")]
    schema: u32,
    take: String,
    made: Made,
    status: String,
    #[serde(default)]
    run_id: String,
    created_at: u64,
    bytes: u64,
    segments: u32,
    #[serde(default)]
    segment_records: Vec<SegmentRecord>,
    #[serde(default)]
    duration_ms: u64,
    #[serde(default)]
    width: u32,
    #[serde(default)]
    height: u32,
    #[serde(default)]
    label: String,
    #[serde(default)]
    marks_version: u64,
    #[serde(default)]
    bookmarks: Vec<u64>,
    #[serde(default)]
    lost_segments: Vec<u32>,
    #[serde(default)]
    saved_name: Option<String>,
}

fn default_schema() -> u32 {
    MANIFEST_SCHEMA
}

#[derive(Deserialize)]
#[serde(
    tag = "step",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Step {
    Start {
        made: Made,
        #[serde(default)]
        label: Option<String>,
    },
    /// The bytes come beside the request. `at` is how much arrived before them in this segment.
    Piece {
        take: String,
        at: u64,
        #[serde(default)]
        segment: Option<u32>,
    },
    /// Seals the current segment and opens the next independently playable segment.
    Segment {
        take: String,
    },
    /// Updates descriptive metadata (dimensions, duration, bookmarks, label) for the recent-captures tray.
    Meta {
        take: String,
        #[serde(default)]
        duration_ms: Option<u64>,
        #[serde(default)]
        width: Option<u32>,
        #[serde(default)]
        height: Option<u32>,
        #[serde(default)]
        label: Option<String>,
        #[serde(default)]
        bookmarks: Option<Vec<u64>>,
    },
    Keep {
        take: String,
    },
    Save {
        take: String,
        #[serde(default)]
        name: Option<String>,
    },
    /// Copies the take's pixels (for PNG) or assembled file (for recordings or when `file` is true) to the clipboard.
    Copy {
        take: String,
        #[serde(default)]
        file: bool,
    },
    /// Lists recent and recoverable takes stored on this computer.
    List {},
    /// Opens a previously interrupted take for inspection, saving or repair.
    Recover {
        take: String,
    },
    /// Reports scratch volume free space and current take counts.
    Status {},
    /// Saves one of the small files kept beside a take's manifest.
    Note {
        take: String,
        kind: String,
        #[serde(default)]
        body: Option<serde_json::Value>,
    },
    /// Reads one of the small files kept beside a take's manifest.
    Notes {
        take: String,
        kind: String,
    },
    /// Opens the picture of a finished take so the existing text reader can run on it.
    Picture {
        take: String,
    },
    /// Removes every stored words file saved beside local takes.
    ForgetWords {},
    /// Makes the small stored picture of a finished take, or repairs a damaged one.
    Preview {
        take: String,
    },
    /// Permanently replaces a picture take with its marked/redacted pixels and clears marks and words.
    Flatten {
        take: String,
    },
    /// Renders a framed picture from the current (marked) capture without touching the original.
    Frame {
        take: String,
        operation: serde_json::Value,
        copy: bool,
    },
    Drop {
        take: String,
        /// Set only by the owner that is discarding this take. A live recording refuses a drop without it.
        #[serde(default)]
        release: bool,
    },
    /// Brings a recently discarded take back from `discarded`.
    Restore {
        take: String,
    },
    /// Removes discarded takes left behind, including after a crash.
    Purge {},
    /// Lists the takes old enough to remove for a clean-up age in days.
    CleanPreview {
        days: u32,
    },
    /// Removes takes old enough for a clean-up age in days, sparing favourites, unsaved takes and active takes.
    Clean {
        days: u32,
    },
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn write_manifest(folder: &Path, manifest: &TakeManifest) -> Result<()> {
    crate::settings::write(&folder.join("take.json"), manifest)
}

fn read_manifest(folder: &Path) -> Option<TakeManifest> {
    let bytes = fs::read(folder.join("take.json")).ok()?;
    let m: TakeManifest = serde_json::from_slice(&bytes).ok()?;
    // Reject malicious manifests with path traversal in segment names.
    for seg in &m.segment_records {
        if seg.filename != m.made.segment_name(seg.index) {
            return None;
        }
    }
    Some(m)
}

fn segment_paths(folder: &Path, made: Made, manifest: Option<&TakeManifest>) -> Vec<(u32, PathBuf)> {
    let mut out = Vec::new();
    let count = manifest.map(|m| m.segments.max(1)).unwrap_or(1);
    let upper = count.clamp(1, 10_000);
    for idx in 0..upper {
        let p = folder.join(made.segment_name(idx));
        if p.is_file() {
            out.push((idx, p));
        }
    }
    // Also pick up any extra sequential segments beyond manifest count if a crash occurred mid-rollover.
    for idx in upper..10_000u32 {
        let p = folder.join(made.segment_name(idx));
        if p.is_file() {
            out.push((idx, p));
        } else {
            break;
        }
    }
    out
}

fn total_take_bytes(folder: &Path, made: Made, manifest: Option<&TakeManifest>) -> u64 {
    segment_paths(folder, made, manifest)
        .into_iter()
        .filter_map(|(_, p)| fs::metadata(p).ok().map(|m| m.len()))
        .sum()
}

fn valid_take(take: &str) -> bool {
    take.len() == 32 && take.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Bytes held under a take or discarded folder, without following links.
fn folder_bytes(path: &Path, depth: u8) -> u64 {
    if depth == 0 {
        return 0;
    }
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    entries
        .flatten()
        .take(10_000)
        .map(|entry| {
            let Ok(kind) = entry.file_type() else {
                return 0;
            };
            if kind.is_file() {
                entry.metadata().map(|m| m.len()).unwrap_or(0)
            } else if kind.is_dir() {
                folder_bytes(&entry.path(), depth - 1)
            } else {
                0
            }
        })
        .sum()
}

pub(crate) fn find_media_tool(worker: &Path, name: &str) -> Option<PathBuf> {
    let exe = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let mut candidates = Vec::new();
    if let Some(dir) = worker.parent() {
        candidates.push(dir.join(&exe));
        candidates.push(dir.join("engines").join(&exe));
        if let Some(root) = dir.parent().and_then(|p| p.parent()) {
            candidates.push(root.join("vendor").join("ffmpeg").join(&exe));
        }
    }
    candidates.push(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../vendor/ffmpeg")
            .join(&exe),
    );
    candidates.into_iter().find(|p| p.is_file())
}

impl Broker {
    /// Native capture needs a private staging directory covered by startup cleanup.
    pub fn capture_staging(&self) -> PathBuf {
        self.queue.scratch()
    }

    fn capture_root(&self) -> PathBuf {
        if self.keeps_unsaved() {
            self.cache_dir().join("captures")
        } else {
            self.capture_staging().join("captures")
        }
    }

    fn capture_roots(&self) -> impl Iterator<Item = PathBuf> {
        std::iter::once(self.cache_dir().join("captures"))
            .chain(self.scratches().into_iter().map(|p| p.join("captures")))
    }

    fn prepare_captures(&self) -> Result<PathBuf> {
        let root = self.capture_root();
        if let Err(e) = fs::create_dir(&root) {
            if e.kind() != std::io::ErrorKind::AlreadyExists || !fs::symlink_metadata(&root)?.is_dir() {
                return Err(e.into());
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&root, fs::Permissions::from_mode(0o700))?;
            if fs::metadata(&root)?.permissions().mode() & 0o077 != 0 {
                return Err(FfError::invalid("this drive cannot keep recordings private"));
            }
        }
        Ok(root)
    }

    fn capture_run(&self) -> String {
        self.scratch
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }

    fn active_capture(&self, m: &TakeManifest) -> bool {
        m.status == "recording"
            && (m.run_id == self.capture_run()
                || (m.run_id.len() == 32
                    && m.run_id.bytes().all(|b| b.is_ascii_hexdigit())
                    && ff_jobs::notes::goes_on(&self.cache_dir().join("work").join(&m.run_id))))
    }

    fn take_folder(&self, take: &str) -> Result<PathBuf> {
        if !valid_take(take) {
            return Err(missing("recording"));
        }
        for root in self.capture_roots().chain(std::iter::once(self.scratch.clone())) {
            let folder = root.join(format!("take-{take}"));
            if fs::symlink_metadata(&root).is_ok_and(|m| m.is_dir())
                && fs::symlink_metadata(&folder).is_ok_and(|m| m.is_dir())
            {
                if read_manifest(&folder).is_some_and(|m| m.run_id != self.capture_run() && self.active_capture(&m)) {
                    return Err(FfError::invalid("this recording is active in another window"));
                }
                return Ok(folder);
            }
        }
        Err(missing("recording"))
    }

    fn capture_roots_all(&self) -> Vec<PathBuf> {
        let mut roots = self.capture_roots().collect::<Vec<_>>();
        if !roots.iter().any(|r| r == &self.scratch) {
            roots.push(self.scratch.clone());
        }
        roots
    }

    fn ensure_discarded(&self, root: &Path) -> Result<PathBuf> {
        let discarded = root.join("discarded");
        match fs::create_dir(&discarded) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
        if !fs::symlink_metadata(&discarded).is_ok_and(|m| m.is_dir()) {
            return Err(FfError::invalid("the discarded folder is not available"));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&discarded, fs::Permissions::from_mode(0o700))?;
        }
        Ok(discarded)
    }

    /// Removes every folder waiting for discard removal.
    pub(crate) fn purge_discarded(&self) -> Result<usize> {
        let mut removed = 0usize;
        for root in self.capture_roots_all() {
            let discarded = root.join("discarded");
            if !fs::symlink_metadata(&discarded).is_ok_and(|m| m.is_dir()) {
                continue;
            }
            let Ok(entries) = fs::read_dir(&discarded) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_dir() {
                    fs::remove_dir_all(path)?;
                    removed += 1;
                } else if kind.is_file() {
                    fs::remove_file(path)?;
                    removed += 1;
                }
            }
        }
        Ok(removed)
    }

    fn clean_candidates(&self, days: u32) -> Vec<(PathBuf, serde_json::Value)> {
        if days == 0 {
            return Vec::new();
        }
        let now = now_secs();
        let age = days as u64 * 86_400;
        let mut out = Vec::new();
        for root in self.capture_roots() {
            if !fs::symlink_metadata(&root).is_ok_and(|m| m.is_dir()) {
                continue;
            }
            let Ok(entries) = fs::read_dir(&root) else {
                continue;
            };
            for entry in entries.flatten() {
                if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                    continue;
                }
                let folder = entry.path();
                let Some(take) = folder
                    .file_name()
                    .and_then(|s| s.to_str())
                    .and_then(|s| s.strip_prefix("take-"))
                    .filter(|s| valid_take(s))
                    .map(str::to_owned)
                else {
                    continue;
                };
                let Some(manifest) = read_manifest(&folder) else {
                    continue;
                };
                // Only saved takes can go; favourites and anything still in use stay.
                if manifest.status != "saved" || self.active_capture(&manifest) {
                    continue;
                }
                let details: TakeDetails = note_json(&folder, NoteKind::Details).unwrap_or_default();
                if details.favourite {
                    continue;
                }
                if now.saturating_sub(manifest.created_at) < age {
                    continue;
                }
                let bytes = if manifest.bytes > 0 {
                    manifest.bytes
                } else {
                    total_take_bytes(&folder, manifest.made, Some(&manifest))
                };
                let title = if details.title.is_empty() {
                    manifest.label.clone()
                } else {
                    details.title
                };
                out.push((
                    folder,
                    serde_json::json!({
                        "take": take,
                        "title": title,
                        "kind": manifest.made.kind(),
                        "bytes": bytes,
                        "createdAt": manifest.created_at,
                    }),
                ));
            }
        }
        out.sort_by(|a, b| {
            let ta = a.1["createdAt"].as_u64().unwrap_or(0);
            let tb = b.1["createdAt"].as_u64().unwrap_or(0);
            ta.cmp(&tb)
        });
        out
    }

    /// Asks the worker for a new preview, then moves it into place only when it is a whole picture.
    fn make_take_preview(&self, folder: &Path, made: Made, output: &Path) -> Result<()> {
        let temp = folder.join(format!(".preview-{}.webp", ff_jobs::id()));
        let input = Input {
            path: output.to_path_buf(),
            name: made.name().into(),
            password: Secret::default(),
        };
        let ask = Ask::TakePreview {
            input,
            kind: made.ext().into(),
            to: temp.clone(),
        };
        let result = self.thumbs.ask(None, ask).and_then(|(answer, _)| match answer {
            Answer::Done => Ok(()),
            Answer::Failed(e) => Err(e),
            _ => Err(FfError::invalid("the take preview could not be made")),
        });
        let done = (|| -> Result<()> {
            result?;
            let bytes = fs::read(&temp)?;
            check_note(NoteKind::Preview, &bytes)?;
            fs::rename(&temp, folder.join(NoteKind::Preview.filename()))?;
            Ok(())
        })();
        let _ = fs::remove_file(&temp);
        done
    }

    fn preview_after_ready(&self, folder: &Path, made: Made, output: &Path) {
        let _ = self.make_take_preview(folder, made, output);
    }

    /// The raw full-resolution picture for MarkView editing only (never for sharing/pins/cards).
    pub(crate) fn take_original_path(&self, take: &str) -> Option<PathBuf> {
        let (_first, made, folder) = self.taken_file(take).ok()?;
        if made != Made::Png {
            return None;
        }
        let (raw_output, _lost) = self.resolve_output(&folder, made).ok()?;
        raw_output.is_file().then_some(raw_output)
    }

    /// The full-resolution marked picture (sharp for pins and live Frame preview).
    /// Fails closed (returns None) when marks exist without matching dimensions or marked.png.
    pub(crate) fn take_picture_path(&self, take: &str) -> Option<PathBuf> {
        let (_first, made, folder) = self.taken_file(take).ok()?;
        if made != Made::Png {
            return None;
        }
        let (raw_output, _lost) = self.resolve_output(&folder, made).ok()?;
        let marks_path = folder.join(NoteKind::Marks.filename());
        if marks_path.is_file() {
            let marks_raw = note_bytes(&folder, NoteKind::Marks)?;
            let plan: MarkPlan = serde_json::from_slice(&marks_raw).ok()?;
            plan.check().ok()?;
            if !plan.operations.is_empty() {
                let (rw, rh) = image::image_dimensions(&raw_output).ok()?;
                if plan.width != rw || plan.height != rh {
                    return None;
                }
                let marked_path = folder.join("marked.png");
                if !marked_path.is_file() {
                    return None;
                }
                let marks_mtime = fs::metadata(&marks_path).ok()?.modified().ok()?;
                let marked_mtime = fs::metadata(&marked_path).ok()?.modified().ok()?;
                if marked_mtime < marks_mtime {
                    return None;
                }
                return Some(marked_path);
            }
        }
        raw_output.is_file().then_some(raw_output)
    }

    /// The small stored preview of one take, served only when it is a whole picture.
    /// Never serves a stale unmarked preview when marks exist for the take.
    pub(crate) fn take_preview_path(&self, take: &str) -> Option<PathBuf> {
        let folder = self.take_folder(take).ok()?;
        let marks_path = folder.join(NoteKind::Marks.filename());
        let preview_path = folder.join(NoteKind::Preview.filename());
        if marks_path.is_file() {
            let marks_raw = note_bytes(&folder, NoteKind::Marks)?;
            let plan: MarkPlan = serde_json::from_slice(&marks_raw).ok()?;
            plan.check().ok()?;
            if !plan.operations.is_empty() {
                let (_first, made, _) = self.taken_file(take).ok()?;
                let (raw_output, _lost) = self.resolve_output(&folder, made).ok()?;
                let (rw, rh) = image::image_dimensions(&raw_output).ok()?;
                if plan.width != rw || plan.height != rh {
                    return None;
                }
                if !folder.join("marked.png").is_file() {
                    return None;
                }
                let marks_mtime = fs::metadata(&marks_path).ok()?.modified().ok()?;
                let preview_mtime = fs::metadata(&preview_path).ok()?.modified().ok()?;
                if preview_mtime < marks_mtime {
                    return None;
                }
            }
        }
        let bytes = note_bytes(&folder, NoteKind::Preview)?;
        check_note(NoteKind::Preview, &bytes).ok()?;
        Some(preview_path)
    }

    fn render_ops_with_worker(
        &self,
        _folder: &Path,
        made: Made,
        input_path: &Path,
        operations: &[ff_core::Operation],
        temp_out: &Path,
    ) -> Result<()> {
        let input = Input {
            path: input_path.to_path_buf(),
            name: made.name().into(),
            password: Secret::default(),
        };
        let ask = Ask::RenderMarks {
            input,
            operations: operations.to_vec(),
            to: temp_out.to_path_buf(),
        };
        let result = self.thumbs.ask(None, ask).and_then(|(answer, _)| match answer {
            Answer::Done => Ok(()),
            Answer::Failed(e) => Err(e),
            _ => Err(FfError::invalid("the marks could not be drawn")),
        });
        result?;
        let head = fs::read(temp_out).map_err(|_| FfError::invalid("the marked picture could not be read"))?;
        if head.len() < 8 || &head[..8] != b"\x89PNG\r\n\x1a\n" {
            return Err(FfError::invalid("the marked picture is not a valid PNG"));
        }
        Ok(())
    }

    /// Ensures every outward path (save, copy, pin, preview, OCR, send-to) uses the picture with
    /// saved marks drawn into it. Never falls back to the unmarked original if drawing fails.
    fn render_marked_output(&self, folder: &Path, made: Made, raw_output: &Path, permanent: bool) -> Result<PathBuf> {
        if made != Made::Png {
            return Ok(raw_output.to_path_buf());
        }
        let marks_path = folder.join(NoteKind::Marks.filename());
        let marked_path = folder.join("marked.png");
        if !marks_path.is_file() {
            if permanent {
                return Ok(raw_output.to_path_buf());
            }
            return Ok(raw_output.to_path_buf());
        }
        let Some(raw_marks) = note_bytes(folder, NoteKind::Marks) else {
            return Err(FfError::damaged("the saved marks could not be read"));
        };
        let plan: MarkPlan =
            serde_json::from_slice(&raw_marks).map_err(|_| FfError::damaged("the saved marks could not be read"))?;
        plan.check()
            .map_err(|_| FfError::damaged("the saved marks are not valid"))?;
        if plan.operations.is_empty() {
            let _ = fs::remove_file(&marked_path);
            return Ok(raw_output.to_path_buf());
        }
        let (real_w, real_h) = image::image_dimensions(raw_output)
            .map_err(|_| FfError::damaged("the picture dimensions could not be read"))?;
        if plan.width != real_w || plan.height != real_h {
            return Err(FfError::invalid("the saved marks do not match this picture size"));
        }
        // Reuse the already-rendered marked.png for the current marks.json so open file
        // handles in Inspect keep a stable revision and are not invalidated by Save/Copy.
        if !permanent && marked_path.is_file() {
            if let (Ok(marks_mtime), Ok(marked_mtime)) = (
                fs::metadata(&marks_path).and_then(|m| m.modified()),
                fs::metadata(&marked_path).and_then(|m| m.modified()),
            ) {
                if marked_mtime >= marks_mtime {
                    return Ok(marked_path);
                }
            }
        }
        let temp = folder.join(format!(".marked-{}.png", ff_jobs::id()));
        let rendered = self.render_ops_with_worker(folder, made, raw_output, &plan.operations, &temp);
        if let Err(err) = rendered {
            let _ = fs::remove_file(&temp);
            return Err(err);
        }
        let target = if permanent {
            raw_output.to_path_buf()
        } else {
            marked_path.clone()
        };
        if let Err(err) = fs::rename(&temp, &target) {
            let _ = fs::remove_file(&temp);
            return Err(err.into());
        }
        // Covered secrets must never survive in old recognised words.
        let _ = fs::remove_file(folder.join(NoteKind::Words.filename()));
        if permanent {
            let _ = fs::remove_file(&marks_path);
            let _ = fs::remove_file(&marked_path);
            if let Some(mut manifest) = read_manifest(folder) {
                manifest.marks_version = manifest.marks_version.saturating_add(1);
                let _ = write_manifest(folder, &manifest);
            }
        }
        let _ = self.make_take_preview(folder, made, &target);
        Ok(target)
    }

    fn taken_file(&self, take: &str) -> Result<(PathBuf, Made, PathBuf)> {
        let folder = self.take_folder(take)?;
        if let Some(manifest) = read_manifest(&folder) {
            if !manifest.take.is_empty() && manifest.take != take {
                return Err(FfError::invalid("recording"));
            }
            // Segment 0 may be missing. Later segments are still this take.
            return Ok((folder.join(manifest.made.segment_name(0)), manifest.made, folder));
        }
        let (path, made) = Made::ALL
            .into_iter()
            .map(|m| (folder.join(m.name()), m))
            .find(|(p, _)| p.is_file())
            .ok_or_else(|| missing("recording"))?;
        Ok((path, made, folder))
    }

    /// Marks a take that could not be published, without deleting its segments.
    fn note_unpublished(&self, folder: &Path) {
        let Some(mut manifest) = read_manifest(folder) else {
            return;
        };
        if manifest.status != "recording" && manifest.status != "unsaved" {
            return;
        }
        let found = segment_paths(folder, manifest.made, Some(&manifest));
        if found.is_empty() {
            manifest.status = "incomplete".into();
            let _ = write_manifest(folder, &manifest);
            return;
        }
        let upper = manifest
            .segments
            .max(found.iter().map(|(i, _)| i + 1).max().unwrap_or(1));
        let mut playable = 0u32;
        let mut unverified = 0u32;
        let mut lost = Vec::new();
        for idx in 0..upper {
            let path = folder.join(manifest.made.segment_name(idx));
            if !path.is_file() {
                lost.push(idx);
                continue;
            }
            match self.verdict(&path, manifest.made) {
                Verdict::Playable => playable += 1,
                Verdict::Unverified => unverified += 1,
                Verdict::Unusable => lost.push(idx),
            }
        }
        manifest.lost_segments = lost;
        manifest.status = if playable == 0 && unverified > 0 {
            "recoverable".into()
        } else if playable == 0 {
            "incomplete".into()
        } else if manifest.lost_segments.is_empty() && unverified == 0 {
            "recoverable".into()
        } else {
            "partial".into()
        };
        let _ = write_manifest(folder, &manifest);
    }

    fn live_take(&self, folder: &Path) -> bool {
        read_manifest(folder).is_some_and(|m| self.active_capture(&m))
    }

    /// Validates a single segment file: container magic, and a readable PNG header for pictures.
    fn whole(&self, path: &Path, made: Made) -> Result<()> {
        let mut head = [0; 8];
        fs::File::open(path)?
            .read_exact(&mut head)
            .map_err(|_| FfError::damaged("nothing usable was recorded"))?;
        if !made.begins(&head) {
            return Err(FfError::damaged("nothing usable was recorded"));
        }
        if made == Made::Png && image::image_dimensions(path).is_err() {
            return Err(FfError::damaged("nothing usable was recorded"));
        }
        Ok(())
    }

    /// What a segment file is, for publishing. Missing tools are unverified, never a success.
    fn verdict(&self, path: &Path, made: Made) -> Verdict {
        if self.whole(path, made).is_err() {
            return Verdict::Unusable;
        }
        if made == Made::Png {
            // A listing asks for many takes at once, so read only the picture header.
            return if image::image_dimensions(path).is_ok() {
                Verdict::Playable
            } else {
                Verdict::Unusable
            };
        }
        // A header, or a few dozen bytes after it, is not a recording.
        if fs::metadata(path).map(|m| m.len()).unwrap_or(0) < 128 {
            return Verdict::Unusable;
        }
        let Some(ffprobe) = find_media_tool(self.worker_path(), "quirehut-ffprobe") else {
            return Verdict::Unverified;
        };
        let Some(ffmpeg) = find_media_tool(self.worker_path(), "quirehut-ffmpeg") else {
            return Verdict::Unverified;
        };
        let streams = ProcessCommand::new(&ffprobe)
            .args([
                "-v",
                "error",
                "-select_streams",
                "v",
                "-show_entries",
                "stream=codec_name,codec_type",
                "-of",
                "csv=p=0",
            ])
            .arg(path)
            .output();
        let Ok(listed) = streams else {
            return Verdict::Unverified;
        };
        if !listed.status.success() {
            return Verdict::Unusable;
        }
        let text = String::from_utf8_lossy(&listed.stdout);
        let video = text.lines().any(|line| {
            let mut parts = line.split(',');
            let codec = parts.next().unwrap_or("").trim();
            let kind = parts.next().unwrap_or("").trim();
            !codec.is_empty() && kind == "video"
        });
        if !video {
            return Verdict::Unusable;
        }
        // A duration by itself is not enough: decode one real frame.
        let decoded = ProcessCommand::new(&ffmpeg)
            .args(["-v", "error", "-i"])
            .arg(path)
            .args(["-frames:v", "1", "-f", "null", "-"])
            .output();
        match decoded {
            Ok(out) if out.status.success() => Verdict::Playable,
            Ok(_) => Verdict::Unusable,
            Err(_) => Verdict::Unverified,
        }
    }

    /// Returns the playable/publishable output path for a take, assembling multi-segment recordings
    /// via the bundled offline ffmpeg concat demuxer so preview, Save, Copy and Recover all see
    /// the complete recording rather than only segment 0.
    fn resolve_output(&self, folder: &Path, made: Made) -> Result<(PathBuf, Vec<u32>)> {
        let manifest = read_manifest(folder);
        let expected_count = manifest.as_ref().map(|m| m.segments.max(1)).unwrap_or(1);
        let found = segment_paths(folder, made, manifest.as_ref());
        if found.is_empty() {
            return Err(missing("recording"));
        }

        // Later files past the manifest count still belong to the take (a crash during rollover).
        let discovered = segment_paths(folder, made, manifest.as_ref());
        let upper = expected_count.max(discovered.iter().map(|(i, _)| i + 1).max().unwrap_or(0));
        let mut valid_paths = Vec::new();
        let mut lost = Vec::new();
        let mut unverified = false;
        for idx in 0..upper {
            let p = folder.join(made.segment_name(idx));
            if !p.is_file() {
                lost.push(idx);
                continue;
            }
            match self.verdict(&p, made) {
                Verdict::Playable => valid_paths.push(p),
                Verdict::Unverified => unverified = true,
                Verdict::Unusable => lost.push(idx),
            }
        }
        if unverified && valid_paths.is_empty() {
            return Err(FfError::invalid("the recording could not be verified"));
        }
        if valid_paths.is_empty() {
            return Err(FfError::damaged("nothing usable was recorded"));
        }
        if valid_paths.len() == 1 {
            return Ok((valid_paths[0].clone(), lost));
        }

        // Multiple valid segments: assemble into `assembled.<ext>` atomically using bundled ffmpeg.
        let assembled = folder.join(made.assembled_name());
        let needed: u64 = valid_paths
            .iter()
            .filter_map(|p| fs::metadata(p).ok().map(|m| m.len()))
            .sum();
        if ff_export::disk::free(folder).is_some_and(|free| free < needed + SPARE) {
            return Err(FfError::DiskFull);
        }

        let Some(ffmpeg) = find_media_tool(self.worker_path(), "quirehut-ffmpeg") else {
            return Err(FfError::invalid("media assembler unavailable"));
        };

        let list_path = folder.join("concat.txt");
        let mut list_content = String::new();
        for p in &valid_paths {
            let escaped = p.to_string_lossy().replace('\'', "'\\''");
            list_content.push_str(&format!("file '{escaped}'\n"));
        }
        fs::write(&list_path, list_content)?;

        let tmp_out = folder.join(format!("assembled.tmp.{}", made.ext()));
        let _ = fs::remove_file(&tmp_out);
        let mut cmd = ProcessCommand::new(&ffmpeg);
        cmd.args(["-y", "-v", "error", "-f", "concat", "-safe", "0", "-i"])
            .arg(&list_path)
            .args(["-c", "copy"]);
        if made == Made::Mp4 {
            cmd.args(["-movflags", "+faststart"]);
        }
        cmd.arg(&tmp_out);

        let status = cmd.status();
        let _ = fs::remove_file(&list_path);
        match status {
            Ok(s) if s.success() && tmp_out.is_file() && self.verdict(&tmp_out, made) == Verdict::Playable => {
                fs::rename(&tmp_out, &assembled)?;
                Ok((assembled, lost))
            }
            _ => {
                let _ = fs::remove_file(&tmp_out);
                Err(FfError::damaged("recording segments could not be assembled"))
            }
        }
    }

    /// Imports an already-written native capture file (such as a macOS screenshot) into a managed take
    /// without exposing any filesystem path to the interface.
    pub fn import_capture(&self, source: &Path, made_kind: &str, label: Option<String>) -> Result<serde_json::Value> {
        let made = made_from(made_kind)?;
        self.whole(source, made)?;
        let take = ff_jobs::id();
        let root = self.prepare_captures()?;
        let folder = root.join(format!("take-{take}"));
        fs::create_dir(&folder)?;
        let dst = folder.join(made.name());
        fs::copy(source, &dst)?;
        let bytes = fs::metadata(&dst)?.len();
        let (width, height) = if made == Made::Png {
            image::image_dimensions(&dst).unwrap_or((0, 0))
        } else {
            (0, 0)
        };
        let now = now_secs();
        let manifest = TakeManifest {
            schema: MANIFEST_SCHEMA,
            take: take.clone(),
            made,
            status: "unsaved".into(),
            run_id: self.capture_run(),
            created_at: now,
            bytes,
            segments: 1,
            segment_records: vec![SegmentRecord {
                index: 0,
                filename: made.segment_name(0),
                bytes,
                complete: true,
                created_at: now,
            }],
            duration_ms: 0,
            width,
            height,
            label: label.unwrap_or_default(),
            marks_version: 0,
            bookmarks: Vec::new(),
            lost_segments: Vec::new(),
            saved_name: None,
        };
        write_manifest(&folder, &manifest)?;
        self.preview_after_ready(&folder, made, &dst);
        let file = self.add(vec![dst]).pop();
        Ok(serde_json::json!({
            "take": take,
            "file": file,
            "width": width,
            "height": height,
            "bytes": bytes,
        }))
    }

    /// Starts a take that native capture code fills directly inside the returned folder. Rust only.
    pub fn begin_native_take(&self, made_kind: &str, label: Option<String>) -> Result<(String, PathBuf)> {
        let made = made_from(made_kind)?;
        let take = ff_jobs::id();
        let root = self.prepare_captures()?;
        let folder = root.join(format!("take-{take}"));
        fs::create_dir(&folder)?;
        fs::File::create_new(folder.join(made.name()))?;
        let now = now_secs();
        let manifest = TakeManifest {
            schema: MANIFEST_SCHEMA,
            take: take.clone(),
            made,
            status: "recording".into(),
            run_id: self.capture_run(),
            created_at: now,
            bytes: 0,
            segments: 1,
            segment_records: vec![SegmentRecord {
                index: 0,
                filename: made.segment_name(0),
                bytes: 0,
                complete: false,
                created_at: now,
            }],
            duration_ms: 0,
            width: 0,
            height: 0,
            label: label.unwrap_or_default(),
            marks_version: 0,
            bookmarks: Vec::new(),
            lost_segments: Vec::new(),
            saved_name: None,
        };
        write_manifest(&folder, &manifest)?;
        Ok((take, folder))
    }

    /// Seals a native take after checking its main file is whole, and records its parts. Rust only.
    pub fn finish_native_take(&self, take: &str, parts: Vec<TakePart>) -> Result<serde_json::Value> {
        check_parts(&parts)?;
        let (first, made, folder) = self.taken_file(take)?;
        self.whole(&first, made)?;
        if !parts.is_empty() {
            let body = serde_json::to_vec(&parts).map_err(|_| FfError::invalid("the take parts are not valid"))?;
            write_note(&folder, NoteKind::Parts, &body)?;
        }
        let bytes = fs::metadata(&first)?.len();
        let (width, height) = if made == Made::Png {
            image::image_dimensions(&first).unwrap_or((0, 0))
        } else {
            (0, 0)
        };
        if let Some(mut manifest) = read_manifest(&folder) {
            manifest.status = "unsaved".into();
            manifest.bytes = bytes;
            manifest.width = width;
            manifest.height = height;
            for rec in &mut manifest.segment_records {
                rec.complete = rec.index == 0;
                if rec.index == 0 {
                    rec.bytes = bytes;
                }
            }
            write_manifest(&folder, &manifest)?;
        }
        self.preview_after_ready(&folder, made, &first);
        let file = self.add(vec![first]).pop();
        Ok(serde_json::json!({
            "take": take,
            "file": file,
            "width": width,
            "height": height,
            "bytes": bytes,
        }))
    }

    /// One step of receiving something the window made. `ask` is JSON; `bytes` belong to a piece.
    pub fn take(&self, ask: &str, bytes: &[u8]) -> Result<serde_json::Value> {
        let step: Step = serde_json::from_str(ask).map_err(|_| FfError::invalid("request"))?;
        match step {
            Step::Start { made, label } => {
                let take = ff_jobs::id();
                let root = self.prepare_captures()?;
                let folder = root.join(format!("take-{take}"));
                fs::create_dir(&folder)?;
                fs::File::create_new(folder.join(made.name()))?;
                let free = ff_export::disk::free(&root);
                let now = now_secs();
                let manifest = TakeManifest {
                    schema: MANIFEST_SCHEMA,
                    take: take.clone(),
                    made,
                    status: "recording".into(),
                    run_id: self.capture_run(),
                    created_at: now,
                    bytes: 0,
                    segments: 1,
                    segment_records: vec![SegmentRecord {
                        index: 0,
                        filename: made.segment_name(0),
                        bytes: 0,
                        complete: false,
                        created_at: now,
                    }],
                    duration_ms: 0,
                    width: 0,
                    height: 0,
                    label: label.unwrap_or_default(),
                    marks_version: 0,
                    bookmarks: Vec::new(),
                    lost_segments: Vec::new(),
                    saved_name: None,
                };
                write_manifest(&folder, &manifest)?;
                Ok(serde_json::json!({
                    "take": take,
                    "most": made.most(free),
                    "free": free,
                    "segmentLimit": SEGMENT_LIMIT,
                }))
            }
            Step::Segment { take } => {
                let (_first, made, folder) = self.taken_file(&take)?;
                if made == Made::Png {
                    return Err(FfError::invalid("pictures cannot be segmented"));
                }
                let now = now_secs();
                let mut manifest = read_manifest(&folder).unwrap_or(TakeManifest {
                    schema: MANIFEST_SCHEMA,
                    take: take.clone(),
                    made,
                    status: "recording".into(),
                    run_id: self.capture_run(),
                    created_at: now,
                    bytes: total_take_bytes(&folder, made, None),
                    segments: segment_paths(&folder, made, None).len() as u32,
                    segment_records: Vec::new(),
                    duration_ms: 0,
                    width: 0,
                    height: 0,
                    label: String::new(),
                    marks_version: 0,
                    bookmarks: Vec::new(),
                    lost_segments: Vec::new(),
                    saved_name: None,
                });
                if let Some(last) = manifest.segment_records.last_mut() {
                    last.complete = true;
                }
                let next_index = manifest.segments;
                let seg_name = made.segment_name(next_index);
                let seg_path = folder.join(&seg_name);
                fs::File::create_new(&seg_path)?;
                manifest.segments = next_index + 1;
                manifest.segment_records.push(SegmentRecord {
                    index: next_index,
                    filename: seg_name,
                    bytes: 0,
                    complete: false,
                    created_at: now,
                });
                manifest.bytes = total_take_bytes(&folder, made, Some(&manifest));
                write_manifest(&folder, &manifest)?;
                Ok(serde_json::json!({
                    "segment": next_index,
                    "segments": manifest.segments,
                    "bytes": manifest.bytes,
                }))
            }
            Step::Piece { take, at, segment } => {
                let (first, made, folder) = self.taken_file(&take)?;
                let seg_idx = segment.unwrap_or(0);
                let path = if seg_idx == 0 {
                    first
                } else {
                    folder.join(made.segment_name(seg_idx))
                };
                if !path.is_file() {
                    return Err(missing("recording"));
                }
                let mut file = OpenOptions::new().append(true).open(&path)?;
                let have = file.metadata()?.len();
                if at != have {
                    return Err(FfError::invalid("a piece arrived out of order"));
                }
                let all = have + bytes.len() as u64;
                if bytes.len() > PIECE {
                    return Err(FfError::invalid("the size limit was reached"));
                }
                if made == Made::Png && all > PICTURE {
                    return Err(FfError::invalid("the size limit was reached"));
                }
                if ff_export::disk::free(&folder).is_some_and(|free| free < bytes.len() as u64 + SPARE) {
                    return Err(FfError::DiskFull);
                }
                if let Err(e) = file.write_all(bytes) {
                    // What was complete before stays usable.
                    let _ = file.set_len(have);
                    return Err(e.into());
                }
                if let Some(mut manifest) = read_manifest(&folder) {
                    if let Some(rec) = manifest.segment_records.iter_mut().find(|r| r.index == seg_idx) {
                        rec.bytes = all;
                    }
                    manifest.bytes = total_take_bytes(&folder, made, Some(&manifest));
                    write_manifest(&folder, &manifest)?;
                }
                Ok(all.into())
            }
            Step::Meta {
                take,
                duration_ms,
                width,
                height,
                label,
                bookmarks,
            } => {
                let (_path, _made, folder) = self.taken_file(&take)?;
                if let Some(mut manifest) = read_manifest(&folder) {
                    if let Some(d) = duration_ms {
                        manifest.duration_ms = d;
                    }
                    if let Some(w) = width {
                        manifest.width = w;
                    }
                    if let Some(h) = height {
                        manifest.height = h;
                    }
                    if let Some(l) = label {
                        manifest.label = l;
                    }
                    if let Some(b) = bookmarks {
                        manifest.bookmarks = b;
                    }
                    write_manifest(&folder, &manifest)?;
                }
                Ok(serde_json::Value::Null)
            }
            Step::Keep { take } => {
                let (_first, made, folder) = self.taken_file(&take)?;
                let (output, lost) = match self.resolve_output(&folder, made) {
                    Ok(found) => found,
                    Err(e) => {
                        self.note_unpublished(&folder);
                        return Err(e);
                    }
                };
                if let Some(mut manifest) = read_manifest(&folder) {
                    for rec in &mut manifest.segment_records {
                        rec.complete = !lost.contains(&rec.index);
                    }
                    manifest.lost_segments = lost.clone();
                    manifest.status = if lost.is_empty() {
                        "unsaved".into()
                    } else {
                        "partial".into()
                    };
                    manifest.bytes = fs::metadata(&output)
                        .map(|m| m.len())
                        .unwrap_or_else(|_| total_take_bytes(&folder, made, Some(&manifest)));
                    if made == Made::Png && (manifest.width == 0 || manifest.height == 0) {
                        if let Ok((w, h)) = image::image_dimensions(&output) {
                            manifest.width = w;
                            manifest.height = h;
                        }
                    }
                    write_manifest(&folder, &manifest)?;
                }
                self.preview_after_ready(&folder, made, &output);
                serde_json::to_value(self.add(vec![output]).pop()).map_err(|_| FfError::invalid("reply"))
            }
            Step::Save { take, name } => {
                let (_first, made, folder) = self.taken_file(&take)?;
                let (raw_output, lost) = match self.resolve_output(&folder, made) {
                    Ok(found) => found,
                    Err(e) => {
                        self.note_unpublished(&folder);
                        return Err(e);
                    }
                };
                let output = self.render_marked_output(&folder, made, &raw_output, false)?;
                let default_name = name
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| made.name());
                let Some(to) = self.shell.pick_save(default_name) else {
                    return Ok(serde_json::Value::Null);
                };
                let dst_folder = to.parent().ok_or_else(|| missing("destination"))?;
                let dst_name = to.file_name().ok_or_else(|| missing("destination"))?.to_string_lossy();
                let needed = fs::metadata(&output).map(|m| m.len()).unwrap_or(0);
                ff_export::disk::room(dst_folder, needed, true)?;
                // The dialog has asked before anything is replaced.
                let Outcome::Saved(saved) = publish(&output, dst_folder, &dst_name, Conflict::Replace, &[])? else {
                    return Err(FfError::DestinationExists);
                };
                if let Some(mut manifest) = read_manifest(&folder) {
                    manifest.lost_segments = lost.clone();
                    // A partial copy is labelled as partial. The original segments stay for another try.
                    manifest.status = if lost.is_empty() {
                        "saved".into()
                    } else {
                        "partial".into()
                    };
                    manifest.saved_name = Some(dst_name.to_string());
                    let _ = write_manifest(&folder, &manifest);
                }
                self.history.add(std::slice::from_ref(&saved), Visit::Saved);
                serde_json::to_value(self.add(vec![saved]).pop()).map_err(|_| FfError::invalid("reply"))
            }
            Step::Copy { take, file } => {
                let (_first, made, folder) = self.taken_file(&take)?;
                let (raw_output, _lost) = match self.resolve_output(&folder, made) {
                    Ok(found) => found,
                    Err(e) => {
                        self.note_unpublished(&folder);
                        return Err(e);
                    }
                };
                let output = self.render_marked_output(&folder, made, &raw_output, false)?;
                if !file && made == Made::Png {
                    let img = image::open(&output)
                        .map_err(|_| FfError::damaged("picture"))?
                        .to_rgba8();
                    let (w, h) = img.dimensions();
                    self.shell.copy_picture(w, h, img.into_raw())?;
                } else {
                    self.shell.copy_file(&output)?;
                }
                Ok(serde_json::json!({ "copied": true }))
            }
            Step::List {} => {
                let mut items = Vec::new();
                for root in self.capture_roots() {
                    if !fs::symlink_metadata(&root).is_ok_and(|m| m.is_dir()) {
                        continue;
                    }
                    let Ok(entries) = fs::read_dir(&root) else {
                        continue;
                    };
                    for entry in entries.flatten() {
                        if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                            continue;
                        }
                        let folder = entry.path();
                        let Some(name) = folder.file_name().and_then(|s| s.to_str()) else {
                            continue;
                        };
                        let Some(take_id) = name.strip_prefix("take-") else {
                            continue;
                        };
                        if let Some(mut manifest) = read_manifest(&folder) {
                            let is_active = self.active_capture(&manifest);
                            if !is_active {
                                let found = segment_paths(&folder, manifest.made, Some(&manifest));
                                let mut playable = 0usize;
                                let mut unverified = 0usize;
                                for (_, path) in &found {
                                    match self.verdict(path, manifest.made) {
                                        Verdict::Playable => playable += 1,
                                        Verdict::Unverified => unverified += 1,
                                        Verdict::Unusable => {}
                                    }
                                }
                                // The response tells the truth. A listing does not rewrite the manifest.
                                if manifest.status == "recording" {
                                    manifest.status = if playable == 0 && unverified > 0 {
                                        "recoverable".into()
                                    } else if playable == 0 {
                                        "incomplete".into()
                                    } else if (playable as u32) < manifest.segments {
                                        "partial".into()
                                    } else {
                                        "recoverable".into()
                                    };
                                } else if playable == 0 && unverified == 0 && manifest.status != "saved" {
                                    manifest.status = "incomplete".into();
                                }
                            }
                            let details: TakeDetails = note_json(&folder, NoteKind::Details).unwrap_or_default();
                            let parts: Vec<TakePart> = note_json(&folder, NoteKind::Parts).unwrap_or_default();
                            let preview = has_preview(&folder);
                            items.push(serde_json::json!({
                                "take": take_id,
                                "kind": manifest.made.kind(),
                                "title": details.title,
                                "tags": details.tags,
                                "favourite": details.favourite,
                                "words": has_words(&folder),
                                "parts": parts,
                                "preview": preview,
                                "made": manifest.made,
                                "status": manifest.status,
                                "active": is_active,
                                "createdAt": manifest.created_at,
                                "bytes": manifest.bytes,
                                "segments": manifest.segments,
                                "durationMs": manifest.duration_ms,
                                "width": manifest.width,
                                "height": manifest.height,
                                "label": manifest.label,
                                "marksVersion": manifest.marks_version,
                                "bookmarks": manifest.bookmarks,
                                "lostSegments": manifest.lost_segments,
                                "savedName": manifest.saved_name,
                            }));
                        }
                    }
                }
                items.sort_by(|a, b| {
                    let ta = a["createdAt"].as_u64().unwrap_or(0);
                    let tb = b["createdAt"].as_u64().unwrap_or(0);
                    tb.cmp(&ta)
                });
                Ok(serde_json::Value::Array(items))
            }
            Step::Recover { take } => {
                let (_first, made, folder) = self.taken_file(&take)?;
                if self.live_take(&folder) {
                    return Err(FfError::invalid("this recording is still in progress"));
                }
                let (output, lost) = match self.resolve_output(&folder, made) {
                    Ok(found) => found,
                    Err(e) => {
                        self.note_unpublished(&folder);
                        return Err(e);
                    }
                };
                let output = if made == Made::Png {
                    self.render_marked_output(&folder, made, &output, false)?
                } else {
                    output
                };
                let mut manifest = read_manifest(&folder);
                if let Some(ref mut m) = manifest {
                    m.lost_segments = lost.clone();
                    if m.status == "recording" {
                        m.status = if lost.is_empty() {
                            "recoverable".into()
                        } else {
                            "partial".into()
                        };
                        let _ = write_manifest(&folder, m);
                    }
                }
                if !has_preview(&folder) {
                    self.preview_after_ready(&folder, made, &output);
                }
                let file = self.add(vec![output]).pop();
                Ok(serde_json::json!({
                    "take": take,
                    "file": file,
                    "lostSegments": lost,
                    "manifest": manifest,
                }))
            }
            Step::Status {} => {
                let root = self.capture_root();

                let free = ff_export::disk::free(&root);
                let mut total = 0usize;
                let mut unsaved = 0usize;
                let mut used_bytes = 0u64;
                for root in self.capture_roots() {
                    if !fs::symlink_metadata(&root).is_ok_and(|m| m.is_dir()) {
                        continue;
                    }
                    let Ok(entries) = fs::read_dir(&root) else {
                        continue;
                    };
                    for entry in entries.flatten() {
                        if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                            continue;
                        }
                        if entry.file_name() == "discarded" {
                            used_bytes = used_bytes.saturating_add(folder_bytes(&entry.path(), 2));
                            continue;
                        }
                        if let Some(m) = read_manifest(&entry.path()) {
                            total += 1;
                            if m.status != "saved" {
                                unsaved += 1;
                            }
                            used_bytes = used_bytes.saturating_add(folder_bytes(&entry.path(), 3));
                        }
                    }
                }
                Ok(serde_json::json!({
                    "freeBytes": free,
                    "spareBytes": SPARE,
                    "segmentLimit": SEGMENT_LIMIT,
                    "takesCount": total,
                    "unsavedCount": unsaved,
                    "usedBytes": used_bytes,
                }))
            }
            Step::Note { take, kind, body } => {
                let kind = NoteKind::parse(&kind)?;
                let folder = self.take_folder(&take)?;
                let payload = match body {
                    None | Some(serde_json::Value::Null) => bytes.to_vec(),
                    Some(serde_json::Value::String(text)) if kind != NoteKind::Preview => text.into_bytes(),
                    Some(serde_json::Value::Array(list)) if kind == NoteKind::Preview => {
                        let mut raw = Vec::with_capacity(list.len());
                        for item in list {
                            let n = item
                                .as_u64()
                                .filter(|n| *n <= 255)
                                .ok_or_else(|| FfError::invalid("unknown take file"))?;
                            raw.push(n as u8);
                        }
                        raw
                    }
                    Some(value) => {
                        serde_json::to_vec(&value).map_err(|_| FfError::invalid("the take file is not valid"))?
                    }
                };
                if kind == NoteKind::Words {
                    let expected = read_manifest(&folder).map(|m| m.marks_version).unwrap_or(0);
                    let got = serde_json::from_slice::<serde_json::Value>(&payload)
                        .ok()
                        .and_then(|v| v.get("marksVersion").and_then(|n| n.as_u64()));
                    if expected > 0 && got != Some(expected) {
                        return Err(FfError::InputChanged);
                    }
                    if got.is_some_and(|v| v != expected) {
                        return Err(FfError::InputChanged);
                    }
                }
                if kind == NoteKind::Marks {
                    check_note(kind, &payload)?;
                    let plan: MarkPlan =
                        serde_json::from_slice(&payload).map_err(|_| FfError::invalid("the marks are not valid"))?;
                    plan.check()?;
                    let (_first, made, folder_check) = self.taken_file(&take)?;
                    if made == Made::Png {
                        let (raw_output, _lost) = self.resolve_output(&folder_check, made)?;
                        if !plan.operations.is_empty() {
                            let (real_w, real_h) = image::image_dimensions(&raw_output)
                                .map_err(|_| FfError::damaged("the picture dimensions could not be read"))?;
                            if plan.width != real_w || plan.height != real_h {
                                return Err(FfError::invalid("the marks do not match this picture size"));
                            }
                            let temp = folder_check.join(format!(".marked-{}.png", ff_jobs::id()));
                            if let Err(err) =
                                self.render_ops_with_worker(&folder_check, made, &raw_output, &plan.operations, &temp)
                            {
                                let _ = fs::remove_file(&temp);
                                return Err(err);
                            }
                            write_note(&folder, kind, &payload)?;
                            fs::rename(&temp, folder_check.join("marked.png"))?;
                            let mut version = 1u64;
                            if let Some(mut manifest) = read_manifest(&folder) {
                                manifest.marks_version = manifest.marks_version.saturating_add(1);
                                version = manifest.marks_version;
                                let _ = write_manifest(&folder, &manifest);
                            }
                            let _ = fs::remove_file(folder.join(NoteKind::Words.filename()));
                            let _ = self.make_take_preview(&folder, made, &folder.join("marked.png"));
                            return Ok(serde_json::json!({ "marksVersion": version }));
                        } else {
                            let _ = fs::remove_file(folder.join("marked.png"));
                            write_note(&folder, kind, &payload)?;
                            let mut version = 1u64;
                            if let Some(mut manifest) = read_manifest(&folder) {
                                manifest.marks_version = manifest.marks_version.saturating_add(1);
                                version = manifest.marks_version;
                                let _ = write_manifest(&folder, &manifest);
                            }
                            let _ = fs::remove_file(folder.join(NoteKind::Words.filename()));
                            let _ = self.make_take_preview(&folder, made, &raw_output);
                            return Ok(serde_json::json!({ "marksVersion": version }));
                        }
                    }
                }
                write_note(&folder, kind, &payload)?;
                Ok(serde_json::Value::Null)
            }
            Step::Notes { take, kind } => {
                let kind = NoteKind::parse(&kind)?;
                let folder = self.take_folder(&take)?;
                let path = folder.join(kind.filename());
                if !path.is_file() {
                    return Ok(serde_json::Value::Null);
                }
                if kind == NoteKind::Preview {
                    let Some(raw) = note_bytes(&folder, kind) else {
                        return Err(FfError::damaged("the take preview is damaged"));
                    };
                    if raw.len() < 12 || &raw[..4] != b"RIFF" || &raw[8..12] != b"WEBP" {
                        return Err(FfError::damaged("the take preview is damaged"));
                    }
                    return serde_json::to_value(self.add(vec![path]).pop()).map_err(|_| FfError::invalid("reply"));
                }
                let Some(raw) = note_bytes(&folder, kind) else {
                    return Err(FfError::damaged("the take file is damaged"));
                };
                check_note(kind, &raw).map_err(|_| FfError::damaged("the take file is damaged"))?;
                serde_json::from_slice(&raw).map_err(|_| FfError::damaged("the take file is damaged"))
            }
            Step::Picture { take } => {
                let (_first, made, folder) = self.taken_file(&take)?;
                if self.live_take(&folder) {
                    return Err(FfError::invalid("this recording is still in progress"));
                }
                if made != Made::Png {
                    return Err(FfError::invalid("only a picture can be read"));
                }
                let (raw_output, _lost) = self.resolve_output(&folder, made)?;
                let output = self.render_marked_output(&folder, made, &raw_output, false)?;
                self.whole(&output, made)?;
                serde_json::to_value(self.add(vec![output]).pop()).map_err(|_| FfError::invalid("reply"))
            }
            Step::ForgetWords {} => {
                let mut removed = 0u64;
                for root in self.capture_roots().chain(std::iter::once(self.scratch.clone())) {
                    if !fs::symlink_metadata(&root).is_ok_and(|m| m.is_dir()) {
                        continue;
                    }
                    let Ok(entries) = fs::read_dir(&root) else {
                        continue;
                    };
                    for entry in entries.flatten() {
                        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                            continue;
                        };
                        if !name.starts_with("take-") || !entry.file_type().is_ok_and(|t| t.is_dir()) {
                            continue;
                        }
                        let path = entry.path().join(NoteKind::Words.filename());
                        if fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
                            fs::remove_file(path)?;
                            removed += 1;
                        }
                    }
                }
                Ok(serde_json::json!(removed))
            }
            Step::Preview { take } => {
                let (_first, made, folder) = self.taken_file(&take)?;
                if self.live_take(&folder) {
                    return Err(FfError::invalid("this recording is still in progress"));
                }
                let (raw_output, _lost) = self.resolve_output(&folder, made)?;
                let output = self.render_marked_output(&folder, made, &raw_output, false)?;
                self.make_take_preview(&folder, made, &output)?;
                Ok(serde_json::Value::Null)
            }
            Step::Flatten { take } => {
                let (_first, made, folder) = self.taken_file(&take)?;
                if self.live_take(&folder) {
                    return Err(FfError::invalid("this recording is still in progress"));
                }
                if made != Made::Png {
                    return Err(FfError::invalid("only a picture can be permanently flattened"));
                }
                let (raw_output, _lost) = self.resolve_output(&folder, made)?;
                let out = self.render_marked_output(&folder, made, &raw_output, true)?;
                let mut version = 0u64;
                if let Some(mut manifest) = read_manifest(&folder) {
                    manifest.bytes = fs::metadata(&out).map(|m| m.len()).unwrap_or(manifest.bytes);
                    version = manifest.marks_version;
                    let _ = write_manifest(&folder, &manifest);
                }
                Ok(serde_json::json!({ "flattened": true, "marksVersion": version }))
            }
            Step::Frame { take, operation, copy } => {
                let (_first, made, folder) = self.taken_file(&take)?;
                if self.live_take(&folder) {
                    return Err(FfError::invalid("this recording is still in progress"));
                }
                if made != Made::Png {
                    return Err(FfError::invalid("only a picture can be framed"));
                }
                let op: ff_core::Operation = serde_json::from_value(operation)
                    .map_err(|_| FfError::invalid("the frame settings are not valid"))?;
                if !matches!(op, ff_core::Operation::Frame { .. }) {
                    return Err(FfError::invalid("only a frame operation is allowed"));
                }
                op.check()?;
                let (raw_output, _lost) = self.resolve_output(&folder, made)?;
                let source = self.render_marked_output(&folder, made, &raw_output, false)?;
                let temp = folder.join(format!(".framed-{}.png", ff_jobs::id()));
                if let Err(err) = self.render_ops_with_worker(&folder, made, &source, &[op], &temp) {
                    let _ = fs::remove_file(&temp);
                    return Err(err);
                }
                let done = if copy {
                    let img = image::open(&temp).map_err(|_| FfError::damaged("picture"))?.to_rgba8();
                    let (w, h) = img.dimensions();
                    self.shell.copy_picture(w, h, img.into_raw())?;
                    Ok(serde_json::json!({ "copied": true }))
                } else {
                    let Some(to) = self.shell.pick_save("framed.png") else {
                        let _ = fs::remove_file(&temp);
                        return Ok(serde_json::Value::Null);
                    };
                    let dst_folder = to.parent().ok_or_else(|| missing("destination"))?;
                    let dst_name = to.file_name().ok_or_else(|| missing("destination"))?.to_string_lossy();
                    let needed = fs::metadata(&temp).map(|m| m.len()).unwrap_or(0);
                    ff_export::disk::room(dst_folder, needed, true)?;
                    let Outcome::Saved(saved) = publish(&temp, dst_folder, &dst_name, Conflict::Replace, &[])? else {
                        let _ = fs::remove_file(&temp);
                        return Err(FfError::DestinationExists);
                    };
                    self.history.add(std::slice::from_ref(&saved), Visit::Saved);
                    serde_json::to_value(self.add(vec![saved]).pop()).map_err(|_| FfError::invalid("reply"))
                };
                let _ = fs::remove_file(&temp);
                done
            }
            Step::Drop { take, release } => {
                let folder = self.take_folder(&take)?;
                if self.live_take(&folder) && !release {
                    return Err(FfError::invalid("this recording is still in progress"));
                }
                if folder.exists() {
                    let root = folder
                        .parent()
                        .ok_or_else(|| FfError::invalid("this take cannot be discarded"))?;
                    let discarded = self.ensure_discarded(root)?;
                    let to = discarded.join(format!("take-{take}"));
                    if fs::symlink_metadata(&to).is_ok() {
                        fs::remove_dir_all(&to)?;
                    }
                    fs::rename(&folder, &to)?;
                }
                Ok(serde_json::json!({
                    "discarded": true,
                    "take": take,
                    "undoMs": 10_000,
                }))
            }
            Step::Restore { take } => {
                if !valid_take(&take) {
                    return Err(missing("recording"));
                }
                for root in self.capture_roots_all() {
                    let discarded = root.join("discarded").join(format!("take-{take}"));
                    if !fs::symlink_metadata(&discarded).is_ok_and(|m| m.is_dir()) {
                        continue;
                    }
                    let target = root.join(format!("take-{take}"));
                    if fs::symlink_metadata(&target).is_ok() {
                        return Err(FfError::invalid("this capture is already there"));
                    }
                    fs::rename(&discarded, &target)?;
                    return Ok(serde_json::json!({
                        "restored": true,
                        "take": take,
                    }));
                }
                Err(missing("recording"))
            }
            Step::Purge {} => {
                let removed = self.purge_discarded()?;
                Ok(serde_json::json!({ "removed": removed }))
            }
            Step::CleanPreview { days } => {
                let items: Vec<_> = self.clean_candidates(days).into_iter().map(|(_, item)| item).collect();
                let bytes: u64 = items.iter().filter_map(|i| i["bytes"].as_u64()).sum();
                let count = items.len();
                Ok(serde_json::json!({
                    "items": items,
                    "count": count,
                    "bytes": bytes,
                }))
            }
            Step::Clean { days } => {
                let candidates = self.clean_candidates(days);
                let mut items = Vec::new();
                let mut bytes = 0u64;
                for (folder, item) in candidates {
                    bytes = bytes.saturating_add(item["bytes"].as_u64().unwrap_or(0));
                    fs::remove_dir_all(&folder)?;
                    items.push(item);
                }
                let count = items.len();
                Ok(serde_json::json!({
                    "items": items,
                    "count": count,
                    "bytes": bytes,
                    "removed": count,
                }))
            }
        }
    }
}
