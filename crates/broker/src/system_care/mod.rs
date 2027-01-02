//! Folder grants allow inspection only. Moving a file requires a separate short-lived selection.
pub(crate) mod activity;
pub(crate) mod apps;
pub(crate) mod apps_actions;
#[cfg(target_os = "macos")]
mod bundle;
pub(crate) mod cleanup;
mod cpu;
pub(crate) mod device;
pub(crate) mod icons;
pub(crate) mod insight;
mod installed;
pub(crate) mod login;
pub(crate) mod monitor;
#[cfg(any(windows, target_os = "linux", test))]
mod packages;
pub(crate) mod permissions;
pub(crate) mod phones;
pub(crate) mod release;
pub(crate) mod removal;
pub(crate) mod repairs;
mod scan;
mod space;
pub(crate) use space::{
    clear_map_cache, forget_selections, hidden_folder, load_map_cache, mac_snapshots, save_map_cache, selected_files,
};
pub(crate) mod trash;
pub(super) fn absent(label: &str) -> bool {
    apps::inventory().absent(label)
}

pub(crate) mod duplicates;
#[cfg(target_os = "macos")]
mod macos;
use crate::{command::Grant, Broker};
use ff_core::{FfError, Result};
use ff_jobs::profile::Computer;
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    fs::{self, Metadata},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        Arc, Condvar, Mutex, MutexGuard,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use ts_rs::TS;

const MAX_ENTRIES: usize = 20_000;
const MAX_DEPTH: usize = 24;
const MAX_ROWS: usize = 100;
const MAX_BYTES: u64 = (1 << 53) - 1;
/// Reviews that read at the same time. Further ones wait for their turn.
const MAX_RUNNING: usize = 4;
const MAX_WAITING: usize = 16;

#[derive(Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SystemCareSnapshot {
    observed_at: u64,
    platform: String,
    version: String,
    scratch_free: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    scratch_capacity: Option<u64>,
    scratch_missing: bool,
    temporary_bytes: Option<u64>,
    recovery_count: Option<usize>,
    capture_count: Option<usize>,
    unsaved_count: usize,
    active_count: usize,
    draft_count: usize,
    #[serde(rename = "reservedMemoryMiB")]
    reserved_memory_mib: u64,
    encoder_slots: usize,
    keep_recents: bool,
    keep_unsaved: bool,
    mail_auto_start: Option<u32>,
    on_battery: Option<bool>,
    #[serde(rename = "freeMemoryMiB")]
    free_memory_mib: Option<u64>,
    cores: usize,
    folder: Option<CareFolder>,
}

#[derive(Debug, Default, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareFolder {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    space: Option<space::CareSpaceFacts>,
    free: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    capacity: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    external_drive: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    omitted: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    scan_limited: Option<bool>,
    same_pool: Option<bool>,
    logical: u64,
    allocated: Option<u64>,
    files: usize,
    directories: usize,
    skipped: usize,
    linked: usize,
    truncated: bool,
    rows: Vec<CareRow>,
}

#[derive(Debug, Default, Serialize, TS)]
#[ts(export)]
struct CareRow {
    #[serde(skip)]
    #[ts(skip)]
    child: Option<Scope>,
    #[serde(skip)]
    #[ts(skip)]
    preview: Option<Box<CareFolder>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    breakdown: Option<Vec<space::CareSlice>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    largest: Option<Vec<space::CareSlice>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    modified: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    project: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    parts: Option<Vec<u64>>,
    name: String,
    directory: bool,
    files: usize,
    logical: u64,
    allocated: Option<u64>,
    skipped: usize,
}

