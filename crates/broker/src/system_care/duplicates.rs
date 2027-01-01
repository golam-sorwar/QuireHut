//! A separate, explicit content review. No paths, digests or authority to act on a file leave the broker.
mod archive;
use super::{cleanup, key, label, ordinary, unavailable, Budget, Reviews, Scope, MAX_DEPTH};
use crate::Broker;
use ff_core::{
    protocol::{Answer, Ask, Input},
    FfError, Result,
};
use ff_export::{transfer, Identity};
use ff_jobs::Viewer;
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ffi::OsStr,
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc,
    },
    time::{Duration, Instant, SystemTime},
};
use ts_rs::TS;

const FILE_LIMIT: u64 = 16 << 30;
const READ_LIMIT: u64 = 64 << 30;
const COPY_MOVE_LIMIT: u64 = 16 << 30;
const PARTIAL_SAMPLE: u64 = 64 << 10;
const PHOTO_LIMIT: u64 = 64 << 20;
const PHOTOS: usize = 256;
const VIDEO_LIMIT: u64 = 4 << 30;
const VIDEOS: usize = 48;
const SIDE: u32 = 128;
const GROUPS: usize = 80;
const LABELS: usize = 12;

#[derive(Debug, Default, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareDuplicates {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    grant: Option<String>,
    files: usize,
    checked: usize,
    empty: usize,
    skipped: usize,
    linked: usize,
    truncated: bool,
    /// The next part compares files of this size and smaller ones. Nothing is left without it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    next: Option<u64>,
    groups: usize,
    exact: Vec<CareCopyGroup>,
    compared: usize,
    photo_skipped: usize,
    similar: Vec<Vec<CarePhoto>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    similar_videos: Vec<Vec<CareVideo>>,
    /// Videos of which enough pictures could be compared, and those that were left out.
    videos: usize,
    video_skipped: usize,
    #[serde(skip)]
    #[ts(skip)]
    offered: HashMap<String, Offered>,
}

impl CareDuplicates {
    pub(crate) fn set_grant(&mut self, grant: String) {
        self.grant = Some(grant);
    }

    pub(super) fn offered(&self) -> HashMap<String, Offered> {
        self.offered.clone()
    }
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
struct CareCopyGroup {
    bytes: u64,
    count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    suggested_keeper: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    keep_reason: Option<String>,
    members: Vec<CareMatch>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
struct CareMatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    token: Option<String>,
    name: String,
    folder: Option<String>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
struct CarePhoto {
    file: CareMatch,
    bytes: u64,
    width: u32,
    height: u32,
    data_url: String,
    difference: u32,
    /// Only the shapes were compared, because the picture was turned or resized.
    shapes: bool,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
struct CareVideo {
    file: CareMatch,
    bytes: u64,
    data_url: String,
    difference: u32,
}

struct Candidate {
    rel: PathBuf,
    size: u64,
    modified: SystemTime,
    key: Option<(u64, u64)>,
}

impl Candidate {
    fn shown(&self) -> CareMatch {
        CareMatch {
            token: None,
            name: label(self.rel.file_name().unwrap_or_default()),
            folder: self.rel.parent().and_then(Path::file_name).map(label),
        }
    }

    fn photo(&self) -> bool {
        self.rel.extension().and_then(OsStr::to_str).is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "jpg" | "jpeg" | "png" | "webp" | "heic" | "heif"
            )
        })
    }

    fn video(&self) -> bool {
        self.rel.extension().and_then(OsStr::to_str).is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "mp4" | "mov" | "m4v" | "mkv" | "webm" | "avi"
            )
        })
    }

    fn open(&self, scope: &Scope) -> Result<(File, Identity)> {
        scope.root.check()?;
        let path = scope.path.join(&self.rel);
        let m = fs::symlink_metadata(&path)?;
        if !scope.accepts(&path, &m) || !m.is_file() || path.canonicalize()? != path {
            return Err(FfError::InputChanged);
        }
        let (_, file) = transfer::open_inside(&scope.path, &self.rel)?;
        let opened = file.metadata()?;
        let id = Identity::of_file(&file)?;
        if !ordinary(&opened)
            || key(&opened) != self.key
            || id.len != self.size
            || id.modified() != Some(self.modified)
            || id.file_key().is_none_or(|(_, n)| n == 0)
        {
            return Err(FfError::InputChanged);
        }
        scope.root.check()?;
        Ok((file, id))
    }
}

pub(super) fn managed(name: &OsStr) -> bool {
    let n = name.to_string_lossy().to_ascii_lowercase();
    matches!(
        n.as_str(),
        "cloudstorage"
            | "mobile documents"
            | "icloud drive"
            | "google drive"
            | "googledrive"
            | "onedrive"
            | "dropbox"
            | "nextcloud"
    ) || n.starts_with("onedrive - ")
        || n.starts_with("dropbox (")
        || n.ends_with(".icloud")
        || super::space::library(&n)
        || [".app", ".band", ".logicx", ".xcodeproj"]
            .iter()
            .any(|end| n.ends_with(end))
}

fn listing(stop: &AtomicBool) -> Budget<'_> {
    Budget {
        stop,
        left: 100_000,
        until: Instant::now() + Duration::from_secs(30),
        scan: None,
    }
}

fn collect(
    scope: &Scope,
    recursive: bool,
    budget: &mut Budget<'_>,
    report: &mut CareDuplicates,
) -> Result<BTreeMap<u64, Vec<Candidate>>> {
    scope.root.check()?;
    if scope.path.canonicalize()? != scope.path || scope.path.iter().any(managed) {
        return Err(unavailable());
    }
    #[cfg(target_os = "linux")]
    if ["/dev", "/sys", "/proc"].iter().any(|dir| scope.path.starts_with(dir)) {
        return Err(unavailable());
    }
    let mut remaining_names = 32 << 20;
    let mut stack = vec![fs::read_dir(&scope.path).map_err(|_| unavailable())?];
    let mut sizes = BTreeMap::<u64, Vec<Candidate>>::new();
    let mut seen = HashSet::new();
    while let Some(dir) = stack.last_mut() {
        let Some(entry) = dir.next() else {
            stack.pop();
            continue;
        };
        if !budget.take() {
            report.truncated = true;
            break;
        }
        let Some((entry, meta)) = entry.ok().and_then(|e| e.metadata().ok().map(|m| (e, m))) else {
            report.skipped += 1;
            continue;
        };
        let path = entry.path();
        if !scope.accepts(&path, &meta)
            || managed(&entry.file_name())
            || entry.file_name().to_string_lossy().starts_with('.')
        {
            report.skipped += 1;
        } else if meta.is_dir() {
            if !recursive {
                continue;
            }
            if super::space::system_package(&path) {
                report.skipped += 1;
                continue;
            }
            if stack.len() > MAX_DEPTH {
                report.truncated = true;
                report.skipped += 1;
            } else if let Ok(children) = fs::read_dir(path) {
                stack.push(children);
            } else {
                report.skipped += 1;
            }
        } else if meta.len() == 0 {
            report.empty += 1;
        } else if key(&meta).is_some_and(|k| !seen.insert(k)) {
            report.linked += 1;
        } else if meta.len() > FILE_LIMIT {
            report.skipped += 1;
            report.truncated = true;
        } else if let (Ok(rel), Ok(modified)) = (path.strip_prefix(&scope.path), meta.modified()) {
            if rel.as_os_str().len() > remaining_names {
                report.truncated = true;
                break;
            }
            remaining_names -= rel.as_os_str().len();
            report.files += 1;
            sizes.entry(meta.len()).or_default().push(Candidate {
                rel: rel.to_owned(),
                size: meta.len(),
                modified,
                key: key(&meta),
            });
        } else {
            report.skipped += 1;
        }
    }
    Ok(sizes)
}

