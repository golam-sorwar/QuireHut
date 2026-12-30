//! One-use plans for cache groups and verified, explicitly selected copies.
//! A storage grant is never a cleanup capability.
mod catalog;
pub(crate) use catalog::extra_sources;
mod leftovers;
mod move_file;
mod query;
mod tidy;
pub use query::{care_answer, CareQuestion};

pub(crate) use leftovers::{known_label, related};
pub(crate) fn rule_known(label: &str) -> bool {
    catalog::rules::rule_by_name(label).is_some()
}

use super::activity::{tool_activity, Processes, ToolActivity};
use super::{label, ordinary, MAX_BYTES};
use crate::{settings, Broker};
use catalog::{discover, Kind, ToolUse};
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
        atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
        Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use ts_rs::TS;

// Keep discovery, the review payload, the intent record and the vault bounded separately.
// A full cache group shares one record. Per-file identity checks still happen at the move.
const MAX_ITEMS: usize = 32_768;
const MAX_BATCHES: usize = 64;
const MAX_HELD: usize = 65_536;
const MAX_RECEIPT: usize = 8 << 20;
pub(super) const MAX_COPIES: usize = 128;
const COPY_LIMIT: u64 = 16 << 30;
/// Both sides are read, so this is 32 GiB of extra copies.
const MAX_COPY_BYTES: u64 = 64 << 30;
const COPY_LIFETIME: Duration = Duration::from_secs(300);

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
/// An open file with its lock. A program that is just being started holds a copy of every open file until
/// it runs. If we only closed ours, the lock would stay for that long, and the next step would take it for
/// the lock of somebody else. So give it back first, on every way out.
struct Locked(File);

impl Locked {
    fn exclusive(file: File) -> Option<Self> {
        file.try_lock().ok()?;
        Some(Self(file))
    }
    fn shared(file: File) -> Option<Self> {
        file.try_lock_shared().ok()?;
        Some(Self(file))
    }
}

impl std::ops::Deref for Locked {
    type Target = File;
    fn deref(&self) -> &File {
        &self.0
    }
}

impl Drop for Locked {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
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
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    waiting: Option<CacheWait>,
    name: String,
    status: String,
    count: usize,
    /// What a person can expect once these are gone, in plain words.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    returns: Option<String>,
}

#[derive(Default, Serialize, TS)]
#[ts(export)]
struct CacheWait {
    recent: u64,
    locked: u64,
}

/// A program that runs package and build tools, and much else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
pub enum CareProgram {
    Node,
    Python,
    Java,
}

impl CareProgram {
    pub(super) fn names(self) -> &'static [&'static str] {
        match self {
            Self::Node => &["node"],
            Self::Python => &[
                "python",
                "python3",
                "python3.9",
                "python3.10",
                "python3.11",
                "python3.12",
                "python3.13",
                "python3.14",
                "python3.15",
            ],
            Self::Java => &["java"],
        }
    }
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
    /// These programs are open and could be working with this cache or build folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    open: Option<Vec<CareProgram>>,
}

#[derive(Serialize, TS)]
#[ts(export)]
pub(crate) struct CareRecovery {
    batches: Vec<CareBatch>,
    unavailable: usize,
    /// Held caches that the automatic release freed since QuireHut was opened.
    released: usize,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    project: Option<bool>,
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
    /// With `ask`: the programs that the person has to look at first.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    open: Option<Vec<CareProgram>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Target {
    parent: Root,
    leaf: String,
    identity: Identity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dir: Option<Root>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bytes: Option<u64>,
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
        let item = Self {
            parent,
            leaf,
            identity,
            dir: None,
            bytes: None,
        };
        item.open()?;
        Ok(item)
    }

    fn new_dir(path: &Path, bytes: u64) -> Result<Self> {
        let item = Self::new_folder(path, bytes, &path.join("index"))?;
        item.open_block()?;
        Ok(item)
    }

    fn new_folder(path: &Path, bytes: u64, sample_file: &Path) -> Result<Self> {
        let leaf = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(invalid)?
            .to_string();
        let base = path.parent().ok_or_else(invalid)?;
        if !catalog::local(base) || !catalog::local(path) || !move_file::leaf_safe(&leaf) || bytes > MAX_BYTES {
            return Err(changed());
        }
        let parent = Root::new(base).map_err(|_| changed())?;
        let p = parent.path.join(&leaf);
        let dir = Root::new(&p).map_err(|_| changed())?;
        let identity = Identity::of(sample_file).map_err(|_| changed())?;
        let item = Self {
            parent,
            leaf,
            identity,
            dir: Some(dir),
            bytes: Some(bytes),
        };
        item.open_dir()?;
        Ok(item)
    }

    fn size(&self) -> u64 {
        self.bytes.unwrap_or(self.identity.len)
    }

    fn open_dir(&self) -> Result<()> {
        self.parent.check()?;
        let path = self.path();
        if path.file_name().and_then(|n| n.to_str()) != Some(self.leaf.as_str())
            || self.identity.file_key().is_none()
            || self.parent.path.canonicalize().ok().as_ref() != Some(&self.parent.path)
            || !fs::symlink_metadata(&path).is_ok_and(|m| ordinary(&m) && m.is_dir())
        {
            return Err(changed());
        }
        let dir = self.dir.as_ref().ok_or_else(changed)?;
        dir.check()?;
        if dir.path != path {
            return Err(changed());
        }
        self.parent.check()?;
        Ok(())
    }

    /// A browser cache folder is also known by its index file.
    fn open_block(&self) -> Result<()> {
        self.open_dir()?;
        self.identity.check(&self.path().join("index"))?;
        Ok(())
    }

    /// The same object under another name. A folder keeps its number when it moves.
    fn placed(&self, parent: &Root, leaf: String) -> Self {
        let dir = self.dir.clone().map(|mut dir| {
            dir.path = parent.path.join(&leaf);
            dir
        });
        Self {
            parent: parent.clone(),
            leaf,
            identity: self.identity.clone(),
            dir,
            bytes: self.bytes,
        }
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
        let name = if matches!(
            self.kind,
            Kind::Copy | Kind::Project | Kind::ProjectFolder | Kind::OldInstaller
        ) {
            self.target.title()
        } else if self.kind.is_folder() {
            format!("Cache folder {}", self.id.get(..6).unwrap_or("…"))
        } else {
            format!("Cache item {}", self.id.get(..6).unwrap_or("…"))
        };
        CareItem {
            id: self.id.clone(),
            name,
            source: self.source.clone(),
            keeper: self.keeper.as_ref().map(Target::title),
            bytes: self.target.size(),
            modified: self
                .target
                .identity
                .modified()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |t| t.as_millis() as u64),
            open: None,
        }
    }

    fn held(&self, root: &Root) -> Result<Target> {
        if !valid_id(&self.id) {
            return Err(invalid());
        }
        // A changed receipt must never turn a protected object into a discardable cache.
        let leaf = match self.kind {
            Kind::Copy => format!("copy-{}", self.id),
            Kind::Project | Kind::ProjectFolder => format!("project-{}", self.id),
            Kind::Leftover | Kind::LeftoverBlock => format!("leftover-{}", self.id),
            Kind::OldInstaller => format!("installer-{}", self.id),
            Kind::CacheFolder => format!("folder-{}", self.id),
            _ => self.id.clone(),
        };
        Ok(self.target.placed(root, leaf))
    }
}

struct Pending {
    when: Instant,
    picks: Vec<Pick>,
}

impl Pending {
    // A personal file choice is deliberately short-lived. Cache and leftover
    // selections keep their identities until dismissed or used. The broker
    // reconstructs their rules and checks current exclusions before each move.
    fn expired(&self) -> bool {
        self.expired_after(self.when.elapsed())
    }

    fn expired_after(&self, elapsed: Duration) -> bool {
        elapsed >= COPY_LIFETIME && self.picks.iter().any(|p| matches!(p.kind, Kind::Copy | Kind::Project))
    }
}

#[derive(Serialize, Deserialize)]
struct Receipt {
    when: u64,
    picks: Vec<Pick>,
}

/// Finder writes this file into a folder it shows.
const VIEW_NOTE: &str = ".DS_Store";

#[derive(Default)]
pub(crate) struct Cleanup {
    generation: Mutex<usize>,
    tidy: tidy::Tidy,
    plans: Mutex<HashMap<String, Pending>>,
    change: Mutex<()>,
    /// When the person said that a program installs nothing, and its processes at that time.
    idle: Mutex<HashMap<CareProgram, (Instant, Processes)>>,
    /// How many held caches the automatic release freed.
    released: AtomicUsize,
    /// Ends the comparison of large copies. What was not compared stays in place.
    stop: AtomicBool,
}

// Permission is sampled after the generation. A rapid opt-out and opt-in
// cannot revive an earlier scan, preview, or already-consumed selection.
#[derive(Clone, Copy)]
struct Permit<'a> {
    cleanup: &'a Cleanup,
    generation: usize,
}

impl Permit<'_> {
    fn check(&self) -> Result<()> {
        self.run(|| Ok(()))
    }

    // Only hold this lock while publishing a plan or performing one final
    // file operation. Never acquire the broker settings lock inside it.
    fn run<T>(&self, operation: impl FnOnce() -> Result<T>) -> Result<T> {
        let generation = self.cleanup.generation.lock().unwrap_or_else(|e| e.into_inner());
        if *generation != self.generation {
            return Err(FfError::Cancelled);
        }
        operation()
    }

    fn publish(&self, mut scan: catalog::Scan) -> Result<CarePlan> {
        for source in &mut scan.sources {
            source.returns = catalog::what_comes_back(&source.name).map(Into::into);
        }
        self.run(|| {
            self.cleanup
                .remember(scan.picks, scan.skipped, scan.limited, scan.sources)
        })
    }
}