pub(crate) struct Preferences {
    pub keep_recents: bool,
    pub keep_unsaved: bool,
    pub mail_auto_start: Option<u32>,
    pub scratch_missing: bool,
    pub recursive: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct Scope {
    root: ff_export::transfer::Root,
    path: PathBuf,
    key: Option<(u64, u64)>,
}

struct Task {
    /// Its place in the line while it waits.
    waits: Option<u64>,
    scope: Option<String>,
    scan: Arc<scan::Scan>,
    stop: Arc<AtomicBool>,
}

#[derive(Default)]
struct State {
    scopes: HashMap<String, Scope>,
    matches: HashMap<String, HashMap<String, duplicates::Offered>>,
    children: HashMap<String, HashMap<String, Scope>>,
    parents: HashMap<String, String>,
    previews: HashMap<String, Box<CareFolder>>,
    references: HashSet<String>,
    /// The last comparison of the personal folders. It only allows a review of the copies it found.
    home_copies: Option<(String, Scope)>,
    running: HashMap<String, Task>,
    line: u64,
}

impl State {
    fn reading(&self) -> usize {
        self.running.values().filter(|t| t.waits.is_none()).count()
    }
}

/// Gives the place to the next review, also when a reading ends with a fault.
struct Turn<'a> {
    reviews: &'a Reviews,
    id: &'a str,
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.reviews.state().running.remove(self.id);
        self.reviews.turn.notify_all();
    }
}

#[derive(Default)]
pub(crate) struct Reviews {
    inner: Mutex<State>,
    turn: Condvar,
    pub(crate) map_session: space::MapSession,
}

impl Reviews {
    fn state(&self) -> MutexGuard<'_, State> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn grant(&self, path: PathBuf) -> Result<Grant> {
        let scope = Scope::new(&path)?;
        let name = path.file_name().map_or_else(|| "Selected folder".into(), label);
        let mut state = self.state();
        if state.scopes.len() >= 16 {
            return Err(FfError::invalid("close a folder review first"));
        }
        let grant = ff_jobs::id();
        state.scopes.insert(grant.clone(), scope);
        Ok(Grant {
            grant,
            name,
            folder: true,
        })
    }

    pub fn forget(&self, grant: &str) {
        let mut state = self.state();
        let mut pending = vec![grant.to_owned()];
        while let Some(id) = pending.pop() {
            pending.extend(
                state
                    .parents
                    .iter()
                    .filter(|(_, parent)| **parent == id)
                    .map(|(key, _)| key.clone()),
            );
            state.parents.remove(&id);
            state.scopes.remove(&id);
            state.matches.remove(&id);
            if let Some(children) = state.children.remove(&id) {
                for token in children.keys() {
                    state.previews.remove(token);
                }
            }
            state.previews.remove(&id);
            state.references.remove(&id);
            for task in state.running.values().filter(|t| t.scope.as_ref() == Some(&id)) {
                task.stop.store(true, Relaxed);
            }
        }
    }

    pub(crate) fn cancel_automatic(&self) {
        let mut state = self.state();
        if let Some((grant, _)) = state.home_copies.take() {
            state.matches.remove(&grant);
        }
        for task in state.running.values().filter(|task| task.scope.is_none()) {
            task.stop.store(true, Relaxed);
        }
    }

    pub(crate) fn home_copies(&self, home: &Path) -> Result<Scope> {
        Scope::new(home)
    }

    /// Replaces the comparison before it, so repeated checks never use up the folder reviews.
    pub(crate) fn offer_home_copies(&self, scope: Scope, report: &duplicates::CareDuplicates) -> String {
        let grant = ff_jobs::id();
        let mut state = self.state();
        if let Some((old, _)) = state.home_copies.replace((grant.clone(), scope)) {
            state.matches.remove(&old);
        }
        state.matches.insert(grant.clone(), report.offered());
        grant
    }

    fn copies_scope(&self, grant: &str) -> Option<Scope> {
        let state = self.state();
        state
            .home_copies
            .as_ref()
            .filter(|(id, _)| id == grant)
            .map(|(_, s)| s.clone())
    }

    pub fn cancel(&self, id: &str) {
        if let Some(task) = self.state().running.get(id) {
            task.stop.store(true, Relaxed);
        }
    }

    fn begin(&self, id: &str, grant: Option<&str>) -> Result<(Option<Scope>, Arc<AtomicBool>)> {
        let mut state = self.state();
        if id.is_empty()
            || id.len() > 128
            || state.running.len() >= MAX_RUNNING + MAX_WAITING
            || state.running.contains_key(id)
        {
            return Err(FfError::invalid("review already in progress"));
        }
        let scope = grant
            .map(|g| state.scopes.get(g).cloned().ok_or_else(unavailable))
            .transpose()?;
        let stop = Arc::new(AtomicBool::new(false));
        state.line += 1;
        let place = state.line;
        state.running.insert(
            id.into(),
            Task {
                waits: Some(place),
                scope: grant.map(String::from),
                scan: Arc::default(),
                stop: stop.clone(),
            },
        );
        // First come, first served. A Stop and a withdrawn permission reach a waiting review too.
        while state.reading() >= MAX_RUNNING || state.running.values().any(|t| t.waits.is_some_and(|n| n < place)) {
            if stop.load(Relaxed) {
                state.running.remove(id);
                self.turn.notify_all();
                return Err(FfError::Cancelled);
            }
            state = self
                .turn
                .wait_timeout(state, Duration::from_millis(100))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        if let Some(task) = state.running.get_mut(id) {
            task.waits = None;
        }
        self.turn.notify_all();
        Ok((scope, stop))
    }

    pub fn review(
        &self,
        broker: &Broker,
        id: &str,
        grant: Option<&str>,
        prefs: Preferences,
    ) -> Result<SystemCareSnapshot> {
        self.task(id, grant, |scope, stop| {
            let scan = self.state().running.get(id).ok_or_else(unavailable)?.scan.clone();
            let cached = grant
                .and_then(|key| self.state().previews.remove(key))
                .filter(|_| prefs.recursive);
            let mut result = if let (Some(child), Some(report)) = (scope.as_ref(), cached) {
                child.root.check()?;
                let mut result = snapshot(broker, None, stop, prefs, &scan);
                result.folder = Some(*report);
                result
            } else {
                snapshot(broker, scope, stop, prefs, &scan)
            };
            if let (Some(key), Some(report)) = (grant, &mut result.folder) {
                self.state().matches.remove(key);
                self.offer_children(key, report);
            }
            Ok(result)
        })
    }

    pub(crate) fn task<T>(
        &self,
        id: &str,
        grant: Option<&str>,
        work: impl FnOnce(Option<Scope>, &AtomicBool) -> Result<T>,
    ) -> Result<T> {
        self.task_with_discard(id, grant, work, drop)
    }

    fn task_with_discard<T>(
        &self,
        id: &str,
        grant: Option<&str>,
        work: impl FnOnce(Option<Scope>, &AtomicBool) -> Result<T>,
        discard: impl FnOnce(T),
    ) -> Result<T> {
        let (scope, stop) = self.begin(id, grant)?;
        let turn = Turn { reviews: self, id };
        let result = work(scope, &stop);
        drop(turn);
        if stop.load(Relaxed) {
            if let Ok(value) = result {
                discard(value);
            }
            Err(FfError::Cancelled)
        } else {
            result
        }
    }
}

