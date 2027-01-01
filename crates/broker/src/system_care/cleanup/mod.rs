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
/// A Stop can overtake the change it is meant for. One that is older than this was for an earlier change.
const EARLY_STOP: Duration = Duration::from_secs(3);
const DAY_MS: u64 = 86_400_000;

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

impl CarePlan {
    /// Compress only the reply, after checking and recording each individual target.
    pub(crate) fn compact(mut self) -> Self {
        let mut previous = None;
        for item in &mut self.items {
            if item.decision.is_some() && item.decision.as_ref() == previous {
                item.decision = None;
                item.repeat = Some(true);
            } else {
                previous = item.decision.as_ref();
            }
        }
        self
    }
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
    /// What was found here and stays, with the reason. A bounded list, the largest first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<CareExcluded>>", optional)]
    excluded: Vec<CareExcluded>,
}

/// One folder that was found but is not offered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub(super) struct CareExcluded {
    name: String,
    reason: CareReason,
    /// What was counted before the check ended. A lower bound when the reason is `large`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    bytes: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub(super) enum CareReason {
    /// It holds a key, a certificate, an environment file or a repository.
    Private,
    /// It has more entries than one check reads.
    Large,
    /// Someone worked on it lately.
    Recent,
    /// The system refused access to a part of it.
    Denied,
    /// Git keeps files of it, or does not ignore it.
    Tracked,
    /// A part of it could not be read or is not an ordinary file.
    Unreadable,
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
    /// The automatic release would free this kind of item, if the person turned it on.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    releases: Option<bool>,
    /// A plan decision, never a permission stored in a Recovery record.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    decision: Option<CareDecision>,
    /// In a cache reply only, reuse the previous row's identical review decision.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    repeat: Option<bool>,
    /// For Recovery listings, whether permanent removal requires typing DELETE.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    typed: Option<bool>,
    /// Only on held items. Restore does not require permission to discard.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    discardable: Option<bool>,
}

#[derive(PartialEq, Serialize, TS)]
#[ts(export)]
struct CareDecision {
    eligible: bool,
    suggested: bool,
    /// All moves start in Recovery. Trash means that only the system can remove the held item later.
    destination: CareDestination,
    reversible: bool,
    reason: &'static str,
    group: CareGroup,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    area: Option<String>,
    /// Removing this item for good after holding it needs a separate confirmation.
    discardable: bool,
    typed: bool,
}

#[derive(PartialEq, Serialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
enum CareDestination {
    Recovery,
    Trash,
}

#[derive(PartialEq, Serialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
enum CareGroup {
    Cache,
    Packages,
    Browser,
    Other,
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
    /// When the automatic release frees the items that have `releases`. Absent when it never does.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    expires: Option<u64>,
    items: Vec<CareItem>,
}

/// The free space is read from the drive that holds Recovery. It is never a sum of file sizes, and other
/// programs change it too.
#[derive(Serialize, TS)]
#[ts(export)]
pub(crate) struct CareResult {
    batch: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    question: Option<String>,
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

impl CareResult {
    fn unchanged(outcomes: Vec<CareOutcome>) -> Self {
        Self {
            batch: String::new(),
            question: None,
            outcomes,
            available_change: None,
            available_before: None,
            available_after: None,
        }
    }

    fn measured(batch: &str, outcomes: Vec<CareOutcome>, before: Option<u64>, after: Option<u64>) -> Self {
        Self {
            batch: batch.into(),
            question: None,
            outcomes,
            available_before: before,
            available_after: after,
            available_change: before.zip(after).map(|(a, b)| b as i64 - a as i64),
        }
    }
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
    // Bind a thumbnail to the original seen at review without recording its path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    thumbnail_of: Option<Box<Identity>>,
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
        if !catalog::local(base) {
            return Err(changed());
        }
        let parent = Root::new(base).map_err(|_| changed())?;
        Self::from_parent(parent, leaf)
    }

