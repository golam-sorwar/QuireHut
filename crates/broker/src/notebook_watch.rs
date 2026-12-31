//! Notices when a file of the notebook changes, so that the page reads the notes again only then.
//! Looks at names, sizes and times. The notes themselves stay closed.
use crate::{settings, store::Broker, Event};
use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        Weak,
    },
    time::{Duration, Instant},
};

const EVERY: Duration = Duration::from_secs(1);
/// A folder on a slow drive is asked less often, so that looking takes at most one part in 200 of the time.
const SHARE: u32 = 200;
const LONGEST: Duration = Duration::from_secs(60);
/// More entries than this are not looked through. The page then reads the notebook at long intervals instead.
const ENTRIES: usize = 60_000;
/// A folder that never rests, such as one that is being synchronised, is still told about after this many looks.
const PATIENCE: u8 = 5;

/// Set once the notes were opened in this run. Until then nobody waits for news, and the folder may be on a drive
/// that sleeps.
#[derive(Default)]
pub(crate) struct Watched(AtomicBool);
impl Watched {
    pub(crate) fn begin(&self) {
        self.0.store(true, Relaxed);
    }
}

#[derive(Default)]
struct Look {
    folder: PathBuf,
    /// What the page knows, or was told about.
    told: Option<u64>,
    /// A change that was seen once and may still be going on.
    seen: Option<u64>,
    waited: u8,
}
impl Look {
    /// Whether to tell the page. Several files that change together, and one that is written in parts, are one change.
    fn news(&mut self, folder: &Path, now: Option<u64>) -> bool {
        if self.folder != folder {
            // Something may have changed between the reading of the page and this first look, so it reads once more.
            *self = Self {
                folder: folder.to_path_buf(),
                seen: now,
                ..Self::default()
            };
            return false;
        }
        // A drive that is away is not an empty notebook.
        if now.is_none() {
            return false;
        }
        if now == self.told {
            (self.seen, self.waited) = (None, 0);
            return false;
        }
        if now != self.seen && self.waited < PATIENCE {
            self.seen = now;
            self.waited += 1;
            return false;
        }
        (self.told, self.seen, self.waited) = (now, None, 0);
        true
    }
}

/// One number for the state of all notes. Nothing when the folder cannot be read or is too large to look through.
fn state(folder: &Path) -> Option<u64> {
    let (mut all, mut left) = (0u64, ENTRIES);
    for (part, dir) in [folder.to_path_buf(), folder.join("Deleted")].iter().enumerate() {
        let items = match fs::read_dir(dir) {
            Ok(items) => items,
            Err(e) if part == 1 && e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return None,
        };
        for item in items {
            left = left.checked_sub(1)?;
            let item = item.ok()?;
            let name = item.file_name();
            if !Path::new(&name)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("md"))
            {
                continue;
            }
            // A file can go away between the list and this question. The next look sees that.
            let Ok(facts) = item.metadata() else { continue };
            let mut one = DefaultHasher::new();
            (part, name, facts.len(), facts.modified().ok()).hash(&mut one);
            // A folder lists its files in any order.
            all = all.wrapping_add(one.finish());
        }
    }
    Some(all)
}

pub(crate) fn run(b: Weak<Broker>) {
    let (mut look, mut rest) = (Look::default(), EVERY);
    loop {
        std::thread::sleep(rest);
        let Some(b) = b.upgrade() else { return };
        rest = EVERY;
        if !b.notebook_watch.0.load(Relaxed) {
            continue;
        }
        let Some(folder) = settings::read::<PathBuf>(&b.config().join("notebook.json")) else {
            continue;
        };
        let began = Instant::now();
        let now = state(&folder);
        rest = (began.elapsed() * SHARE).clamp(EVERY, LONGEST);
        if look.news(&folder, now) {
            b.shell.emit(Event::NotebookChanged);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn several_files_that_change_together_are_told_once() {
        let dir = tempfile::tempdir().unwrap();
        let at = |n: &str| dir.path().join(n);
        fs::write(at("a.md"), "one").unwrap();
        let mut look = Look::default();
        let mut news = || look.news(dir.path(), state(dir.path()));
        assert!(!news());
        assert!(news(), "what changed before the first look is not missed");
        assert!(!news());
        // A burst, seen half way through and again when it is over.
        fs::write(at("b.md"), "two").unwrap();
        assert!(!news());
        fs::write(at("c.md"), "three").unwrap();
        fs::write(at("a.md"), "one and more").unwrap();
        assert!(!news(), "still changing");
        assert!(news());
        assert!(!news() && !news(), "told only once");
        // Other files are not notes.
        fs::write(at("picture.png"), "x").unwrap();
        assert!(!news() && !news());
        // Removing a note, and moving one to the deleted notes, count as well.
        fs::create_dir(at("Deleted")).unwrap();
        fs::rename(at("b.md"), at("Deleted/b.md")).unwrap();
        assert!(!news());
        assert!(news());
    }

    #[test]
    fn a_folder_that_is_away_or_never_rests_neither_lies_nor_stays_silent() {
        let mut look = Look::default();
        let here = Path::new("/notes");
        assert!(!look.news(here, Some(0)) && look.news(here, Some(0)));
        assert!(!look.news(here, None) && !look.news(here, None));
        assert!(!look.news(here, Some(0)), "it came back unchanged");
        let told = (1..=12).filter(|n| look.news(here, Some(*n))).count();
        assert_eq!(told, 2);
        // Another notebook begins afresh.
        assert!(!look.news(Path::new("/other"), Some(99)));
        let gone = tempfile::tempdir().unwrap().path().join("gone");
        assert_eq!(state(&gone), None);
    }
}
