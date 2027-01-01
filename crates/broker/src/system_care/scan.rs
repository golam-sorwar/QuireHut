//! An explicit folder walk can run longer than an automatic workspace reading.
//! Only the broker knows how a child token maps to an authorised directory.
use super::{label, unavailable, CareFolder, CareRow, Grant, Reviews, Scope, MAX_ROWS};
use ff_core::{FfError, Result};
use serde::Serialize;
use std::{
    collections::HashMap,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        Mutex,
    },
    time::{Duration, Instant},
};
use ts_rs::TS;

#[derive(Clone, Default, Serialize, TS)]
#[ts(export)]
pub(crate) struct CareScanProgress {
    files: usize,
    directories: usize,
    skipped: usize,
    logical: u64,
    paused: bool,
    /// Other reviews are reading, and this one goes on by itself after them.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    waiting: Option<bool>,
}

#[derive(Default)]
pub(super) struct Scan {
    pause: AtomicBool,
    reading: Mutex<CareScanProgress>,
}

impl Scan {
    pub(super) fn record(&self, total: &CareFolder, row: &CareRow) {
        *self.reading.lock().unwrap_or_else(|e| e.into_inner()) = CareScanProgress {
            files: total.files,
            directories: total.directories,
            skipped: total.skipped + row.skipped,
            logical: total.logical,
            paused: false,
            waiting: None,
        };
    }

    pub(super) fn wait(&self, stop: &AtomicBool, until: &mut Instant) -> bool {
        if !self.pause.load(Relaxed) {
            return true;
        }
        let start = Instant::now();
        while self.pause.load(Relaxed) {
            if stop.load(Relaxed) || start.elapsed() >= Duration::from_secs(300) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        *until += start.elapsed();
        true
    }
}

impl Reviews {
    pub fn progress(&self, id: &str, paused: Option<bool>) -> Option<CareScanProgress> {
        let (scan, waits) = {
            let state = self.state();
            let task = state.running.get(id)?;
            (task.scan.clone(), task.waits.is_some())
        };
        if let Some(value) = paused {
            scan.pause.store(value, Relaxed);
        }
        let mut reading = scan.reading.lock().unwrap_or_else(|e| e.into_inner()).clone();
        reading.paused = scan.pause.load(Relaxed);
        reading.waiting = waits.then_some(true);
        Some(reading)
    }

    pub(super) fn offer_children(&self, grant: &str, report: &mut CareFolder) {
        let mut children = HashMap::new();
        let mut previews = Vec::new();
        for row in &mut report.rows {
            if let Some(scope) = row.child.take() {
                let token = ff_jobs::id();
                children.insert(token.clone(), scope);
                if let Some(preview) = row.preview.take() {
                    previews.push((token.clone(), preview));
                }
                row.token = Some(token);
            }
        }
        let mut state = self.state();
        if state.scopes.contains_key(grant) {
            if let Some(old) = state.children.insert(grant.to_owned(), children) {
                for token in old.keys() {
                    state.previews.remove(token);
                }
            }
            state.previews.extend(previews);
        }
    }

    pub fn enter(&self, grant: &str, token: &str) -> Result<Grant> {
        let (parent, child) = {
            let state = self.state();
            let parent = state.scopes.get(grant).ok_or_else(unavailable)?;
            let child = state
                .children
                .get(grant)
                .and_then(|c| c.get(token))
                .ok_or_else(unavailable)?;
            (parent.clone(), child.clone())
        };
        parent.root.check()?;
        let current = Scope::new(&child.path)?;
        if current.root != child.root || current.path.parent() != Some(&parent.path) {
            return Err(unavailable());
        }
        let mut state = self.state();
        if !state.children.get(grant).is_some_and(|c| c.contains_key(token)) {
            return Err(unavailable());
        }
        if state.scopes.len() >= 16 {
            return Err(FfError::invalid("close a folder review first"));
        }
        let name = label(current.path.file_name().ok_or_else(unavailable)?);
        let id = ff_jobs::id();
        if let Some(report) = state.previews.remove(token) {
            state.previews.insert(id.clone(), report);
        }
        state.parents.insert(id.clone(), grant.to_owned());
        state.scopes.insert(id.clone(), current);
        Ok(Grant {
            grant: id,
            name,
            folder: true,
        })
    }

    pub fn reference(&self, grant: &str, protect: bool) -> Result<bool> {
        let mut state = self.state();
        if !state.scopes.contains_key(grant) {
            return Err(unavailable());
        }
        if protect {
            state.references.insert(grant.to_owned());
        } else {
            state.references.remove(grant);
        }
        Ok(protect)
    }

