//! Separate, one-use plans for cache objects and verified, explicitly selected copies.
//! A storage grant is never a cleanup capability.
mod catalog;
pub(crate) use catalog::extra_sources;
mod leftovers;
mod move_file;

pub(crate) use leftovers::{known_label, related};

use super::{label, ordinary, MAX_BYTES};
use crate::{settings, Broker};
use catalog::{discover, Kind};
use ff_core::{FfError, Result};
use ff_export::{
    transfer::{open_inside, Root},
    Identity,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use ts_rs::TS;

const MAX_ITEMS: usize = 128;
const MAX_BATCHES: usize = 32;
const MAX_COPIES: usize = 32;
const MAX_COPY_BYTES: u64 = 512 << 20;
const LIFETIME: Duration = Duration::from_secs(300);

fn changed() -> FfError {
    FfError::InputChanged
}
fn invalid() -> FfError {
    FfError::invalid("review the selection again")
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|c| c.is_ascii_hexdigit())
}

#[derive(Serialize, TS)]
#[ts(export)]
pub(crate) struct CarePlan {
    plan: String,
    items: Vec<CareItem>,
    skipped: usize,
    limited: bool,
    sources: Vec<CareSource>,
}

#[derive(Serialize, TS)]
#[ts(export)]
struct CareSource {
    name: String,
    status: String,
    count: usize,
}

#[derive(Serialize, TS)]
#[ts(export)]
struct CareItem {
    id: String,
    name: String,
    source: String,
    keeper: Option<String>,
    bytes: u64,
    modified: u64,
}

#[derive(Serialize, TS)]
#[ts(export)]
pub(crate) struct CareRecovery {
    batches: Vec<CareBatch>,
    unavailable: usize,
}

#[derive(Serialize, TS)]
#[ts(export)]
struct CareBatch {
    batch: String,
    when: u64,
    cache: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    leftover: Option<bool>,
    items: Vec<CareItem>,
}

#[derive(Serialize, TS)]
#[ts(export)]
pub(crate) struct CareResult {
    batch: String,
    #[serde(rename = "availableChange", skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    available_change: Option<i64>,
    #[serde(rename = "availableBefore", skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    available_before: Option<u64>,
    #[serde(rename = "availableAfter", skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    available_after: Option<u64>,
    outcomes: Vec<CareOutcome>,
}

#[derive(Serialize, TS)]
#[ts(export)]
struct CareOutcome {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    id: Option<String>,
    name: String,
    bytes: u64,
    status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Target {
    parent: Root,
    leaf: String,
    identity: Identity,
}

impl Target {
    fn new(path: &Path) -> Result<Self> {
        let leaf = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(invalid)?
            .to_string();
        let base = path.parent().ok_or_else(invalid)?;
        // macOS file pickers can return the system aliases /var and /tmp.
        #[cfg(target_os = "macos")]
        let expanded = if base.starts_with("/var") || base.starts_with("/tmp") {
            Path::new("/private").join(base.strip_prefix("/").map_err(|_| invalid())?)
        } else {
            base.to_path_buf()
        };
        #[cfg(target_os = "macos")]
        let base = expanded.as_path();
        if !catalog::local(base) || !move_file::leaf_safe(&leaf) {
            return Err(changed());
        }
        let parent = Root::new(base).map_err(|_| changed())?;
        let p = parent.path.join(&leaf);
        let m = fs::symlink_metadata(&p).map_err(|_| changed())?;
        if !ordinary(&m) || !m.is_file() || m.len() > MAX_BYTES {
            return Err(changed());
        }
        let identity = Identity::of(&p).map_err(|_| changed())?;
        let item = Self { parent, leaf, identity };
        item.open()?;
        Ok(item)
    }

    fn path(&self) -> PathBuf {
        self.parent.path.join(&self.leaf)
    }

