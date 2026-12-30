//! Opt-in local observations. No file grants, command lines or paths cross the bridge.
use ff_core::{FfError, Result};
use serde::Serialize;
use std::{
    fs::{self, Metadata},
    path::{Component, Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use ts_rs::TS;

#[cfg_attr(target_os = "linux", path = "insight/linux.rs")]
#[cfg_attr(target_os = "macos", path = "insight/mac.rs")]
#[cfg_attr(windows, path = "insight/windows.rs")]
mod native;

pub(super) fn local_mount(path: &Path) -> bool {
    native::local_mount(path)
}

#[derive(Debug, Default, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareFileUse {
    name: String,
    applications: Vec<String>,
    partial: bool,
    volume: bool,
}

impl CareFileUse {
    fn record(&mut self, name: Option<String>) {
        let Some(name) = name.filter(|n| super::apps::displayable(n)) else {
            self.partial = true;
            return;
        };
        if !self.applications.contains(&name) {
            if self.applications.len() >= 24 {
                self.partial = true;
            } else {
                self.applications.push(name);
            }
        }
    }
}

#[derive(Debug, Default, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareBackup {
    recorded_at: Option<u64>,
    source: String,
    snapshot: bool,
}

impl CareBackup {
    fn observed(source: &str, snapshot: bool, ms: Option<u64>) -> Self {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        if let Some(at) = ms.filter(|at| *at >= 946_684_800_000 && u128::from(*at) <= now) {
            return Self {
                recorded_at: Some(at),
                source: source.into(),
                snapshot,
            };
        }
        Self::default()
    }
}

// One outstanding lookup per feature, even if an OS API stalls after the UI timeout.
pub(super) fn bounded<T: Send + 'static>(
    busy: &'static AtomicBool,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    struct Active(&'static AtomicBool);
    impl Drop for Active {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Release);
        }
    }
    if busy.swap(true, Ordering::AcqRel) {
        return None;
    }
    let guard = Active(busy);
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .spawn(move || {
            let outcome = work();
            drop(guard);
            let _ = tx.send(outcome);
        })
        .ok()?;
    rx.recv_timeout(Duration::from_secs(3)).ok()
}

/// Only positive evidence is meaningful. A missing signal does not rule out another drive.
pub(crate) fn external_drive() -> Option<bool> {
    static BUSY: AtomicBool = AtomicBool::new(false);
    bounded(&BUSY, native::external_drive).filter(|found| *found)
}

pub(crate) fn backup() -> CareBackup {
    static BUSY: AtomicBool = AtomicBool::new(false);
    bounded(&BUSY, native::backup).unwrap_or_default()
}

fn unavailable() -> FfError {
    FfError::invalid("Could not check this selection. Choose an available local file or drive.")
}

pub(crate) fn file_use(paths: Vec<PathBuf>) -> Result<Option<CareFileUse>> {
    if paths.len() > 1 {
        return Err(unavailable());
    }
    selected(paths.into_iter().next(), false)
}

pub(crate) fn volume_use(folder: Option<PathBuf>) -> Result<Option<CareFileUse>> {
    selected(folder, true)
}

fn selected(path: Option<PathBuf>, volume: bool) -> Result<Option<CareFileUse>> {
    static BUSY: AtomicBool = AtomicBool::new(false);
    let Some(path) = path else { return Ok(None) };
    bounded(&BUSY, move || inspect(&path, volume))
        .flatten()
        .map(Some)
        .ok_or_else(unavailable)
}

// Verify the mount before touching the selected path. Reject cloud placeholders,
// links and reparse points on every component, including the selected item.
fn local(path: &Path) -> Option<Metadata> {
    if !path.is_absolute()
        || path.components().count() > 64
        || path
            .components()
            .any(|c| matches!(c, Component::ParentDir) || super::duplicates::managed(c.as_os_str()))
        || !native::local_mount(path)
    {
        return None;
    }
    let mut item = None;
    for ancestor in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let meta = fs::symlink_metadata(ancestor).ok()?;
        if !super::ordinary(&meta) || meta.is_symlink() {
            return None;
        }
        item = Some(meta);
    }
    item
}