    pub(crate) fn references_inside(&self, place: &Path) -> bool {
        let state = self.state();
        state
            .references
            .iter()
            .filter_map(|id| state.scopes.get(id))
            .any(|scope| scope.path.starts_with(place))
    }

    pub(crate) fn is_reference(&self, path: &Path) -> bool {
        let roots: Vec<_> = {
            let state = self.state();
            state
                .references
                .iter()
                .filter_map(|id| state.scopes.get(id).cloned())
                .collect()
        };
        roots.iter().any(|scope| {
            if path.starts_with(&scope.path) {
                return true;
            }
            // On case-insensitive drives a picker can return another spelling of the same directory.
            // Compare directory identities too. A changed reference is unsafe until released.
            if scope.root.check().is_err() {
                return true;
            }
            path.ancestors()
                .skip(1)
                .any(|ancestor| ff_export::transfer::Root::new(ancestor).is_ok_and(|root| root == scope.root))
        })
    }
}

// The entry limit protects the walk, while the display limit keeps path and label memory bounded.
// Keep just the next level of a complete walk. A child name still requires
// revalidating its folder grant before any part of that reading is returned.
pub(super) struct Part {
    logical: u64,
    files: usize,
    allocated: Option<u64>,
    row: CareRow,
}
impl Part {
    pub(super) fn new(
        parent: &CareRow,
        entry: &std::fs::DirEntry,
        meta: &std::fs::Metadata,
        child: Option<Scope>,
    ) -> Self {
        Self {
            logical: parent.logical,
            files: parent.files,
            allocated: parent.allocated,
            row: CareRow {
                name: label(&entry.file_name()),
                directory: meta.is_dir(),
                child,
                modified: meta
                    .modified()
                    .ok()
                    .and_then(|d| d.duration_since(std::time::UNIX_EPOCH).ok())
                    .and_then(|d| (d.as_millis() <= super::MAX_BYTES as u128).then_some(d.as_millis() as u64)),
                ..Default::default()
            },
        }
    }
}

pub(super) fn finish_part(preview: &mut Option<CareFolder>, part: &mut Option<Part>, parent: &CareRow) {
    if let (Some(preview), Some(mut part)) = (preview, part.take()) {
        part.row.files = parent.files - part.files;
        part.row.logical = parent.logical - part.logical;
        part.row.allocated = parent.allocated.zip(part.allocated).map(|(a, b)| a - b);
        preview.rows.push(part.row);
        if preview.rows.len() >= 2 * MAX_ROWS {
            trim(preview);
        }
    }
}

pub(super) fn trim(total: &mut CareFolder) {
    total
        .rows
        .sort_by(|a, b| b.logical.cmp(&a.logical).then_with(|| a.name.cmp(&b.name)));
    if total.rows.len() > MAX_ROWS {
        total.omitted = Some(total.omitted.unwrap_or(0) + total.rows.len() - MAX_ROWS);
        total.truncated = true;
        total.rows.truncate(MAX_ROWS);
    }
}

pub(super) fn add_part(parts: &mut Vec<u64>, size: u64) {
    if size != 0 {
        parts.push(size);
        parts.sort_unstable_by(|a, b| b.cmp(a));
        parts.truncate(6);
    }
}

#[cfg(windows)]
fn file_key(entry: &std::fs::DirEntry, meta: &std::fs::Metadata) -> Option<(u64, u64)> {
    use std::{fs::OpenOptions, os::windows::fs::OpenOptionsExt};
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_OPEN_NO_RECALL, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    };
    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_OPEN_NO_RECALL | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(entry.path())
        .ok()?;
    let checked = file.metadata().ok()?;
    if !super::ordinary(&checked)
        || !checked.is_file()
        || meta.len() != checked.len()
        || meta.modified().ok() != checked.modified().ok()
    {
        return None;
    }
    ff_export::Identity::of_file(&file)
        .ok()?
        .file_key()
        .filter(|(_, ino)| *ino != 0)
}

#[cfg(unix)]
fn file_key(_: &std::fs::DirEntry, meta: &std::fs::Metadata) -> Option<(u64, u64)> {
    super::key(meta)
}

