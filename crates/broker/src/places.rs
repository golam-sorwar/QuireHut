//! Private per-file reading places and file references stored in the app's private config folder.
//! Each file is identified by its content digest and private path; the interface only ever sees an opaque ID.
use crate::settings::{read, write};
use ff_core::{FfError, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{SystemTime, UNIX_EPOCH},
};
use ts_rs::TS;

const MAX_REFS: usize = 2_000;
const MAX_PLACES: usize = 500;
const MAX_NOTE_CHARS: usize = 300;

/// One marked page and optional note kept privately for a document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ReadingPlace {
    pub page: u32,
    pub note: String,
}

/// Whether a previously referenced file is still intact at its recorded location.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum FileRefStatus {
    Found,
    Changed,
    Missing,
}

/// Reading places and last stopped position returned to the page. Never contains a path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FilePlaces {
    pub id: String,
    pub status: FileRefStatus,
    pub places: Vec<ReadingPlace>,
    pub last_page: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Record {
    id: String,
    sha256: String,
    bytes: u64,
    path: PathBuf,
    #[serde(default)]
    places: Vec<ReadingPlace>,
    #[serde(default)]
    last_page: Option<u32>,
    #[serde(default)]
    updated_at: u64,
    #[serde(default)]
    linked: bool,
}