struct Limit<'a> {
    stop: &'a AtomicBool,
    until: Instant,
    remaining: u64,
}

/// What one part of a large library holds at most, without a file that is too large for a preview.
fn full(report: &CareDuplicates, photos: usize, videos: usize) -> bool {
    report.exact.len() >= GROUPS || photos >= PHOTOS || videos >= VIDEOS
}

impl Limit<'_> {
    fn stopped(&self) -> bool {
        self.stop.load(Relaxed) || Instant::now() >= self.until
    }

    fn reserve(&mut self, size: u64) -> bool {
        if self.stopped() || size > self.remaining {
            return false;
        }
        self.remaining -= size;
        true
    }

    fn tick(&self) -> Result<()> {
        if self.stopped() {
            Err(FfError::Cancelled)
        } else {
            Ok(())
        }
    }
}

// Use a private, bounded snapshot. The worker must never reopen a user-controlled name after the checks above.
fn render(
    broker: &Broker,
    viewer: &Viewer,
    file: &mut File,
    size: u64,
    limit: &Limit<'_>,
) -> Result<(Answer, Vec<u8>)> {
    Broker::room(&broker.scratch, size)?;
    let path = broker.scratch.join(ff_jobs::id());
    let mut temp = File::create_new(&path)?;
    let result = (|| {
        let mut left = size;
        let mut buffer = vec![0; 128 << 10];
        while left > 0 {
            limit.tick()?;
            let n = buffer.len().min(left as usize);
            file.read_exact(&mut buffer[..n])?;
            temp.write_all(&buffer[..n])?;
            left -= n as u64;
        }
        drop(temp);
        let input = Input {
            path: path.clone(),
            ..Default::default()
        };
        viewer.ask_if(|| !limit.stopped(), Ask::Thumb { input, max: SIDE })
    })();
    fs::remove_file(path)?;
    result
}

#[cfg(target_os = "linux")]
pub(super) fn system_icon(
    broker: &Broker,
    viewer: &Viewer,
    file: &mut File,
    size: u64,
    until: Instant,
) -> Option<image::RgbaImage> {
    let stop = AtomicBool::new(false);
    let limit = Limit {
        stop: &stop,
        until,
        remaining: size,
    };
    let (answer, pixels) = render(broker, viewer, file, size, &limit).ok()?;
    let Answer::Pixels { width, height, .. } = answer else {
        return None;
    };
    if !(1..=SIDE).contains(&width) || !(1..=SIDE).contains(&height) || pixels.len() != (width * height * 4) as usize {
        return None;
    }
    image::RgbaImage::from_raw(width, height, pixels)
}

struct Picture {
    tiles: image::RgbaImage,
    dhashes: Option<[u64; 4]>,
    preview: CarePhoto,
}

fn dhash_8x8(img: &image::RgbaImage) -> (u64, u32) {
    let small = image::imageops::resize(img, 9, 8, image::imageops::FilterType::Triangle);
    let mut luma = [0u32; 72];
    let mut min_l = u32::MAX;
    let mut max_l = 0u32;
    for y in 0..8 {
        for x in 0..9 {
            let p = small.get_pixel(x, y).0;
            let l = (u32::from(p[0]) * 299 + u32::from(p[1]) * 587 + u32::from(p[2]) * 114) / 1000;
            luma[(y * 9 + x) as usize] = l;
            min_l = min_l.min(l);
            max_l = max_l.max(l);
        }
    }
    let mut hash = 0u64;
    let mut bit = 0u32;
    for y in 0..8 {
        for x in 0..8 {
            if luma[(y * 9 + x) as usize] < luma[(y * 9 + x + 1) as usize] {
                hash |= 1u64 << bit;
            }
            bit += 1;
        }
    }
    (hash, max_l.saturating_sub(min_l))
}

fn dhash_rotations(img: &image::RgbaImage) -> Option<[u64; 4]> {
    let (h0, spread) = dhash_8x8(img);
    if spread < 12 {
        return None;
    }
    let r90 = image::imageops::rotate90(img);
    let r180 = image::imageops::rotate180(img);
    let r270 = image::imageops::rotate270(img);
    Some([h0, dhash_8x8(&r90).0, dhash_8x8(&r180).0, dhash_8x8(&r270).0])
}

impl Picture {
    fn new(item: &Candidate, (answer, pixels): (Answer, Vec<u8>)) -> Option<Self> {
        let Answer::Pixels {
            width, height, full, ..
        } = answer
        else {
            return None;
        };
        if !(1..=SIDE).contains(&width)
            || !(1..=SIDE).contains(&height)
            || full.0 == 0
            || full.1 == 0
            || pixels.len() != (width * height * 4) as usize
        {
            return None;
        }
        let image = image::RgbaImage::from_raw(width, height, pixels)?;
        let tiles = image::imageops::thumbnail(&image, 16, 16);
        let dhashes = dhash_rotations(&image);
        let mut png = Vec::new();
        let encoder = image::codecs::png::PngEncoder::new(&mut png);
        image::ImageEncoder::write_image(encoder, image.as_raw(), width, height, image::ExtendedColorType::Rgba8)
            .ok()?;
        Some(Self {
            tiles,
            dhashes,
            preview: CarePhoto {
                file: item.shown(),
                bytes: item.size,
                width: full.0,
                height: full.1,
                data_url: ff_mail::store::png_data_url(&png),
                difference: 0,
                shapes: false,
            },
        })
    }

