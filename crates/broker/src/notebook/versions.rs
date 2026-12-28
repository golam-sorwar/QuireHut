//! Previous note bodies stay with the chosen notebook. A version can be read
//! only through its owning note, and restoring still uses the normal save check.
use super::*;

const KEEP: usize = 50;
/// The text of a file from another program, as it was before the first change. It is kept for good.
const FIRST: &str = "00000000000000000000000000000000";
const AGE: Duration = Duration::from_secs(30 * 24 * 60 * 60);
#[derive(Serialize)]
pub(super) struct Version {
    key: String,
    modified: u64,
    title: String,
}
impl Book {
    fn history_dir(&self, id: &str, create: bool) -> Result<Option<PathBuf>> {
        if !is_id(id) {
            return Err(FfError::InputChanged);
        }
        let mut path = self.folder.clone();
        for part in [".versions", id] {
            if create {
                path = subfolder(&path, part)?;
            } else {
                path.push(part);
                if !path.try_exists()? {
                    return Ok(None);
                }
                check_folder(&path)?;
            }
        }
        Ok(Some(path))
    }

    fn snapshots(&self, id: &str) -> Result<Vec<(SystemTime, String, Identity)>> {
        let Some(dir) = self.history_dir(id, false)? else {
            return Ok(vec![]);
        };
        let mut items = Vec::new();
        for e in fs::read_dir(&dir)? {
            let item = e?;
            let name = item.file_name();
            let Some(key) = name
                .to_str()
                .and_then(|n| n.strip_prefix("snapshot-")?.strip_suffix(".md"))
                .filter(|k| is_id(k))
            else {
                continue;
            };
            if !item.file_type()?.is_file() {
                continue;
            }
            let identity = Identity::of_file(&open_regular(&item.path())?)?;
            let Some(modified) = identity.modified() else {
                continue;
            };
            items.push((modified, key.to_owned(), identity));
            if items.len() > 1000 {
                return Err(FfError::invalid("Check this note's versions folder."));
            }
        }
        items.sort_unstable_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
        let first = items.iter().position(|e| e.1 == FIRST).map(|i| items.remove(i));
        let now = SystemTime::now();
        for (i, (when, key, identity)) in items.iter().enumerate() {
            if i >= KEEP || now.duration_since(*when).unwrap_or_default() > AGE {
                let path = dir.join(format!("snapshot-{key}.md"));
                check_folder(&dir)?;
                // Never prune another file placed in this directory.
                if read_note(&path).is_ok_and(|(_, n)| n.id == id) {
                    identity.check(&path)?;
                    fs::remove_file(path)?;
                }
            }
        }
        items.truncate(KEEP);
        items.retain(|(when, _, _)| now.duration_since(*when).unwrap_or_default() <= AGE);
        items.extend(first);
        Ok(items)
    }

    pub(super) fn replace_note(
        &self,
        previous: &NoteFile,
        name: &str,
        bytes: &[u8],
        identity: &Identity,
    ) -> Result<PathBuf> {
        let path = self.folder.join(name);
        if path.symlink_metadata()?.permissions().readonly() {
            return Err(FfError::PermissionDenied);
        }
        identity.check(&path)?;
        let old = encoded(previous)?;
        if old == bytes {
            return write_file(&self.folder, name, bytes, Some(identity));
        }
        // Keep a durable copy before replacing the live note. A failed replacement
        // must never advance retention or displace a previously saved version.
        let dir = self.history_dir(&previous.id, true)?.ok_or(FfError::InputChanged)?;
        let foreign = previous.revision.starts_with("import-");
        let first = foreign && !dir.join(format!("snapshot-{FIRST}.md")).try_exists()?;
        let key = if first { FIRST.to_owned() } else { ff_jobs::id() };
        let snapshot = write_file(&dir, &format!("snapshot-{key}.md"), &old, None)?;
        let staged = Identity::of_file(&open_regular(&snapshot)?)?;
        match write_file(&self.folder, name, bytes, Some(identity)) {
            Ok(saved) => {
                // Pruning also runs on the next history read. A cleanup error
                // cannot turn a committed edit into a reported failure.
                let _ = self.snapshots(&previous.id);
                Ok(saved)
            }
            Err(error) => {
                if check_folder(&dir).is_ok() && staged.check(&snapshot).is_ok() {
                    let _ = fs::remove_file(snapshot);
                }
                Err(error)
            }
        }
    }

    pub(super) fn versions(&self, id: &str) -> Result<Vec<Version>> {
        self.current(id)?;
        let snapshots = self.snapshots(id)?;
        let Some(dir) = self.history_dir(id, false)? else {
            return Ok(vec![]);
        };
        let mut versions = vec![];
        for (_, key, _) in snapshots {
            let (_, n) = read_note(&dir.join(format!("snapshot-{key}.md")))?;
            if n.id == id {
                versions.push(Version {
                    key,
                    modified: n.modified,
                    title: n.title,
                });
            }
        }
        Ok(versions)
    }

    pub(super) fn read_version(&self, id: &str, key: &str) -> Result<NoteFile> {
        self.current(id)?;
        if !is_id(key) || !self.snapshots(id)?.iter().any(|e| e.1 == key) {
            return Err(FfError::InputChanged);
        }
        let dir = self.history_dir(id, false)?.ok_or(FfError::InputChanged)?;
        let (_, n) = read_note(&dir.join(format!("snapshot-{key}.md")))?;
        if n.id != id {
            return Err(FfError::InputChanged);
        }
        Ok(n)
    }
}