fn snapshot(
    broker: &Broker,
    scope: Option<Scope>,
    stop: &AtomicBool,
    prefs: Preferences,
    scan: &scan::Scan,
) -> SystemCareSnapshot {
    let scratch = broker.queue.scratch();
    let mut budget = Budget::new(stop);
    let temporary_bytes = broker
        .scratches()
        .iter()
        .try_fold(0_u64, |sum, root| {
            let report = measure(&Scope::new(root).ok()?, &scratch, &mut budget, false, true).ok()?;
            (report.skipped == 0 && !report.truncated).then_some(sum.saturating_add(report.logical))
        })
        .filter(|n| *n <= MAX_BYTES);
    let recovery_count = records(broker.recovery.root(), true, &mut budget);
    let capture_count = std::iter::once(broker.cache_dir().join("captures"))
        .chain(broker.scratches().into_iter().map(|p| p.join("captures")))
        .try_fold(0, |sum, root| Some(sum + records(&root, false, &mut budget)?));
    // A drive can disappear after selection. Keep the independent workspace observations.
    let folder = scope.and_then(|s| measure(&s, &scratch, &mut Budget::folder(stop, scan), true, prefs.recursive).ok());
    let computer = Computer::now();
    let (scratch_free, scratch_capacity) = match ff_export::disk::space(&scratch) {
        Some((n, total)) if n <= MAX_BYTES => (
            Some(n),
            (total >= n && total > 0 && total <= MAX_BYTES).then_some(total),
        ),
        _ => (None, None),
    };
    let reservations = broker.queue.reservations();
    SystemCareSnapshot {
        observed_at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64,
        platform: std::env::consts::OS.into(),
        version: env!("CARGO_PKG_VERSION").into(),
        scratch_free,
        scratch_capacity,
        scratch_missing: prefs.scratch_missing,
        temporary_bytes,
        recovery_count,
        capture_count,
        unsaved_count: broker.unsaved(),
        active_count: broker.busy(),
        draft_count: reservations.drafts,
        reserved_memory_mib: reservations.memory_mib,
        encoder_slots: reservations.encoder_slots,
        keep_recents: prefs.keep_recents,
        keep_unsaved: prefs.keep_unsaved,
        mail_auto_start: prefs.mail_auto_start,
        on_battery: power(&computer),
        free_memory_mib: memory(&computer),
        cores: computer.cores,
        folder,
    }
}