    // Compare each member to one reference so a sequence of small edits cannot link unrelated pictures.
    /// How far apart, and whether only the shapes were compared.
    fn difference(&self, other: &Self) -> Option<(u32, bool)> {
        let same_aspect = {
            let a = self.preview.width as f64 * other.preview.height as f64;
            let b = other.preview.width as f64 * self.preview.height as f64;
            (a - b).abs() <= 0.08 * a.max(b)
        };
        let rotated_aspect = {
            let a = self.preview.width as f64 * other.preview.width as f64;
            let b = other.preview.height as f64 * self.preview.height as f64;
            (a - b).abs() <= 0.08 * a.max(b)
        };
        if !same_aspect && !rotated_aspect {
            return None;
        }
        if same_aspect {
            let total: u32 = self
                .tiles
                .iter()
                .zip(other.tiles.iter())
                .map(|(x, y)| u32::from(x.abs_diff(*y)))
                .sum();
            let average = total.div_ceil(self.tiles.len() as u32);
            if average <= 14 {
                return Some((average, false));
            }
        }
        // Perceptual dHash across 0/90/180/270 rotations catches resized and rotated copies.
        if let (Some(a), Some(b)) = (self.dhashes, other.dhashes) {
            let dist = b.iter().map(|&h| (a[0] ^ h).count_ones()).min().unwrap_or(64);
            if dist <= 8 {
                return Some(((dist * 14).div_ceil(8).min(14), true));
            }
        }
        None
    }
}

struct VideoSignature {
    /// One place for each sampled moment. A dark or plain picture says nothing and stays empty.
    hashes: Vec<Option<u64>>,
    preview: CareVideo,
}

const MOMENTS: u32 = 5;
const NEEDED: usize = 3;

/// The average difference, if enough moments show something and every one of them is alike.
fn video_difference(a: &[Option<u64>], b: &[Option<u64>]) -> Option<u32> {
    let pairs: Vec<u32> = a
        .iter()
        .zip(b)
        .filter_map(|(a, b)| Some((a.as_ref()? ^ b.as_ref()?).count_ones()))
        .collect();
    if pairs.len() < NEEDED || pairs.iter().any(|n| *n > 12) {
        return None;
    }
    Some(pairs.iter().sum::<u32>() / pairs.len() as u32).filter(|n| *n <= 8)
}

fn group_videos(mut videos: Vec<VideoSignature>) -> Vec<Vec<CareVideo>> {
    let mut groups = Vec::new();
    while let Some(reference) = videos.pop() {
        let mut matches = Vec::new();
        let mut others = Vec::new();
        for mut video in videos {
            if let Some(difference) = video_difference(&reference.hashes, &video.hashes) {
                video.preview.difference = difference;
                matches.push(video.preview);
            } else {
                others.push(video);
            }
        }
        if !matches.is_empty() {
            matches.sort_by_key(|m| m.difference);
            matches.insert(0, reference.preview);
            groups.push(matches);
        }
        videos = others;
    }
    groups
}

/// The worker reads the video, without a network, and returns a few small pictures. They are
/// decoded by the worker too, so that nothing taken from a person's file is parsed here.
fn sample_video(
    broker: &Broker,
    viewer: &Viewer,
    scope: &Scope,
    item: &Candidate,
    limit: &Limit<'_>,
) -> Option<VideoSignature> {
    use base64::Engine as _;
    let (_, id) = item.open(scope).ok()?;
    let ask = Ask::Media {
        input: Input {
            path: scope.path.join(&item.rel),
            ..Default::default()
        },
        look: ff_core::MediaAsk::Film {
            count: MOMENTS,
            start: 0.,
            // No end means the whole film.
            end: 0.,
        },
    };
    let (Answer::Media(film), _) = viewer.ask_if(|| !limit.stopped(), ask).ok()? else {
        return None;
    };
    let (mut hashes, mut shown) = (Vec::new(), String::new());
    for moment in film.as_array()?.iter().take(MOMENTS as usize) {
        let picture = moment.as_str().unwrap_or_default();
        hashes.push(picture.strip_prefix("data:image/jpeg;base64,").and_then(|data| {
            let jpeg = base64::engine::general_purpose::STANDARD.decode(data).ok()?;
            let image = small_picture(broker, viewer, &jpeg, limit)?;
            let (hash, spread) = dhash_8x8(&image);
            (spread >= 12).then_some(hash)
        }));
        if shown.is_empty() && hashes.last().is_some_and(Option::is_some) {
            shown = picture.to_owned();
        }
    }
    if hashes.iter().flatten().count() < NEEDED || limit.stopped() || item.open(scope).ok()?.1 != id {
        return None;
    }
    Some(VideoSignature {
        hashes,
        preview: CareVideo {
            file: item.shown(),
            bytes: item.size,
            data_url: shown,
            difference: 0,
        },
    })
}

fn small_picture(broker: &Broker, viewer: &Viewer, data: &[u8], limit: &Limit<'_>) -> Option<image::RgbaImage> {
    let path = broker.scratch.join(ff_jobs::id());
    fs::write(&path, data).ok()?;
    let ask = Ask::Thumb {
        input: Input {
            path: path.clone(),
            ..Default::default()
        },
        max: SIDE,
    };
    let answer = viewer.ask_if(|| !limit.stopped(), ask);
    let _ = fs::remove_file(path);
    match answer.ok()? {
        (Answer::Pixels { width, height, .. }, pixels)
            if (1..=SIDE).contains(&width)
                && (1..=SIDE).contains(&height)
                && pixels.len() == (width * height * 4) as usize =>
        {
            image::RgbaImage::from_raw(width, height, pixels)
        }
        _ => None,
    }
}

fn has_copy_suffix(name: &str) -> bool {
    let stem = Path::new(name)
        .file_stem()
        .and_then(OsStr::to_str)
        .unwrap_or(name)
        .to_ascii_lowercase();
    stem.ends_with(" copy")
        || stem.ends_with("-copy")
        || stem.ends_with("_copy")
        || stem.contains(" copy ")
        || (stem.ends_with(')')
            && stem
                .rsplit_once('(')
                .is_some_and(|(_, n)| n.trim_end_matches(')').chars().all(|c| c.is_ascii_digit()) && n.len() > 1))
}

fn in_downloads(rel: &Path) -> bool {
    rel.components()
        .any(|c| c.as_os_str().to_string_lossy().eq_ignore_ascii_case("downloads"))
}