    // The caller checks every ancestor before using the parent, even when reusing a walk's root.
    fn from_parent(parent: Root, leaf: String) -> Result<Self> {
        if !move_file::leaf_safe(&leaf) {
            return Err(changed());
        }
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
            thumbnail_of: None,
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
            thumbnail_of: None,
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
            thumbnail_of: self.thumbnail_of.clone(),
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
    // Only exact copies need a second target. Do not reserve one for every cache entry.
    keeper: Option<Box<Target>>,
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
            keeper: self.keeper.as_deref().map(Target::title),
            bytes: self.target.size(),
            modified: self
                .target
                .identity
                .modified()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |t| t.as_millis() as u64),
            open: None,
            releases: self.releases().then_some(true),
            decision: None,
            repeat: None,
            typed: None,
            discardable: None,
        }
    }

    fn typed(&self) -> bool {
        self.kind.needs_typed_delete()
            || catalog::rules::rule_by_name(&self.source)
                .is_some_and(|r| r.disposal == catalog::rules::Disposal::TypedDelete)
    }

    fn blocked(&self, broker: &Broker) -> Option<&'static str> {
        self.blocked_if(broker, |path| broker.care_available(path))
    }

    fn blocked_if(&self, broker: &Broker, available: impl FnOnce(&Path) -> bool) -> Option<&'static str> {
        let path = self.target.path();
        if self.kind == Kind::Thumbnail {
            Some("The original picture could not be verified.")
        } else if (protected_source(self.kind)
            || catalog::rules::rule_by_name(&self.source).is_some_and(|r| r.needs_protected))
            && !broker.care_protected()
        {
            Some("Access to app data is off.")
        } else if broker.care_ignored(&self.source) || broker.care_kept(&path) {
            Some("You chose to leave this alone.")
        } else if !available(&path) || self.kind.is_folder() && !broker.care_free(&path) {
            Some("This item is in use or protected.")
        } else {
            None
        }
    }

    fn releases(&self) -> bool {
        self.keeper.is_none() && catalog::released_later(self)
    }

    /// A saved label is not permission. Check the original layout without opening a path
    /// from the receipt: a cache or even its entire profile may have gone since the move.
    fn can_discard(&self, broker: &Broker, home: Option<&Path>, held: &Target) -> bool {
        let Some(home) = home else { return false };
        if !self.kind.discardable() || self.keeper.is_some() || self.kind == Kind::Thumbnail {
            return false;
        }
        let path = self.target.path();
        let Ok(relative) = path.strip_prefix(home) else {
            return false;
        };
        if relative
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
            || catalog::rules::is_trap_path(&path)
            || self.kind.is_folder() != self.target.dir.is_some()
            || self.kind.is_folder() != self.target.bytes.is_some()
        {
            return false;
        }
        let kind = if self.kind.is_block() {
            Kind::Chromium
        } else {
            self.kind
        };
        let rule = catalog::rules::rule_by_name(&self.source);
        let dir = if let Some(rule) = rule {
            if !rule.system.matches(catalog::rules::System::current())
                || rule.kind != kind
                || rule.disposal == catalog::rules::Disposal::Trash
                || kind == Kind::Firefox
            {
                return false;
            }
            home.join(rule.place)
        } else {
            let dir = if self.kind.is_block() {
                &path
            } else {
                &self.target.parent.path
            };
            if !self.profile_matches(home, dir) {
                return false;
            }
            dir.clone()
        };
        let matches = if self.kind.is_block() {
            path == dir && self.target.dir.as_ref().is_some_and(|root| root.path == path)
        } else {
            catalog::Source {
                home: home.to_owned(),
                label: self.source.clone(),
                dir,
                kind,
                locks: vec![],
            }
            .accepts_record(&path)
        };
        matches
            && self.blocked(broker).is_none()
            && rule.is_none_or(|r| {
                r.pattern != catalog::rules::Pattern::VerifiedThumbnails
                    || broker.care_folders() && catalog::rules::matches_content(r, &path, held)
            })
    }

    /// Old receipts can describe entries we no longer recognise. Hash large build
    /// results only for the final check, never just to list Recovery.
    fn verified_for_discard(
        &self,
        broker: &Broker,
        home: Option<&Path>,
        held: &Target,
        stop: &AtomicBool,
    ) -> Option<Vec<Target>> {
        if !self.can_discard(broker, home, held) {
            return None;
        }
        if self.kind.is_block() {
            return move_file::block_files(held, stop).ok();
        }
        (catalog::held_entry(self, held, stop)
            && catalog::rules::rule_by_name(&self.source)
                .filter(|rule| rule.pattern == catalog::rules::Pattern::HashedBuildFiles)
                .is_none_or(|rule| catalog::rules::matches_content(rule, &self.target.path(), held)))
        .then(Vec::new)
    }

    fn discard_held(
        &self,
        grant: Permit<'_>,
        held: &Target,
        files: &[Target],
        running: impl Fn() -> bool,
    ) -> Result<()> {
        if self.kind.is_block() {
            move_file::discard_block_dir(held, files, grant, running)
        } else {
            grant.run(|| move_file::discard(held))
        }
    }

    /// Browser profile labels aren't fixed rules. Bind the label to its browser, installation
    /// and cache location, including the per-installation Linux homes.
    fn profile_matches(&self, home: &Path, dir: &Path) -> bool {
        let Some(profile) = dir.parent().and_then(Path::parent) else {
            return false;
        };
        let Some(root) = profile.parent() else { return false };
        if self.kind == Kind::Firefox {
            let Some(rule) = catalog::rules::rule_by_name("Firefox · profiles") else {
                return false;
            };
            return self
                .source
                .strip_prefix("Firefox · profile ")
                .is_some_and(|n| n.parse::<usize>().is_ok_and(|n| (1..=12).contains(&n)))
                && dir.ends_with("cache2/entries")
                && (root == home.join(rule.place)
                    || cfg!(target_os = "linux")
                        && (root == home.join("snap/firefox/common/.cache/mozilla/firefox")
                            || root == home.join(".var/app/org.mozilla.firefox/cache/mozilla/firefox")));
        }
        matches!(self.kind, Kind::Chromium | Kind::ChromiumBlock)
            && catalog::chromium_receipt(home, dir, &self.source, false).is_some()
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

/// What `receipt.json` holds.
#[derive(Deserialize)]
struct Record {
    #[serde(flatten)]
    receipt: Receipt,
    /// When the files moved. Versions up to 1.5 know only `when` and release by their own setting, whatever the
    /// person was told here. They leave a group without a time alone, so `when` is 0 beside this.
    #[serde(default)]
    moved: Option<u64>,
    /// The days after which the automatic release may free this group, as the person was told at the move.
    /// Absent when it was off then. Turning it on or changing the days later never adds or shortens this.
    #[serde(default)]
    release: Option<u32>,
}

impl Record {
    /// Absent for a record without a believable time or term, which then stays until the person acts.
    fn expires(&self) -> Option<u64> {
        let days = self.release.filter(|days| matches!(days, 7 | 30))?;
        let when = self.receipt.when;
        (when != 0).then(|| when.saturating_add(u64::from(days) * DAY_MS))
    }
}

/// Finder writes this file into a folder it shows.
const VIEW_NOTE: &str = ".DS_Store";

#[derive(Default)]
pub(crate) struct Cleanup {
    generation: Mutex<usize>,
    tidy: tidy::Tidy,
    plans: Mutex<HashMap<String, Pending>>,
    change: Mutex<()>,
    /// Another question invalidates the earlier one, even in a different tab.
    asked: Mutex<Option<(String, Instant, catalog::Idle)>>,
    /// When the person said that a program installs nothing, and its processes at that time.
    idle: Mutex<HashMap<CareProgram, (Instant, Processes)>>,
    /// How many held caches the automatic release freed.
    released: AtomicUsize,
    /// Ends the running change before its next item, and the comparison of large copies.
    stop: AtomicBool,
    gate: Mutex<Gate>,
}

/// Tells a Stop for the running change from one that arrived before its change.
#[derive(Default)]
struct Gate {
    /// The plan or batch of the change that runs now.
    running: Option<String>,
    /// When it came, and the plan or batch of the change that it is for.
    early: Option<(Instant, String)>,
}

/// One change to held or chosen files. Only the holder of `Cleanup::change` may begin one.
struct Running<'a>(&'a Cleanup);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        // A Stop for this change must not reach the next one.
        let mut gate = self.0.gate.lock().unwrap_or_else(|e| e.into_inner());
        gate.running = None;
        self.0.stop.store(false, Relaxed);
    }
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

    fn publish(&self, broker: &Broker, mut scan: catalog::Scan, stop: &AtomicBool) -> Result<CarePlan> {
        for source in &mut scan.sources {
            source.returns = catalog::what_comes_back(&source.name).map(Into::into);
        }
        let available = broker.care_preview();
        self.plan(scan, |pick| {
            if stop.load(Relaxed) {
                return Err(FfError::Cancelled);
            }
            Ok(pick.blocked_if(broker, &available))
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

impl super::Reviews {
    pub(crate) fn plan_task(
        &self,
        id: &str,
        grant: Option<&str>,
        cleanup: &Cleanup,
        work: impl FnOnce(Option<super::Scope>, &AtomicBool) -> Result<CarePlan>,
    ) -> Result<CarePlan> {
        // Stop can arrive after publication. The page cannot dismiss a token it never receives.
        self.task_with_discard(id, grant, work, |plan| cleanup.dismiss(&plan.plan))
    }
}

impl Cleanup {
    pub(crate) fn dismiss(&self, plan: &str) {
        self.plans.lock().unwrap_or_else(|e| e.into_inner()).remove(plan);
    }

    fn remember(&self, picks: Vec<Pick>, skipped: usize, limited: bool, sources: Vec<CareSource>) -> Result<CarePlan> {
        // The separately granted project review checks each path and dismisses a revoked scope.
        // Automatic scans instead publish with the permit they acquired before reading anything.
        self.permit().plan(
            catalog::Scan {
                picks,
                skipped,
                limited,
                sources,
            },
            |_| Ok(None),
        )
    }
}

impl Permit<'_> {
    fn plan(
        &self,
        mut scan: catalog::Scan,
        blocked: impl Fn(&Pick) -> Result<Option<&'static str>>,
    ) -> Result<CarePlan> {
        // Multiple discovery rules may encounter the same object. Only one can be reviewed.
        let mut identities = HashSet::new();
        // A thumbnail with a checked original can also appear in the unverified inventory.
        scan.picks.sort_by_key(|p| p.kind == Kind::Thumbnail);
        let mut picks = Vec::with_capacity(scan.picks.len());
        let mut items = Vec::with_capacity(scan.picks.len());
        let mut activity = HashMap::new();
        let home = catalog::home().ok();
        let checked: HashSet<_> = scan
            .sources
            .iter()
            .filter(|s| s.status == "Checked")
            .map(|s| s.name.as_str())
            .collect();
        for pick in scan.picks {
            if !identities.insert(pick.target.identity.file_key()) {
                continue;
            }
            let usage = activity
                .entry(catalog::rules::tool_source(&pick.source).to_owned())
                .or_insert_with_key(|source| catalog::tool_use(source));
            let mut decision = catalog::decision(&pick, blocked(&pick)?, usage, checked.contains(pick.source.as_str()));
            let eligible = decision.eligible;
            if eligible && !matches!(decision.group, CareGroup::Other) {
                let path = pick.target.path();
                decision.area = home
                    .as_ref()
                    .and_then(|home| path.strip_prefix(home).ok())
                    .and_then(super::space::review_area);
            }
            items.push(CareItem {
                open: match usage {
                    ToolUse::Ask(open) => Some(open.clone()),
                    _ => None,
                },
                decision: Some(decision),
                ..pick.item()
            });
            // A disabled row must not become actionable by submitting its id, even if a setting changes.
            if eligible {
                picks.push(pick);
            }
        }
        for source in &mut scan.sources {
            if source.status == "Checked"
                && activity.get(catalog::rules::tool_source(&source.name)) == Some(&ToolUse::Busy)
            {
                source.status = "In use or locked".into();
            }
        }
        // A long-lived review only needs space for the eligible, distinct targets.
        picks.shrink_to_fit();
        let plan = ff_jobs::id();
        self.run(|| {
            if picks.is_empty() {
                return Ok(());
            }
            let mut plans = self.cleanup.plans.lock().unwrap_or_else(|e| e.into_inner());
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
            Ok(())
        })?;
        Ok(CarePlan {
            plan,
            items,
            skipped: scan.skipped,
            limited: scan.limited,
            sources: scan.sources,
        })
    }
}

impl Cleanup {
    /// Never extend the answer to an instance that started while the question was on screen.
    pub(crate) fn nothing_installing(&self, question: &str) -> Result<()> {
        let mut asked = self.asked.lock().unwrap_or_else(|e| e.into_inner());
        let (_, at, seen) = asked
            .take_if(|(id, at, _)| id == question && at.elapsed() < COPY_LIFETIME)
            .ok_or_else(invalid)?;
        let mut idle = self.idle.lock().unwrap_or_else(|e| e.into_inner());
        idle.extend(seen.into_iter().map(|(program, instances)| (program, (at, instances))));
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
        let mut activity = HashMap::new();
        let outcomes: Vec<_> = picks
            .map(|p| {
                match activity
                    .entry(catalog::rules::tool_source(&p.source))
                    .or_insert_with(|| rules.tool_use(p))
                {
                    ToolUse::Ask(open) => asking(p, open.clone()),
                    _ => outcome(p, "waiting"),
                }
            })
            .collect();
        let programs: Vec<_> = activity
            .values()
            .filter_map(|a| match a {
                ToolUse::Ask(open) => Some(open.as_slice()),
                _ => None,
            })
            .flatten()
            .copied()
            .collect();
        if programs.is_empty() {
            return None;
        }
        let mut result = CareResult::unchanged(outcomes);
        if let ToolActivity::Shared(seen) = tool_activity(&[], &programs) {
            let id = ff_jobs::id();
            *self.asked.lock().unwrap_or_else(|e| e.into_inner()) = Some((id.clone(), Instant::now(), seen));
            result.question = Some(id);
        }
        Some(result)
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
        self.asked.lock().unwrap_or_else(|e| e.into_inner()).take();
        self.idle.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.tidy.revoke();
    }

    pub(crate) fn caches(&self, broker: &Broker, browser: bool, stop: &AtomicBool) -> Result<CarePlan> {
        let grant = self.permit();
        let scan = discover(browser, broker.care_protected(), broker.care_folders(), stop)?;
        grant.publish(broker, scan, stop)
    }

    pub(crate) fn folders(&self, broker: &Broker, stop: &AtomicBool) -> Result<CarePlan> {
        let grant = self.permit();
        let mut scan = catalog::folders(broker.care_protected(), broker.care_folders(), stop)?;
        scan.picks.retain(|pick| !broker.care_kept(&pick.target.path()));
        grant.publish(broker, scan, stop)
    }

    /// Only the broker can supply the label from a verified removal review.
    pub(crate) fn leftovers(&self, broker: &Broker, label: &str, stop: &AtomicBool) -> Result<CarePlan> {
        let grant = self.permit();
        if !broker.care_protected() {
            return Err(invalid());
        }
        let scan = leftovers::review(&catalog::home()?, label, stop)?;
        grant.publish(broker, scan, stop)
    }

    pub(crate) fn copies(&self, broker: &Broker, paths: Vec<PathBuf>, stop: &AtomicBool) -> Result<CarePlan> {
        let grant = self.permit();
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
                    keeper: Some(Box::new(k)),
                    kind: Kind::Copy,
                    source: "Exact copy".into(),
                });
            } else {
                all.push(t);
            }
        }
        grant.publish(
            broker,
            catalog::Scan {
                picks,
                skipped: skipped + all.len(),
                limited,
                sources: vec![],
            },
            stop,
        )
    }

    /// The first file is the keeper explicitly chosen from a content comparison.
    /// Never pick another keeper, even if a member is missing or has since been replaced.
    pub(crate) fn with_keepers(
        &self,
        broker: &Broker,
        groups: Vec<Vec<(PathBuf, Identity)>>,
        stop: &AtomicBool,
    ) -> Result<CarePlan> {
        let grant = self.permit();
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
                    keeper: Some(Box::new(keeper.clone())),
                });
            }
        }
        grant.publish(
            broker,
            catalog::Scan {
                picks,
                skipped: 0,
                limited: false,
                sources: vec![],
            },
            stop,
        )
    }

    pub(crate) fn apply(&self, broker: &Broker, plan: &str, items: Vec<String>) -> Result<CareResult> {
        let _guard = self.change.try_lock().map_err(|_| invalid())?;
        let _running = self.begin(plan);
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
        if self.stopped() {
            let chosen = p.picks.iter().filter(|p| selected.contains(p.id.as_str()));
            return Ok(CareResult::unchanged(chosen.map(|p| outcome(p, "stopped")).collect()));
        }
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
        let before = super::free(&root.path);
        let batch = ff_jobs::id();
        let release = broker.care_release_days().filter(|_| picks.iter().any(Pick::releases));
        let receipt = Receipt { when: now(), picks };
        let dir = record(&root, &batch, &receipt, release)?;
        #[cfg(test)]
        move_file::pass("receipt");
        let mut rules = catalog::Rules::for_picks(&receipt.picks, self.idle(), &self.stop);
        let mut outcomes = Vec::with_capacity(receipt.picks.len());
        let mut touched_parents = HashSet::new();
        for p in &receipt.picks {
            let result = (|| -> Result<()> {
                if self.stopped() {
                    return Err(FfError::Cancelled);
                }
                grant.check()?;
                if p.blocked(broker).is_some() || p.target.thumbnail_of.is_some() && !broker.care_folders() {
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
                rules.moved(p);
                touched_parents.insert(p.target.parent.path.as_path());
                outcome(p, "moved")
            } else if fs::symlink_metadata(p.held(&dir)?.path()).is_ok() {
                touched_parents.insert(p.target.parent.path.as_path());
                outcome(p, "unverified")
            } else if self.stopped() {
                outcome(p, "stopped")
            } else {
                left_alone(&mut rules, p)
            };
            tell(broker, &mut outcomes, end);
        }
        // The receipt was synced before the first move; sync each touched folder once at the end.
        if !touched_parents.is_empty() {
            let _ = move_file::sync(&dir.path);
            for parent in touched_parents {
                let _ = move_file::sync(parent);
            }
        }
        tidy(&dir);
        Ok(CareResult::measured(&batch, outcomes, before, super::free(&root.path)))
    }

    fn begin(&self, change: &str) -> Running<'_> {
        let mut gate = self.gate.lock().unwrap_or_else(|e| e.into_inner());
        let early = gate
            .early
            .take()
            .is_some_and(|(at, of)| of == change && at.elapsed() < EARLY_STOP);
        gate.running = Some(change.to_owned());
        self.stop.store(early, Relaxed);
        Running(self)
    }

    fn stopped(&self) -> bool {
        self.stop.load(Relaxed)
    }

    /// What is done stays done. Every item after the current one stays where it is. The page sends the change
    /// and the Stop separately, so a Stop that comes first counts for its own change that follows at once. One that
    /// comes too late, while the change of another tab runs, leaves that one alone.
    pub(crate) fn stop(&self, change: &str) {
        let mut gate = self.gate.lock().unwrap_or_else(|e| e.into_inner());
        if gate.running.as_deref() == Some(change) {
            self.stop.store(true, Relaxed);
        } else {
            gate.early = Some((Instant::now(), change.to_owned()));
        }
    }

    pub(crate) fn show_recovery(&self, broker: &Broker) -> Result<()> {
        let root = vault(broker.config(), false)?;
        root.check()?;
        broker.shell.reveal(&root.path)?;
        Ok(())
    }

    /// What is held, with a date only where the automatic release will act on it as things are now.
    pub(crate) fn review(&self, broker: &Broker) -> Result<CareRecovery> {
        self.list_held(broker.config(), Some(broker))
    }

    #[cfg(test)]
    pub(crate) fn recovery(&self, config: &Path) -> Result<CareRecovery> {
        self.list_held(config, None)
    }

    /// Lists what is held. Nothing is ever deleted here.
    fn list_held(&self, config: &Path, broker: Option<&Broker>) -> Result<CareRecovery> {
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
        let home = catalog::home().ok();
        let on = broker.is_some_and(|b| b.care_release_days().is_some());
        for entry in fs::read_dir(&root.path)?.take(MAX_BATCHES + 2) {
            let Ok(e) = entry else {
                unavailable += 1;
                continue;
            };
            if e.file_name() == "lock" || e.file_name() == VIEW_NOTE {
                continue;
            }
            let batch = e.file_name().to_string_lossy().to_string();
            let Ok((dir, record)) = read_record(&root, &batch) else {
                // A crash can leave a folder without a record. The next move clears it away.
                if unwritten(&e.path()).is_none() {
                    unavailable += 1;
                }
                continue;
            };
            let expires = record.expires();
            let receipt = record.receipt;
            let cache = receipt.picks.iter().all(|p| p.kind.discardable() && p.keeper.is_none());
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
                let complete = if p.kind.is_block() && available > 0 {
                    let Some(verified) = catalog::held_block(&held) else {
                        if !matches!(held.path().try_exists(), Ok(false)) {
                            unavailable += 1;
                        }
                        continue;
                    };
                    verified
                } else {
                    true
                };
                if available == 0 {
                    unavailable += 1;
                } else if (p.kind.is_folder() && held.open_dir().is_ok())
                    || (!p.kind.is_folder() && held.open().is_ok())
                {
                    let discardable =
                        cache && complete && broker.is_some_and(|b| p.can_discard(b, home.as_deref(), &held));
                    items.push(CareItem {
                        typed: Some(p.typed()),
                        discardable: Some(discardable),
                        releases: (discardable && p.releases()).then_some(true),
                        ..p.item()
                    });
                    available -= 1;
                } else if !matches!(held.path().try_exists(), Ok(false)) {
                    unavailable += 1;
                }
            }
            if !items.is_empty() {
                batches.push(CareBatch {
                    batch,
                    when: receipt.when,
                    cache,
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
                    expires: expires.filter(|_| on && items.iter().any(|item| item.releases.is_some())),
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
        let grant = self.permit();
        let _guard = self.change.try_lock().map_err(|_| invalid())?;
        let _running = self.begin(batch);
        let root = vault(broker.config(), false)?;
        let _lock = lock_vault(&root)?;
        let (dir, receipt) = read_receipt(&root, batch)?;
        let before = super::free(&root.path);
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
                .any(Pick::typed);
            let accepted = if needs_word {
                word == "DELETE"
            } else {
                word == "CONFIRM" || word == "DELETE"
            };
            if !accepted {
                return Err(FfError::invalid("confirm removal"));
            }
        }
        if discard && !self.stopped() {
            if let Some(question) = self.question(receipt.picks.iter().filter(|p| selected.contains(p.id.as_str()))) {
                return Ok(question);
            }
        }
        let mut outcomes = Vec::with_capacity(ids.len());
        let home = if discard { catalog::home().ok() } else { None };
        let mut rules = if discard {
            catalog::Rules::for_tools(self.idle())
        } else {
            catalog::Rules::for_picks(&receipt.picks, self.idle(), &self.stop)
        };
        let mut restored_parents = HashSet::new();
        for p in receipt.picks.iter().filter(|p| selected.contains(p.id.as_str())) {
            let held = p.held(&dir)?;
            if matches!(held.path().try_exists(), Ok(false)) {
                tell(broker, &mut outcomes, outcome(p, "skipped"));
                continue;
            }
            if self.stopped() {
                tell(broker, &mut outcomes, outcome(p, "stopped"));
                continue;
            }
            let lease = (p.kind == Kind::Project).then(|| catalog::project_lease(p));
            if !discard && p.kind.is_block() && held.open_dir().is_ok() {
                move_file::drop_view_note(&held.path());
            }
            let status = if discard {
                let Some(files) = grant
                    .check()
                    .ok()
                    .and_then(|_| p.verified_for_discard(broker, home.as_deref(), &held, &self.stop))
                else {
                    tell(
                        broker,
                        &mut outcomes,
                        outcome(p, if self.stopped() { "stopped" } else { "skipped" }),
                    );
                    continue;
                };
                if rules.tool_use(p) != ToolUse::Free {
                    let end = left_alone(&mut rules, p);
                    tell(broker, &mut outcomes, end);
                    continue;
                } else if self.stopped() {
                    "stopped"
                } else if p.blocked(broker).is_some() {
                    "skipped"
                } else {
                    match p.discard_held(grant, &held, &files, || !self.stopped()) {
                        Ok(()) => "discarded",
                        Err(FfError::Cancelled) => "stopped",
                        Err(_) if p.kind.is_block() => "unverified",
                        Err(_) => {
                            // A refused deletion can leave a file under its waiting name.
                            let _ = move_file::reconcile(&held);
                            still_held(&held)
                        }
                    }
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
                rules.moved(p);
                restored_parents.insert(p.target.parent.path.as_path());
                "restored"
            } else {
                still_held(&held)
            };
            tell(broker, &mut outcomes, outcome(p, status));
        }
        if !restored_parents.is_empty() {
            let _ = move_file::sync(&dir.path);
            for parent in restored_parents {
                let _ = move_file::sync(parent);
            }
        }
        tidy(&dir);
        Ok(CareResult::measured(batch, outcomes, before, super::free(&root.path)))
    }

    /// Move reviewed extra copies, app leftovers or project files from Recovery to the system Trash.
    /// Always re-verifies the retained original before moving a copy. Never empties Trash.
    pub(crate) fn trash(&self, broker: &Broker, batch: &str, ids: &[String]) -> Result<CareResult> {
        let _guard = self.change.try_lock().map_err(|_| invalid())?;
        let _running = self.begin(batch);
        let grant = self.permit();
        let root = vault(broker.config(), false)?;
        let _lock = lock_vault(&root)?;
        let (dir, receipt) = read_receipt(&root, batch)?;
        let before = super::free(&root.path);
        if receipt.picks.iter().any(|p| !p.kind.trashable()) {
            return Err(invalid());
        }
        let selected = checked_selection(ids, &receipt.picks)?;
        // A build folder already left its project, so no build can be working with it.
        let in_use = |p: &Pick| p.kind != Kind::ProjectFolder;
        let chosen = receipt.picks.iter().filter(|p| selected.contains(p.id.as_str()));
        if !self.stopped() {
            if let Some(question) = self.question(chosen.filter(|p| in_use(p))) {
                return Ok(question);
            }
        }
        let mut outcomes = Vec::with_capacity(ids.len());
        let mut rules = catalog::Rules::for_picks(&receipt.picks, self.idle(), &self.stop);
        for p in receipt.picks.iter().filter(|p| selected.contains(p.id.as_str())) {
            let held = p.held(&dir)?;
            if matches!(held.path().try_exists(), Ok(false)) {
                tell(broker, &mut outcomes, outcome(p, "skipped"));
                continue;
            }
            if self.stopped() {
                tell(broker, &mut outcomes, outcome(p, "stopped"));
                continue;
            }
            if in_use(p) && rules.tool_use(p) != ToolUse::Free {
                let end = left_alone(&mut rules, p);
                tell(broker, &mut outcomes, end);
                continue;
            }
            let keeper_ok = p.kind != Kind::Copy
                || p.keeper.as_ref().is_some_and(|k| {
                    broker.care_available(&k.path())
                        && move_file::selectable(k)
                        && compare(k, &held, &self.stop).unwrap_or(false)
                        && k.open().is_ok()
                });
            let allowed = keeper_ok
                && p.blocked(broker).is_none()
                && (!matches!(p.kind, Kind::ProjectFolder | Kind::OldInstaller) || broker.care_folders())
                && grant.check().is_ok();
            let status = if !allowed {
                // A Stop during the comparison with the kept original is no finding about the copy.
                if self.stopped() {
                    "stopped"
                } else {
                    "skipped"
                }
            } else if if p.kind.is_folder() {
                move_file::trash_dir(&held, &p.target, p.kind.is_block(), &self.stop).is_ok()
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
                if self.stopped() {
                    "stopped"
                } else {
                    "untrashed"
                }
            } else {
                still_held(&held)
            };
            tell(broker, &mut outcomes, outcome(p, status));
        }
        tidy(&dir);
        Ok(CareResult::measured(batch, outcomes, before, super::free(&root.path)))
    }

    /// Release rebuildable cache items whose own record names a term that is over (7 or 30 days).
    /// A record without one stays, and so do package downloads, thumbnails, copies, app leftovers and project
    /// files. `now_ms` must come from a clock that can be believed.
    /// It gives way before the next item when a permission goes, the setting is turned off or QuireHut closes.
    pub(crate) fn release_expired(&self, broker: &Broker, now_ms: u64) -> Result<usize> {
        let grant = self.permit();
        let goes_on = || grant.check().is_ok() && broker.care_releasing();
        let _guard = self.change.try_lock().map_err(|_| invalid())?;
        if matches!(broker.config().join("system-care").try_exists(), Ok(false)) {
            return Ok(0);
        }
        let root = vault(broker.config(), false)?;
        let _lock = lock_vault(&root)?;
        let home = catalog::home().ok();
        let mut released = 0;
        for entry in fs::read_dir(&root.path)?.take(MAX_BATCHES + 2) {
            let Ok(e) = entry else { continue };
            if e.file_name() == "lock" || e.file_name() == VIEW_NOTE {
                continue;
            }
            let batch = e.file_name().to_string_lossy().to_string();
            let Ok((dir, record)) = read_record(&root, &batch) else {
                continue;
            };
            // A group from the future has a date that is not over either.
            if record.expires().is_none_or(|date| date > now_ms) {
                continue;
            }
            let receipt = record.receipt;
            if receipt
                .picks
                .iter()
                .any(|p| !p.kind.discardable() || p.keeper.is_some())
            {
                continue;
            }
            // Nobody is there to ask, so an earlier answer does not count here.
            let mut rules = catalog::Rules::for_tools(catalog::Idle::new());
            for p in &receipt.picks {
                if !goes_on() {
                    break;
                }
                if !p.releases() {
                    continue;
                }
                let Ok(held) = p.held(&dir) else { continue };
                if matches!(held.path().try_exists(), Ok(false)) {
                    continue;
                }
                let Some(files) = p.verified_for_discard(broker, home.as_deref(), &held, &self.stop) else {
                    continue;
                };
                if rules.tool_use(p) != ToolUse::Free || p.blocked(broker).is_some() || !goes_on() {
                    continue;
                }
                if p.discard_held(grant, &held, &files, goes_on).is_ok() {
                    released += 1;
                } else {
                    let _ = move_file::reconcile(&held);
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

/// As an earlier version writes it, without a term.
#[cfg(test)]
fn journal(root: &Root, batch: &str, receipt: &Receipt) -> Result<Root> {
    save(root, batch, &serde_json::to_vec(receipt).map_err(|_| invalid())?)
}

fn record(root: &Root, batch: &str, receipt: &Receipt, release: Option<u32>) -> Result<Root> {
    #[derive(Serialize)]
    struct Note<'a> {
        when: u64,
        picks: &'a [Pick],
        moved: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        release: Option<u32>,
    }
    let note = Note {
        when: 0,
        picks: &receipt.picks,
        moved: receipt.when,
        release,
    };
    save(root, batch, &serde_json::to_vec(&note).map_err(|_| invalid())?)
}

fn save(root: &Root, batch: &str, data: &[u8]) -> Result<Root> {
    use std::io::Write;
    if data.len() > MAX_RECEIPT {
        return Err(FfError::invalid("review fewer files together"));
    }
    let dir = new_directory(&root.path.join(batch))?;
    // A full disk, truncated write or replacement must fail before the first move.
    let written = (|| {
        settings::write_with(&dir.path.join("receipt.json"), |file| {
            file.write_all(data)?;
            Ok(())
        })?;
        let (observed, _) = read_record(root, batch)?;
        if observed != dir || fs::read(dir.path.join("receipt.json"))? != data {
            return Err(changed());
        }
        move_file::sync(&dir.path)?;
        move_file::sync(&root.path)
    })();
    if let Err(err) = written {
        // Nothing moved yet, so an empty record would only count as a group that does not exist.
        tidy(&dir);
        return Err(err);
    }
    Ok(dir)
}

fn tell(broker: &Broker, outcomes: &mut Vec<CareOutcome>, end: CareOutcome) {
    broker.shell.emit(crate::Event::CareProgress {
        item: end.id.clone().unwrap_or_default(),
        status: end.status.clone(),
    });
    outcomes.push(end);
}

/// After a step that failed. Something that is no longer in Recovery is never called left in place.
fn still_held(held: &Target) -> &'static str {
    if matches!(fs::symlink_metadata(held.path()), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
        "unverified"
    } else {
        "skipped"
    }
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
    read_record(root, batch).map(|(dir, record)| (dir, record.receipt))
}
fn read_record(root: &Root, batch: &str) -> Result<(Root, Record)> {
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
    let mut record: Record = serde_json::from_slice(&data).map_err(|_| invalid())?;
    if let Some(moved) = record.moved {
        record.receipt.when = moved;
    }
    let receipt = &record.receipt;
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
    Ok((dir, record))
}
/// The unfinished receipts of a folder that holds nothing else. Nothing moves before its receipt has its name,
/// so such a folder never held a file of the person.
fn unwritten(dir: &Path) -> Option<Vec<PathBuf>> {
    fs::read_dir(dir)
        .ok()?
        .map(|entry| {
            let entry = entry.ok()?;
            let name = entry.file_name();
            let id = name.to_str()?.strip_prefix('.')?.strip_suffix(".tmp")?;
            (valid_id(id) && entry.file_type().ok()?.is_file()).then(|| entry.path())
        })
        .collect()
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
        } else if let Some(notes) = unwritten(&e.path()) {
            for note in notes {
                let _ = fs::remove_file(note);
            }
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
mod tests;