#[derive(Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareVitals {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    scratch_capacity: Option<u64>,
    cpu_ticks: Option<(u64, u64)>,
    observed_at: u64,
    platform: String,
    scratch_free: Option<u64>,
    scratch_missing: bool,
    unsaved_count: usize,
    active_count: usize,
    draft_count: usize,
    #[serde(rename = "reservedMemoryMiB")]
    reserved_memory_mib: u64,
    encoder_slots: usize,
    on_battery: Option<bool>,
    #[serde(rename = "freeMemoryMiB")]
    free_memory_mib: Option<u64>,
    cores: usize,
    running: usize,
    task_limit: usize,
    #[serde(rename = "memoryLimitMiB")]
    memory_limit_mib: u64,
    encoder_limit: usize,
}

/// Monitoring never enumerates the person's folders.
pub(crate) fn vitals(broker: &Broker, scratch: crate::ScratchPlace) -> CareVitals {
    let c = Computer::now();
    let r = broker.queue.reservations();
    let (running, limit) = broker.queue.capacity(&c);
    CareVitals {
        cpu_ticks: cpu::counters().filter(|(_, total)| *total <= MAX_BYTES),
        observed_at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64,
        platform: std::env::consts::OS.into(),
        scratch_capacity: scratch.capacity,
        scratch_free: scratch.free.filter(|n| *n <= MAX_BYTES),
        scratch_missing: scratch.missing,
        unsaved_count: broker.unsaved(),
        active_count: broker.busy(),
        draft_count: r.drafts,
        reserved_memory_mib: r.memory_mib,
        encoder_slots: r.encoder_slots,
        on_battery: power(&c),
        free_memory_mib: memory(&c),
        cores: c.cores,
        running,
        task_limit: limit.tasks,
        memory_limit_mib: limit.memory,
        encoder_limit: limit.cards,
    }
}

fn power(computer: &Computer) -> Option<bool> {
    #[cfg(target_os = "macos")]
    if computer.battery.is_none() {
        return macos::battery();
    }
    computer.battery
}
fn memory(computer: &Computer) -> Option<u64> {
    #[cfg(target_os = "macos")]
    if computer.free.is_none() {
        return macos::available_mib();
    }
    computer.free
}
fn free(root: &Path) -> Option<u64> {
    ff_export::disk::free(root).filter(|n| *n <= MAX_BYTES)
}

fn unavailable() -> FfError {
    FfError::invalid("choose an available local folder")
}

fn label(name: &std::ffi::OsStr) -> String {
    name.to_string_lossy()
        .chars()
        .take(180)
        .map(|c| {
            if c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '/' | '\\') {
                '�'
            } else {
                c
            }
        })
        .collect()
}

#[cfg(unix)]
fn key(m: &Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    (m.ino() != 0).then_some((m.dev(), m.ino()))
}
#[cfg(windows)]
fn key(_: &Metadata) -> Option<(u64, u64)> {
    // Metadata alone cannot give a reliable file index on Windows.
    None
}

#[cfg(unix)]
fn allocation(m: &Metadata) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    m.blocks().checked_mul(512).filter(|n| *n <= MAX_BYTES)
}
#[cfg(windows)]
fn allocation(_: &Metadata) -> Option<u64> {
    None
}