fn suggest_keeper(group: &[(&Candidate, Identity)]) -> (usize, String) {
    let mut best_idx = 0usize;
    let mut best_key: Option<(u8, u8, SystemTime, usize)> = None;
    for (i, (cand, _)) in group.iter().enumerate() {
        let name = cand.rel.file_name().and_then(OsStr::to_str).unwrap_or("");
        let copy_penalty = u8::from(has_copy_suffix(name));
        let dl_penalty = u8::from(in_downloads(&cand.rel));
        let depth = cand.rel.components().count();
        let key = (copy_penalty, dl_penalty, cand.modified, depth);
        if best_key.is_none_or(|cur| key < cur) {
            best_key = Some(key);
            best_idx = i;
        }
    }
    let chosen = group[best_idx].0;
    let name = chosen.rel.file_name().and_then(OsStr::to_str).unwrap_or("");
    let any_copy_suffix = group
        .iter()
        .any(|(c, _)| has_copy_suffix(c.rel.file_name().and_then(OsStr::to_str).unwrap_or("")));
    let any_in_downloads = group.iter().any(|(c, _)| in_downloads(&c.rel));
    let reason = if any_copy_suffix && !has_copy_suffix(name) {
        "Original name without a copy suffix"
    } else if any_in_downloads && !in_downloads(&chosen.rel) {
        "Outside Downloads"
    } else {
        "Oldest copy in this group"
    };
    (best_idx, reason.into())
}

fn hash_bytes(bytes: &[u8]) -> (u64, u64) {
    use std::hash::Hasher;
    // Two independent 64-bit FNV-1a / split hashes form a fast 128-bit pre-filter key.
    // Every matching candidate is still verified in full with SHA-256 before reporting.
    let mut h1 = std::collections::hash_map::DefaultHasher::new();
    h1.write(bytes);
    let mut h2: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h2 ^= u64::from(b);
        h2 = h2.wrapping_mul(0x0100_0000_01b3);
    }
    (h1.finish(), h2)
}

fn partial_digest(file: &mut File, _size: u64) -> Result<((u64, u64), (u64, u64))> {
    let sample_len = PARTIAL_SAMPLE as usize;
    let mut head = vec![0u8; sample_len];
    let mut tail = vec![0u8; sample_len];
    file.seek(SeekFrom::Start(0))?;
    file.read_exact(&mut head)?;
    file.seek(SeekFrom::End(-(PARTIAL_SAMPLE as i64)))?;
    file.read_exact(&mut tail)?;
    file.seek(SeekFrom::Start(0))?;
    Ok((hash_bytes(&head), hash_bytes(&tail)))
}

fn group_photos(mut pictures: Vec<Picture>) -> Vec<Vec<CarePhoto>> {
    let mut groups = Vec::new();
    while let Some(reference) = pictures.pop() {
        let mut matches = Vec::new();
        let mut others = Vec::new();
        for mut picture in pictures {
            if let Some((difference, shapes)) = reference.difference(&picture) {
                picture.preview.difference = difference;
                picture.preview.shapes = shapes;
                matches.push(picture.preview);
            } else {
                others.push(picture);
            }
        }
        if !matches.is_empty() {
            matches.sort_by_key(|m| m.difference);
            matches.insert(0, reference.preview);
            groups.push(matches);
        }
        pictures = others;
    }
    groups
}

/// Leaves out what the parts before have compared.
fn rest(sizes: &mut BTreeMap<u64, Vec<Candidate>>, from: Option<u64>) {
    if let Some(from) = from {
        sizes.retain(|size, _| *size <= from);
    }
}

