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
/// Takes out the versions that go, from a list with the newest first. A note is saved at every short pause, so the
/// oldest ones can't simply go: a few minutes of writing would push out the version of the day before. The one goes
/// that leaves the smallest hole for its age, so versions lie close together lately and further apart before.
fn thin<T>(items: &mut Vec<(SystemTime, String, T)>, now: SystemTime) -> Vec<(SystemTime, String, T)> {
    let age = |when: SystemTime| now.duration_since(when).unwrap_or_default();
    let fresh = items.iter().take_while(|item| age(item.0) <= AGE).count();
    let mut gone = items.split_off(fresh);
    while items.len() > KEEP {
        let hole = |i: &usize| {
            let gap = age(items[i + 1].0).saturating_sub(age(items[i - 1].0));
            gap.as_secs_f64() / (age(items[*i].0).as_secs_f64() + 1.0)
        };
        let Some(at) = (1..items.len() - 1).min_by(|a, b| hole(a).total_cmp(&hole(b))) else {
            break;
        };
        gone.push(items.remove(at));
    }
    gone
}
/// The name of a new version. It begins with the time, and no two of one run begin alike, so versions saved within
/// one step of the clock of files stay in the order they were saved in. On Windows such a step can be 16 ms long.
fn key() -> String {
    static LAST: Mutex<u64> = Mutex::new(0);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let now = u64::try_from(now.as_nanos()).unwrap_or(u64::MAX);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    *last = now.max(last.saturating_add(1));
    format!("{:016x}{}", *last, &ff_jobs::id()[..16])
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
        for (_, key, identity) in thin(&mut items, SystemTime::now()) {
            let path = dir.join(format!("snapshot-{key}.md"));
            check_folder(&dir)?;
            // Never prune another file placed in this directory.
            if read_note(&path).is_ok_and(|(_, n)| n.id == id) {
                identity.check(&path)?;
                fs::remove_file(path)?;
            }
        }
        items.extend(first);
        Ok(items)
    }

    pub(super) fn replace_note(
        &self,
        previous: &NoteFile,
        name: &str,
        bytes: &[u8],
        identity: &Identity,
        staged: Option<(&Path, &Identity)>,
    ) -> Result<PathBuf> {
        let path = self.folder.join(name);
        if path.symlink_metadata()?.permissions().readonly() {
            return Err(FfError::PermissionDenied);
        }
        identity.check(&path)?;
        let old = encoded(previous)?;
        let put = || match staged {
            Some(staged) => settle(staged, &self.folder, name, Some(identity)),
            None => write_file(&self.folder, name, bytes, Some(identity)),
        };
        if old == bytes {
            return put();
        }
        // Keep a durable copy before replacing the live note. A failed replacement
        // must never advance retention or displace a previously saved version.
        let dir = self.history_dir(&previous.id, true)?.ok_or(FfError::InputChanged)?;
        let first = is_foreign(previous) && !dir.join(format!("snapshot-{FIRST}.md")).try_exists()?;
        let key = if first { FIRST.to_owned() } else { key() };
        let snapshot = write_file(&dir, &format!("snapshot-{key}.md"), &old, None)?;
        let kept = Identity::of_file(&open_regular(&snapshot)?)?;
        match put() {
            Ok(saved) => {
                // Pruning also runs on the next history read. A cleanup error
                // cannot turn a committed edit into a reported failure.
                let _ = self.snapshots(&previous.id);
                Ok(saved)
            }
            Err(error) => {
                if check_folder(&dir).is_ok() && kept.check(&snapshot).is_ok() {
                    let _ = fs::remove_file(snapshot);
                }
                Err(error)
            }
        }
    }

    /// Whose folder holds the history of a note, and the title its entries need. A note without an id of its own has
    /// none yet, unless it shares one with another note. Then the titles say which entry belongs to which.
    fn history_of(&self, id: &str) -> Result<Option<(String, Option<String>)>> {
        let note = self.current(id)?.2;
        if !is_foreign(&note) {
            return Ok(Some((note.id, None)));
        }
        let shared = self.cache.get(&note.id).and_then(|e| e.shared.clone());
        Ok(shared.map(|id| (id, Some(note.title))))
    }

    /// Titles of notes that still share this id. Their entries are not this note's.
    fn others(&self, id: &str) -> Vec<&str> {
        let own = self.cache.get(id).map(|e| e.preview.title.as_str());
        let all = self.cache.values().filter(|e| e.shared.as_deref() == Some(id));
        all.map(|e| e.preview.title.as_str())
            .filter(|t| Some(*t) != own)
            .collect()
    }

    fn entries(&self, id: &str) -> Result<Vec<(String, NoteFile)>> {
        let Some((home, title)) = self.history_of(id)? else {
            return Ok(vec![]);
        };
        let Some(dir) = self.history_dir(&home, false)? else {
            return Ok(vec![]);
        };
        let others = self.others(&home);
        let mut list = vec![];
        for (_, key, _) in self.snapshots(&home)? {
            let (_, note) = read_note(&dir.join(format!("snapshot-{key}.md")))?;
            let own = match &title {
                Some(title) => note.title == *title,
                None => !others.contains(&note.title.as_str()),
            };
            if note.id == home && own {
                list.push((key, note));
            }
        }
        Ok(list)
    }

    pub(super) fn versions(&self, id: &str) -> Result<Vec<Version>> {
        let version = |(key, n): (String, NoteFile)| Version {
            key,
            modified: n.modified,
            title: n.title,
        };
        Ok(self.entries(id)?.into_iter().map(version).collect())
    }

    pub(super) fn read_version(&self, id: &str, key: &str) -> Result<NoteFile> {
        let found = self.entries(id)?.into_iter().find(|(k, _)| k == key);
        let mut note = found.ok_or(FfError::InputChanged)?.1;
        note.id = id.to_owned();
        Ok(note)
    }

    /// Copies what belongs to a note that shared its id into a history of its own. Gives the entries it copied.
    pub(super) fn take_history(&self, id: &str, title: &str, to: &str) -> Result<Vec<PathBuf>> {
        let Some(home) = self.cache.get(id).and_then(|e| e.shared.clone()) else {
            return Ok(vec![]);
        };
        let Some(from) = self.history_dir(&home, false)? else {
            return Ok(vec![]);
        };
        let mut taken = vec![];
        for (key, mut note) in self.entries(id)? {
            debug_assert_eq!(note.title, title);
            let name = format!("snapshot-{key}.md");
            let source = from.join(&name);
            let modified = Identity::of(&source)?.modified();
            note.id = to.to_owned();
            let dir = self.history_dir(to, true)?.ok_or(FfError::InputChanged)?;
            write_at(&dir, &name, &encoded(&note)?, None, modified)?;
            taken.push(source);
        }
        Ok(taken)
    }

    /// Nothing was saved, so a history that was only just begun goes again. The entries are still where they were.
    pub(super) fn give_back(&self, id: &str) {
        let Ok(Some(dir)) = self.history_dir(id, false) else {
            return;
        };
        for item in fs::read_dir(&dir).into_iter().flatten().flatten() {
            if read_note(&item.path()).is_ok_and(|(_, n)| n.id == id) {
                let _ = fs::remove_file(item.path());
            }
        }
        let _ = fs::remove_dir(dir);
    }

    /// Entries that were copied leave the shared history, unless its own note has the same title and may own them.
    pub(super) fn let_go(&self, home: Option<&str>, title: &str, taken: Vec<PathBuf>) {
        let Some(owner) = home.and_then(|id| self.cache.get(id)) else {
            return;
        };
        if owner.preview.title != title {
            for path in taken {
                let _ = fs::remove_file(path);
            }
        }
    }
}