fn canonical(path: &Path) -> PathBuf {
    if let Ok(p) = fs::canonicalize(path) {
        return p;
    }
    if let (Some(parent), Some(name)) = (path.parent(), path.file_name()) {
        if let Ok(p) = fs::canonicalize(parent) {
            return p.join(name);
        }
    }
    path.to_path_buf()
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn clean_places(places: Vec<ReadingPlace>) -> Vec<ReadingPlace> {
    let mut out: Vec<ReadingPlace> = places
        .into_iter()
        .take(MAX_PLACES)
        .map(|p| ReadingPlace {
            page: p.page,
            note: p
                .note
                .trim()
                .chars()
                .filter(|c| !c.is_control() || *c == ' ')
                .take(MAX_NOTE_CHARS)
                .collect(),
        })
        .collect();
    out.sort_by(|a, b| a.page.cmp(&b.page).then_with(|| a.note.cmp(&b.note)));
    out.dedup();
    out
}

pub struct ReadingStore {
    config: PathBuf,
    scratch: PathBuf,
    on: AtomicBool,
    turn: Mutex<()>,
}

impl ReadingStore {
    pub fn new(config: &Path, scratch: &Path, on: bool) -> Self {
        let store = Self {
            config: config.into(),
            scratch: scratch.into(),
            on: AtomicBool::new(on),
            turn: Mutex::default(),
        };
        if !on {
            store.clear();
        }
        store
    }

    fn file(&self) -> PathBuf {
        self.config.join("places.json")
    }

    fn is_scratch(&self, path: &Path) -> bool {
        path.starts_with(&self.scratch) || canonical(path).starts_with(canonical(&self.scratch))
    }

    fn load(&self) -> Vec<Record> {
        read(&self.file()).unwrap_or_default()
    }

    fn save(&self, records: &mut Vec<Record>) -> Result<()> {
        if records.len() > MAX_REFS {
            return Err(FfError::invalid("The reading list is full. Clear unused places first."));
        }
        records.sort_by_key(|record| std::cmp::Reverse(record.updated_at));
        write(&self.file(), records)
    }

    fn fingerprint(path: &Path) -> Result<(PathBuf, String, u64)> {
        let meta = fs::metadata(path).map_err(|_| FfError::invalid("the file is no longer available"))?;
        if !meta.is_file() {
            return Err(FfError::invalid("the file is no longer available"));
        }
        let sha256 = ff_export::sha256_file(path).map_err(|_| FfError::invalid("could not read the file"))?;
        Ok((canonical(path), sha256, meta.len()))
    }

    /// Finds an existing record for this file: exact path first, then same content whose old path is gone.
    fn find_index(records: &[Record], canon: &Path, sha256: &str) -> Option<usize> {
        if let Some(i) = records.iter().position(|r| r.path == canon && r.sha256 == sha256) {
            return Some(i);
        }
        // A file renamed or moved retains its content digest while its old path no longer exists.
        let mut moved = records
            .iter()
            .enumerate()
            .filter(|(_, r)| r.sha256 == sha256 && !r.path.exists());
        let index = moved.next()?.0;
        moved.next().is_none().then_some(index)
    }

    /// Assign an opaque reference without inventing a page mark. A replacement at
    /// the same path must never inherit the old file's links.
    pub fn link(&self, path: &Path) -> Result<String> {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        if !self.on.load(Ordering::Relaxed) || self.is_scratch(path) {
            return Err(FfError::invalid(
                "Turn on recent files to remember a place in a saved file.",
            ));
        }
        let (path, sha256, bytes) = Self::fingerprint(path)?;
        let mut records = self.load();
        let id = if let Some(i) = Self::find_index(&records, &path, &sha256) {
            let r = &mut records[i];
            r.linked = true;
            r.path = path;
            r.updated_at = now_secs();
            r.id.clone()
        } else {
            let id = ff_jobs::id();
            records.push(Record {
                id: id.clone(),
                sha256,
                bytes,
                path,
                places: vec![],
                last_page: None,
                updated_at: now_secs(),
                linked: true,
            });
            id
        };
        self.save(&mut records)?;
        Ok(id)
    }

    pub fn resolve(&self, id: &str) -> Result<PathBuf> {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        let missing = || FfError::invalid("The linked file was moved or deleted.");
        if !self.on.load(Ordering::Relaxed) {
            return Err(missing());
        }
        let r = self.load().into_iter().find(|r| r.id == id).ok_or_else(missing)?;
        if !r.path.is_file() || self.is_scratch(&r.path) {
            return Err(missing());
        }
        let (path, hash, size) = Self::fingerprint(&r.path)?;
        if path != r.path || hash != r.sha256 || size != r.bytes {
            return Err(FfError::InputChanged);
        }
        Ok(path)
    }

    pub fn locate(&self, id: &str, selected: &Path) -> Result<FileRefStatus> {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        let mut records = self.load();
        let Some(record) = records.iter_mut().find(|r| r.id == id) else {
            return Ok(FileRefStatus::Missing);
        };
        if !self.on.load(Ordering::Relaxed) || self.is_scratch(selected) {
            return Ok(FileRefStatus::Missing);
        }
        let (path, hash, size) = Self::fingerprint(selected)?;
        if hash != record.sha256 || size != record.bytes {
            return Ok(FileRefStatus::Changed);
        }
        record.path = path;
        record.updated_at = now_secs();
        self.save(&mut records)?;
        Ok(FileRefStatus::Found)
    }

    /// Reads the saved places and last page for a file without exposing any path.
    pub fn for_path(&self, path: &Path) -> Result<FilePlaces> {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        let (canon, sha256, bytes) = Self::fingerprint(path)?;
        if !self.on.load(Ordering::Relaxed) || self.is_scratch(&canon) {
            return Ok(FilePlaces {
                id: String::new(),
                status: FileRefStatus::Found,
                places: vec![],
                last_page: None,
            });
        }
        let mut records = self.load();
        if let Some(i) = Self::find_index(&records, &canon, &sha256) {
            let status = if records[i].sha256 == sha256 {
                FileRefStatus::Found
            } else {
                FileRefStatus::Changed
            };
            let path_moved = records[i].path != canon;
            if path_moved {
                records[i].path = canon;
                records[i].bytes = bytes;
                records[i].updated_at = now_secs();
            }
            let r = records[i].clone();
            if path_moved {
                self.save(&mut records)?;
            }
            return Ok(FilePlaces {
                id: r.id.clone(),
                status,
                places: r.places.clone(),
                last_page: r.last_page,
            });
        }
        Ok(FilePlaces {
            id: String::new(),
            status: FileRefStatus::Found,
            places: vec![],
            last_page: None,
        })
    }

    /// Saves reading places for a file. Does nothing when privacy settings forbid storing history.
    pub fn set_places(&self, path: &Path, places: Vec<ReadingPlace>) -> Result<FilePlaces> {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        let (canon, sha256, bytes) = Self::fingerprint(path)?;
        let cleaned = clean_places(places);
        if !self.on.load(Ordering::Relaxed) || self.is_scratch(&canon) {
            return Ok(FilePlaces {
                id: String::new(),
                status: FileRefStatus::Found,
                places: cleaned,
                last_page: None,
            });
        }
        let mut records = self.load();
        let at = now_secs();
        let idx = if let Some(i) = Self::find_index(&records, &canon, &sha256) {
            records[i].path = canon;
            records[i].sha256 = sha256;
            records[i].bytes = bytes;
            records[i].places = cleaned.clone();
            records[i].updated_at = at;
            i
        } else {
            records.push(Record {
                id: ff_jobs::id(),
                sha256,
                bytes,
                path: canon,
                places: cleaned.clone(),
                last_page: None,
                updated_at: at,
                linked: false,
            });
            records.len() - 1
        };
        let result = FilePlaces {
            id: records[idx].id.clone(),
            status: FileRefStatus::Found,
            places: records[idx].places.clone(),
            last_page: records[idx].last_page,
        };
        if !records[idx].linked && records[idx].places.is_empty() && records[idx].last_page.is_none() {
            records.remove(idx);
        }
        self.save(&mut records)?;
        Ok(result)
    }

    /// Records the page where a person stopped reading, following the same privacy setting.
    pub fn set_last_page(&self, path: &Path, page: Option<u32>) -> Result<()> {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        if !self.on.load(Ordering::Relaxed) {
            return Ok(());
        }
        let (canon, sha256, bytes) = Self::fingerprint(path)?;
        if self.is_scratch(&canon) {
            return Ok(());
        }
        let mut records = self.load();
        let at = now_secs();
        if let Some(i) = Self::find_index(&records, &canon, &sha256) {
            records[i].path = canon;
            records[i].sha256 = sha256;
            records[i].bytes = bytes;
            records[i].last_page = page;
            records[i].updated_at = at;
            if !records[i].linked && records[i].places.is_empty() && records[i].last_page.is_none() {
                records.remove(i);
            }
        } else if let Some(p) = page {
            records.push(Record {
                id: ff_jobs::id(),
                sha256,
                bytes,
                path: canon,
                places: vec![],
                last_page: Some(p),
                linked: false,
                updated_at: at,
            });
        } else {
            return Ok(());
        }
        self.save(&mut records)
    }

    /// Checks whether a stored file reference can be found again after a restart.
    pub fn status(&self, id: &str) -> FileRefStatus {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        if id.is_empty() || !self.on.load(Ordering::Relaxed) {
            return FileRefStatus::Missing;
        }
        let records = self.load();
        let Some(rec) = records.iter().find(|r| r.id == id) else {
            return FileRefStatus::Missing;
        };
        if !rec.path.is_file() {
            return FileRefStatus::Missing;
        }
        match ff_export::sha256_file(&rec.path) {
            Ok(hash) if hash == rec.sha256 => FileRefStatus::Found,
            Ok(_) => FileRefStatus::Changed,
            Err(_) => FileRefStatus::Missing,
        }
    }

    /// Updates recorded locations when QuireHut renames files.
    pub fn apply_renames<'a>(&self, pairs: impl IntoIterator<Item = (&'a Path, &'a Path)>) {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        if !self.on.load(Ordering::Relaxed) {
            return;
        }
        let moved: Vec<(PathBuf, PathBuf)> = pairs
            .into_iter()
            .map(|(from, to)| (canonical(from), canonical(to)))
            .collect();
        if moved.is_empty() {
            return;
        }
        let mut records = self.load();
        let mut changed = false;
        for rec in &mut records {
            if let Some((_, to)) = moved.iter().find(|(from, _)| rec.path == *from) {
                rec.path = to.clone();
                rec.updated_at = now_secs();
                changed = true;
            }
        }
        if changed {
            let _ = self.save(&mut records);
        }
    }

    pub fn clear(&self) {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        let _ = fs::remove_file(self.file());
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
    fn links_survive_removing_the_last_mark_and_reject_a_namesake() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("report.pdf");
        let other = dir.path().join("moved.pdf");
        let config = dir.path().join("config");
        let scratch = dir.path().join("scratch");
        fs::write(&original, b"one").unwrap();
        let store = ReadingStore::new(&config, &scratch, true);
        let id = store.link(&original).unwrap();
        assert_eq!(id, store.link(&original).unwrap());
        store.set_places(&original, vec![]).unwrap();
        store.set_last_page(&original, None).unwrap();
        let store = ReadingStore::new(&config, &scratch, true);
        assert_eq!(store.resolve(&id).unwrap(), canonical(&original));
        fs::rename(&original, &other).unwrap();
        assert!(store.resolve(&id).is_err());
        fs::write(&original, b"two").unwrap();
        assert!(store.resolve(&id).is_err());
        assert_eq!(store.locate(&id, &original).unwrap(), FileRefStatus::Changed);
        assert!(store.resolve(&id).is_err());
        let next = store.link(&original).unwrap();
        assert_ne!(id, next);
        assert_eq!(store.locate(&id, &other).unwrap(), FileRefStatus::Found);
        assert_eq!(store.resolve(&id).unwrap(), canonical(&other));
        assert_eq!(store.resolve(&next).unwrap(), canonical(&original));
        store.keep(false);
        assert!(store.link(&original).is_err());
        assert!(store.resolve(&id).is_err());
    }

    #[test]
    fn two_files_with_the_same_name_keep_separate_notes() {
        let dir = tempfile::tempdir().unwrap();
        let a_dir = dir.path().join("a");
        let b_dir = dir.path().join("b");
        fs::create_dir_all(&a_dir).unwrap();
        fs::create_dir_all(&b_dir).unwrap();
        let a = a_dir.join("contract.pdf");
        let b = b_dir.join("contract.pdf");
        fs::write(&a, b"%PDF-1.4 contract alpha").unwrap();
        fs::write(&b, b"%PDF-1.4 contract beta").unwrap();

        let store = ReadingStore::new(&dir.path().join("cfg"), &dir.path().join("scratch"), true);
        store
            .set_places(
                &a,
                vec![ReadingPlace {
                    page: 2,
                    note: "Private note A".into(),
                }],
            )
            .unwrap();

        let got_a = store.for_path(&a).unwrap();
        let got_b = store.for_path(&b).unwrap();
        assert_eq!(got_a.places.len(), 1);
        assert_eq!(got_a.places[0].note, "Private note A");
        assert!(got_b.places.is_empty());

        store
            .set_places(
                &b,
                vec![ReadingPlace {
                    page: 4,
                    note: "Private note B".into(),
                }],
            )
            .unwrap();
        assert_eq!(store.for_path(&a).unwrap().places[0].note, "Private note A");
        assert_eq!(store.for_path(&b).unwrap().places[0].note, "Private note B");
    }

    #[test]
    fn a_file_renamed_in_quirehut_keeps_its_notes() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("draft.pdf");
        let renamed = dir.path().join("final.pdf");
        fs::write(&old, b"%PDF-1.4 unique body").unwrap();

        let cfg = dir.path().join("cfg");
        let scratch = dir.path().join("scratch");
        let store = ReadingStore::new(&cfg, &scratch, true);
        let saved = store
            .set_places(
                &old,
                vec![ReadingPlace {
                    page: 1,
                    note: "Check clause 4".into(),
                }],
            )
            .unwrap();

        fs::rename(&old, &renamed).unwrap();
        store.apply_renames([(old.as_path(), renamed.as_path())]);

        // Reopen after a restart to verify persistence and status.
        let restarted = ReadingStore::new(&cfg, &scratch, true);
        assert_eq!(restarted.status(&saved.id), FileRefStatus::Found);
        let got = restarted.for_path(&renamed).unwrap();
        assert_eq!(got.id, saved.id);
        assert_eq!(got.places.len(), 1);
        assert_eq!(got.places[0].note, "Check clause 4");
    }

    #[test]
    fn nothing_is_stored_when_history_is_turned_off() {
        let dir = tempfile::tempdir().unwrap();
        let pdf = dir.path().join("secret.pdf");
        fs::write(&pdf, b"%PDF-1.4 confidential").unwrap();
        let cfg = dir.path().join("cfg");
        let scratch = dir.path().join("scratch");

        let store = ReadingStore::new(&cfg, &scratch, false);
        store
            .set_places(
                &pdf,
                vec![ReadingPlace {
                    page: 0,
                    note: "Must not persist".into(),
                }],
            )
            .unwrap();
        store.set_last_page(&pdf, Some(3)).unwrap();
        assert!(!cfg.join("places.json").exists());
        assert!(store.for_path(&pdf).unwrap().places.is_empty());

        // Enabling, saving, then turning off deletes the stored file.
        store.keep(true);
        store
            .set_places(
                &pdf,
                vec![ReadingPlace {
                    page: 0,
                    note: "Temporary".into(),
                }],
            )
            .unwrap();
        assert!(cfg.join("places.json").exists());
        store.keep(false);
        assert!(!cfg.join("places.json").exists());
    }

    #[test]
    fn a_stored_reference_reports_found_changed_and_missing_after_restart() {
        let dir = tempfile::tempdir().unwrap();
        let pdf = dir.path().join("report.pdf");
        fs::write(&pdf, b"%PDF-1.4 version one").unwrap();
        let cfg = dir.path().join("cfg");
        let scratch = dir.path().join("scratch");

        let store = ReadingStore::new(&cfg, &scratch, true);
        let saved = store
            .set_places(
                &pdf,
                vec![ReadingPlace {
                    page: 3,
                    note: "Summary".into(),
                }],
            )
            .unwrap();
        assert!(!saved.id.is_empty());
        // The response serialized to the page never contains any path.
        let json = serde_json::to_string(&saved).unwrap();
        assert!(!json.contains("report.pdf"));
        assert!(!json.contains(&dir.path().to_string_lossy().to_string()));

        let restarted = ReadingStore::new(&cfg, &scratch, true);
        assert_eq!(restarted.status(&saved.id), FileRefStatus::Found);

        fs::write(&pdf, b"%PDF-1.4 version two modified").unwrap();
        assert_eq!(restarted.status(&saved.id), FileRefStatus::Changed);

        fs::remove_file(&pdf).unwrap();
        assert_eq!(restarted.status(&saved.id), FileRefStatus::Missing);
    }

    #[test]
    fn clear_removes_all_saved_places_and_last_pages() {
        let dir = tempfile::tempdir().unwrap();
        let pdf = dir.path().join("book.pdf");
        fs::write(&pdf, b"%PDF-1.4 chapters").unwrap();
        let cfg = dir.path().join("cfg");
        let scratch = dir.path().join("scratch");

        let store = ReadingStore::new(&cfg, &scratch, true);
        store
            .set_places(
                &pdf,
                vec![ReadingPlace {
                    page: 7,
                    note: "Chapter 2".into(),
                }],
            )
            .unwrap();
        store.set_last_page(&pdf, Some(12)).unwrap();
        assert_eq!(store.for_path(&pdf).unwrap().last_page, Some(12));

        store.clear();
        assert!(!cfg.join("places.json").exists());
        let after = store.for_path(&pdf).unwrap();
        assert!(after.places.is_empty());
        assert_eq!(after.last_page, None);
    }
}