    fn open(&self) -> Result<File> {
        self.parent.check()?;
        let path = self.path();
        if path.file_name().and_then(|n| n.to_str()) != Some(self.leaf.as_str())
            || self.identity.file_key().is_none()
            || self.parent.path.canonicalize().ok().as_ref() != Some(&self.parent.path)
            || !fs::symlink_metadata(&path).is_ok_and(|m| ordinary(&m) && m.is_file())
        {
            return Err(changed());
        }
        let (_, file) = open_inside(&self.parent.path, Path::new(&self.leaf))?;
        let meta = file.metadata()?;
        if !ordinary(&meta)
            || !meta.is_file()
            || !move_file::owned_single(&file, &meta)
            || Identity::of_file(&file)? != self.identity
        {
            return Err(changed());
        }
        self.parent.check()?;
        Ok(file)
    }

    fn title(&self) -> String {
        format!(
            "{} / {}",
            label(std::ffi::OsStr::new(&self.parent.name())),
            label(std::ffi::OsStr::new(&self.leaf))
        )
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Pick {
    id: String,
    target: Target,
    keeper: Option<Target>,
    kind: Kind,
    source: String,
}
impl Pick {
    fn item(&self) -> CareItem {
        let name = if self.kind == Kind::Copy {
            self.target.title()
        } else {
            format!("Cache item {}", self.id.get(..6).unwrap_or("…"))
        };
        CareItem {
            id: self.id.clone(),
            name,
            source: self.source.clone(),
            keeper: self.keeper.as_ref().map(Target::title),
            bytes: self.target.identity.len,
            modified: self
                .target
                .identity
                .modified()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |t| t.as_millis() as u64),
        }
    }

    fn held(&self, root: &Root) -> Result<Target> {
        if !valid_id(&self.id) {
            return Err(invalid());
        }
        Ok(Target {
            parent: root.clone(),
            // A changed receipt must never turn a protected object into a discardable cache.
            leaf: match self.kind {
                Kind::Copy => format!("copy-{}", self.id),
                Kind::Leftover => format!("leftover-{}", self.id),
                _ => self.id.clone(),
            },
            identity: self.target.identity.clone(),
        })
    }
}

struct Pending {
    when: Instant,
    picks: Vec<Pick>,
}

#[derive(Serialize, Deserialize)]
struct Receipt {
    when: u64,
    picks: Vec<Pick>,
}

#[derive(Default)]
pub(crate) struct Cleanup {
    plans: Mutex<HashMap<String, Pending>>,
    change: Mutex<()>,
}

fn compare(a: &Target, b: &Target, stop: &AtomicBool) -> Result<bool> {
    if a.identity.len != b.identity.len || a.identity.same_file(&b.identity) {
        return Ok(false);
    }
    let (mut left, mut right) = (a.open()?, b.open()?);
    let mut buf = vec![0; 128 * 1024];
    let (one, two) = buf.split_at_mut(64 * 1024);
    let mut remaining = a.identity.len;
    while remaining > 0 {
        if stop.load(Relaxed) {
            return Err(FfError::Cancelled);
        }
        let n = remaining.min(one.len() as u64) as usize;
        left.read_exact(&mut one[..n])?;
        right.read_exact(&mut two[..n])?;
        if one[..n] != two[..n] {
            return Ok(false);
        }
        remaining -= n as u64;
    }
    Ok(Identity::of_file(&left)? == a.identity && Identity::of_file(&right)? == b.identity)
}

impl Cleanup {
    pub(crate) fn dismiss(&self, plan: &str) {
        self.plans.lock().unwrap_or_else(|e| e.into_inner()).remove(plan);
    }

