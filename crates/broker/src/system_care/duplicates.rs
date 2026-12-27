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
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc,
    },
    time::{Duration, Instant, SystemTime},
};
use ts_rs::TS;

const FILE_LIMIT: u64 = 512 << 20;
const READ_LIMIT: u64 = 4 << 30;
const PHOTO_LIMIT: u64 = 16 << 20;
const PHOTOS: usize = 64;
const SIDE: u32 = 128;
const GROUPS: usize = 40;
const LABELS: usize = 12;

#[derive(Debug, Default, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareDuplicates {
    files: usize,
    checked: usize,
    empty: usize,
    skipped: usize,
    linked: usize,
    truncated: bool,
    groups: usize,
    exact: Vec<CareCopyGroup>,
    compared: usize,
    photo_skipped: usize,
    similar: Vec<Vec<CarePhoto>>,
    #[serde(skip)]
    #[ts(skip)]
    offered: HashMap<String, Offered>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
struct CareCopyGroup {
    bytes: u64,
    count: usize,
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
        self.rel
            .extension()
            .and_then(OsStr::to_str)
            .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png" | "webp"))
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
        || n.ends_with(".photoslibrary")
        || n.ends_with(".photolibrary")
        || n.ends_with(".icloud")
        || n.ends_with(".app")
}

fn collect(
    scope: &Scope,
    recursive: bool,
    stop: &AtomicBool,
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
    let mut budget = Budget {
        stop,
        left: 100_000,
        until: Instant::now() + Duration::from_secs(30),
        scan: None,
    };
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
    preview: CarePhoto,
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
        let mut png = Vec::new();
        let encoder = image::codecs::png::PngEncoder::new(&mut png);
        image::ImageEncoder::write_image(encoder, image.as_raw(), width, height, image::ExtendedColorType::Rgba8)
            .ok()?;
        Some(Self {
            tiles,
            preview: CarePhoto {
                file: item.shown(),
                bytes: item.size,
                width: full.0,
                height: full.1,
                data_url: ff_mail::store::png_data_url(&png),
                difference: 0,
            },
        })
    }

    // Compare each member to one reference so a sequence of small edits cannot link unrelated pictures.
    fn difference(&self, other: &Self) -> Option<u32> {
        let a = self.preview.width as f64 * other.preview.height as f64;
        let b = other.preview.width as f64 * self.preview.height as f64;
        if (a - b).abs() > 0.05 * a.max(b) {
            return None;
        }
        let total: u32 = self
            .tiles
            .iter()
            .zip(other.tiles.iter())
            .map(|(x, y)| u32::from(x.abs_diff(*y)))
            .sum();
        let average = total.div_ceil(self.tiles.len() as u32);
        (average <= 14).then_some(average)
    }
}

fn group_photos(mut pictures: Vec<Picture>) -> Vec<Vec<CarePhoto>> {
    let mut groups = Vec::new();
    while let Some(reference) = pictures.pop() {
        let mut matches = Vec::new();
        let mut others = Vec::new();
        for mut picture in pictures {
            if let Some(difference) = reference.difference(&picture) {
                picture.preview.difference = difference;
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

fn scan(
    scope: &Scope,
    recursive: bool,
    photos: bool,
    mut limit: Limit<'_>,
    mut preview: impl FnMut(&mut File, u64, &Limit<'_>) -> Result<(Answer, Vec<u8>)>,
) -> Result<CareDuplicates> {
    let mut report = CareDuplicates::default();
    limit.tick()?;
    let sizes = collect(scope, recursive, limit.stop, &mut report)?;
    let mut seen = HashSet::new();
    let mut candidates = Vec::new();
    for (&size, items) in sizes.iter().rev() {
        if limit.stopped() {
            report.truncated = true;
            break;
        }
        if items.len() == 1 {
            if photos && items[0].photo() {
                candidates.push(&items[0]);
            }
            continue;
        }
        let mut matches = BTreeMap::<[u8; 32], Vec<(&Candidate, Identity)>>::new();
        for item in items {
            if !limit.reserve(size) {
                report.truncated = true;
                report.skipped += 1;
                continue;
            }
            let Ok((mut file, id)) = item.open(scope) else {
                report.skipped += 1;
                continue;
            };
            // On Windows a file number is only available after opening a handle.
            if !seen.insert(id.file_key()) {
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
                    report.truncated |= limit.stopped();
                }
            }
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
                    report.exact.push(CareCopyGroup {
                        bytes: size,
                        count: group.len(),
                        members: group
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
                                if !ambiguous && size <= 128 << 20 && item.rel.as_os_str().len() <= 4096 {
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
                            .collect(),
                    });
                }
            }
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
            let frame = preview(&mut file, item.size, &limit).ok()?;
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
    Ok(report)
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
        let state = self.state();
        let scope = state.scopes.get(grant).ok_or_else(unavailable)?;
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
        self.task(id, Some(grant), |scope, stop| {
            let scope = scope.ok_or_else(unavailable)?;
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
    stop: &AtomicBool,
) -> Result<CareDuplicates> {
    let until = Instant::now() + Duration::from_secs(90);
    let limit = Limit {
        stop,
        until,
        remaining: READ_LIMIT,
    };
    let viewer = Viewer::new(broker.worker_path().to_path_buf(), broker.scratch.clone());
    // Give this review its own worker. Cancelling it must never interrupt a document or another review.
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
        let result = scan(scope, recursive, photos, limit, |file, size, limit| {
            render(broker, &viewer, file, size, limit)
        });
        drop(finished);
        result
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
}