fn protected_source(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Chromium | Kind::ChromiumBlock | Kind::Firefox | Kind::Script | Kind::Leftover | Kind::LeftoverBlock
    )
}

#[cfg(all(test, target_os = "macos"))]
pub(crate) fn take_test_trashed() -> Vec<PathBuf> {
    move_file::take_test_trashed()
}

/// Move one item of the map to the Trash. `dir` or `file` is what the person saw in the list.
pub(crate) fn trash_now(path: &Path, file: Option<&Identity>, dir: Option<&Root>) -> Result<()> {
    let item = match (file, dir) {
        (Some(identity), None) => Target::new(path).ok().filter(|t| t.identity == *identity),
        (None, Some(root)) => {
            root.check()?;
            let sample = catalog::first_file(path).ok_or_else(changed)?;
            Target::new_folder(path, 0, &sample)
                .ok()
                .filter(|t| t.path() == root.path)
        }
        _ => None,
    }
    .ok_or_else(changed)?;
    if let Some(root) = dir {
        root.check()?;
    }
    move_file::trash_in_place(&item)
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
        let mut open = HashMap::new();
        let items = picks
            .iter()
            .map(|pick| CareItem {
                open: open
                    .entry(catalog::rules::tool_source(&pick.source))
                    .or_insert_with_key(|source| catalog::open_programs(source))
                    .clone(),
                ..pick.item()
            })
            .collect();
        if !picks.is_empty() {
            let mut plans = self.plans.lock().unwrap_or_else(|e| e.into_inner());
            plans.retain(|_, p| !p.expired());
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

    /// The person looked at these open programs and says that they install or build nothing. The answer
    /// covers only the processes of this moment, and only for as long as a review lasts.
    pub(crate) fn nothing_installing(&self, programs: &[CareProgram]) -> Result<()> {
        let mut seen = match tool_activity(&[], programs) {
            ToolActivity::Closed => HashMap::new(),
            ToolActivity::Shared(seen) => seen,
            ToolActivity::Open => return Err(FfError::invalid("the open programs could not be read")),
        };
        let mut idle = self.idle.lock().unwrap_or_else(|e| e.into_inner());
        for program in programs {
            idle.insert(*program, (Instant::now(), seen.remove(program).unwrap_or_default()));
        }
        Ok(())
    }

    fn idle(&self) -> catalog::Idle {
        let idle = self.idle.lock().unwrap_or_else(|e| e.into_inner());
        idle.iter()
            .filter(|(_, (at, _))| at.elapsed() < COPY_LIFETIME)
            .map(|(program, (_, seen))| (*program, seen.clone()))
            .collect()
    }

    /// A result without a batch: nothing changed, because the person has to answer first.
    fn question<'a>(&self, picks: impl Iterator<Item = &'a Pick>) -> Option<CareResult> {
        let mut rules = catalog::Rules::for_tools(self.idle());
        let outcomes: Vec<_> = picks
            .map(|p| match rules.tool_use(p) {
                ToolUse::Ask(open) => asking(p, open),
                _ => outcome(p, "waiting"),
            })
            .collect();
        outcomes.iter().any(|o| o.status == "ask").then(|| CareResult {
            batch: String::new(),
            outcomes,
            available_change: None,
            available_before: None,
            available_after: None,
        })
    }

    fn permit(&self) -> Permit<'_> {
        Permit {
            cleanup: self,
            generation: *self.generation.lock().unwrap_or_else(|e| e.into_inner()),
        }
    }

    pub(crate) fn checked<T>(&self, read: impl FnOnce() -> Result<T>) -> Result<T> {
        let grant = self.permit();
        let data = read()?;
        grant.check()?;
        Ok(data)
    }

    pub(crate) fn revoke(&self) {
        let mut generation = self.generation.lock().unwrap_or_else(|e| e.into_inner());
        *generation = generation.wrapping_add(1);
        self.plans.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.tidy.revoke();
    }

    pub(crate) fn caches(&self, broker: &Broker, browser: bool, stop: &AtomicBool) -> Result<CarePlan> {
        let grant = self.permit();
        let scan = if broker.care_protected() {
            discover(browser, stop)?
        } else {
            catalog::restricted(browser, stop)?
        };
        grant.publish(scan)
    }

    pub(crate) fn folders(&self, broker: &Broker, stop: &AtomicBool) -> Result<CarePlan> {
        let grant = self.permit();
        let mut scan = catalog::folders(broker.care_protected(), broker.care_folders(), stop)?;
        scan.picks.retain(|pick| !broker.care_kept(&pick.target.path()));
        grant.publish(scan)
    }

    /// Only the broker can supply the label from a verified removal review.
    pub(crate) fn leftovers(&self, broker: &Broker, label: &str, stop: &AtomicBool) -> Result<CarePlan> {
        let grant = self.permit();
        if !broker.care_protected() {
            return Err(invalid());
        }
        let scan = leftovers::review(&catalog::home()?, label, stop)?;
        grant.publish(scan)
    }

    pub(crate) fn copies(&self, broker: &Broker, paths: Vec<PathBuf>, stop: &AtomicBool) -> Result<CarePlan> {
        if paths.len() < 2 || paths.len() > MAX_COPIES {
            return Err(FfError::invalid("choose between two and 128 copies"));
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
            if !seen.insert(t.identity.file_key()) || !broker.care_available(&t.path()) || !move_file::selectable(&t) {
                skipped += 1;
                continue;
            }
            if t.identity.len > COPY_LIMIT {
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
            if broker.care_kept(&t.path()) {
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

    /// The first file is the keeper explicitly chosen from a content comparison.
    /// Never pick another keeper, even if a member is missing or has since been replaced.
    pub(crate) fn with_keepers(
        &self,
        broker: &Broker,
        groups: Vec<Vec<(PathBuf, Identity)>>,
        stop: &AtomicBool,
    ) -> Result<CarePlan> {
        if groups.is_empty()
            || groups.len() > MAX_COPIES / 2
            || groups.iter().any(|g| g.len() < 2)
            || groups.iter().map(Vec::len).sum::<usize>() > MAX_COPIES
        {
            return Err(invalid());
        }
        let verified = |(path, identity): (PathBuf, Identity)| -> Result<Target> {
            if stop.load(Relaxed) {
                return Err(FfError::Cancelled);
            }
            let target = Target::new(&path)?;
            if target.identity != identity
                || target.identity.len > COPY_LIMIT
                || !broker.care_available(&target.path())
                || !move_file::selectable(&target)
            {
                return Err(changed());
            }
            Ok(target)
        };
        let mut seen = HashSet::new();
        let mut budget = MAX_COPY_BYTES;
        let mut picks = vec![];
        for paths in groups {
            let mut paths = paths.into_iter();
            let keeper = verified(paths.next().ok_or_else(invalid)?)?;
            if !seen.insert(keeper.identity.file_key()) {
                return Err(changed());
            }
            for member in paths {
                let target = verified(member)?;
                budget = budget.checked_sub(target.identity.len * 2).ok_or_else(invalid)?;
                if broker.care_kept(&target.path())
                    || !seen.insert(target.identity.file_key())
                    || !compare(&keeper, &target, stop)?
                {
                    return Err(changed());
                }
                picks.push(Pick {
                    id: ff_jobs::id(),
                    source: "Exact copy".into(),
                    kind: Kind::Copy,
                    target,
                    keeper: Some(keeper.clone()),
                });
            }
        }
        self.remember(picks, 0, false, vec![])
    }

    pub(crate) fn apply(&self, broker: &Broker, plan: &str, items: Vec<String>) -> Result<CareResult> {
        let _guard = self.change.try_lock().map_err(|_| invalid())?;
        self.stop.store(false, std::sync::atomic::Ordering::Relaxed);
        let grant = self.permit();
        if items.is_empty() || items.len() > MAX_ITEMS || !valid_id(plan) {
            return Err(invalid());
        }
        let p = self
            .plans
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(plan)
            .ok_or_else(invalid)?;
        if p.expired() {
            return Err(invalid());
        }
        let selected = checked_selection(&items, &p.picks)?;
        if let Some(question) = self.question(p.picks.iter().filter(|p| selected.contains(p.id.as_str()))) {
            // The review stays open for the answer.
            grant.run(|| {
                let mut plans = self.plans.lock().unwrap_or_else(|e| e.into_inner());
                plans.insert(plan.to_owned(), p);
                Ok(())
            })?;
            return Ok(question);
        }
        let picks = p
            .picks
            .into_iter()
            .filter(|p| selected.contains(p.id.as_str()))
            .collect::<Vec<_>>();
        if picks.iter().any(|p| protected_source(p.kind)) && !broker.care_protected() {
            return Err(invalid());
        }
        grant.check()?;
        let root = vault(broker.config(), true)?;
        let _lock = lock_vault(&root)?;
        capacity(&root, picks.len())?;
        // Another installation sharing its cache may have returned since preview.
        if picks
            .first()
            .is_some_and(|p| matches!(p.kind, Kind::Leftover | Kind::LeftoverBlock) && !super::absent(&p.source))
        {
            return Err(changed());
        }
        grant.check()?;
        let batch = ff_jobs::id();
        let receipt = Receipt { when: now(), picks };
        let dir = journal(&root, &batch, &receipt)?;
        let mut rules = catalog::Rules::for_picks(&receipt.picks, self.idle());
        let mut outcomes = Vec::with_capacity(receipt.picks.len());
        let mut touched_parents = HashSet::new();
        for p in &receipt.picks {
            let result = (|| -> Result<()> {
                if self.stopped() {
                    return Err(FfError::Cancelled);
                }
                grant.check()?;
                if p.kind == Kind::Thumbnail
                    || protected_source(p.kind) && !broker.care_protected()
                    || !broker.care_available(&p.target.path())
                    || p.kind.is_folder() && !broker.care_free(&p.target.path())
                    || broker.care_kept(&p.target.path())
                    || broker.care_ignored(&p.source)
                {
                    return Err(changed());
                }
                if let Some(k) = &p.keeper {
                    if !broker.care_available(&k.path())
                        || !move_file::selectable(k)
                        || !move_file::selectable(&p.target)
                        || !compare(k, &p.target, &self.stop)?
                        || k.open().is_err()
                    {
                        return Err(changed());
                    }
                } else if !rules.eligible(p) {
                    return Err(changed());
                }
                let _lease = if p.kind == Kind::Project {
                    Some(catalog::project_lease(p).ok_or_else(changed)?)
                } else {
                    None
                };
                grant.run(|| {
                    let dest = p.held(&dir)?;
                    if p.kind.is_folder() {
                        move_file::move_dir(&p.target, &dest)
                    } else {
                        move_file::move_one(&p.target, &dest)
                    }
                })
            })();
            let end = if result.is_ok() {
                touched_parents.insert(p.target.parent.path.as_path());
                outcome(p, "moved")
            } else if fs::symlink_metadata(p.held(&dir)?.path()).is_ok() {
                touched_parents.insert(p.target.parent.path.as_path());
                outcome(p, "unverified")
            } else {
                left_alone(&mut rules, p)
            };
            broker.shell.emit(crate::Event::CareProgress {
                item: p.id.clone(),
                status: end.status.clone(),
            });
            outcomes.push(end);
        }
        // The receipt was synced before the first move; sync each touched folder once at the end.
        if !touched_parents.is_empty() {
            let _ = move_file::sync(&dir.path);
            for parent in touched_parents {
                let _ = move_file::sync(parent);
            }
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

    fn stopped(&self) -> bool {
        self.stop.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Moves already made stay made. Everything after this is skipped.
    pub(crate) fn stop(&self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    pub(crate) fn show_recovery(&self, broker: &Broker) -> Result<()> {
        let root = vault(broker.config(), false)?;
        root.check()?;
        broker.shell.reveal(&root.path)?;
        Ok(())
    }

    /// Lists what is held. Nothing is ever deleted here.
    pub(crate) fn recovery(&self, config: &Path) -> Result<CareRecovery> {
        let _guard = self.change.try_lock().map_err(|_| invalid())?;
        let mut batches = vec![];
        let mut unavailable = 0;
        let released = self.released.load(Relaxed);
        let mut available = MAX_HELD;
        if matches!(config.join("system-care").try_exists(), Ok(false)) {
            return Ok(CareRecovery {
                batches,
                unavailable,
                released,
            });
        }
        let root = vault(config, false)?;
        let _lock = lock_vault(&root)?;
        for entry in fs::read_dir(&root.path)?.take(MAX_BATCHES + 2) {
            let Ok(e) = entry else {
                unavailable += 1;
                continue;
            };
            if e.file_name() == "lock" || e.file_name() == VIEW_NOTE {
                continue;
            }
            let batch = e.file_name().to_string_lossy().to_string();
            let Ok((dir, receipt)) = read_receipt(&root, &batch) else {
                // A crash can leave an empty folder. The next move clears it away.
                if !fs::read_dir(e.path()).is_ok_and(|mut it| it.next().is_none()) {
                    unavailable += 1;
                }
                continue;
            };
            let mut items = vec![];
            for p in &receipt.picks {
                let held = p.held(&dir)?;
                if p.kind.discardable() && move_file::reconcile(&held).is_err() {
                    unavailable += 1;
                    continue;
                }
                if p.kind.trashable() && move_file::reconcile_staged_trash(&held, &p.target.leaf).is_err() {
                    unavailable += 1;
                    continue;
                }
                if available == 0 {
                    unavailable += 1;
                } else if (p.kind.is_folder() && held.open_dir().is_ok())
                    || (!p.kind.is_folder() && held.open().is_ok())
                {
                    items.push(p.item());
                    available -= 1;
                } else if !matches!(held.path().try_exists(), Ok(false)) {
                    unavailable += 1;
                }
            }
            if !items.is_empty() {
                batches.push(CareBatch {
                    batch,
                    when: receipt.when,
                    cache: receipt.picks.iter().all(|p| p.kind.discardable()),
                    project: receipt
                        .picks
                        .iter()
                        .all(|p| matches!(p.kind, Kind::Project | Kind::ProjectFolder))
                        .then_some(true),
                    leftover: receipt
                        .picks
                        .iter()
                        .all(|p| matches!(p.kind, Kind::Leftover | Kind::LeftoverBlock))
                        .then_some(true),
                    items,
                });
            }
        }
        batches.sort_by_key(|b| std::cmp::Reverse(b.when));
        Ok(CareRecovery {
            batches,
            unavailable,
            released,
        })
    }

    pub(crate) fn discard(
        &self,
        broker: &Broker,
        batch: &str,
        ids: &[String],
        confirmation: &str,
    ) -> Result<CareResult> {
        self.finish_inner(broker, batch, ids, Some(confirmation))
    }

    pub(crate) fn finish(&self, broker: &Broker, batch: &str, ids: &[String], discard: bool) -> Result<CareResult> {
        self.finish_inner(broker, batch, ids, discard.then_some("DELETE"))
    }

    fn finish_inner(
        &self,
        broker: &Broker,
        batch: &str,
        ids: &[String],
        confirmation: Option<&str>,
    ) -> Result<CareResult> {
        let discard = confirmation.is_some();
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
        let selected = checked_selection(ids, &receipt.picks)?;
        if let Some(word) = confirmation {
            let needs_word = receipt
                .picks
                .iter()
                .filter(|p| selected.contains(p.id.as_str()))
                .any(|p| {
                    p.kind.needs_typed_delete()
                        || catalog::rules::rule_by_name(&p.source)
                            .is_some_and(|r| r.disposal == catalog::rules::Disposal::TypedDelete)
                });
            let accepted = if needs_word {
                word == "DELETE"
            } else {
                word == "CONFIRM" || word == "DELETE"
            };
            if !accepted {
                return Err(FfError::invalid("confirm removal"));
            }
        }
        if discard {
            if let Some(question) = self.question(receipt.picks.iter().filter(|p| selected.contains(p.id.as_str()))) {
                return Ok(question);
            }
        }
        let mut outcomes = Vec::with_capacity(ids.len());
        let mut rules = catalog::Rules::for_picks(&receipt.picks, self.idle());
        let mut restored_parents = HashSet::new();
        for p in receipt.picks.iter().filter(|p| selected.contains(p.id.as_str())) {
            let held = p.held(&dir)?;
            if matches!(held.path().try_exists(), Ok(false)) {
                outcomes.push(outcome(p, "skipped"));
                continue;
            }
            // Going back is always possible: it never replaces a file.
            if discard && rules.tool_use(p) != ToolUse::Free {
                outcomes.push(left_alone(&mut rules, p));
                continue;
            }
            let lease = (p.kind == Kind::Project).then(|| catalog::project_lease(p));
            if p.kind.is_block() {
                move_file::drop_view_note(&held.path());
            }
            let status = if discard {
                if p.kind != Kind::Thumbnail
                    && !broker.care_ignored(&p.source)
                    && !broker.care_reference(&p.target.path())
                    && if p.kind.is_block() {
                        move_file::discard_block_dir(&held).is_ok()
                    } else {
                        move_file::discard(&held).is_ok()
                    }
                {
                    "discarded"
                } else {
                    "skipped"
                }
            } else if !broker.care_available(&p.target.path())
                || !catalog::local(&p.target.parent.path)
                || !(if p.kind == Kind::Copy {
                    move_file::user_file(&p.target)
                } else if p.kind == Kind::Project {
                    matches!(&lease, Some(Some(_))) && catalog::project_restore(p, &held)
                } else {
                    rules.restorable(p, &held)
                })
            {
                "skipped"
            } else if !matches!(fs::symlink_metadata(p.target.path()),Err(e) if e.kind()==std::io::ErrorKind::NotFound)
            {
                "conflict"
            } else if if p.kind.is_folder() {
                move_file::move_dir(&held, &p.target).is_ok()
            } else {
                move_file::move_one(&held, &p.target).is_ok()
            } {
                restored_parents.insert(p.target.parent.path.as_path());
                "restored"
            } else {
                "skipped"
            };
            outcomes.push(outcome(p, status));
        }
        if !restored_parents.is_empty() {
            let _ = move_file::sync(&dir.path);
            for parent in restored_parents {
                let _ = move_file::sync(parent);
            }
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

    /// Move reviewed extra copies, app leftovers or project files from Recovery to the system Trash.
    /// Always re-verifies the retained original before moving a copy. Never empties Trash.
    pub(crate) fn trash(&self, broker: &Broker, batch: &str, ids: &[String]) -> Result<CareResult> {
        let _guard = self.change.try_lock().map_err(|_| invalid())?;
        self.stop.store(false, std::sync::atomic::Ordering::Relaxed);
        let root = vault(broker.config(), false)?;
        let _lock = lock_vault(&root)?;
        let (dir, receipt) = read_receipt(&root, batch)?;
        if receipt.picks.iter().any(|p| !p.kind.trashable()) {
            return Err(invalid());
        }
        let selected = checked_selection(ids, &receipt.picks)?;
        // A build folder already left its project, so no build can be working with it.
        let in_use = |p: &Pick| p.kind != Kind::ProjectFolder;
        let chosen = receipt.picks.iter().filter(|p| selected.contains(p.id.as_str()));
        if let Some(question) = self.question(chosen.filter(|p| in_use(p))) {
            return Ok(question);
        }
        let mut outcomes = Vec::with_capacity(ids.len());
        let mut rules = catalog::Rules::for_picks(&receipt.picks, self.idle());
        for p in receipt.picks.iter().filter(|p| selected.contains(p.id.as_str())) {
            let held = p.held(&dir)?;
            if matches!(held.path().try_exists(), Ok(false)) {
                outcomes.push(outcome(p, "skipped"));
                continue;
            }
            if in_use(p) && rules.tool_use(p) != ToolUse::Free {
                outcomes.push(left_alone(&mut rules, p));
                continue;
            }
            let allowed = !self.stopped()
                && !broker.care_ignored(&p.source)
                && !broker.care_reference(&p.target.path())
                && if p.kind == Kind::Copy {
                    p.keeper.as_ref().is_some_and(|k| {
                        broker.care_available(&k.path())
                            && move_file::selectable(k)
                            && compare(k, &held, &self.stop).unwrap_or(false)
                            && k.open().is_ok()
                    })
                } else {
                    true
                };
            let status = if !allowed {
                "skipped"
            } else if if p.kind.is_folder() {
                move_file::trash_dir(&held, &p.target, p.kind.is_block()).is_ok()
            } else {
                move_file::trash(&held, &p.target).is_ok()
            } {
                "trashed"
            } else if if p.kind.is_block() {
                held.open_block().is_ok()
            } else if p.kind.is_folder() {
                held.open_dir().is_ok()
            } else {
                held.open().is_ok()
            } {
                // Nothing changed here, so the system did not take it.
                "untrashed"
            } else {
                "skipped"
            };
            outcomes.push(outcome(p, status));
        }
        tidy(&dir);
        Ok(CareResult {
            available_before: None,
            available_after: None,
            available_change: None,
            batch: batch.into(),
            outcomes,
        })
    }

    /// Release expired, rebuildable cache items held in Recovery when opted in (7 or 30 days).
    /// Package downloads, thumbnails, copies, app leftovers and project files are never touched.
    /// `now_ms` must come from a clock that can be believed.
    pub(crate) fn release_expired(&self, broker: &Broker, days: u32, now_ms: u64) -> Result<usize> {
        if !matches!(days, 7 | 30) {
            return Err(invalid());
        }
        let _guard = self.change.try_lock().map_err(|_| invalid())?;
        if matches!(broker.config().join("system-care").try_exists(), Ok(false)) {
            return Ok(0);
        }
        let root = vault(broker.config(), false)?;
        let _lock = lock_vault(&root)?;
        let cutoff = now_ms.saturating_sub(u64::from(days) * 86_400_000);
        let mut released = 0;
        for entry in fs::read_dir(&root.path)?.take(MAX_BATCHES + 2) {
            let Ok(e) = entry else { continue };
            if e.file_name() == "lock" || e.file_name() == VIEW_NOTE {
                continue;
            }
            let batch = e.file_name().to_string_lossy().to_string();
            let Ok((dir, receipt)) = read_receipt(&root, &batch) else {
                continue;
            };
            // A group from the future has no known age.
            if receipt.when == 0 || receipt.when > now_ms || receipt.when > cutoff {
                continue;
            }
            // Nobody is there to ask, so an earlier answer does not count here.
            let mut rules = catalog::Rules::for_tools(catalog::Idle::new());
            for p in &receipt.picks {
                if !catalog::released_later(p)
                    || p.keeper.is_some()
                    || broker.care_ignored(&p.source)
                    || broker.care_reference(&p.target.path())
                    || rules.tool_use(p) != ToolUse::Free
                {
                    continue;
                }
                let Ok(held) = p.held(&dir) else { continue };
                if matches!(held.path().try_exists(), Ok(false)) {
                    continue;
                }
                let discarded = if p.kind.is_block() {
                    move_file::discard_block_dir(&held).is_ok()
                } else {
                    move_file::discard(&held).is_ok()
                };
                if discarded {
                    released += 1;
                }
            }
            tidy(&dir);
        }
        self.released.fetch_add(released, Relaxed);
        Ok(released)
    }
}

// Membership must be exact, even if a client supplied the same ID twice.
fn checked_selection<'a>(ids: &'a [String], picks: &[Pick]) -> Result<HashSet<&'a str>> {
    if ids.is_empty() || ids.len() > MAX_ITEMS || ids.iter().any(|id| !valid_id(id)) {
        return Err(invalid());
    }
    let selected = ids.iter().map(String::as_str).collect::<HashSet<_>>();
    if selected.len() != ids.len() || picks.iter().filter(|p| selected.contains(p.id.as_str())).count() != ids.len() {
        return Err(invalid());
    }
    Ok(selected)
}

fn capacity(root: &Root, requested: usize) -> Result<()> {
    root.check()?;
    // Only a new move clears empty records away. Looking at Recovery never does.
    reconcile_empty(root)?;
    // Count actual held objects, not old receipt entries already restored.
    // Unknown files consume the budget, but can never be silently discarded.
    let mut held = requested;
    let mut batches = 0;
    for entry in fs::read_dir(&root.path)?.take(MAX_BATCHES + 2) {
        let entry = entry?;
        if entry.file_name() == "lock" || entry.file_name() == VIEW_NOTE {
            continue;
        }
        batches += 1;
        if batches >= MAX_BATCHES {
            return Err(FfError::invalid("restore an earlier batch before moving more files"));
        }
        if !entry.file_type()?.is_dir()
            || !valid_id(&entry.file_name().to_string_lossy())
            || !catalog::local(&entry.path())
        {
            continue;
        }
        for file in fs::read_dir(entry.path())? {
            let name = file?.file_name();
            if name != "receipt.json" && name != VIEW_NOTE {
                held += 1;
            }
            if held > MAX_HELD {
                return Err(FfError::invalid("restore an earlier batch before moving more files"));
            }
        }
    }
    Ok(())
}

fn journal(root: &Root, batch: &str, receipt: &Receipt) -> Result<Root> {
    use std::io::Write;
    let data = serde_json::to_vec(receipt).map_err(|_| invalid())?;
    if data.len() > MAX_RECEIPT {
        return Err(FfError::invalid("review fewer files together"));
    }
    let dir = new_directory(&root.path.join(batch))?;
    // A full disk, truncated write or replacement must fail before the first move.
    settings::write_with(&dir.path.join("receipt.json"), |file| {
        file.write_all(&data)?;
        Ok(())
    })?;
    let (observed, saved) = read_receipt(root, batch)?;
    if observed != dir || serde_json::to_vec(&saved).map_err(|_| invalid())? != data {
        return Err(changed());
    }
    move_file::sync(&dir.path)?;
    move_file::sync(&root.path)?;
    Ok(dir)
}

/// Why an item stays where it is, when the check just before the change refused it.
fn left_alone(rules: &mut catalog::Rules, p: &Pick) -> CareOutcome {
    match rules.tool_use(p) {
        ToolUse::Free => outcome(p, "skipped"),
        ToolUse::Ask(open) => asking(p, open),
        ToolUse::Busy => outcome(p, "in-use"),
    }
}

fn asking(p: &Pick, open: Vec<CareProgram>) -> CareOutcome {
    CareOutcome {
        open: Some(open),
        ..outcome(p, "ask")
    }
}

fn outcome(p: &Pick, status: &str) -> CareOutcome {
    CareOutcome {
        open: None,
        id: Some(p.id.clone()),
        name: p.item().name,
        bytes: p.target.size(),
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
fn lock_vault(root: &Root) -> Result<Locked> {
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
    Locked::exclusive(f).ok_or_else(invalid)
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
    let note = fs::symlink_metadata(path.join("receipt.json"))?;
    if !ordinary(&note) || !note.is_file() || note.len() > MAX_RECEIPT as u64 {
        return Err(invalid());
    }
    let (_, f) = open_inside(&path, Path::new("receipt.json"))?;
    let meta = f.metadata()?;
    if !ordinary(&meta) || !meta.is_file() || !move_file::owned_single(&f, &meta) || meta.len() > MAX_RECEIPT as u64 {
        return Err(invalid());
    }
    f.take(MAX_RECEIPT as u64 + 1).read_to_end(&mut data)?;
    if data.len() > MAX_RECEIPT || data.len() as u64 != meta.len() {
        return Err(invalid());
    }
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
        && fs::read_dir(&dir.path).is_ok_and(|mut it| {
            it.all(|e| e.is_ok_and(|f| f.file_name() == "receipt.json" || f.file_name() == VIEW_NOTE))
        })
    {
        move_file::drop_view_note(&dir.path);
        let _ = fs::remove_file(dir.path.join("receipt.json"));
        let _ = fs::remove_dir(&dir.path);
    }
}

/// A second program with a copy of an open file, as one that is being started has.
#[cfg(test)]
struct Starting(std::process::Child);
#[cfg(test)]
fn starting(file: &File) -> Starting {
    use std::process::{Command, Stdio};
    let mut program = if cfg!(windows) {
        let mut wait = Command::new("ping");
        wait.args(["-n", "60", "127.0.0.1"]);
        wait
    } else {
        let mut wait = Command::new("sleep");
        wait.arg("60");
        wait
    };
    program.stdin(file.try_clone().unwrap()).stdout(Stdio::null());
    Starting(program.spawn().unwrap())
}
#[cfg(test)]
impl Starting {
    fn runs(&mut self) -> bool {
        self.0.try_wait().unwrap().is_none()
    }
}
#[cfg(test)]
impl Drop for Starting {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn revocation_blocks_late_scan_publication_and_private_probe_results() {
        let cleanup = Cleanup::default();
        let before = cleanup.permit();
        assert!(matches!(
            cleanup.checked(|| {
                cleanup.revoke();
                Ok(123)
            }),
            Err(FfError::Cancelled)
        ));
        let scan = || catalog::Scan {
            picks: vec![],
            sources: vec![],
            skipped: 0,
            limited: false,
        };
        assert!(matches!(before.publish(scan()), Err(FfError::Cancelled)));
        assert!(cleanup.permit().publish(scan()).is_ok());
        assert!(before.run(|| -> Result<()> { panic!("revoked move") }).is_err());
        for kind in [Kind::Firefox, Kind::Chromium, Kind::Script, Kind::Leftover] {
            assert!(protected_source(kind));
        }
        assert!(!protected_source(Kind::Npm));
    }

    #[test]
    fn a_lock_ends_on_every_way_out_while_another_program_is_being_started() {
        let home = tempfile::tempdir().unwrap();
        let root = vault(home.path(), true).unwrap();
        for way in ["finished", "error", "cancelled", "panic"] {
            let mut other = None;
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<()> {
                let lock = lock_vault(&root)?;
                other = Some(starting(&lock));
                assert!(lock_vault(&root).is_err(), "the work under it still goes on");
                match way {
                    "finished" => Ok(()),
                    "error" => Err(changed()),
                    "cancelled" => Err(FfError::Cancelled),
                    _ => panic!("a made-up fault"),
                }
            }));
            assert_eq!(matches!(result, Ok(Ok(()))), way == "finished");
            assert!(other.as_mut().unwrap().runs());
            assert!(lock_vault(&root).is_ok(), "{way}");
        }
    }

    #[test]
    fn thousands_of_selected_objects_share_one_restartable_record() {
        let home = tempfile::tempdir().unwrap();
        let base = home.path().canonicalize().unwrap();
        let cache = base.join("cache");
        fs::create_dir(&cache).unwrap();
        for n in 0_u32..2048 {
            let mut item = File::create_new(cache.join(format!("{n:016x}_0"))).unwrap();
            std::io::Write::write_all(&mut item, &n.to_le_bytes()).unwrap();
            item.set_modified(UNIX_EPOCH + Duration::from_secs(100_000)).unwrap();
        }
        let scan = catalog::scan(
            vec![catalog::Source {
                home: base.clone(),
                dir: cache,
                kind: Kind::Chromium,
                label: "Example".into(),
                locks: vec![],
            }],
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(!scan.limited);
        assert_eq!(scan.sources[0].count, 2048);
        let receipt = Receipt {
            when: now(),
            picks: scan.picks,
        };
        let ids = receipt.picks.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
        assert_eq!(checked_selection(&ids, &receipt.picks).unwrap().len(), 2048);
        assert!(checked_selection(&[ids[0].clone(), ids[0].clone()], &receipt.picks).is_err());
        assert!(checked_selection(&[ids[0].clone(), ff_jobs::id()], &receipt.picks).is_err());

        let root = vault(&base, true).unwrap();
        let batch = ff_jobs::id();
        let dir = journal(&root, &batch, &receipt).unwrap();
        let (original, changed, last) = (&receipt.picks[0], &receipt.picks[1], &receipt.picks[2047]);
        let before = fs::read(original.target.path()).unwrap();
        fs::write(changed.target.path(), b"replacement").unwrap();
        assert!(move_file::move_one(&changed.target, &changed.held(&dir).unwrap()).is_err());
        for p in [original, last] {
            move_file::move_one(&p.target, &p.held(&dir).unwrap()).unwrap();
        }
        assert!(capacity(&root, MAX_HELD - 1).is_err());
        let report = Cleanup::default().recovery(&base).unwrap();
        assert_eq!(report.unavailable, 0);
        assert_eq!(report.batches.len(), 1);
        assert_eq!(report.batches[0].items.len(), 2);
        let (saved_dir, saved) = read_receipt(&root, &batch).unwrap();
        let first = &saved.picks[0];
        move_file::move_one(&first.held(&saved_dir).unwrap(), &first.target).unwrap();
        assert_eq!(fs::read(first.target.path()).unwrap(), before);
        assert_eq!(fs::read(changed.target.path()).unwrap(), b"replacement");
        assert!(capacity(&root, MAX_HELD - 1).is_ok());
        let report = Cleanup::default().recovery(&base).unwrap();
        assert_eq!(report.batches[0].items.len(), 1);
        assert_eq!(report.batches[0].items[0].id, last.id);
    }

    #[test]
    fn an_old_cache_snapshot_still_requires_an_unchanged_file_and_copy_consent_expires() {
        let home = tempfile::tempdir().unwrap();
        let base = home.path().canonicalize().unwrap();
        let path = base.join("example.txt");
        fs::write(&path, b"sample").unwrap();
        let target = Target::new(&path).unwrap();
        let mut pending = Pending {
            when: Instant::now(),
            picks: vec![Pick {
                target,
                id: ff_jobs::id(),
                keeper: None,
                kind: Kind::Npm,
                source: "npm downloads".into(),
            }],
        };
        assert!(!pending.expired_after(COPY_LIFETIME));
        fs::write(&path, b"something different").unwrap();
        assert!(pending.picks[0].target.open().is_err());
        pending.picks[0].kind = Kind::Copy;
        assert!(pending.expired_after(COPY_LIFETIME));
    }

    #[test]
    fn project_sources_and_backups_cannot_be_chosen_as_redundant_personal_files() {
        let home = tempfile::Builder::new().prefix("sample-").tempdir().unwrap();
        let base = home.path().canonicalize().unwrap();
        let file = base.join("guide.md");
        fs::write(&file, b"example").unwrap();
        let target = Target::new(&file).unwrap();
        assert!(move_file::selectable(&target));
        for name in ["Backups", "OneDrive - Work", "Nextcloud"] {
            let dir = base.join(name);
            fs::create_dir(&dir).unwrap();
            let copy = dir.join("other.md");
            fs::write(&copy, b"example").unwrap();
            assert!(!move_file::selectable(&Target::new(&copy).unwrap()));
        }
        let source = base.join("main.ts");
        fs::write(&source, b"example").unwrap();
        assert!(!move_file::selectable(&Target::new(&source).unwrap()));
        fs::write(base.join("package.json"), b"{}").unwrap();
        assert!(!move_file::selectable(&target));
    }

    #[test]
    fn recovery_refuses_a_truncated_or_oversized_record_without_touching_a_held_item() {
        let home = tempfile::tempdir().unwrap();
        let root = vault(home.path(), true).unwrap();
        let batch = ff_jobs::id();
        let dir = new_directory(&root.path.join(&batch)).unwrap();
        let held = dir.path.join(ff_jobs::id());
        fs::write(&held, b"keep").unwrap();
        let note = dir.path.join("receipt.json");
        fs::write(&note, br#"{"when":42,"picks":["#).unwrap();
        assert!(read_receipt(&root, &batch).is_err());
        File::options()
            .write(true)
            .open(note)
            .unwrap()
            .set_len(MAX_RECEIPT as u64 + 1)
            .unwrap();
        let report = Cleanup::default().recovery(home.path()).unwrap();
        assert_eq!(report.unavailable, 1);
        assert_eq!(fs::read(held).unwrap(), b"keep");
    }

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
        assert_eq!((report.batches.len(), report.unavailable), (1, 0));
        // Looking changes nothing. The next move clears the empty records away.
        assert!(abandoned.path.exists() && journal.path.exists());
        capacity(&root, 1).unwrap();
        assert!(!abandoned.path.exists() && !journal.path.exists());
        assert!(report.batches[0].cache);
        assert_eq!(report.batches[0].items.len(), 1);
        assert_eq!(fs::read(d.path().join("two")).unwrap(), b"cache entry");
        move_file::discard(&held).unwrap();
        assert!(!held.path().exists());
        tidy(&dir);
        assert!(!dir.path.exists());
    }

    struct QuietShell;
    impl crate::Shell for QuietShell {
        fn pick_files(&self, _: bool, _: &[&str]) -> Vec<PathBuf> {
            vec![]
        }
        fn pick_folder(&self) -> Option<PathBuf> {
            None
        }
        fn pick_save(&self, _: &str) -> Option<PathBuf> {
            None
        }
        fn open(&self, _: &Path) -> std::io::Result<()> {
            Ok(())
        }
        fn reveal(&self, _: &Path) -> std::io::Result<()> {
            Ok(())
        }
        fn open_website(&self) -> std::io::Result<()> {
            Ok(())
        }
        fn clipboard_image(&self) -> Option<(u32, u32, Vec<u8>)> {
            None
        }
        fn emit(&self, _: crate::Event) {}
    }

    #[test]
    fn a_stopped_comparison_keeps_the_copy() {
        let d = tempfile::Builder::new().prefix("care-stop-").tempdir().unwrap();
        let base = d.path().canonicalize().unwrap();
        let cleanup = Cleanup::default();
        let make = |name: &str| {
            fs::write(base.join(name), b"the same words").unwrap();
            Target::new(&base.join(name)).unwrap()
        };
        let (keep, extra) = (make("keep.pdf"), make("extra.pdf"));
        assert!(compare(&keep, &extra, &cleanup.stop).unwrap());
        cleanup.stop();
        assert!(cleanup.stopped() && !compare(&keep, &extra, &cleanup.stop).unwrap_or(false));
    }

    #[test]
    fn reviewed_copies_leftovers_and_project_files_move_to_trash_while_keeping_a_verified_original() {
        use std::sync::Arc;
        let d = tempfile::Builder::new().prefix("care-trash-").tempdir().unwrap();
        let base = d.path().canonicalize().unwrap();
        #[cfg(target_os = "linux")]
        move_file::set_test_trash_root(Some(base.join("test-trash")));
        struct CleanupGuard;
        impl Drop for CleanupGuard {
            fn drop(&mut self) {
                #[cfg(target_os = "linux")]
                move_file::set_test_trash_root(None);
                for path in move_file::take_test_trashed() {
                    let _ = fs::remove_file(path);
                }
            }
        }
        let _cleanup = CleanupGuard;
        let broker = Broker::new(
            Arc::new(QuietShell),
            crate::Places {
                worker: base.join("unused"),
                config: base.join("config"),
                cache: base.join("cache"),
                version: "test".into(),
            },
        )
        .unwrap();
        let root = vault(broker.config(), true).unwrap();

        let original_ok = base.join("keep-ok.pdf");
        let copy_ok = base.join("extra-ok.pdf");
        fs::write(&original_ok, b"verified pdf bytes").unwrap();
        fs::write(&copy_ok, b"verified pdf bytes").unwrap();

        let original_changed = base.join("keep-changed.pdf");
        let copy_changed = base.join("extra-changed.pdf");
        fs::write(&original_changed, b"before edit").unwrap();
        fs::write(&copy_changed, b"before edit").unwrap();

        let leftover_path = base.join("0011223344556677_0");
        fs::write(&leftover_path, b"old leftover cache").unwrap();
        let project_path = base.join("dep-graph.bin");
        fs::write(&project_path, b"RSIC compiler header").unwrap();
        let cache_path = base.join("npm-download.tgz");
        fs::write(&cache_path, b"package bytes").unwrap();

        let stage = |picks: Vec<Pick>| -> (String, Vec<String>) {
            let batch = ff_jobs::id();
            let receipt = Receipt { when: now(), picks };
            let dir = journal(&root, &batch, &receipt).unwrap();
            let mut ids = Vec::new();
            for p in &receipt.picks {
                let held = p.held(&dir).unwrap();
                move_file::move_one(&p.target, &held).unwrap();
                ids.push(p.id.clone());
            }
            (batch, ids)
        };

        let (copy_batch, copy_ids) = stage(vec![
            Pick {
                id: ff_jobs::id(),
                target: Target::new(&copy_ok).unwrap(),
                keeper: Some(Target::new(&original_ok).unwrap()),
                kind: Kind::Copy,
                source: "Exact copy".into(),
            },
            Pick {
                id: ff_jobs::id(),
                target: Target::new(&copy_changed).unwrap(),
                keeper: Some(Target::new(&original_changed).unwrap()),
                kind: Kind::Copy,
                source: "Exact copy".into(),
            },
        ]);
        let (leftover_batch, leftover_ids) = stage(vec![Pick {
            id: ff_jobs::id(),
            target: Target::new(&leftover_path).unwrap(),
            keeper: None,
            kind: Kind::Leftover,
            source: "Discord".into(),
        }]);
        let (project_batch, project_ids) = stage(vec![Pick {
            id: ff_jobs::id(),
            target: Target::new(&project_path).unwrap(),
            keeper: None,
            kind: Kind::Project,
            source: "Rust · incremental builds".into(),
        }]);
        let (cache_batch, cache_ids) = stage(vec![Pick {
            id: ff_jobs::id(),
            target: Target::new(&cache_path).unwrap(),
            keeper: None,
            kind: Kind::Npm,
            source: "npm downloads".into(),
        }]);

        // Permanent deletion stays refused for copies, leftovers and project files.
        for (batch, ids) in [
            (&copy_batch, &copy_ids),
            (&leftover_batch, &leftover_ids),
            (&project_batch, &project_ids),
        ] {
            let discard: crate::Command = serde_json::from_value(serde_json::json!({
                "do": "careDiscardCache",
                "batch": batch,
                "items": ids,
                "confirmation": "DELETE",
            }))
            .unwrap();
            assert!(broker.run(discard).is_err());
        }

        // Modify the second keeper before trashing: its extra copy must stay in Recovery.
        fs::write(&original_changed, b"edited text").unwrap();

        let trash_cmd = |batch: &str, items: &[String]| -> Result<serde_json::Value> {
            let cmd: crate::Command = serde_json::from_value(serde_json::json!({
                "do": "careTrashItems",
                "batch": batch,
                "items": items,
            }))
            .map_err(|_| invalid())?;
            match broker.run(cmd)? {
                crate::Reply::Json(v) => Ok(v),
                _ => Err(invalid()),
            }
        };

        let copy_res = trash_cmd(&copy_batch, &copy_ids).unwrap();
        assert_eq!(copy_res["outcomes"][0]["status"], "trashed");
        assert_eq!(copy_res["outcomes"][1]["status"], "skipped");
        assert_eq!(fs::read(&original_ok).unwrap(), b"verified pdf bytes");
        assert_eq!(fs::read(&original_changed).unwrap(), b"edited text");

        let left_res = trash_cmd(&leftover_batch, &leftover_ids).unwrap();
        assert_eq!(left_res["outcomes"][0]["status"], "trashed");

        let proj_res = trash_cmd(&project_batch, &project_ids).unwrap();
        assert_eq!(proj_res["outcomes"][0]["status"], "trashed");

        // Caches must not be trashed through the Trash command.
        assert!(trash_cmd(&cache_batch, &cache_ids).is_err());

        // Recovery still holds only the skipped copy (whose keeper changed) and the untouched cache.
        let held = Cleanup::default().recovery(broker.config()).unwrap();
        assert_eq!(held.batches.len(), 2);
        let remaining_copy = held.batches.iter().find(|b| b.batch == copy_batch).unwrap();
        assert_eq!(remaining_copy.items.len(), 1);
        assert_eq!(remaining_copy.items[0].id, copy_ids[1]);
    }

    #[test]
    fn compiled_scripts_and_browser_caches_accept_button_confirm_while_package_downloads_require_typed_delete() {
        use std::sync::Arc;
        let d = tempfile::Builder::new().prefix("care-confirm-").tempdir().unwrap();
        let base = d.path().canonicalize().unwrap();
        let broker = Broker::new(
            Arc::new(QuietShell),
            crate::Places {
                worker: base.join("unused"),
                config: base.join("config"),
                cache: base.join("cache"),
                version: "test".into(),
            },
        )
        .unwrap();
        let root = vault(broker.config(), true).unwrap();

        let make_pick = |name: &str, kind: Kind, source: &str| {
            let p = base.join(name);
            fs::write(&p, b"synthetic cache payload").unwrap();
            Pick {
                id: ff_jobs::id(),
                target: Target::new(&p).unwrap(),
                keeper: None,
                kind,
                source: source.into(),
            }
        };
        let stage = |picks: Vec<Pick>| -> (String, Vec<String>) {
            let batch = ff_jobs::id();
            let receipt = Receipt { when: now(), picks };
            let dir = journal(&root, &batch, &receipt).unwrap();
            let mut ids = Vec::new();
            for p in &receipt.picks {
                move_file::move_one(&p.target, &p.held(&dir).unwrap()).unwrap();
                ids.push(p.id.clone());
            }
            (batch, ids)
        };
        let discard = |batch: &str, items: &[String], word: &str| -> Result<serde_json::Value> {
            let cmd: crate::Command = serde_json::from_value(serde_json::json!({
                "do": "careDiscardCache",
                "batch": batch,
                "items": items,
                "confirmation": word,
            }))
            .unwrap();
            match broker.run(cmd)? {
                crate::Reply::Json(v) => Ok(v),
                _ => Err(invalid()),
            }
        };

        let (script_batch, script_ids) = stage(vec![make_pick(
            "0123456789abcdef_0",
            Kind::Script,
            "VS Code · compiled scripts",
        )]);
        let (browser_batch, browser_ids) = stage(vec![make_pick(
            "fedcba9876543210_0",
            Kind::Chromium,
            "Chrome · Default",
        )]);
        let (mixed_batch, mixed_ids) = stage(vec![
            make_pick("1111111111111111_0", Kind::Script, "VS Code · compiled scripts"),
            make_pick("pkg.tgz", Kind::Npm, "npm downloads"),
        ]);

        // Empty or wrong case must always fail.
        assert!(discard(&script_batch, &script_ids, "").is_err());
        assert!(discard(&script_batch, &script_ids, "confirm").is_err());
        assert!(discard(&script_batch, &script_ids, "delete").is_err());

        // Rebuildable compiled scripts and browser page caches accept button confirmation ("CONFIRM").
        let s_res = discard(&script_batch, &script_ids, "CONFIRM").unwrap();
        assert_eq!(s_res["outcomes"][0]["status"], "discarded");
        let b_res = discard(&browser_batch, &browser_ids, "CONFIRM").unwrap();
        assert_eq!(b_res["outcomes"][0]["status"], "discarded");

        // Any batch selecting a package download refuses "CONFIRM" and still requires "DELETE".
        assert!(discard(&mixed_batch, &mixed_ids, "CONFIRM").is_err());
        assert!(discard(&mixed_batch, &[mixed_ids[1].clone()], "CONFIRM").is_err());
        use super::super::activity::set_test_programs;
        set_test_programs(&["npm"]);
        let busy = discard(&mixed_batch, &mixed_ids[1..], "DELETE").unwrap();
        assert_eq!(busy["outcomes"][0]["status"], "in-use");
        // Node alone is a question. Nothing of the batch changes before the answer.
        set_test_programs(&["node"]);
        let question = discard(&mixed_batch, &mixed_ids, "DELETE").unwrap();
        assert_eq!(question["batch"], "");
        assert_eq!(question["outcomes"][0]["status"], "waiting");
        assert_eq!(question["outcomes"][1]["status"], "ask");
        assert_eq!(question["outcomes"][1]["open"], serde_json::json!(["Node"]));
        let programs = vec![CareProgram::Node];
        broker.run(crate::Command::CareNothingInstalling { programs }).unwrap();
        let m_res = discard(&mixed_batch, &mixed_ids, "DELETE").unwrap();
        assert_eq!(m_res["outcomes"][0]["status"], "discarded");
        assert_eq!(m_res["outcomes"][1]["status"], "discarded");
    }

    #[test]
    fn the_automatic_release_waits_for_an_open_shared_program_even_after_an_answer() {
        use super::super::activity::set_test_programs;
        let d = tempfile::Builder::new().prefix("care-release-java-").tempdir().unwrap();
        let base = d.path().canonicalize().unwrap();
        let broker = Broker::new(
            std::sync::Arc::new(QuietShell),
            crate::Places {
                worker: base.join("unused"),
                config: base.join("config"),
                cache: base.join("cache"),
                version: "test".into(),
            },
        )
        .unwrap();
        let root = vault(broker.config(), true).unwrap();
        let file = base.join("0123456789abcdef0123456789abcdef");
        fs::write(&file, b"made up").unwrap();
        let receipt = Receipt {
            when: now().saturating_sub(10 * 86_400_000),
            picks: vec![Pick {
                id: ff_jobs::id(),
                target: Target::new(&file).unwrap(),
                keeper: None,
                kind: Kind::SafeCache,
                source: "Gradle build cache".into(),
            }],
        };
        let dir = journal(&root, &ff_jobs::id(), &receipt).unwrap();
        let held = receipt.picks[0].held(&dir).unwrap();
        move_file::move_one(&receipt.picks[0].target, &held).unwrap();

        let cleanup = Cleanup::default();
        set_test_programs(&["java"]);
        cleanup.nothing_installing(&[CareProgram::Java]).unwrap();
        assert_eq!(cleanup.release_expired(&broker, 7, now()).unwrap(), 0);
        assert!(held.path().exists());
        set_test_programs(&[]);
        assert_eq!(cleanup.release_expired(&broker, 7, now()).unwrap(), 1);
        assert!(!held.path().exists());
    }

    #[test]
    fn a_build_folder_needs_an_answer_while_node_is_open_and_stays_while_a_build_tool_runs() {
        use super::super::activity::set_test_programs;
        let d = tempfile::Builder::new().prefix("care-build-").tempdir().unwrap();
        let base = d.path().canonicalize().unwrap();
        let broker = Broker::new(
            std::sync::Arc::new(QuietShell),
            crate::Places {
                worker: base.join("unused"),
                config: base.join("config"),
                cache: base.join("cache"),
                version: "test".into(),
            },
        )
        .unwrap();
        let project = base.join("home/Projects/demo");
        let put = |name: &str, data: &[u8]| {
            let path = project.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, data).unwrap();
            let file = File::options().write(true).open(&path).unwrap();
            file.set_modified(UNIX_EPOCH + Duration::from_secs(100_000)).unwrap();
        };
        put("package.json", b"{}");
        put(".gitignore", b"dist/\n");
        put(".git/config", b"[core]\n");
        put(".git/index", &[b"DIRC\0\0\0\x02\0\0\0\0".as_slice(), &[0; 20]].concat());
        put("dist/app.js", b"made up");
        let dist = project.join("dist");

        let find = || catalog::rules::discover_project_build_dirs(&base.join("home"), &AtomicBool::new(false));
        let review = |cleanup: &Cleanup| {
            let plan = cleanup.remember(find().0, 0, false, vec![]).unwrap();
            (plan.plan, plan.items[0].id.clone(), plan.items[0].open.clone())
        };
        let node = Some(vec![CareProgram::Node]);
        let cleanup = Cleanup::default();
        let apply = |plan: &str, id: &str| cleanup.apply(&broker, plan, vec![id.to_owned()]).unwrap();

        // A build tool that runs keeps the folder out of the review.
        set_test_programs(&["cargo"]);
        assert_eq!((find().0.len(), find().1.status.as_str()), (0, "In use or locked"));

        // Without an answer the folder is found, and stays.
        set_test_programs(&["node"]);
        let (plan, id, open) = review(&cleanup);
        assert_eq!(open, node);
        let asked = apply(&plan, &id);
        assert!(asked.batch.is_empty() && dist.exists());
        assert_eq!(
            (asked.outcomes[0].status.as_str(), &asked.outcomes[0].open),
            ("ask", &node)
        );

        // The answer covers neither another process nor another program.
        cleanup.nothing_installing(&[CareProgram::Node]).unwrap();
        set_test_programs(&["node", "node", "java"]);
        let asked = apply(&plan, &id);
        assert_eq!(asked.outcomes[0].open, Some(vec![CareProgram::Node, CareProgram::Java]));
        assert!(dist.exists());

        // A build tool that starts later still blocks, whatever was answered.
        cleanup
            .nothing_installing(&[CareProgram::Node, CareProgram::Java])
            .unwrap();
        set_test_programs(&["node", "cargo"]);
        assert_eq!(apply(&plan, &id).outcomes[0].status, "in-use");
        assert!(dist.exists());

        set_test_programs(&["node"]);
        let (plan, id, _) = review(&cleanup);
        let moved = apply(&plan, &id);
        assert_eq!(moved.outcomes[0].status, "moved");
        assert!(!dist.exists() && project.join("package.json").exists());

        // It left the project already, so an open program is no reason to keep it out of the Trash.
        // Another folder in its place is refused, so this test ends before the real Trash and after the
        // check for programs.
        set_test_programs(&["cargo"]);
        let batch = vault(broker.config(), false).unwrap().path.join(&moved.batch);
        let held = batch.join(format!("project-{id}"));
        fs::rename(&held, base.join("aside")).unwrap();
        fs::create_dir(&held).unwrap();
        assert_eq!(
            cleanup.trash(&broker, &moved.batch, &[id]).unwrap().outcomes[0].status,
            "skipped"
        );
    }

    #[test]
    fn a_folder_stays_while_a_file_inside_is_open_or_a_reference() {
        let d = tempfile::Builder::new().prefix("care-open-inside-").tempdir().unwrap();
        let base = d.path().canonicalize().unwrap();
        let broker = Broker::new(
            std::sync::Arc::new(QuietShell),
            crate::Places {
                worker: base.join("unused"),
                config: base.join("config"),
                cache: base.join("cache"),
                version: "test".into(),
            },
        )
        .unwrap();
        let (open, reference, other) = (base.join("build"), base.join("dist"), base.join("target"));
        for dir in [&open, &reference, &other] {
            fs::create_dir_all(dir.join("inner")).unwrap();
            fs::write(dir.join("inner/report.pdf"), b"%PDF-1.4 made up").unwrap();
        }
        assert!(broker.care_free(&open) && broker.care_free(&reference));
        broker.opened(vec![open.join("inner/report.pdf")]);
        let reviews = crate::system_care::Reviews::default();
        let grant = reviews.grant(reference.join("inner")).unwrap().grant;
        reviews.reference(&grant, true).unwrap();
        assert!(!broker.care_free(&open), "a document inside is open");
        assert!(reviews.references_inside(&reference) && !reviews.references_inside(&other));
        assert!(broker.care_free(&other));
    }

    #[test]
    fn only_the_background_frees_expired_rebuildable_caches_and_opening_recovery_never_does() {
        use std::sync::Arc;
        let d = tempfile::Builder::new().prefix("care-autorelease-").tempdir().unwrap();
        let base = d.path().canonicalize().unwrap();
        let broker = Broker::new(
            Arc::new(QuietShell),
            crate::Places {
                worker: base.join("unused"),
                config: base.join("config"),
                cache: base.join("cache"),
                version: "test".into(),
            },
        )
        .unwrap();
        let root = vault(broker.config(), true).unwrap();

        let current_ms = now();
        let old_ms = current_ms.saturating_sub(10 * 86_400_000);
        let fresh_ms = current_ms.saturating_sub(2 * 86_400_000);

        let keep_orig = base.join("orig.pdf");
        fs::write(&keep_orig, b"important").unwrap();

        let stage = |name: &str, kind: Kind, source: &str, when: u64, keeper: Option<Target>| {
            let p = base.join(name);
            fs::write(&p, b"important").unwrap();
            let pick = Pick {
                id: ff_jobs::id(),
                target: Target::new(&p).unwrap(),
                keeper,
                kind,
                source: source.into(),
            };
            let batch = ff_jobs::id();
            let receipt = Receipt {
                when,
                picks: vec![pick],
            };
            let dir = journal(&root, &batch, &receipt).unwrap();
            move_file::move_one(&receipt.picks[0].target, &receipt.picks[0].held(&dir).unwrap()).unwrap();
            batch
        };

        let old_script = stage("s1", Kind::Script, "VS Code · compiled scripts", old_ms, None);
        let old_browser = stage("b1", Kind::Chromium, "Chrome · Default", old_ms, None);
        let fresh_script = stage("s2", Kind::Script, "VS Code · compiled scripts", fresh_ms, None);
        let old_npm = stage("n1", Kind::Npm, "npm downloads", old_ms, None);
        let old_copy = stage(
            "c1.pdf",
            Kind::Copy,
            "Exact copy",
            old_ms,
            Some(Target::new(&keep_orig).unwrap()),
        );
        let old_leftover = stage("l1", Kind::Leftover, "Discord", old_ms, None);
        let old_project = stage("p1", Kind::Project, "Rust · incremental builds", old_ms, None);

        let ahead = stage(
            "s3",
            Kind::Script,
            "VS Code · compiled scripts",
            current_ms + 86_400_000,
            None,
        );
        let listed = || {
            let reply = broker.run(crate::Command::CareRecovery).unwrap();
            let crate::Reply::Json(val) = reply else { panic!("json") };
            val
        };
        assert_eq!(listed()["batches"].as_array().unwrap().len(), 8);

        // Off by default: the background releases nothing.
        assert_eq!(broker.care_monitor().settings.weekly, None);
        broker.release_held_caches(current_ms);
        assert_eq!(listed()["batches"].as_array().unwrap().len(), 8);

        // Invalid day choices are rejected; 7 and 30 are accepted.
        let bad = crate::Settings {
            care_auto_release_days: Some(14),
            ..Default::default()
        };
        assert!(bad.check().is_err());

        // Turn on 7-day automatic release via settings.
        let on = crate::Settings {
            care_auto_release_days: Some(7),
            ..Default::default()
        };
        assert!(on.check().is_ok());
        broker
            .run(crate::Command::SetSettings {
                settings: Box::new(on),
                review: None,
            })
            .unwrap();

        // Opening Recovery shows expired caches and leaves them.
        for _ in 0..2 {
            let val = listed();
            assert_eq!(val["batches"].as_array().unwrap().len(), 8);
            assert_eq!(val["released"], 0);
        }

        // A clock that jumps ahead makes everything look expired. Nothing goes until it ran evenly again.
        let (mut clock, minute) = (super::super::release::EvenClock::default(), 60_000);
        clock.release(&broker, current_ms - 400 * 86_400_000, 0);
        clock.release(&broker, current_ms, 20 * minute);
        clock.release(&broker, current_ms + 10 * minute, 30 * minute);
        assert_eq!(listed()["batches"].as_array().unwrap().len(), 8);

        // The weekly check is off, and the background releases all the same.
        clock.release(&broker, current_ms + 15 * minute, 35 * minute);
        let val = listed();
        let remaining: Vec<&str> = val["batches"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["batch"].as_str().unwrap())
            .collect();
        assert!(!remaining.contains(&old_script.as_str()));
        assert!(!remaining.contains(&old_browser.as_str()));
        assert_eq!(val["released"], 2, "the person is told what was released");
        for kept in [&fresh_script, &old_npm, &old_copy, &old_leftover, &old_project, &ahead] {
            assert!(remaining.contains(&kept.as_str()), "must keep {kept}");
        }
    }

    #[test]
    fn moving_a_batch_syncs_once_per_directory_and_recovers_if_stopped_before_final_sync() {
        let d = tempfile::Builder::new().prefix("care-fast-move-").tempdir().unwrap();
        let base = d.path().canonicalize().unwrap();
        let src = base.join("cache");
        fs::create_dir(&src).unwrap();
        let mut picks = Vec::with_capacity(64);
        for n in 0_u32..64 {
            let path = src.join(format!("{n:016x}_0"));
            fs::write(&path, format!("item-{n}")).unwrap();
            picks.push(Pick {
                id: ff_jobs::id(),
                target: Target::new(&path).unwrap(),
                keeper: None,
                kind: Kind::Chromium,
                source: "Chrome · Default".into(),
            });
        }
        let root = vault(&base, true).unwrap();
        let batch = ff_jobs::id();
        let receipt = Receipt { when: now(), picks };
        let dir = journal(&root, &batch, &receipt).unwrap();

        let before = move_file::dir_sync_count();
        // Simulate stopping halfway through the batch before the final directory sync.
        for p in &receipt.picks[..32] {
            move_file::move_one(&p.target, &p.held(&dir).unwrap()).unwrap();
        }
        let after_half = move_file::dir_sync_count();
        // Recovery still sees the 32 completed moves after a crash before the final sync.
        let report = Cleanup::default().recovery(&base).unwrap();
        assert_eq!(report.unavailable, 0);
        assert_eq!(report.batches.len(), 1);
        assert_eq!(report.batches[0].items.len(), 32);
        // Unmoved files remain untouched at their original paths.
        assert_eq!(fs::read(receipt.picks[32].target.path()).unwrap(), b"item-32");
        // Finish the remaining moves and sync each directory once at the end.
        for p in &receipt.picks[32..] {
            move_file::move_one(&p.target, &p.held(&dir).unwrap()).unwrap();
        }
        move_file::sync(&dir.path).unwrap();
        move_file::sync(&src).unwrap();
        let total_syncs = move_file::dir_sync_count() - before;
        assert!(
            after_half == before && total_syncs == 2,
            "expected no per-file syncs; got {total_syncs} syncs for 64 moves"
        );
        // Restore one item from the batch and verify identical bytes.
        let first = &receipt.picks[0];
        move_file::move_one(&first.held(&dir).unwrap(), &first.target).unwrap();
        assert_eq!(fs::read(first.target.path()).unwrap(), b"item-0");
    }

    #[test]
    fn a_real_batch_of_moves_syncs_each_folder_once_and_not_once_for_each_file() {
        use std::sync::Arc;
        let d = tempfile::Builder::new().prefix("care-batch-sync-").tempdir().unwrap();
        let base = d.path().canonicalize().unwrap();
        let broker = Broker::new(
            Arc::new(QuietShell),
            crate::Places {
                worker: base.join("unused"),
                config: base.join("config"),
                cache: base.join("cache"),
                version: "test".into(),
            },
        )
        .unwrap();
        let count = 12;
        let groups = (0..count)
            .map(|n| {
                ["keep", "extra"].map(|word| {
                    let path = base.join(format!("{word}-{n}.pdf"));
                    fs::write(&path, format!("same bytes {n}")).unwrap();
                    let identity = Identity::of(&path).unwrap();
                    (path, identity)
                })
            })
            .map(Vec::from)
            .collect();
        let cleanup = Cleanup::default();
        let plan = cleanup.with_keepers(&broker, groups, &AtomicBool::new(false)).unwrap();
        let ids = plan.items.iter().map(|i| i.id.clone()).collect();
        let before = move_file::dir_sync_count();
        let done = cleanup.apply(&broker, &plan.plan, ids).unwrap();
        assert_eq!(done.outcomes.iter().filter(|o| o.status == "moved").count(), count);
        // Two for the record before the first move, then one for each of the two folders.
        assert_eq!(move_file::dir_sync_count() - before, 4);
    }

    #[test]
    fn an_item_returns_to_its_own_place_before_the_trash_takes_it() {
        let d = tempfile::Builder::new().prefix("care-origin-").tempdir().unwrap();
        let base = d.path().canonicalize().unwrap();
        #[cfg(target_os = "linux")]
        move_file::set_test_trash_root(Some(base.join("test-trash")));
        struct CleanupGuard;
        impl Drop for CleanupGuard {
            fn drop(&mut self) {
                #[cfg(target_os = "linux")]
                move_file::set_test_trash_root(None);
                for path in move_file::take_test_trashed() {
                    let _ = fs::remove_file(path);
                }
            }
        }
        let _cleanup = CleanupGuard;
        let root = vault(&base, true).unwrap();
        let hold = |path: &Path| {
            let pick = Pick {
                id: ff_jobs::id(),
                target: Target::new(path).unwrap(),
                keeper: None,
                kind: Kind::Leftover,
                source: "Example".into(),
            };
            let held = pick.held(&root).unwrap();
            move_file::move_one(&pick.target, &held).unwrap();
            (pick, held)
        };
        let free = base.join("0011223344556677_0");
        fs::write(&free, b"free place").unwrap();
        let (pick, held) = hold(&free);
        move_file::trash(&held, &pick.target).unwrap();
        assert!(!held.path().exists() && !free.exists());
        #[cfg(not(target_os = "linux"))]
        assert_eq!(move_file::take_trash_origins(), std::slice::from_ref(&free));
        #[cfg(target_os = "linux")]
        {
            let info = fs::read_to_string(base.join("test-trash/info/0011223344556677_0.trashinfo")).unwrap();
            assert!(info.contains(&format!("Path={}\n", free.display())));
            assert!(!info.contains("1970"));
        }

        // Something new at that place stays untouched, and the item still reaches the Trash.
        let taken = base.join("8899aabbccddeeff_0");
        fs::write(&taken, b"old").unwrap();
        let (pick, held) = hold(&taken);
        fs::write(&taken, b"new").unwrap();
        move_file::trash(&held, &pick.target).unwrap();
        assert!(!held.path().exists());
        assert_eq!(fs::read(&taken).unwrap(), b"new");
    }
}