fn ordinary(m: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Reparse points, offline data and files that require a recall.
        if m.file_attributes() & (0x400 | 0x1000 | 0x40000 | 0x400000) != 0 {
            return false;
        }
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        if m.st_flags() & 0x4000_0000 != 0 {
            return false;
        }
    }
    m.is_file() || m.is_dir()
}

impl Scope {
    fn new(root: &Path) -> Result<Self> {
        #[cfg(windows)]
        if matches!(root.components().next(), Some(std::path::Component::Prefix(p)) if !matches!(p.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))
        {
            return Err(unavailable());
        }
        let m = fs::symlink_metadata(root).map_err(|_| unavailable())?;
        if !ordinary(&m) || !m.is_dir() {
            return Err(unavailable());
        }
        let path = root.canonicalize().map_err(|_| unavailable())?;
        Ok(Self {
            root: ff_export::transfer::Root::new(&path).map_err(|_| unavailable())?,
            path,
            key: key(&m),
        })
    }

    fn accepts(&self, path: &Path, m: &Metadata) -> bool {
        ordinary(m)
            && !self.key.zip(key(m)).is_some_and(|(a, b)| a.0 != b.0)
            && (!m.is_dir()
                || path
                    .canonicalize()
                    .is_ok_and(|p| p == path && p.starts_with(&self.path)))
    }
}

struct Budget<'a> {
    stop: &'a AtomicBool,
    left: usize,
    until: Instant,
    scan: Option<&'a scan::Scan>,
}
impl<'a> Budget<'a> {
    fn new(stop: &'a AtomicBool) -> Self {
        Self {
            stop,
            left: MAX_ENTRIES,
            until: Instant::now() + Duration::from_secs(5),
            scan: None,
        }
    }
    fn folder(stop: &'a AtomicBool, scan: &'a scan::Scan) -> Self {
        Self {
            stop,
            scan: Some(scan),
            left: 1_000_000,
            until: Instant::now() + Duration::from_secs(180),
        }
    }
    fn take(&mut self) -> bool {
        if self.left == 0
            || self.stop.load(Relaxed)
            || self.scan.is_some_and(|s| !s.wait(self.stop, &mut self.until))
            || Instant::now() >= self.until
        {
            return false;
        }
        self.left -= 1;
        true
    }
}

// Count record markers only. Reading a draft, note or recording would disclose more than the review needs.
fn records(root: &Path, recovery: bool, budget: &mut Budget<'_>) -> Option<usize> {
    match fs::symlink_metadata(root) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(0),
        Ok(m) if ordinary(&m) && m.is_dir() => (),
        _ => return None,
    }
    let mut count = 0;
    for entry in fs::read_dir(root).ok()? {
        if !budget.take() {
            return None;
        }
        let e = entry.ok()?;
        let m = e.metadata().ok()?;
        if !ordinary(&m) {
            return None;
        }
        if !m.is_dir() {
            continue;
        }
        if !recovery {
            if e.file_name().to_string_lossy().starts_with("take-") {
                count += 1;
            }
            continue;
        }
        for item in fs::read_dir(e.path()).ok()? {
            if !budget.take() {
                return None;
            }
            let item = item.ok()?;
            let m = item.metadata().ok()?;
            if !ordinary(&m) {
                return None;
            }
            let name = item.file_name();
            let n = name.to_string_lossy();
            if m.is_file()
                && (n.ends_with(".json")
                    || n.ends_with(".review")
                    || n.ends_with(".draft")
                    || n.ends_with("-log")
                    || n.split_once('-')
                        .is_some_and(|(_, name)| crate::recovery::media_name(name)))
            {
                count += 1;
            }
        }
    }
    Some(count)
}