pub(super) fn count_once(
    entry: &std::fs::DirEntry,
    meta: &std::fs::Metadata,
    seen: &mut std::collections::HashSet<(u64, u64)>,
    linked: &mut usize,
    skipped: &mut usize,
) -> bool {
    match file_key(entry, meta) {
        Some(id) if seen.insert(id) => true,
        Some(_) => {
            *linked += 1;
            false
        }
        None => {
            *skipped += 1;
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system_care::{measure, Budget};
    use std::fs;
    use tempfile::tempdir;
    #[test]
    fn drill_down_uses_only_the_listed_directory_and_releases_descendants() {
        let home = tempdir().unwrap();
        let other = tempdir().unwrap();
        let child = home.path().join("Projects");
        fs::create_dir(&child).unwrap();
        fs::write(child.join("Cargo.toml"), b"one").unwrap();
        fs::write(child.join("second"), b"two-two").unwrap();
        let reviews = Reviews::default();
        let parent = reviews.grant(home.path().into()).unwrap();
        let unrelated = reviews.grant(other.path().into()).unwrap();
        let mut report = measure(
            &Scope::new(home.path()).unwrap(),
            home.path(),
            &mut Budget::new(&AtomicBool::new(false)),
            true,
            true,
        )
        .unwrap();
        reviews.offer_children(&parent.grant, &mut report);
        assert_eq!(report.rows[0].parts.as_deref(), Some([7u64, 3].as_slice()));
        assert_eq!(report.rows[0].project, Some(true));
        let token = report.rows[0].token.as_deref().unwrap();
        assert!(reviews.enter(&unrelated.grant, token).is_err());
        assert!(reviews.enter(&parent.grant, "Projects").is_err());
        assert!(!serde_json::to_string(&report).unwrap().contains("Cargo.toml"));
        let nested = reviews.enter(&parent.grant, token).unwrap();
        assert_eq!(nested.name, "Projects");
        let preview = reviews.state().previews.remove(&nested.grant).unwrap();
        assert_eq!(preview.logical, 10);
        assert_eq!(preview.rows[0].name, "second");
        assert_eq!(preview.rows[1].logical, 3);
        assert!(reviews.reference(&parent.grant, true).unwrap());
        assert!(reviews.is_reference(&child.canonicalize().unwrap().join("second")));
        assert!(!reviews.is_reference(&other.path().canonicalize().unwrap().join("independent")));
        fs::rename(&child, home.path().join("moved")).unwrap();
        fs::create_dir(&child).unwrap();
        assert!(reviews.enter(&parent.grant, token).is_err());
        reviews.forget(&parent.grant);
        assert!(reviews.reference(&nested.grant, true).is_err());
        assert!(reviews.enter(&parent.grant, token).is_err());
        assert!(!reviews.is_reference(&child.join("second")));
    }

    #[test]
    fn a_fifth_review_waits_in_line_and_says_so_until_stop_or_its_turn() {
        let reviews = Reviews::default();
        for id in ["a", "b", "c", "d"] {
            reviews.begin(id, None).unwrap();
        }
        let waits = |id: &str| {
            let until = Instant::now() + Duration::from_secs(20);
            while reviews.progress(id, None).and_then(|p| p.waiting) != Some(true) {
                assert!(Instant::now() < until, "{id} never waited");
                std::thread::yield_now();
            }
        };
        let order = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            let run = |id: &'static str| {
                let (reviews, order) = (&reviews, &order);
                scope.spawn(move || {
                    reviews.task(id, None, |_, _| {
                        order.lock().unwrap().push(id);
                        Ok(())
                    })
                })
            };
            let stopped = run("stopped");
            waits("stopped");
            let second = run("second");
            waits("second");
            let third = run("third");
            waits("third");
            reviews.cancel("stopped");
            assert!(matches!(stopped.join().unwrap(), Err(FfError::Cancelled)));
            assert!(order.lock().unwrap().is_empty());
            drop(super::super::Turn {
                reviews: &reviews,
                id: "a",
            });
            assert!(second.join().unwrap().is_ok() && third.join().unwrap().is_ok());
        });
        assert_eq!(*order.lock().unwrap(), ["second", "third"]);
        assert_eq!(reviews.state().running.len(), 3);
    }

    #[test]
    fn progress_is_scoped_and_a_paused_walk_can_always_be_cancelled() {
        let reviews = Reviews::default();
        let (_, stop) = reviews.begin("one", None).unwrap();
        let (_, other) = reviews.begin("two", None).unwrap();
        let scan = reviews.state().running["one"].scan.clone();
        let mut budget = Budget::folder(&stop, &scan);
        for _ in 0..20_001 {
            assert!(budget.take());
        }
        scan.record(
            &CareFolder {
                files: 12,
                logical: 456,
                ..Default::default()
            },
            &CareRow::default(),
        );
        let shown = reviews.progress("one", Some(true)).unwrap();
        assert_eq!((shown.paused, shown.files, shown.logical), (true, 12, 456));
        assert_eq!(reviews.progress("two", None).unwrap().files, 0);
        std::thread::scope(|scope| {
            let task = scope.spawn(|| budget.take());
            std::thread::sleep(Duration::from_millis(10));
            reviews.cancel("one");
            assert!(!task.join().unwrap());
        });
        assert!(!other.load(Relaxed));
        assert!(reviews.progress("missing", None).is_none());
    }
}