#[cfg(test)]
fn scan(
    scope: &Scope,
    recursive: bool,
    photos: bool,
    mut limit: Limit<'_>,
    mut preview: impl FnMut(&mut File, u64, &Limit<'_>) -> Result<(Answer, Vec<u8>)>,
) -> Result<CareDuplicates> {
    let mut report = CareDuplicates::default();
    limit.tick()?;
    let sizes = collect(scope, recursive, &mut listing(limit.stop), &mut report)?;
    scan_sizes(scope, &sizes, photos, &mut limit, &mut report, &mut preview)?;
    Ok(report)
}

fn scan_sizes(
    scope: &Scope,
    sizes: &BTreeMap<u64, Vec<Candidate>>,
    photos: bool,
    limit: &mut Limit<'_>,
    report: &mut CareDuplicates,
    preview: &mut impl FnMut(&mut File, u64, &Limit<'_>) -> Result<(Answer, Vec<u8>)>,
) -> Result<()> {
    let mut seen = HashSet::new();
    let mut candidates: Vec<&Candidate> = Vec::new();
    let mut videos = 0;
    // The pictures are looked at last, so they keep half of the time.
    let now = Instant::now();
    let turn = if photos {
        now + limit.until.saturating_duration_since(now) / 2
    } else {
        limit.until
    };
    let first = sizes.keys().next_back().copied();
    // Large files hold the most space, so they come first.
    for (&size, items) in sizes.iter().rev() {
        let small = candidates.iter().filter(|item| item.size <= PHOTO_LIMIT).count();
        if first != Some(size) && (full(report, small, videos) || Instant::now() >= turn) {
            report.next = Some(size);
            break;
        }
        let before = (report.checked, report.skipped, report.linked, candidates.len());
        let mut cut = false;
        if photos && size <= VIDEO_LIMIT {
            videos += items.iter().filter(|item| item.video()).count();
        }
        if items.len() == 1 {
            if photos && items[0].photo() {
                candidates.push(&items[0]);
            }
            continue;
        }
        // Two-stage filter: for large files (> 128 KiB), hash the first + last 64 KiB first
        // so non-matching files are eliminated without reading gigabytes.
        let narrowed: Vec<&Candidate> = if size > PARTIAL_SAMPLE * 2 {
            let mut by_partial = BTreeMap::<((u64, u64), (u64, u64)), Vec<&Candidate>>::new();
            for item in items {
                if limit.stopped() {
                    cut = true;
                    break;
                }
                let Ok((mut file, id)) = item.open(scope) else {
                    report.skipped += 1;
                    continue;
                };
                if !seen.insert(id.file_key()) {
                    report.linked += 1;
                    continue;
                }
                match partial_digest(&mut file, size) {
                    Ok(part) => by_partial.entry(part).or_default().push(item),
                    Err(_) => {
                        report.skipped += 1;
                    }
                }
            }
            let mut out = Vec::new();
            for (_, group) in by_partial {
                if group.len() > 1 {
                    out.extend(group);
                } else if photos && group[0].photo() {
                    candidates.push(group[0]);
                }
            }
            out
        } else {
            items.iter().collect()
        };

        let mut matches = BTreeMap::<[u8; 32], Vec<(&Candidate, Identity)>>::new();
        for item in narrowed {
            if !limit.reserve(size) {
                cut = true;
                report.skipped += 1;
                continue;
            }
            let Ok((mut file, id)) = item.open(scope) else {
                report.skipped += 1;
                continue;
            };
            // On Windows a file number is only available after opening a handle.
            if size <= PARTIAL_SAMPLE * 2 && !seen.insert(id.file_key()) {
                report.linked += 1;
                continue;
            }
            let result = transfer::hash(&mut file, size, &mut |_| limit.tick());
            match result {
                Ok((digest, bytes)) if bytes == size && item.open(scope).is_ok_and(|(_, current)| current == id) => {
                    report.checked += 1;
                    matches.entry(digest).or_default().push((item, id));
                }
                _ => {
                    report.skipped += 1;
                    cut |= limit.stopped();
                }
            }
        }
        let copies = matches.values().filter(|group| group.len() > 1).count();
        if first != Some(size) && report.exact.len() + copies > GROUPS {
            // A group that is only counted would never be shown, so the whole size waits for the next part.
            cut = true;
        }
        if cut && first != Some(size) {
            // The next part starts with this size again, and then it has the whole time.
            (report.checked, report.skipped, report.linked) = (before.0, before.1, before.2);
            candidates.truncate(before.3);
            report.next = Some(size);
            break;
        }
        for group in matches.values() {
            // At most one preview per distinct file content.
            if photos {
                if let Some((item, _)) = group.iter().find(|(item, _)| item.photo()) {
                    candidates.push(*item);
                }
            }
            if group.len() > 1 {
                report.groups += 1;
                if report.exact.len() < GROUPS {
                    let (suggested_idx, reason) = suggest_keeper(group);
                    let members: Vec<_> = group
                        .iter()
                        .take(LABELS)
                        .map(|(item, identity)| {
                            let mut entry = item.shown();
                            // A short label must distinguish this copy from every other one in its group.
                            let ambiguous = group
                                .iter()
                                .filter(|(candidate, _)| {
                                    let other = candidate.shown();
                                    entry.name == other.name && entry.folder == other.folder
                                })
                                .take(2)
                                .count()
                                > 1;
                            if !ambiguous && size <= COPY_MOVE_LIMIT && item.rel.as_os_str().len() <= 4096 {
                                let token = ff_jobs::id();
                                report.offered.insert(
                                    token.clone(),
                                    Offered {
                                        group: report.groups,
                                        relative: item.rel.clone(),
                                        identity: identity.clone(),
                                    },
                                );
                                entry.token = Some(token);
                            }
                            entry
                        })
                        .collect();
                    let suggested_keeper = (suggested_idx < members.len()).then_some(suggested_idx);
                    report.exact.push(CareCopyGroup {
                        bytes: size,
                        count: group.len(),
                        suggested_keeper,
                        keep_reason: suggested_keeper.map(|_| reason),
                        members,
                    });
                }
            }
        }
        if cut || copies > GROUPS {
            // Even a part of its own was too short for the files of this size, so the next one leaves them.
            report.truncated = true;
            report.next = sizes.range(..size).next_back().map(|(size, _)| *size);
            break;
        }
    }

    let mut pictures = Vec::new();
    let mut attempts = 0;
    for item in candidates {
        if item.size > PHOTO_LIMIT || attempts >= PHOTOS || !limit.reserve(item.size) {
            report.photo_skipped += 1;
            continue;
        }
        attempts += 1;
        let picture = item.open(scope).ok().and_then(|(mut file, id)| {
            let frame = preview(&mut file, item.size, limit).ok()?;
            if limit.stopped() || item.open(scope).ok()?.1 != id {
                return None;
            }
            Picture::new(item, frame)
        });
        if let Some(picture) = picture {
            pictures.push(picture);
        } else {
            report.photo_skipped += 1;
        }
    }
    report.compared = pictures.len();
    report.similar = group_photos(pictures);
    scope.root.check()?;
    if limit.stop.load(Relaxed) {
        return Err(FfError::Cancelled);
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub(super) struct Offered {
    group: usize,
    relative: PathBuf,
    identity: Identity,
}

impl Reviews {
    pub fn offer_copies(&self, grant: &str, report: &CareDuplicates) {
        let mut state = self.state();
        if state.scopes.contains_key(grant) {
            state.matches.insert(grant.to_owned(), report.offered.clone());
        }
    }

    fn exact_members(&self, grant: &str, members: &[String]) -> Result<Vec<(PathBuf, Identity)>> {
        if !(2..=LABELS).contains(&members.len()) {
            return Err(unavailable());
        }
        let home = self.copies_scope(grant);
        let state = self.state();
        let scope = home
            .as_ref()
            .or_else(|| state.scopes.get(grant))
            .ok_or_else(unavailable)?;
        let offered = state.matches.get(grant).ok_or_else(unavailable)?;
        let keeper = offered.get(&members[0]).ok_or_else(unavailable)?;
        let mut seen = HashSet::new();
        members
            .iter()
            .map(|token| {
                let item = offered.get(token).ok_or_else(unavailable)?;
                if item.group != keeper.group || !seen.insert(token) {
                    return Err(unavailable());
                }
                Ok((scope.path.join(&item.relative), item.identity.clone()))
            })
            .collect()
    }

    fn chosen_groups(&self, grant: &str, groups: &[Vec<String>]) -> Result<Vec<Vec<(PathBuf, Identity)>>> {
        let mut seen = HashSet::new();
        if groups.is_empty()
            || groups.len() > cleanup::MAX_COPIES / 2
            || groups.iter().map(Vec::len).sum::<usize>() > cleanup::MAX_COPIES
            || groups.iter().flatten().any(|token| !seen.insert(token))
        {
            return Err(unavailable());
        }
        groups.iter().map(|g| self.exact_members(grant, g)).collect()
    }

    pub fn review_copies(
        &self,
        broker: &Broker,
        plans: &cleanup::Cleanup,
        id: &str,
        grant: &str,
        groups: &[Vec<String>],
    ) -> Result<cleanup::CarePlan> {
        let home = self.copies_scope(grant);
        self.task(id, home.is_none().then_some(grant), |scope, stop| {
            let scope = scope.or(home).ok_or_else(unavailable)?;
            scope.root.check()?;
            // Only the members of one explicit, still-current content comparison qualify.
            // Rechecking, the final confirmation, and the move all use the same cleanup engine.
            plans.with_keepers(broker, self.chosen_groups(grant, groups)?, stop)
        })
    }
}

pub(crate) fn find(
    broker: &Broker,
    scope: &Scope,
    recursive: bool,
    photos: bool,
    from: Option<u64>,
    stop: &AtomicBool,
) -> Result<CareDuplicates> {
    compare(broker, scope, photos, from, stop, |report| {
        collect(scope, recursive, &mut listing(stop), report)
    })
}

/// Compare the person's own folders without a folder picker. Hidden folders, cloud placeholders
/// and managed photo libraries stay out.
pub(crate) fn find_home(
    broker: &Broker,
    home: &Scope,
    photos: bool,
    from: Option<u64>,
    stop: &AtomicBool,
) -> Result<CareDuplicates> {
    compare(broker, home, photos, from, stop, |report| {
        collect_home(home, stop, report)
    })
}

fn collect_home(home: &Scope, stop: &AtomicBool, report: &mut CareDuplicates) -> Result<BTreeMap<u64, Vec<Candidate>>> {
    let mut all = BTreeMap::<u64, Vec<Candidate>>::new();
    // One allowance for all folders, so that a long list ends in time.
    let mut budget = listing(stop);
    for name in [
        "Downloads",
        "Documents",
        "Desktop",
        "Pictures",
        "Movies",
        "Videos",
        "Music",
    ] {
        let folder = home.path.join(name);
        match fs::symlink_metadata(&folder) {
            Ok(meta) if home.accepts(&folder, &meta) && meta.is_dir() && !super::space::synced(&folder) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            _ => {
                report.skipped += 1;
                continue;
            }
        }
        let Ok(sizes) = Scope::new(&folder).and_then(|scope| collect(&scope, true, &mut budget, report)) else {
            // A folder without access must not look like a folder without copies.
            report.skipped += 1;
            continue;
        };
        for (size, items) in sizes {
            all.entry(size).or_default().extend(items.into_iter().map(|mut item| {
                item.rel = Path::new(name).join(item.rel);
                item
            }));
        }
    }
    Ok(all)
}

fn compare(
    broker: &Broker,
    scope: &Scope,
    photos: bool,
    from: Option<u64>,
    stop: &AtomicBool,
    gather: impl FnOnce(&mut CareDuplicates) -> Result<BTreeMap<u64, Vec<Candidate>>>,
) -> Result<CareDuplicates> {
    let until = Instant::now() + Duration::from_secs(120);
    let mut limit = Limit {
        stop,
        until,
        remaining: READ_LIMIT,
    };
    // Give this review its own worker. Cancelling it must never interrupt a document or another review.
    let viewer = Viewer::new(broker.worker_path().to_path_buf(), broker.scratch.clone());
    std::thread::scope(|threads| {
        let (finished, wait) = mpsc::channel::<()>();
        if photos {
            let worker = &viewer;
            std::thread::Builder::new().spawn_scoped(threads, move || {
                while let Err(mpsc::RecvTimeoutError::Timeout) = wait.recv_timeout(Duration::from_millis(50)) {
                    if stop.load(Relaxed) || Instant::now() >= until {
                        worker.cancel();
                    }
                }
            })?;
        }
        let mut report = CareDuplicates::default();
        limit.tick()?;
        let mut sizes = gather(&mut report)?;
        rest(&mut sizes, from);
        scan_sizes(
            scope,
            &sizes,
            photos,
            &mut limit,
            &mut report,
            &mut |file, size, limit| render(broker, &viewer, file, size, limit),
        )?;
        if photos {
            let mut found = Vec::new();
            let here = sizes.iter().rev().take_while(|(size, _)| report.next != Some(**size));
            for item in here.flat_map(|(_, items)| items).filter(|item| item.video()) {
                let sample = (item.size <= VIDEO_LIMIT && found.len() < VIDEOS && !limit.stopped())
                    .then(|| sample_video(broker, &viewer, scope, item, &limit))
                    .flatten();
                match sample {
                    Some(sample) => found.push(sample),
                    None => report.video_skipped += 1,
                }
            }
            report.videos = found.len();
            report.similar_videos = group_videos(found);
        }
        drop(finished);
        Ok(report)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn budget(stop: &AtomicBool) -> Limit<'_> {
        Limit {
            stop,
            until: Instant::now() + Duration::from_secs(30),
            remaining: READ_LIMIT,
        }
    }

    fn exact(scope: &Scope, recursive: bool, limit: Limit<'_>) -> Result<CareDuplicates> {
        scan(scope, recursive, false, limit, |_, _, _| {
            panic!("a content comparison must not start a preview")
        })
    }

    #[test]
    fn parts_of_a_library_are_never_compared() {
        for name in [
            "Trip.fcpbundle",
            "Old.iMovieLibrary",
            "Song.logicx",
            "Music Library.musiclibrary",
            "Dropbox (Made up)",
        ] {
            assert!(managed(OsStr::new(name)), "{name}");
        }
        assert!(!managed(OsStr::new("Trip")));
    }

    #[test]
    fn only_distinct_full_matches_are_shown_without_paths_or_contents() {
        let source = tempdir().unwrap();
        let root = source.path();
        fs::create_dir(root.join("album")).unwrap();
        fs::create_dir(root.join("private.photoslibrary")).unwrap();
        for name in [
            "first",
            "album/other",
            ".hidden",
            "offline.icloud",
            "private.photoslibrary/data",
        ] {
            fs::write(root.join(name), b"abcdefghij").unwrap();
        }
        fs::write(root.join("same-size"), b"abcdefghiK").unwrap();
        fs::write(root.join("empty"), []).unwrap();
        #[cfg(unix)]
        {
            fs::hard_link(root.join("first"), root.join("alias")).unwrap();
            std::os::unix::fs::symlink(root.join("first"), root.join("link")).unwrap();
            std::os::unix::fs::symlink(root, root.join("album/back")).unwrap();
        }
        let scope = Scope::new(root).unwrap();
        let stop = AtomicBool::new(false);
        assert!(exact(&scope, false, budget(&stop)).unwrap().exact.is_empty());
        let result = exact(&scope, true, budget(&stop)).unwrap();
        assert_eq!((result.groups, result.checked, result.empty), (1, 3, 1));
        assert_eq!((result.exact[0].count, result.exact[0].bytes), (2, 10));
        assert!(result.skipped >= 3);
        #[cfg(unix)]
        assert_eq!((result.linked, result.skipped), (1, 5));
        let reply = serde_json::to_string(&result).unwrap();
        for excluded in [
            "same-size",
            "abcdefghij",
            "offline.icloud",
            "photoslibrary",
            "hidden",
            root.to_str().unwrap(),
        ] {
            assert!(!reply.contains(excluded));
        }
        assert_eq!(fs::read(root.join("first")).unwrap(), b"abcdefghij");
    }

    #[test]
    fn only_a_current_explicit_group_can_be_sent_to_review() {
        let source = tempdir().unwrap();
        for (name, value) in [("a.txt", "a"), ("b.txt", "a"), ("c.txt", "b"), ("d.txt", "b")] {
            fs::write(source.path().join(name), value).unwrap();
        }
        let reviews = Reviews::default();
        let grant = reviews.grant(source.path().into()).unwrap().grant;
        let scope = Scope::new(source.path()).unwrap();
        let report = exact(&scope, true, budget(&AtomicBool::new(false))).unwrap();
        assert_eq!(report.exact.len(), 2);
        let tokens: Vec<_> = report
            .exact
            .iter()
            .flat_map(|g| g.members.iter().map(|m| m.token.clone().unwrap()))
            .collect();
        assert!(!serde_json::to_string(&report).unwrap().contains("relative"));
        assert!(reviews.exact_members(&grant, &tokens[..2]).is_err());
        reviews.offer_copies(&grant, &report);
        let pairs = [tokens[..2].to_vec(), tokens[2..].to_vec()];
        assert_eq!(reviews.chosen_groups(&grant, &pairs).unwrap().len(), 2);
        assert!(reviews
            .chosen_groups(&grant, &[pairs[0].clone(), pairs[0].clone()])
            .is_err());
        assert!(reviews.chosen_groups(&grant, &[tokens[1..3].to_vec()]).is_err());
        assert!(reviews.chosen_groups(&grant, &[]).is_err());
        assert!(reviews.exact_members(&grant, &tokens[..1]).is_err());
        assert!(reviews
            .exact_members(&grant, &[tokens[0].clone(), tokens[0].clone()])
            .is_err());
        assert!(reviews.exact_members(&grant, &tokens[1..3]).is_err());
        let keeper = report.exact[0].members[1].name.clone();
        let ordered = reviews
            .exact_members(&grant, &[tokens[1].clone(), tokens[0].clone()])
            .unwrap();
        assert_eq!(ordered[0].0, scope.path.join(keeper));
        reviews.forget(&grant);
        assert!(reviews.exact_members(&grant, &tokens[..2]).is_err());
    }

    #[test]
    fn a_cancelled_or_limited_read_never_claims_an_unchecked_match() {
        let root = tempdir().unwrap();
        for name in ["a", "b"] {
            fs::write(root.path().join(name), b"same").unwrap();
        }
        let scope = Scope::new(root.path()).unwrap();
        let stop = AtomicBool::new(false);
        let mut limit = budget(&stop);
        limit.remaining = 5;
        let result = exact(&scope, false, limit).unwrap();
        assert!(result.truncated && result.exact.is_empty());
        assert_eq!((result.checked, result.skipped), (1, 1));
        stop.store(true, Relaxed);
        assert!(matches!(exact(&scope, true, budget(&stop)), Err(FfError::Cancelled)));
    }

    #[test]
    fn the_parts_of_a_large_library_show_every_group_once() {
        let root = tempdir().unwrap();
        let count = GROUPS * 2 + 3;
        for n in 1..=count {
            for name in ["a", "b"] {
                fs::write(root.path().join(format!("{n}{name}")), vec![7; n]).unwrap();
            }
        }
        let scope = Scope::new(root.path()).unwrap();
        let stop = AtomicBool::new(false);
        let part = |from, remaining| {
            let mut report = CareDuplicates::default();
            let mut sizes = collect(&scope, true, &mut listing(&stop), &mut report).unwrap();
            rest(&mut sizes, from);
            let mut limit = budget(&stop);
            limit.remaining = remaining;
            scan_sizes(
                &scope,
                &sizes,
                false,
                &mut limit,
                &mut report,
                &mut |_, _, _| unreachable!(),
            )
            .unwrap();
            report
        };
        let shown = |report: &CareDuplicates| report.exact.iter().map(|group| group.bytes).collect::<Vec<_>>();
        let (mut from, mut all, mut parts) = (None, vec![], 0);
        loop {
            let report = part(from, READ_LIMIT);
            assert!(!report.truncated);
            all.extend(shown(&report));
            parts += 1;
            from = report.next;
            if from.is_none() {
                break;
            }
        }
        assert_eq!((parts, all), (3, (1..=count as u64).rev().collect()));

        // Ten groups of one size do not fit beside 79 others, so they wait together.
        let crowd = tempdir().unwrap();
        for n in 0..10 {
            for name in ["a", "b"] {
                fs::write(crowd.path().join(format!("{n}{name}")), [n; 50]).unwrap();
            }
        }
        for n in 100..179 {
            for name in ["a", "b"] {
                fs::write(crowd.path().join(format!("{n}{name}")), vec![7; n]).unwrap();
            }
        }
        let crowd = Scope::new(crowd.path()).unwrap();
        let report = scan(&crowd, true, false, budget(&stop), |_, _, _| unreachable!()).unwrap();
        assert_eq!((report.groups, report.exact.len(), report.next), (79, 79, Some(50)));

        // A size that no longer fits is left to the next part as a whole.
        let most = count as u64;
        let report = part(None, 2 * most + (most - 1));
        assert_eq!((shown(&report), report.next), (vec![most], Some(most - 1)));
        assert_eq!((report.checked, report.skipped, report.truncated), (2, 0, false));
        // A size that does not even fit alone is left out, says so, and never holds up the rest.
        let report = part(Some(9), 9);
        assert_eq!((shown(&report), report.next, report.truncated), (vec![], Some(8), true));
    }

    fn pixels(value: u8) -> (Answer, Vec<u8>) {
        (
            Answer::Pixels {
                width: 16,
                height: 16,
                full: (800, 800),
                warnings: vec![],
            },
            [value, value, value, 255].repeat(256),
        )
    }

    #[test]
    fn photos_use_one_preview_per_content_and_compare_directly_to_the_reference() {
        let root = tempdir().unwrap();
        for (name, value) in [("a.jpg", 20), ("b.PNG", 20), ("c.jpeg", 24), ("d.webp", 180)] {
            fs::write(root.path().join(name), [value]).unwrap();
        }
        let scope = Scope::new(root.path()).unwrap();
        let stop = AtomicBool::new(false);
        let result = scan(&scope, false, true, budget(&stop), |file, _, _| {
            let mut value = [0];
            file.read_exact(&mut value)?;
            Ok(pixels(value[0]))
        })
        .unwrap();
        assert_eq!((result.groups, result.compared, result.similar.len()), (1, 3, 1));
        assert_eq!(result.similar[0].len(), 2);
        assert_eq!(result.similar[0][1].difference, 3);
        assert!(result.similar[0][0].data_url.starts_with("data:image/png;base64,"));
    }

    #[test]
    fn changed_and_failed_previews_are_excluded() {
        let root = tempdir().unwrap();
        let photo = root.path().join("photo.jpg");
        fs::write(&photo, b"example").unwrap();
        fs::write(root.path().join("other.png"), b"x").unwrap();
        let scope = Scope::new(root.path()).unwrap();
        let stop = AtomicBool::new(false);
        let result = scan(&scope, false, true, budget(&stop), |_, size, _| {
            if size > 1 {
                fs::write(&photo, b"changed size")?;
                Ok(pixels(20))
            } else {
                Ok((pixels(20).0, vec![1]))
            }
        })
        .unwrap();
        assert!(result.similar.is_empty());
        assert_eq!((result.compared, result.photo_skipped), (0, 2));
    }

    #[test]
    fn partial_hash_skips_full_reads_for_large_distinct_files_and_suggests_keeper() {
        let root = tempdir().unwrap();
        let dir = root.path().canonicalize().unwrap();
        fs::create_dir(dir.join("Downloads")).unwrap();
        fs::create_dir(dir.join("Archive")).unwrap();
        // Two large files (> 128 KiB) with identical size but different first byte:
        // partial hash must filter both out so checked == 0.
        let mut a = vec![1u8; 200 * 1024];
        let mut b = vec![1u8; 200 * 1024];
        b[0] = 2;
        fs::write(dir.join("distinct-a.bin"), &a).unwrap();
        fs::write(dir.join("distinct-b.bin"), &b).unwrap();
        // Two identical large files where one is in Downloads with a " copy" suffix.
        a[0] = 7;
        fs::write(dir.join("Archive/movie.mp4"), &a).unwrap();
        fs::write(dir.join("Downloads/movie copy.mp4"), &a).unwrap();

        let scope = Scope::new(&dir).unwrap();
        let stop = AtomicBool::new(false);
        let result = exact(&scope, true, budget(&stop)).unwrap();
        assert_eq!(result.groups, 1);
        // Only the 2 matching files needed full SHA-256 reads; the 2 distinct ones were eliminated by partial hash!
        assert_eq!(result.checked, 2);
        let group = &result.exact[0];
        let keeper_idx = group.suggested_keeper.expect("must suggest a keeper");
        assert_eq!(group.members[keeper_idx].name, "movie.mp4");
        assert!(group.keep_reason.as_deref().unwrap_or("").contains("copy suffix"));
    }

    #[test]
    fn perceptual_dhash_matches_resized_and_rotated_photos_and_supports_heic() {
        let root = tempdir().unwrap();
        fs::write(root.path().join("vacation.heic"), b"fake-heic-1").unwrap();
        fs::write(root.path().join("vacation_rot.jpg"), b"fake-jpg-2").unwrap();
        let scope = Scope::new(root.path()).unwrap();
        // Build a synthetic patterned image (horizontal gradient + corner block) and its 90-degree rotated, resized version.
        let mut base = image::RgbaImage::new(64, 48);
        for y in 0..48 {
            for x in 0..64 {
                let r = ((x * 4) % 256) as u8;
                let g = ((y * 5) % 256) as u8;
                let b = if x < 20 && y < 20 { 240 } else { 30 };
                base.put_pixel(x, y, image::Rgba([r, g, b, 255]));
            }
        }
        let rot = image::imageops::rotate90(&base);
        let rot_small = image::imageops::resize(&rot, 24, 32, image::imageops::FilterType::Triangle);

        let stop = AtomicBool::new(false);
        let result = scan(&scope, false, true, budget(&stop), |_, size, _| {
            if size == 11 {
                Ok((
                    Answer::Pixels {
                        width: 64,
                        height: 48,
                        full: (1600, 1200),
                        warnings: vec![],
                    },
                    base.as_raw().clone(),
                ))
            } else {
                Ok((
                    Answer::Pixels {
                        width: 24,
                        height: 32,
                        full: (600, 800),
                        warnings: vec![],
                    },
                    rot_small.as_raw().clone(),
                ))
            }
        })
        .unwrap();
        assert_eq!(result.compared, 2, "HEIC and JPG must both be compared");
        assert_eq!(
            result.similar.len(),
            1,
            "resized + 90° rotated photo must match via dHash"
        );
        assert_eq!(result.similar[0].len(), 2);
    }

    #[test]
    fn similar_video_signatures_group_matching_frames_without_preselection() {
        let mk = |name: &str, hashes: [Option<u64>; 5]| VideoSignature {
            hashes: hashes.to_vec(),
            preview: CareVideo {
                file: CareMatch {
                    token: None,
                    name: name.into(),
                    folder: None,
                },
                bytes: 1024,
                data_url: String::new(),
                difference: 0,
            },
        };
        let film = [0xAAAA_5555, 0x1234_5678, 0xF0F0_0F0F, 0x7777_1111, 0x9999_3333].map(Some);
        let mut again = film.map(|n| n.map(|n| n ^ 1));
        again[4] = None;
        // The same start does not make two films alike, and dark moments prove nothing.
        let mut other_end = film;
        other_end[3] = Some(!0x7777_1111);
        let dark = [film[0], film[1], None, None, None];
        let groups = group_videos(vec![
            mk("film.mp4", film),
            mk("other-end.mp4", other_end),
            mk("dark.mp4", dark),
            mk("film-again.mov", again),
        ]);
        assert_eq!(groups.len(), 1);
        let names: Vec<_> = groups[0].iter().map(|v| v.file.name.as_str()).collect();
        assert_eq!(names, ["film-again.mov", "film.mp4"]);
        assert!(groups[0].iter().all(|v| v.file.token.is_none()));
    }

    #[test]
    fn the_personal_folders_are_compared_together_and_nothing_else_is() {
        let source = tempdir().unwrap();
        let home = source.path().canonicalize().unwrap();
        for file in [
            "Downloads/a.bin",
            "Documents/Work/b.bin",
            "Library/c.bin",
            "Projects/d.bin",
            "Documents/.hidden/e.bin",
        ] {
            fs::create_dir_all(home.join(file).parent().unwrap()).unwrap();
            fs::write(home.join(file), b"the same words").unwrap();
        }
        let scope = Scope::new(&home).unwrap();
        let stop = AtomicBool::new(false);
        let mut report = CareDuplicates::default();
        let sizes = collect_home(&scope, &stop, &mut report).unwrap();
        let mut limit = budget(&stop);
        scan_sizes(
            &scope,
            &sizes,
            false,
            &mut limit,
            &mut report,
            &mut |_, _, _| unreachable!(),
        )
        .unwrap();
        assert_eq!((report.groups, report.exact[0].count), (1, 2));

        // A second comparison replaces the first one, and stopping access ends the last.
        let reviews = Reviews::default();
        let first = reviews.offer_home_copies(scope.clone(), &report);
        let mut last = String::new();
        for _ in 0..40 {
            last = reviews.offer_home_copies(scope.clone(), &report);
        }
        let tokens: Vec<String> = report.offered.keys().cloned().collect();
        assert!(reviews.exact_members(&first, &tokens).is_err());
        assert_eq!(reviews.exact_members(&last, &tokens).unwrap().len(), 2);
        assert!(reviews.grant(home.join("Downloads")).is_ok());
        assert!(
            reviews.task("other", Some(&last), |_, _| Ok(())).is_err(),
            "it opens no other tool"
        );
        reviews.cancel_automatic();
        assert!(reviews.exact_members(&last, &tokens).is_err());
    }
}