    fn remember(&self, picks: Vec<Pick>, skipped: usize, limited: bool, sources: Vec<CareSource>) -> Result<CarePlan> {
        // Multiple discovery rules may encounter the same object. Only one can be reviewed.
        let mut identities = HashSet::new();
        let picks: Vec<_> = picks
            .into_iter()
            .filter(|pick| identities.insert(pick.target.identity.file_key()))
            .collect();
        let plan = ff_jobs::id();
        let items = picks.iter().map(Pick::item).collect();
        if !picks.is_empty() {
            let mut plans = self.plans.lock().unwrap_or_else(|e| e.into_inner());
            plans.retain(|_, p| p.when.elapsed() < LIFETIME);
            if plans.len() >= 8 {
                return Err(FfError::invalid("close a previous review first"));
            }
            plans.insert(
                plan.clone(),
                Pending {
                    when: Instant::now(),
                    picks,
                },
            );
        }
        Ok(CarePlan {
            plan,
            items,
            skipped,
            limited,
            sources,
        })
    }

    pub(crate) fn caches(&self, browser: bool, stop: &AtomicBool) -> Result<CarePlan> {
        let scan = discover(browser, stop)?;
        self.remember(scan.picks, scan.skipped, scan.limited, scan.sources)
    }

    /// Only the broker can supply the label from a verified removal review.
    pub(crate) fn leftovers(&self, label: &str, stop: &AtomicBool) -> Result<CarePlan> {
        let scan = leftovers::review(&catalog::home()?, label, stop)?;
        self.remember(scan.picks, scan.skipped, scan.limited, scan.sources)
    }

    pub(crate) fn copies(&self, broker: &Broker, paths: Vec<PathBuf>, stop: &AtomicBool) -> Result<CarePlan> {
        if paths.len() < 2 || paths.len() > MAX_COPIES {
            return Err(FfError::invalid("choose between two and 32 copies"));
        }
        let mut picks = Vec::new();
        let mut all = Vec::<Target>::new();
        let mut seen = HashSet::new();
        let mut skipped = 0;
        let mut budget = MAX_COPY_BYTES;
        let mut limited = false;
        for path in paths {
            if stop.load(Relaxed) {
                return Err(FfError::Cancelled);
            }
            let Ok(t) = Target::new(&path) else {
                skipped += 1;
                continue;
            };
            if !seen.insert(t.identity.file_key()) || !broker.care_available(&t.path()) || !move_file::user_file(&t) {
                skipped += 1;
                continue;
            }
            if t.identity.len > 128 << 20 {
                limited = true;
                skipped += 1;
                continue;
            }
            let mut keeper = None;
            for k in all.iter().filter(|k| k.identity.len == t.identity.len) {
                let Some(left) = budget.checked_sub(t.identity.len * 2) else {
                    limited = true;
                    break;
                };
                budget = left;
                if compare(k, &t, stop)? {
                    keeper = Some(k.clone());
                    break;
                }
            }
            if broker.care_reference(&t.path()) {
                all.insert(0, t);
                continue;
            }
            if let Some(k) = keeper {
                // A reference copy is never offered for a move in this plan.
                picks.push(Pick {
                    id: ff_jobs::id(),
                    target: t,
                    keeper: Some(k),
                    kind: Kind::Copy,
                    source: "Exact copy".into(),
                });
            } else {
                all.push(t);
            }
        }
        self.remember(picks, skipped + all.len(), limited, vec![])
    }