fn measure(scope: &Scope, scratch: &Path, budget: &mut Budget<'_>, show: bool, recursive: bool) -> Result<CareFolder> {
    if show && scope.path.iter().any(duplicates::managed) {
        return Err(unavailable());
    }
    #[cfg(target_os = "linux")]
    if show
        && ["/dev", "/proc", "/sys"]
            .iter()
            .any(|root| scope.path.starts_with(root))
    {
        return Err(unavailable());
    }
    let checked = Scope::new(&scope.path)?;
    if checked.root != scope.root || checked.path != scope.path || checked.key != scope.key {
        return Err(unavailable());
    }
    let entries = fs::read_dir(&scope.path).map_err(|_| unavailable())?;
    let space = show.then(|| ff_export::disk::space(&scope.path)).flatten();
    let mut total = CareFolder {
        free: space.map(|s| s.0).filter(|v| *v <= MAX_BYTES),
        capacity: space.and_then(|(f, c)| (c >= f && c > 0 && c <= MAX_BYTES).then_some(c)),
        // Distinct devices can still share backing storage, for example APFS volumes.
        same_pool: scope
            .key
            .zip(fs::metadata(scratch).ok().and_then(|m| key(&m)))
            .and_then(|(a, b)| (a.0 == b.0).then_some(true)),
        allocated: cfg!(unix).then_some(0),
        ..Default::default()
    };
    let mut seen = HashSet::new();
    let mut exhausted = false;
    let mut preview_slots = 1024;
    let mut limited = false;
    for entry in entries {
        if !budget.take() {
            limited = true;
            break;
        }
        let Ok(top) = entry else {
            total.skipped += 1;
            continue;
        };
        let mut row = CareRow {
            name: if show { label(&top.file_name()) } else { String::new() },
            allocated: cfg!(unix).then_some(0),
            ..Default::default()
        };
        let mut preview = (show && recursive && preview_slots > 0).then(|| CareFolder {
            free: total.free,
            capacity: total.capacity,
            same_pool: total.same_pool,
            ..Default::default()
        });
        let mut boundary = None;
        let mut stack = Vec::<fs::ReadDir>::new();
        let mut next = Some(Ok(top));
        let mut section_start = None;
        let mut parts = Vec::new();
        while let Some(item) = next.take() {
            if let Some(scan) = budget.scan {
                if budget.left.is_multiple_of(128) {
                    scan.record(&total, &row);
                }
            }
            if stack.len() == 1 && show {
                scan::finish_part(&mut preview, &mut boundary, &row);
                if let Some(start) = section_start.replace(row.logical) {
                    scan::add_part(&mut parts, row.logical - start);
                }
            }
            if let Some((e, m)) = item
                .ok()
                .and_then(|e| e.metadata().ok().map(|m| (e, m)))
                .filter(|(e, m)| scope.accepts(&e.path(), m) && (!show || !duplicates::managed(&e.file_name())))
            {
                if stack.len() == 1 && preview.is_some() {
                    if preview_slots == 0 || e.path().as_os_str().len() > 4096 {
                        preview = None;
                    } else {
                        preview_slots -= 1;
                        let child = m
                            .is_dir()
                            .then(|| {
                                Scope::new(&e.path())
                                    .ok()
                                    .filter(|s| s.path == e.path() && s.key == key(&m))
                            })
                            .flatten();
                        boundary = Some(scan::Part::new(&row, &e, &m, child));
                    }
                }
                if show && stack.is_empty() {
                    row.modified = m
                        .modified()
                        .ok()
                        .and_then(|date| date.duration_since(UNIX_EPOCH).ok())
                        .and_then(|age| (age.as_millis() <= MAX_BYTES as u128).then_some(age.as_millis() as u64));
                }
                if show
                    && stack.len() == 1
                    && matches!(
                        e.file_name().to_str(),
                        Some(
                            "Cargo.toml"
                                | "go.mod"
                                | "package.json"
                                | "composer.json"
                                | "pyproject.toml"
                                | "pom.xml"
                                | ".git"
                                | "pubspec.yaml"
                        )
                    )
                {
                    row.project = Some(true);
                }
                if m.is_dir() {
                    if stack.is_empty() {
                        row.directory = true;
                        if show && recursive {
                            row.child = Scope::new(&e.path()).ok().filter(|child| {
                                child.path == e.path()
                                    && child.key == key(&m)
                                    && child.path.parent() == Some(scope.path.as_path())
                            });
                        }
                    }
                    total.directories += 1;
                    if !stack.is_empty() {
                        if let Some(report) = &mut preview {
                            report.directories += 1;
                        }
                    }
                    if !recursive {
                        continue;
                    } else if stack.len() >= MAX_DEPTH {
                        row.skipped += 1;
                        limited = true;
                    } else if let Ok(children) = fs::read_dir(e.path()) {
                        stack.push(children);
                    } else {
                        row.skipped += 1;
                    }
                } else if total.logical.saturating_add(m.len()) > MAX_BYTES {
                    row.skipped += 1;
                    limited = true;
                } else if scan::count_once(&e, &m, &mut seen, &mut total.linked, &mut row.skipped) {
                    row.files += 1;
                    total.files += 1;
                    row.logical += m.len();
                    total.logical += m.len();
                    row.allocated = row
                        .allocated
                        .zip(allocation(&m))
                        .map(|(a, b)| a + b)
                        .filter(|n| *n <= MAX_BYTES);
                }
            } else {
                row.skipped += 1;
            }
            while let Some(children) = stack.last_mut() {
                if let Some(item) = children.next() {
                    if budget.take() {
                        next = Some(item);
                    } else {
                        limited = true;
                        exhausted = true;
                    }
                    break;
                }
                stack.pop();
            }
        }
        if let Some(start) = section_start {
            scan::add_part(&mut parts, row.logical - start);
            if parts.len() >= 2 {
                row.parts = Some(parts);
            }
        }
        if row.directory && !exhausted && row.skipped == 0 && total.linked == 0 && !limited {
            scan::finish_part(&mut preview, &mut boundary, &row);
            if let Some(mut report) = preview {
                report.files = row.files;
                report.logical = row.logical;
                report.allocated = row.allocated;
                scan::trim(&mut report);
                row.preview = Some(Box::new(report));
            }
        }
        total.skipped += row.skipped;
        total.allocated = total
            .allocated
            .zip(row.allocated)
            .map(|(a, b)| a + b)
            .filter(|n| *n <= MAX_BYTES);
        if show && ((recursive && row.directory) || row.files > 0) {
            total.rows.push(row);
            if total.rows.len() >= 2 * MAX_ROWS {
                scan::trim(&mut total);
            }
        }
        if exhausted {
            break;
        }
    }
    scope.root.check()?;
    scan::trim(&mut total);
    total.scan_limited = limited.then_some(true);
    total.truncated |= limited;
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    #[test]
    fn the_review_counts_bytes_without_exposing_a_nested_name_or_a_path() {
        let d = tempdir().unwrap();
        let sub = d.path().join("folder");
        fs::create_dir(&sub).unwrap();
        let secret = sub.join("private.txt");
        fs::write(&secret, b"contents").unwrap();
        fs::write(d.path().join("small"), b"12").unwrap();
        #[cfg(unix)]
        {
            fs::hard_link(&secret, sub.join("other")).unwrap();
            std::os::unix::fs::symlink(d.path(), sub.join("back")).unwrap();
        }
        let flat = measure(
            &Scope::new(d.path()).unwrap(),
            d.path(),
            &mut Budget::new(&AtomicBool::new(false)),
            true,
            false,
        )
        .unwrap();
        assert_eq!(
            (flat.logical, flat.files, flat.directories, flat.rows.len()),
            (2, 1, 1, 1)
        );
        let report = measure(
            &Scope::new(d.path()).unwrap(),
            d.path(),
            &mut Budget::new(&AtomicBool::new(false)),
            true,
            true,
        )
        .unwrap();
        assert_eq!((report.logical, report.files, report.directories), (10, 2, 1));
        assert_eq!(report.rows[0].name, "folder");
        assert_eq!(report.rows[0].logical, 8);
        #[cfg(unix)]
        assert_eq!((report.same_pool, report.linked, report.skipped), (Some(true), 1, 1));
        let reply = serde_json::to_string(&report).unwrap();
        assert!(
            !reply.contains("private")
                && !reply.contains("contents")
                && !reply.contains(&d.path().to_string_lossy()[..])
        );
        assert_eq!(fs::read(secret).unwrap(), b"contents");
    }

    #[cfg(unix)]
    #[test]
    fn a_replaced_folder_or_link_cannot_extend_the_original_scope() {
        let home = tempdir().unwrap();
        let original = home.path().join("chosen");
        let other = home.path().join("other");
        fs::create_dir(&original).unwrap();
        let scope = Scope::new(&original).unwrap();
        fs::rename(&original, &other).unwrap();
        std::os::unix::fs::symlink(&other, &original).unwrap();
        assert!(Reviews::default().grant(original.clone()).is_err());
        let stopped = AtomicBool::new(false);
        let mut budget = Budget::new(&stopped);
        assert!(measure(&scope, home.path(), &mut budget, true, true).is_err());
        fs::remove_file(&original).unwrap();
        fs::create_dir(&original).unwrap();
        assert!(measure(&scope, home.path(), &mut budget, true, true).is_err());
    }

    #[test]
    fn a_display_label_is_bounded_and_cannot_reverse_or_split_a_row() {
        let name = "a\u{202e}b\n".to_string() + &"x".repeat(300);
        let shown = label(std::ffi::OsStr::new(&name));
        assert_eq!(shown.chars().count(), 180);
        assert!(shown.starts_with("a�b�"));
    }

    #[test]
    fn automatic_revocation_leaves_explicit_folder_tasks_alone() {
        let d = tempdir().unwrap();
        let reviews = Reviews::default();
        let grant = reviews.grant(d.path().into()).unwrap().grant;
        let (_, chosen) = reviews.begin("explicit", Some(&grant)).unwrap();
        let result = reviews.task("probe", None, |_, stop| {
            reviews.cancel_automatic();
            assert!(stop.load(Relaxed));
            Ok("old result")
        });
        assert!(matches!(result, Err(FfError::Cancelled)));
        assert!(!chosen.load(Relaxed));
        assert!(reviews.task("fresh", None, |_, _| Ok(())).is_ok());
    }

    #[test]
    fn revoked_grants_stop_only_their_own_tasks_and_cannot_be_replayed() {
        let d = tempdir().unwrap();
        let reviews = Reviews::default();
        let grant = reviews.grant(d.path().into()).unwrap().grant;
        assert!(reviews.begin("", None).is_err());
        assert!(reviews.begin("x", Some("forged")).is_err());
        let (_, first) = reviews.begin("a", Some(&grant)).unwrap();
        assert!(reviews.begin("a", None).is_err());
        let (_, other) = reviews.begin("b", None).unwrap();
        reviews.forget(&grant);
        assert!(first.load(Relaxed));
        assert!(!other.load(Relaxed));
        assert!(reviews.begin("c", Some(&grant)).is_err());
        reviews.cancel("b");
        assert!(other.load(Relaxed));
    }

    #[test]
    fn limits_keep_partial_results_visible_and_do_not_invent_complete_totals() {
        let d = tempdir().unwrap();
        for n in 0..103 {
            fs::write(d.path().join(n.to_string()), vec![0; n]).unwrap();
        }
        let scope = Scope::new(d.path()).unwrap();
        let stop = AtomicBool::new(false);
        let mut budget = Budget::new(&stop);
        let report = measure(&scope, d.path(), &mut budget, true, false).unwrap();
        assert_eq!(
            (report.rows.len(), report.files, report.rows[0].logical),
            (100, 103, 102)
        );
        assert!(report.truncated);
        budget.left = 1;
        let part = measure(&scope, d.path(), &mut budget, true, false).unwrap();
        assert!(part.truncated);
        assert_eq!(part.files, 1);
        assert!(records(d.path(), true, &mut budget).is_none());
    }

    #[test]
    fn recovery_markers_do_not_require_reading_or_parsing_a_draft() {
        let d = tempdir().unwrap();
        fs::create_dir(d.path().join("run")).unwrap();
        fs::write(d.path().join("run/db-log"), b"untrusted").unwrap();
        fs::write(d.path().join("run/db-data"), b"extra").unwrap();
        let stopped = AtomicBool::new(false);
        let mut budget = Budget::new(&stopped);
        assert_eq!(records(d.path(), true, &mut budget), Some(1));
    }
}
