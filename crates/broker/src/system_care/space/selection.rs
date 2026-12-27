//! A short-lived reference to a visible file. This is not a read grant:
//! the caller still needs a fresh grant for the exact containing directory.
use super::{hidden, label, managed, ordinary, unavailable, CareRow, CareSlice, Scope};
use ff_core::{FfError, Result};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, Metadata},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        LazyLock, Mutex,
    },
    time::{Duration, Instant, SystemTime},
};

struct Choice {
    relative: PathBuf,
    size: u64,
    modified: SystemTime,
    id: (u64, u64),
}
struct Session {
    root: Scope,
    expires: Instant,
    files: HashMap<String, Choice>,
}
// A revoke followed immediately by a re-grant still cancels work that began
// under the older decision. It cannot republish its old file selections.
static REVISION: AtomicUsize = AtomicUsize::new(0);
pub(super) fn revision() -> usize {
    REVISION.load(Ordering::Acquire)
}
static ACTIVE: LazyLock<Mutex<Option<Session>>> = LazyLock::new(|| Mutex::new(None));

pub(crate) fn forget_selections() {
    let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
    REVISION.fetch_add(1, Ordering::AcqRel);
    *active = None;
}

#[cfg(unix)]
fn key(_: &Path, m: &Metadata) -> Option<(u64, u64)> {
    super::super::key(m)
}
#[cfg(windows)]
fn key(path: &Path, m: &Metadata) -> Option<(u64, u64)> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_OPEN_NO_RECALL, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    };
    let f = fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_OPEN_NO_RECALL | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .ok()?;
    let current = f.metadata().ok()?;
    if !ordinary(&current)
        || !current.is_file()
        || current.len() != m.len()
        || current.modified().ok() != m.modified().ok()
    {
        return None;
    }
    ff_export::Identity::of_file(&f)
        .ok()?
        .file_key()
        .filter(|(_, n)| *n != 0)
}