    pub(crate) fn apply(&self, broker: &Broker, plan: &str, items: Vec<String>) -> Result<CareResult> {
        let _guard = self.change.try_lock().map_err(|_| invalid())?;
        if items.is_empty() || items.len() > MAX_ITEMS || !valid_id(plan) {
            return Err(invalid());
        }
        let p = self
            .plans
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(plan)
            .ok_or_else(invalid)?;
        let picks = p
            .picks
            .into_iter()
            .filter(|p| items.contains(&p.id))
            .collect::<Vec<_>>();
        if p.when.elapsed() >= LIFETIME || picks.len() != items.len() {
            return Err(invalid());
        }
        let root = vault(broker.config(), true)?;
        let _lock = lock_vault(&root)?;
        if fs::read_dir(&root.path)?.take(MAX_BATCHES + 1).count() > MAX_BATCHES {
            reconcile_empty(&root)?;
        }
        if fs::read_dir(&root.path)?.take(MAX_BATCHES + 1).count() > MAX_BATCHES {
            return Err(FfError::invalid("restore an earlier batch before moving more files"));
        }
        // The app or another installation sharing its cache may have returned since preview.
        if let Some(app) = picks.iter().find(|p| p.kind == Kind::Leftover) {
            if !super::absent(&app.source) || p.when.elapsed() >= LIFETIME {
                return Err(changed());
            }
        }
        let batch = ff_jobs::id();
        let receipt = Receipt { when: now(), picks };
        if serde_json::to_vec_pretty(&receipt).map_err(|_| invalid())?.len() > 4 << 20 {
            return Err(invalid());
        }
        let dir = new_directory(&root.path.join(&batch))?;
        // Persist intent before the first move. Recovery checks actual objects, never retries a move.
        settings::write(&dir.path.join("receipt.json"), &receipt)?;
        read_receipt(&root, &batch)?;
        move_file::sync(&dir.path)?;
        move_file::sync(&root.path)?;
        let mut outcomes = Vec::new();
        for p in &receipt.picks {
            let result = (|| -> Result<()> {
                if p.kind == Kind::Thumbnail
                    || !broker.care_available(&p.target.path())
                    || broker.care_reference(&p.target.path())
                    || broker.care_ignored(&p.source)
                {
                    return Err(changed());
                }
                if let Some(k) = &p.keeper {
                    if !broker.care_available(&k.path()) || !compare(k, &p.target, &AtomicBool::new(false))? {
                        return Err(changed());
                    }
                } else if !catalog::eligible(p) {
                    return Err(changed());
                }
                move_file::move_one(&p.target, &p.held(&dir)?)
            })();
            let status = if result.is_ok() {
                "moved"
            } else if fs::symlink_metadata(p.held(&dir)?.path()).is_ok() {
                "unverified"
            } else {
                "skipped"
            };
            broker.shell.emit(crate::Event::CareProgress {
                item: p.id.clone(),
                status: status.into(),
            });
            outcomes.push(outcome(p, status));
        }
        tidy(&dir);
        Ok(CareResult {
            batch,
            outcomes,
            available_change: None,
            available_before: None,
            available_after: None,
        })
    }

    pub(crate) fn show_recovery(&self, broker: &Broker) -> Result<()> {
        let root = vault(broker.config(), false)?;
        root.check()?;
        broker.shell.reveal(&root.path)?;
        Ok(())
    }

    pub(crate) fn recovery(&self, config: &Path) -> Result<CareRecovery> {
        let _guard = self.change.try_lock().map_err(|_| invalid())?;
        let mut batches = vec![];
        let mut unavailable = 0;
        if matches!(config.join("system-care").try_exists(), Ok(false)) {
            return Ok(CareRecovery { batches, unavailable });
        }
        let root = vault(config, false)?;
        let _lock = lock_vault(&root)?;
        reconcile_empty(&root)?;
        for entry in fs::read_dir(&root.path)?.take(MAX_BATCHES + 2) {
            let Ok(e) = entry else {
                unavailable += 1;
                continue;
            };
            if e.file_name() == "lock" {
                continue;
            }
            let batch = e.file_name().to_string_lossy().to_string();
            let Ok((dir, receipt)) = read_receipt(&root, &batch) else {
                unavailable += 1;
                continue;
            };
            let mut items = vec![];
            for p in &receipt.picks {
                let held = p.held(&dir)?;
                if p.kind.discardable() && move_file::reconcile(&held).is_err() {
                    unavailable += 1;
                    continue;
                }
                if held.open().is_ok() {
                    items.push(p.item());
                } else if !matches!(held.path().try_exists(), Ok(false)) {
                    unavailable += 1;
                }
            }
            if !items.is_empty() {
                batches.push(CareBatch {
                    batch,
                    when: receipt.when,
                    cache: receipt.picks.iter().all(|p| p.kind.discardable()),
                    leftover: receipt.picks.iter().all(|p| p.kind == Kind::Leftover).then_some(true),
                    items,
                });
            }
        }
        batches.sort_by_key(|b| std::cmp::Reverse(b.when));
        Ok(CareRecovery { batches, unavailable })
    }