fn inspect(path: &Path, volume: bool) -> Option<CareFileUse> {
    let before = local(path)?;
    if before.is_dir() != volume {
        return None;
    }
    let mut report = CareFileUse {
        name: if volume {
            "Selected drive".into()
        } else {
            super::label(path.file_name()?)
        },
        volume,
        ..Default::default()
    };
    native::applications(path, &before, &mut report)?;
    let after = local(path)?;
    if after.is_dir() != volume
        || super::key(&before) != super::key(&after)
        || before.created().ok() != after.created().ok()
    {
        return None;
    }
    report.applications.sort_unstable();
    Some(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_selection_and_hides_paths() {
        assert!(file_use(vec![]).unwrap().is_none());
        assert!(volume_use(None).unwrap().is_none());
        assert!(file_use(vec!["a".into(), "b".into()]).is_err());
        assert!(inspect(Path::new("../private"), false).is_none());
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().canonicalize().unwrap();
        assert!(inspect(&dir, false).is_none());
        let cloud = dir.join("secret.icloud");
        fs::write(&cloud, b"").unwrap();
        assert!(inspect(&cloud, false).is_none());
        #[cfg(unix)]
        {
            let link = dir.join("alias");
            std::os::unix::fs::symlink(cloud, &link).unwrap();
            assert!(local(&link).is_none());
        }
    }

    #[cfg(unix)]
    #[test]
    fn identifies_an_open_local_fixture_without_disclosing_its_path() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().canonicalize().unwrap();
        // Sandboxed runners can supply a virtual/network temp volume. Never probe that mount.
        if !native::local_mount(&dir) {
            assert!(local(&dir).is_none());
            return;
        }
        let path = dir.join("fixture.txt");
        let open = fs::File::create(&path).unwrap();
        #[cfg(target_os = "linux")]
        {
            use std::os::fd::AsRawFd;
            let info = fs::read_to_string(format!("/proc/self/fdinfo/{}", open.as_raw_fd())).unwrap();
            if !info.lines().any(|line| line.starts_with("ino:")) {
                return; // Older kernels cannot identify a file from fdinfo.
            }
        }
        let report = inspect(&path, false).unwrap();
        assert!(!report.applications.is_empty());
        assert_eq!(report.name, "fixture.txt");
        assert!(!serde_json::to_string(&report)
            .unwrap()
            .contains(dir.to_string_lossy().as_ref()));
        drop(open);
    }

    // Programs close other files all the time. That must not hide the one that was asked about.
    #[cfg(unix)]
    #[test]
    fn an_app_that_keeps_closing_other_files_is_still_found() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().canonicalize().unwrap();
        if !native::local_mount(&dir) {
            return;
        }
        let other = dir.join("other.txt");
        fs::write(&other, b"").unwrap();
        // The system looks at the files in the order of their numbers. Free lower ones for those that close.
        let earlier = (0..64).map(|_| fs::File::open(&other).unwrap()).collect::<Vec<_>>();
        let path = dir.join("fixture.txt");
        let _open = fs::File::create(&path).unwrap();
        drop(earlier);
        #[cfg(target_os = "linux")]
        {
            use std::os::fd::AsRawFd;
            let info = fs::read_to_string(format!("/proc/self/fdinfo/{}", _open.as_raw_fd())).unwrap();
            if !info.lines().any(|line| line.starts_with("ino:")) {
                return; // Older kernels cannot identify a file from fdinfo.
            }
        }
        let stop = AtomicBool::new(false);
        let missed = std::thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| {
                    while !stop.load(Ordering::Relaxed) {
                        drop((0..32).map(|_| fs::File::open(&other)).collect::<Vec<_>>());
                    }
                });
            }
            let missed = (0..60)
                .filter(|_| inspect(&path, false).is_none_or(|report| report.applications.is_empty()))
                .count();
            stop.store(true, Ordering::Relaxed);
            missed
        });
        assert_eq!(missed, 0);
    }

    #[test]
    fn names_are_bounded_safe_and_unique() {
        let mut report = CareFileUse::default();
        for name in ["App", "App", "app --token", "/home/alice", "line\nbreak", "D:\\file"] {
            report.record(Some(name.into()));
        }
        assert_eq!(report.applications, ["App"]);
        assert!(report.partial);
        for n in 0..40 {
            report.record(Some(format!("App {n}")));
        }
        assert_eq!(report.applications.len(), 24);
    }

    #[test]
    fn unknown_or_future_dates_do_not_advertise_a_backup() {
        for timestamp in [None, Some(0), Some(u64::MAX)] {
            let result = CareBackup::observed("Example", true, timestamp);
            assert!(result.recorded_at.is_none() && result.source.is_empty() && !result.snapshot);
        }
        let result = CareBackup::observed("Example", true, Some(1_600_000_000_000));
        assert!(result.snapshot && result.recorded_at.is_some());
    }
}