#[derive(Default)]
pub(super) struct Choices(BTreeMap<&'static str, Vec<(CareSlice, Choice)>>);
impl Choices {
    pub(super) fn offer(
        &mut self,
        category: &'static str,
        home: &Path,
        relative: &Path,
        m: &Metadata,
        allocated: u64,
        modified: Option<u64>,
    ) {
        let candidates = self.0.entry(category).or_default();
        if candidates.len() >= 24
            && candidates
                .last()
                .is_some_and(|(s, _)| s.allocated.unwrap_or(0) >= allocated)
        {
            return;
        }
        let (Ok(time), Some(id), Some(name)) = (m.modified(), key(&home.join(relative), m), relative.file_name())
        else {
            return;
        };
        let slice = CareSlice {
            name: label(name),
            allocated: Some(allocated),
            logical: m.len(),
            modified,
            files: 1,
            selection: None,
        };
        let entry = Choice {
            relative: relative.to_owned(),
            size: m.len(),
            modified: time,
            id,
        };
        candidates.push((slice, entry));
        candidates.sort_by_key(|(s, _)| std::cmp::Reverse(s.allocated));
        candidates.truncate(24);
    }

    pub(super) fn publish(
        self,
        home: &Scope,
        rows: &mut BTreeMap<&'static str, CareRow>,
        started: usize,
    ) -> Result<()> {
        let mut files = HashMap::new();
        for (category, entries) in self.0 {
            let Some(row) = rows.get_mut(category) else { continue };
            let largest = row.largest.get_or_insert_default();
            for (mut slice, entry) in entries {
                let token = ff_jobs::id();
                slice.selection = Some(token.clone());
                files.insert(token, entry);
                largest.push(slice);
            }
        }
        let session = Session {
            root: home.clone(),
            expires: Instant::now() + Duration::from_secs(600),
            files,
        };
        let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        if started != revision() {
            return Err(FfError::Cancelled);
        }
        *active = Some(session);
        Ok(())
    }
}

impl Session {
    fn resolve(&self, tokens: &[String], granted: &Path) -> Result<Vec<PathBuf>> {
        if Instant::now() >= self.expires || tokens.is_empty() || tokens.len() > 32 || !granted.is_absolute() {
            return Err(unavailable());
        }
        if !super::super::insight::local_mount(granted)
            || granted
                .ancestors()
                .any(|part| !fs::symlink_metadata(part).is_ok_and(|m| ordinary(&m) && m.is_dir()))
        {
            return Err(unavailable());
        }
        let granted = granted.canonicalize().map_err(|_| unavailable())?;
        self.root.root.check()?;
        let mut paths = Vec::new();
        let mut used = HashSet::new();
        for token in tokens {
            let item = self.files.get(token).ok_or_else(unavailable)?;
            let absolute = self.root.path.join(&item.relative);
            if !used.insert(item.id) || absolute.parent() != Some(granted.as_path()) {
                return Err(unavailable());
            }
            let mut path = self.root.path.clone();
            for part in item.relative.iter() {
                path.push(part);
                let m = fs::symlink_metadata(&path).map_err(|_| FfError::InputChanged)?;
                if managed(part) || !ordinary(&m) || hidden::invisible(&m) || !self.root.accepts(&path, &m) {
                    return Err(FfError::InputChanged);
                }
                if path == absolute {
                    if !m.is_file()
                        || key(&path, &m) != Some(item.id)
                        || m.len() != item.size
                        || m.modified().ok() != Some(item.modified)
                        || path.canonicalize().ok().as_ref() != Some(&path)
                    {
                        return Err(FfError::InputChanged);
                    }
                } else if !m.is_dir() {
                    return Err(FfError::InputChanged);
                }
            }
            paths.push(absolute);
        }
        self.root.root.check()?;
        Ok(paths)
    }
}

pub(crate) fn selected_files(tokens: &[String], granted: &Path) -> Result<Vec<PathBuf>> {
    let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
    if active.as_ref().is_some_and(|s| Instant::now() >= s.expires) {
        *active = None;
    }
    active.as_ref().ok_or_else(unavailable)?.resolve(tokens, granted)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_parent_is_required_and_changed_or_replaced_files_are_rejected() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().canonicalize().unwrap();
        let folder = home.join("Downloads");
        fs::create_dir(&folder).unwrap();
        let file = folder.join("picture.jpg");
        fs::write(&file, b"local").unwrap();
        let m = fs::symlink_metadata(&file).unwrap();
        let choice = Choice {
            relative: PathBuf::from("Downloads").join("picture.jpg"),
            size: m.len(),
            modified: m.modified().unwrap(),
            id: key(&file, &m).unwrap(),
        };
        let mut session = Session {
            root: Scope::new(&home).unwrap(),
            expires: Instant::now() + Duration::from_secs(600),
            files: HashMap::from([("abc".into(), choice)]),
        };
        let tokens = ["abc".to_string()];
        assert!(matches!(
            Choices::default().publish(&session.root, &mut BTreeMap::new(), revision().wrapping_sub(1)),
            Err(FfError::Cancelled)
        ));
        assert_eq!(session.resolve(&tokens, &folder).unwrap(), vec![file.clone()]);
        assert!(session.resolve(&tokens, &home).is_err());
        assert!(session.resolve(&["forged".into()], &folder).is_err());
        assert!(session.resolve(&["abc".into(), "abc".into()], &folder).is_err());
        fs::write(&file, b"local change").unwrap();
        assert!(session.resolve(&tokens, &folder).is_err());
        fs::rename(&file, folder.join("old.jpg")).unwrap();
        fs::write(&file, b"other").unwrap();
        assert!(session.resolve(&tokens, &folder).is_err());
        session.expires = Instant::now();
        assert!(session.resolve(&tokens, &folder).is_err());
        #[cfg(unix)]
        {
            fs::rename(&file, folder.join("new.jpg")).unwrap();
            std::os::unix::fs::symlink(folder.join("old.jpg"), &file).unwrap();
            session.expires = Instant::now() + Duration::from_secs(600);
            assert!(session.resolve(&tokens, &folder).is_err());
        }
    }
}
