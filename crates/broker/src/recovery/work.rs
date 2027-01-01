//! Work on a file that exists only as settings in the page, such as the edits of a picture or the fields of a new
//! form. What is kept belongs to one state of its file. It holds no pixels, no document and no copy of the file.
use super::{now, plain, read_up_to, write_review, Recovery, Unsaved};
use ff_core::{FfError, Result};
use ff_export::Identity;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};
use ts_rs::TS;

/// Most settings that are kept, which is room for about 45,000 points of a brush.
pub(crate) const MOST: usize = 2 << 20;
/// Quotation marks take twice the room inside a record. The rest is for the places of the files.
const RECORD: u64 = 2 * MOST as u64 + (64 << 10);
type Fields = serde_json::Map<String, serde_json::Value>;
/// Pictures that are laid over or behind another one.
pub(crate) const FILES: usize = 8;

/// What the settings belong to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "kebab-case")]
pub enum WorkKind {
    Picture,
    Form,
}
/// Settings of the page, and the further files they name by their number.
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export, optional_fields)]
#[serde(deny_unknown_fields)]
pub struct PageWork {
    pub kind: WorkKind,
    /// The page wrote it and checks it again. It is never read here.
    pub data: String,
    #[serde(default)]
    pub extras: Vec<String>,
}
/// Whether the settings would come back after an unexpected end, or why not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "kebab-case")]
pub enum WorkKept {
    Kept,
    /// Keeping unfinished work is turned off.
    Off,
    /// The file, or one laid over it, goes away together with this run.
    NoFile,
    Protected,
    Changed,
    TooLarge,
}

/// One state of a file.
#[derive(Serialize, Deserialize)]
pub(crate) struct Original {
    pub path: PathBuf,
    pub identity: Identity,
}
impl Original {
    pub fn name(&self) -> String {
        self.path
            .file_name()
            .map_or_else(|| "File".into(), |n| n.to_string_lossy().into_owned())
    }
    /// A drive may have another number after a new start. Length and time still have to agree.
    pub fn is(&self, now: &Identity) -> bool {
        *now == self.identity || now.looks_like(&self.identity)
    }
}
#[derive(Serialize, Deserialize)]
pub(crate) struct KeptWork {
    pub kind: WorkKind,
    pub original: Original,
    pub extras: Vec<Original>,
    pub data: String,
    /// Seconds since 1970.
    pub when: u64,
}

fn read(path: &Path) -> Option<KeptWork> {
    // A link could lead to any file of this computer.
    path.symlink_metadata().ok().filter(|m| m.is_file())?;
    read_up_to::<KeptWork>(path, RECORD).filter(|w| w.data.len() <= MOST && w.extras.len() <= FILES)
}