    pub(crate) fn finish(&self, broker: &Broker, batch: &str, ids: &[String], discard: bool) -> Result<CareResult> {
        let _guard = self.change.try_lock().map_err(|_| invalid())?;
        let root = vault(broker.config(), false)?;
        let _lock = lock_vault(&root)?;
        let (dir, receipt) = read_receipt(&root, batch)?;
        let before = if discard { super::free(&root.path) } else { None };
        if discard
            && receipt
                .picks
                .iter()
                .any(|p| !p.kind.discardable() || p.keeper.is_some())
        {
            return Err(invalid());
        }
        // Treat the last displayed set as an upper bound even when a missing file reappears.
        if ids.is_empty()
            || ids.len() > MAX_ITEMS
            || receipt.picks.iter().filter(|p| ids.contains(&p.id)).count() != ids.len()
        {
            return Err(invalid());
        }
        let mut outcomes = vec![];
        for p in receipt.picks.iter().filter(|p| ids.contains(&p.id)) {
            let held = p.held(&dir)?;
            if matches!(held.path().try_exists(), Ok(false)) {
                outcomes.push(outcome(p, "skipped"));
                continue;
            }
            let status = if discard {
                if p.kind != Kind::Thumbnail
                    && !broker.care_ignored(&p.source)
                    && !broker.care_reference(&p.target.path())
                    && move_file::discard(&held).is_ok()
                {
                    "discarded"
                } else {
                    "skipped"
                }
            } else if !broker.care_available(&p.target.path())
                || !catalog::local(&p.target.parent.path)
                || !(if p.kind == Kind::Copy {
                    move_file::user_file(&p.target)
                } else {
                    catalog::eligible(p)
                })
            {
                "skipped"
            } else if !matches!(fs::symlink_metadata(p.target.path()),Err(e) if e.kind()==std::io::ErrorKind::NotFound)
            {
                "conflict"
            } else if move_file::move_one(&held, &p.target).is_ok() {
                "restored"
            } else {
                "skipped"
            };
            outcomes.push(outcome(p, status));
        }
        tidy(&dir);
        let after = if discard { super::free(&root.path) } else { None };
        Ok(CareResult {
            available_before: before,
            available_after: after,
            // The account's available space may change for unrelated reasons during a discard.
            available_change: before.zip(after).map(|(a, b)| b as i64 - a as i64),
            batch: batch.into(),
            outcomes,
        })
    }
}

fn outcome(p: &Pick, status: &str) -> CareOutcome {
    CareOutcome {
        id: Some(p.id.clone()),
        name: p.item().name,
        bytes: p.target.identity.len,
        status: status.into(),
    }
}

fn new_directory(path: &Path) -> Result<Root> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(path)?;
    }
    #[cfg(not(unix))]
    fs::create_dir(path)?;
    Root::new(path)
}
fn vault(config: &Path, create: bool) -> Result<Root> {
    let path = config.join("system-care");
    if create && matches!(path.try_exists(), Ok(false)) {
        return new_directory(&path);
    }
    let meta = fs::symlink_metadata(&path)?;
    if !ordinary(&meta) || !meta.is_dir() {
        return Err(invalid());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: geteuid has no arguments or preconditions.
        if meta.mode() & 0o077 != 0 || meta.uid() != unsafe { libc::geteuid() } {
            return Err(invalid());
        }
    }
    Root::new(&path)
}
fn lock_vault(root: &Root) -> Result<File> {
    root.check()?;
    let path = root.path.join("lock");
    if fs::symlink_metadata(&path).is_ok_and(|m| !m.is_file() || !ordinary(&m)) {
        return Err(invalid());
    }
    let f = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)?;
    f.try_lock().map_err(|_| invalid())?;
    Ok(f)
}
fn read_receipt(root: &Root, batch: &str) -> Result<(Root, Receipt)> {
    if !valid_id(batch) {
        return Err(invalid());
    }
    root.check()?;
    let path = root.path.join(batch);
    let m = fs::symlink_metadata(&path)?;
    if !ordinary(&m) || !m.is_dir() {
        return Err(invalid());
    }
    let dir = Root::new(&path)?;
    if dir.path != path {
        return Err(invalid());
    }
    let mut data = vec![];
    let (_, f) = open_inside(&path, Path::new("receipt.json"))?;
    if !f.metadata()?.is_file() {
        return Err(invalid());
    }
    f.take(4 << 20).read_to_end(&mut data)?;
    let receipt: Receipt = serde_json::from_slice(&data).map_err(|_| invalid())?;
    if receipt.picks.is_empty()
        || receipt.picks.iter().map(|p| &p.id).collect::<HashSet<_>>().len() != receipt.picks.len()
        || receipt.picks.len() > MAX_ITEMS
        || receipt.picks.iter().any(|p| {
            !valid_id(&p.id)
                || !move_file::leaf_safe(&p.target.leaf)
                || p.target.identity.len > MAX_BYTES
                || (p.kind == Kind::Copy) != p.keeper.is_some()
                || !p.target.parent.path.is_absolute()
        })
    {
        return Err(invalid());
    }
    Ok((dir, receipt))
}
// A crash can leave an empty directory or a journal before the first move.
fn reconcile_empty(root: &Root) -> Result<()> {
    for e in fs::read_dir(&root.path)?.take(MAX_BATCHES + 2).flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !valid_id(&name) || !e.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        if let Ok((dir, _)) = read_receipt(root, &name) {
            tidy(&dir);
        } else if fs::read_dir(e.path()).is_ok_and(|mut it| it.next().is_none()) {
            let _ = fs::remove_dir(e.path());
        }
    }
    Ok(())
}
fn tidy(dir: &Root) {
    if dir.check().is_ok()
        && fs::read_dir(&dir.path).is_ok_and(|mut it| it.all(|e| e.is_ok_and(|f| f.file_name() == "receipt.json")))
    {
        let _ = fs::remove_file(dir.path.join("receipt.json"));
        let _ = fs::remove_dir(&dir.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recovery_lists_only_completed_moves_after_an_interruption() {
        let d = tempfile::tempdir().unwrap();
        let root = vault(d.path(), true).unwrap();
        let dir = new_directory(&root.path.join(ff_jobs::id())).unwrap();
        let make = |name: &str| {
            let path = d.path().join(name);
            fs::write(&path, b"cache entry").unwrap();
            Pick {
                id: ff_jobs::id(),
                target: Target::new(&path).unwrap(),
                keeper: None,
                kind: Kind::Thumbnail,
                source: "Thumbnails".into(),
            }
        };
        let r = Receipt {
            when: now(),
            picks: vec![make("one"), make("two")],
        };
        settings::write(&dir.path.join("receipt.json"), &r).unwrap();
        let held = r.picks[0].held(&dir).unwrap();
        move_file::move_one(&r.picks[0].target, &held).unwrap();
        let abandoned = new_directory(&root.path.join(ff_jobs::id())).unwrap();
        let journal = new_directory(&root.path.join(ff_jobs::id())).unwrap();
        settings::write(&journal.path.join("receipt.json"), &r).unwrap();
        let report = Cleanup::default().recovery(d.path()).unwrap();
        assert!(!abandoned.path.exists() && !journal.path.exists());
        assert_eq!(report.batches.len(), 1);
        assert!(report.batches[0].cache);
        assert_eq!(report.batches[0].items.len(), 1);
        assert_eq!(fs::read(d.path().join("two")).unwrap(), b"cache entry");
        move_file::discard(&held).unwrap();
        assert!(!held.path().exists());
        tidy(&dir);
        assert!(!dir.path.exists());
    }
}
