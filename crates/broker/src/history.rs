//! Files that were opened and saved, as a private list on this computer. It holds places and times, never contents.
use crate::{
    last_tabs::{self, Day},
    settings::{read, write},
};
use ff_core::OpenedFile;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{SystemTime, UNIX_EPOCH},
};
use ts_rs::TS;

const MOST: usize = 200;
/// Kinds of files that another program may be asked to show.
pub const CONTENT: [&str; 49] = [
    "pdf", "jpg", "jpeg", "png", "webp", "avif", "heic", "heif", "tif", "tiff", "bmp", "gif", "ico", "docx", "xlsx",
    "pptx", "odt", "ods", "odp", "rtf", "csv", "txt", "md", "json", "xfdf", "zip", "mp4", "m4v", "mov", "mkv", "avi",
    "webm", "mpg", "mpeg", "ts", "flv", "mp3", "wav", "flac", "aac", "m4a", "ogg", "opus", "aiff", "html", "p7s",
    "log", "srt", "vtt",
];

/// Whether a file that was read as plain text is an ordinary document. Settings, keys, certificates and
/// signatures stay out of the list. Tables and drawings that only open inside the application are on it.
pub(crate) fn ordinary(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        let e = e.to_ascii_lowercase();
        e != "p7s" && (CONTENT.contains(&e.as_str()) || matches!(e.as_str(), "tsv" | "svg"))
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Visit {
    Opened,
    Saved,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct Entry {
    id: String,
    path: PathBuf,
    /// Seconds since 1970; 0 when unknown.
    at: u64,
    what: Visit,
}
/// A line of the history as the interface shows it. The full path stays behind.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct HistoryItem {
    pub id: String,
    pub name: String,
    /// Name of the folder that holds the file.
    pub folder: String,
    #[ts(type = "number")]
    pub at: u64,
    pub what: Visit,
    /// Missing when the file was moved, renamed or deleted.
    pub file: Option<OpenedFile>,
}

#[derive(Serialize, TS)]
#[ts(export)]
pub(crate) struct CareHistoryReview {
    count: usize,
    token: String,
    restorable: usize,
}

#[derive(Default)]
struct Pending {
    preview: Option<(String, Vec<Entry>)>,
    /// The tabs of the last days name the same files, so they go and come back together.
    undo: Option<(String, Vec<Entry>, Vec<Day>)>,
}

pub struct History {
    pending: Mutex<Pending>,
    config: PathBuf,
    scratch: PathBuf,
    on: AtomicBool,
    turn: Mutex<()>,
    /// Files that a person took out, until they are used again.
    gone: Mutex<HashSet<PathBuf>>,
}
impl History {
    pub fn new(config: &Path, scratch: &Path, on: bool) -> Self {
        let h = Self {
            config: config.into(),
            scratch: scratch.into(),
            on: AtomicBool::new(on),
            turn: Mutex::default(),
            pending: Mutex::default(),
            gone: Mutex::default(),
        };
        if !on {
            h.clear();
        }
        h
    }
    fn file(&self) -> PathBuf {
        self.config.join("history.json")
    }
    /// The list of earlier versions held places only.
    fn former(&self) -> PathBuf {
        self.config.join("recents.json")
    }
    fn load(&self) -> Vec<Entry> {
        read(&self.file()).unwrap_or_else(|| {
            let old: Vec<PathBuf> = read(&self.former()).unwrap_or_default();
            old.into_iter()
                .map(|path| Entry {
                    id: ff_jobs::id(),
                    path,
                    at: 0,
                    what: Visit::Opened,
                })
                .collect()
        })
    }
    fn store(&self, v: &[Entry]) {
        // A list that can't be written must not stop anybody's work.
        if write(&self.file(), &v).is_ok() {
            let _ = fs::remove_file(self.former());
        }
    }
    /// All pairs count at the same moment, as files can take over each other's names.
    pub(crate) fn renamed(&self, pairs: &[(&Path, &Path)]) {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        if !self.on.load(Ordering::Relaxed) {
            return;
        }
        let moved: HashMap<&Path, &Path> = pairs.iter().copied().filter(|(from, to)| from != to).collect();
        let mut gone = self.gone();
        let taken: Vec<&Path> = moved.keys().copied().filter(|from| gone.remove(*from)).collect();
        gone.extend(taken.iter().map(|from| moved[from].to_path_buf()));
        drop(gone);
        let mut entries = self.load();
        let onto: HashSet<&Path> = entries
            .iter()
            .filter_map(|e| moved.get(e.path.as_path()).copied())
            .collect();
        if onto.is_empty() {
            return;
        }
        entries.retain(|e| moved.contains_key(e.path.as_path()) || !onto.contains(e.path.as_path()));
        for item in &mut entries {
            if let Some(to) = moved.get(item.path.as_path()) {
                item.path = to.to_path_buf();
            }
        }
        self.store(&entries);
    }
    pub fn add(&self, paths: &[PathBuf], what: Visit) {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        if !self.on.load(Ordering::Relaxed) {
            return;
        }
        let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let new: Vec<Entry> = paths
            .iter()
            .filter(|p| !p.starts_with(&self.scratch))
            .map(|p| Entry {
                id: ff_jobs::id(),
                path: p.clone(),
                at,
                what,
            })
            .collect();
        if new.is_empty() {
            return;
        }
        self.gone().retain(|p| !paths.contains(p));
        let mut v = self.load();
        v.retain(|e| !new.iter().any(|n| n.path == e.path));
        v.splice(0..0, new);
        v.truncate(MOST);
        self.store(&v);
    }
    /// Entries from the newest, each with what the caller makes of its place.
    pub fn list(&self, open: impl Fn(PathBuf) -> Option<OpenedFile>) -> Vec<HistoryItem> {
        let v = {
            let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
            if !self.on.load(Ordering::Relaxed) {
                return vec![];
            }
            let v = self.load();
            // Names of entries must last until the next call.
            if !self.file().exists() && !v.is_empty() {
                self.store(&v);
            }
            v
        };
        let name = |p: Option<&Path>| {
            p.and_then(Path::file_name)
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
        };
        v.into_iter()
            .map(|e| HistoryItem {
                id: e.id,
                name: name(Some(&e.path)),
                folder: name(e.path.parent()),
                at: e.at,
                what: e.what,
                file: if e.path.is_file() { open(e.path) } else { None },
            })
            .collect()
    }
    /// Only a count and an opaque token reach the page. A new entry invalidates the preview.
    pub(crate) fn review(&self, action: &str, token: Option<&str>) -> ff_core::Result<CareHistoryReview> {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        let stale = || ff_core::FfError::invalid("review recent files again");
        if !self.on.load(Ordering::Relaxed) || !matches!(self.former().try_exists(), Ok(false)) {
            return Err(stale());
        }
        let current: Vec<Entry> = match fs::symlink_metadata(self.file()) {
            Ok(m) if m.is_file() => read(&self.file()).ok_or_else(stale)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            _ => return Err(stale()),
        };
        if current.len() > MOST {
            return Err(stale());
        }
        let update = |entries: &[Entry]| -> ff_core::Result<()> {
            write(&self.file(), &entries)?;
            if read::<Vec<Entry>>(&self.file()).as_deref() != Some(entries) {
                return Err(stale());
            }
            Ok(())
        };
        match action {
            "preview" => {
                if let Some((id, old, _)) = &pending.undo {
                    return Ok(CareHistoryReview {
                        count: current.len(),
                        token: id.clone(),
                        restorable: old.len(),
                    });
                }
                let id = ff_jobs::id();
                let count = current.len();
                pending.preview = Some((id.clone(), current));
                Ok(CareHistoryReview {
                    count,
                    token: id,
                    restorable: 0,
                })
            }
            "clear" => {
                let (id, entries) = pending.preview.take().ok_or_else(stale)?;
                if Some(id.as_str()) != token || entries.is_empty() || current != entries {
                    return Err(stale());
                }
                let id = ff_jobs::id();
                pending.undo = Some((id.clone(), entries, last_tabs::days(&self.config)));
                update(&[])?;
                last_tabs::clear(&self.config)?;
                Ok(CareHistoryReview {
                    count: 0,
                    token: id,
                    restorable: current.len(),
                })
            }
            "undo" | "release" => {
                let (id, entries, tabs) = pending.undo.as_ref().ok_or_else(stale)?;
                if Some(id.as_str()) != token {
                    return Err(stale());
                }
                let mut merged = current;
                if action == "undo" {
                    let extra = entries
                        .iter()
                        .filter(|old| !merged.iter().any(|e| e.path == old.path))
                        .cloned()
                        .collect::<Vec<_>>();
                    if merged.len() + extra.len() > MOST {
                        return Err(stale());
                    }
                    merged.extend(extra);
                    update(&merged)?;
                    last_tabs::bring_back(&self.config, tabs)?;
                }
                *pending = Pending::default();
                Ok(CareHistoryReview {
                    count: merged.len(),
                    token: String::new(),
                    restorable: 0,
                })
            }
            _ => Err(stale()),
        }
    }

    /// Takes out one file and says which it was.
    pub fn forget(&self, id: &str) -> Option<PathBuf> {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        *self.pending.lock().unwrap_or_else(|e| e.into_inner()) = Pending::default();
        let mut v = self.load();
        let gone = v.iter().find(|e| e.id == id).map(|e| e.path.clone());
        v.retain(|e| e.id != id);
        self.store(&v);
        self.gone().extend(gone.clone());
        gone
    }
    fn gone(&self) -> std::sync::MutexGuard<'_, HashSet<PathBuf>> {
        self.gone.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Whether a file was taken out and not used since. It can still be open in a tab.
    pub(crate) fn forgotten(&self, path: &Path) -> bool {
        self.gone().contains(path)
    }
    pub fn clear(&self) {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        *self.pending.lock().unwrap_or_else(|e| e.into_inner()) = Pending::default();
        let _ = fs::remove_file(self.file());
        let _ = fs::remove_file(self.former());
    }
    pub fn keep(&self, on: bool) {
        self.on.store(on, Ordering::Relaxed);
        if !on {
            self.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_review_refuses_a_stale_count_and_undo_preserves_new_visits() {
        let dir = tempfile::tempdir().unwrap();
        let h = History::new(dir.path(), &dir.path().join("scratch"), true);
        let add = |name: &str| h.add(&[dir.path().join(name)], Visit::Opened);
        add("one.pdf");
        let p = h.review("preview", None).unwrap();
        assert_eq!(p.count, 1);
        assert!(!serde_json::to_string(&p).unwrap().contains("one.pdf"));
        add("two.pdf");
        assert!(h.review("clear", Some(&p.token)).is_err());
        let p = h.review("preview", None).unwrap();
        let cleared = h.review("clear", Some(&p.token)).unwrap();
        assert_eq!(cleared.restorable, 2);
        assert_eq!(h.load().len(), 0);
        add("three.pdf");
        assert!(h.review("undo", Some("forged")).is_err());
        assert_eq!(h.review("undo", Some(&cleared.token)).unwrap().count, 3);
        assert!(h.load()[0].path.ends_with("three.pdf"));
        assert!(h.review("undo", Some(&cleared.token)).is_err());
    }
    #[test]
    fn the_tabs_of_the_last_days_go_and_come_back_with_the_list() {
        let dir = tempfile::tempdir().unwrap();
        let h = History::new(dir.path(), &dir.path().join("scratch"), true);
        h.add(&[dir.path().join("one.pdf")], Visit::Opened);
        let list = dir.path().join(last_tabs::FILE);
        let day = |day: &str, title: &str| {
            let tab = serde_json::json!({"id":title,"kind":"document","tool":null,"title":title,"path":title});
            serde_json::json!({"day":day,"tabs":[tab]})
        };
        let now = || fs::read_to_string(&list).unwrap();
        fs::write(
            &list,
            serde_json::json!([day("2027-01-31", "old.pdf"), day("2027-01-30", "one.pdf")]).to_string(),
        )
        .unwrap();
        let p = h.review("preview", None).unwrap();
        let cleared = h.review("clear", Some(&p.token)).unwrap();
        assert!(!list.exists());
        // The list of today was started again in the meantime.
        fs::write(&list, serde_json::json!([day("2027-01-31", "new.pdf")]).to_string()).unwrap();
        h.review("undo", Some(&cleared.token)).unwrap();
        assert!(now().contains("new.pdf") && now().contains("one.pdf") && !now().contains("old.pdf"));
        // Without an undo they are gone for good.
        let p = h.review("preview", None).unwrap();
        let cleared = h.review("clear", Some(&p.token)).unwrap();
        h.review("release", Some(&cleared.token)).unwrap();
        assert!(!list.exists());
        assert!(h.review("undo", Some(&cleared.token)).is_err());
    }
    #[test]
    fn files_that_swap_their_names_keep_their_own_entries() {
        let dir = tempfile::tempdir().unwrap();
        let h = History::new(dir.path(), &dir.path().join("scratch"), true);
        let [a, b, c, d] = ["a", "b", "c", "d"].map(|n| dir.path().join(n));
        h.add(std::slice::from_ref(&a), Visit::Opened);
        let id = |path: &Path| h.load().iter().find(|e| e.path == path).map(|e| e.id.clone());
        h.add(&[b.clone(), c.clone()], Visit::Opened);
        let (first, second, third) = (id(&a), id(&b), id(&c));
        h.renamed(&[(&a, &b), (&b, &a), (&c, &d)]);
        assert_eq!((id(&b), id(&a), id(&d)), (first, second, third));
        assert_eq!(h.load().len(), 3);
    }
}