impl Recovery {
    fn work_file(&self, s: &str) -> PathBuf {
        self.own().join(format!("{s}.draft"))
    }
    pub(crate) fn keep_work(&self, s: &str, mut w: KeptWork) -> Result<()> {
        self.ready()?;
        w.when = now();
        write_review(&self.work_file(s), &w, RECORD)
    }
    /// Only the settings of the page. Edits of the same document stay.
    pub(crate) fn drop_work(&self, s: &str) -> Result<()> {
        if !plain(s) {
            return Err(FfError::invalid("unsaved document"));
        }
        match fs::remove_file(self.work_file(s)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
        // Only succeeds once the folders are empty.
        let _ = fs::remove_dir(self.own());
        let _ = fs::remove_dir(&self.root);
        Ok(())
    }
    pub(crate) fn has_work(&self, id: &str) -> bool {
        self.split(id)
            .is_ok_and(|(dir, s)| dir.join(format!("{s}.draft")).is_file())
    }
    pub(crate) fn work(&self, id: &str) -> Result<KeptWork> {
        let (dir, s) = self.split(id)?;
        read(&dir.join(format!("{s}.draft"))).ok_or_else(|| FfError::invalid("the kept changes can't be read"))
    }
    pub(super) fn work_shown(file: &Path, id: String) -> Option<Unsaved> {
        let w = read(file)?;
        Some(Unsaved {
            id,
            name: w.original.name(),
            kind: Some(w.kind),
            changes: 0,
            when: w.when.saturating_mul(1000),
        })
    }
    /// Removes what runs that are over left half written, and settings that can never be read again. They hold
    /// parts of somebody's work, and nothing would ever offer to discard them.
    pub(crate) fn prune(&self, work: &Path) {
        for run in fs::read_dir(&self.root).into_iter().flatten().flatten() {
            let name = run.file_name().to_string_lossy().into_owned();
            let over = plain(&name) && name != self.run && run.file_type().is_ok_and(|t| t.is_dir());
            if !over || ff_jobs::notes::goes_on(&work.join(&name)) {
                continue;
            }
            for f in fs::read_dir(run.path()).into_iter().flatten().flatten() {
                let file = f.file_name().to_string_lossy().into_owned();
                let half = file.starts_with('.') && file.ends_with(".tmp");
                // A record that is whole but unknown may come from a newer version, and one that can't be read just
                // now may be fine at the next start.
                let large = fs::metadata(f.path()).is_ok_and(|m| m.len() > RECORD);
                let cut = || fs::read(f.path()).is_ok_and(|b| serde_json::from_slice::<Fields>(&b).is_err());
                let broken = || large || cut();
                if half || (file.ends_with(".draft") && broken()) {
                    let _ = fs::remove_file(f.path());
                }
            }
            let _ = fs::remove_dir(run.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some(path: &Path, data: &str) -> KeptWork {
        KeptWork {
            kind: WorkKind::Picture,
            original: Original {
                path: path.into(),
                identity: Identity::of(path).unwrap(),
            },
            extras: vec![],
            data: data.into(),
            when: 0,
        }
    }

    #[test]
    fn settings_of_a_page_are_private_bounded_and_kept_for_each_document() {
        let d = tempfile::tempdir().unwrap();
        let photo = d.path().join("photo.png");
        fs::write(&photo, b"pixels").unwrap();
        let r = Recovery::new(d.path(), "run1");
        r.keep_work("s1", some(&photo, "one")).unwrap();
        r.keep_work("s2", some(&photo, "two")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: PathBuf| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!((mode(r.work_file("s1")), mode(r.own())), (0o600, 0o700));
        }
        // What does not fit leaves the last state that did.
        assert!(r.keep_work("s1", some(&photo, &"\"".repeat(3 * MOST))).is_err());
        let next = Recovery::new(d.path(), "run2");
        assert_eq!(next.work("run1/s1").unwrap().data, "one");
        assert_eq!(next.work("run1/s2").unwrap().data, "two");
        assert!(next.work("../run1/s1").is_err() && r.drop_work("../run1/s1").is_err());
        r.drop_work("s1").unwrap();
        let left = next.list(&d.path().join("work"));
        assert_eq!((left.len(), left[0].id.as_str()), (1, "run1/s2"));
        assert_eq!(
            (left[0].name.as_str(), left[0].kind),
            ("photo.png", Some(WorkKind::Picture))
        );
        r.drop_work("s2").unwrap();
        assert!(!r.root().exists());
    }

    #[test]
    fn a_damaged_or_foreign_record_is_never_offered() {
        let d = tempfile::tempdir().unwrap();
        let photo = d.path().join("photo.png");
        fs::write(&photo, b"pixels").unwrap();
        let work = d.path().join("work");
        let r = Recovery::new(d.path(), "run1");
        r.keep_work("good", some(&photo, "{}")).unwrap();
        let whole = fs::read_to_string(r.work_file("good")).unwrap();
        fs::write(r.work_file("cut"), &whole[..whole.len() / 2]).unwrap();
        fs::write(r.work_file("newer"), whole.replace("\"picture\"", "\"sculpture\"")).unwrap();
        fs::write(r.work_file("large"), vec![b' '; RECORD as usize + 1]).unwrap();
        fs::write(r.own().join(".0.tmp"), "half").unwrap();
        let long = whole.replace("\"data\":\"{}\"", &format!("\"data\":\"{}\"", "x".repeat(MOST + 1)));
        fs::write(r.work_file("long"), long).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(r.work_file("good"), r.work_file("link")).unwrap();
        let next = Recovery::new(d.path(), "run2");
        let ids: Vec<_> = next.list(&work).into_iter().map(|u| u.id).collect();
        assert_eq!(ids, ["run1/good"]);
        for id in ["cut", "newer", "large", "long", "link"] {
            assert!(next.work(&format!("run1/{id}")).is_err(), "{id}");
        }
        // The files of a run that still works are its own.
        fs::create_dir_all(work.join("run1")).unwrap();
        let held = fs::File::create(work.join("run1/lock")).unwrap();
        held.try_lock().unwrap();
        next.prune(&work);
        assert!(r.own().join(".0.tmp").exists());
        held.unlock().unwrap();
        next.prune(&work);
        let there = |n: &str| r.work_file(n).symlink_metadata().is_ok();
        assert!(there("good") && there("newer"));
        assert!(!there("cut") && !there("large") && !r.own().join(".0.tmp").exists());
        next.forget("run1/newer").unwrap();
        assert!(!there("newer"));
    }
}
