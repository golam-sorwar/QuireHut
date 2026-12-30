//! Private per-file reading places and file references stored in the app's private config folder.
//! Each file is identified by its content digest and private path; the interface only ever sees an opaque ID.
use crate::settings::write;
use ff_core::{FfError, Result};
use ff_export::Identity;
use serde::{Deserialize, Serialize};
use std::{
    collections::{hash_map::DefaultHasher, HashMap, HashSet},
    fs,
    hash::{Hash, Hasher},
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Arc, Mutex, MutexGuard,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use ts_rs::TS;

const MAX_REFS: usize = 2_000;
const MAX_PLACES: usize = 500;
const MAX_NOTE_CHARS: usize = 300;
const MAX_BYTES: usize = 4 << 20;
/// The coarsest step in which a drive notes the time of a change.
const TIME_STEP: Duration = Duration::from_secs(2);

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
    // Number of marks in the previous version offered for review.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub earlier: Option<usize>,
}

/// Counts only. A preview never needs to reveal which files have notes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PlaceReview {
    pub notes: usize,
    pub files: usize,
    pub revision: u32,
    /// The saved notes are there but cannot be understood, so nothing could be counted.
    #[serde(default)]
    pub damaged: bool,
}

/// A verified Word copy already contains the displayed cells. Never store them here.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export, optional_fields)]
pub struct TableSource {
    at: usize,
    id: String,
    cells: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    sheet: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reading: Option<TableReading>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
struct TableReading {
    delimiter: char,
    encoding: String,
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
    /// A note leads to this file, so the record stays although it has no marks.
    #[serde(default)]
    linked: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tables: Vec<TableSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    table_file: Option<Identity>,
}

impl Record {
    fn detach_tables(&mut self) {
        self.tables.clear();
        self.table_file = None;
    }

    fn unused(&self) -> bool {
        !self.linked && self.places.is_empty() && self.tables.is_empty()
    }
}

enum Saved {
    Records(Vec<Record>),
    /// Stands for the content, so that a confirmation for it cannot delete anything else.
    Damaged(u64),
}

/// A lock or a missing permission says nothing about the content. It must never lead to deleting it.
fn unavailable<E>(_: E) -> FfError {
    FfError::Io {
        detail: "saved notes are not available".into(),
    }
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

// Concurrent lookups for the same file share one read. Files being hashed never
// hold up reading, clearing or updating the private records for other files.
type DigestSlot = Arc<Mutex<Option<(Identity, String)>>>;

struct TableReceipt {
    token: String,
    revision: String,
    file: Identity,
    positions: Vec<usize>,
}

pub struct ReadingStore {
    digests: Mutex<HashMap<PathBuf, DigestSlot>>,
    published: Mutex<HashMap<PathBuf, TableReceipt>>,
    config: PathBuf,
    scratch: PathBuf,
    on: AtomicBool,
    revision: AtomicU32,
    damage: Mutex<Option<u64>>,
    turn: Mutex<()>,
    #[cfg(test)]
    reads: std::sync::atomic::AtomicUsize,
}

impl ReadingStore {
    pub fn new(config: &Path, scratch: &Path, on: bool) -> Self {
        let store = Self {
            config: config.into(),
            scratch: scratch.into(),
            on: AtomicBool::new(on),
            revision: AtomicU32::new(0),
            damage: Mutex::default(),
            turn: Mutex::default(),
            digests: Mutex::default(),
            published: Mutex::default(),
            #[cfg(test)]
            reads: Default::default(),
        };
        if !on {
            let _ = store.clear();
        }
        store
    }

    fn file(&self) -> PathBuf {
        self.config.join("places.json")
    }

    fn is_scratch(&self, path: &Path) -> bool {
        path.starts_with(&self.scratch) || canonical(path).starts_with(canonical(&self.scratch))
    }

    fn load(&self) -> Result<Vec<Record>> {
        match self.saved()? {
            Saved::Records(records) => Ok(records),
            Saved::Damaged(_) => Err(FfError::invalid("could not read saved places")),
        }
    }

    fn saved(&self) -> Result<Saved> {
        let file = match fs::File::open(self.file()) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Saved::Records(Vec::new())),
            Err(e) => return Err(unavailable(e)),
        };
        let len = file.metadata().map_err(unavailable)?.len();
        let mut bytes = Vec::new();
        file.take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(unavailable)?;
        if bytes.len() <= MAX_BYTES {
            if let Ok(records) = serde_json::from_slice(&bytes) {
                return Ok(Saved::Records(records));
            }
        }
        let mut content = DefaultHasher::new();
        (len, bytes).hash(&mut content);
        Ok(Saved::Damaged(content.finish()))
    }

    fn save(&self, records: &mut Vec<Record>) -> Result<()> {
        records.sort_by_key(|r| std::cmp::Reverse(r.updated_at));
        // Never evict a person's notes or links to remember another reading position.
        while records.len() > MAX_REFS {
            let i = records
                .iter()
                .rposition(Record::unused)
                .ok_or_else(|| FfError::invalid("too many saved places"))?;
            records.remove(i);
        }
        let bytes = serde_json::to_vec_pretty(records).map_err(|_| FfError::invalid("saved places"))?;
        if bytes.len() > MAX_BYTES {
            return Err(FfError::invalid("saved places are full"));
        }
        write(&self.file(), records)
    }

    // A pending reading position does not change the notes under review.
    fn save_notes(&self, records: &mut Vec<Record>) -> Result<()> {
        self.save(records)?;
        self.revision.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    fn fingerprint(&self, path: &Path) -> Result<(PathBuf, String, u64)> {
        let canon = fs::canonicalize(path)?;
        let slot = {
            let mut digests = self.digests.lock().unwrap_or_else(|e| e.into_inner());
            if digests.len() >= MAX_REFS && !digests.contains_key(&canon) {
                digests.clear();
            }
            digests.entry(canon.clone()).or_default().clone()
        };
        let mut cached = slot.lock().unwrap_or_else(|e| e.into_inner());
        let identity = Identity::of(&canon)?;
        if let Some((previous, hash)) = cached.as_ref() {
            if previous == &identity && identity.file_key().is_some() && identity.modified().is_some() {
                return Ok((canon, hash.clone(), identity.len));
            }
        }
        #[cfg(test)]
        self.reads.fetch_add(1, Ordering::Relaxed);
        let started = SystemTime::now();
        let hash = ff_export::sha256_file(&canon)?;
        identity.check(path)?;
        let len = identity.len;
        // Another change right after this one can carry the same time and length. So remember only a file
        // that was at rest, or the notes of one content would appear beside another.
        let at_rest = identity
            .modified()
            .and_then(|changed| started.duration_since(changed).ok())
            .is_some_and(|rest| rest > TIME_STEP);
        *cached = at_rest.then(|| (identity, hash.clone()));
        Ok((canon, hash, len))
    }

    pub fn forget(&self, path: &Path) {
        let canon = canonical(path);
        self.digests.lock().unwrap_or_else(|e| e.into_inner()).remove(&canon);
    }

    // Equal bytes at another location can belong to a different person.
    // Only a completed rename can transfer a reference to another path.
    fn find_index(records: &[Record], canon: &Path, sha256: &str) -> Option<usize> {
        records.iter().position(|r| r.path == canon && r.sha256 == sha256)
    }

    fn previous<'a>(records: &'a [Record], path: &Path, hash: &str) -> Option<&'a Record> {
        records
            .iter()
            .find(|r| r.path == path && r.sha256 != hash && !r.places.is_empty())
    }

    fn view(records: &[Record], path: &Path, hash: &str) -> FilePlaces {
        let current = Self::find_index(records, path, hash).map(|i| &records[i]);
        let earlier = Self::previous(records, path, hash).map(|r| r.places.len());
        let changed = earlier.is_some() || (current.is_none() && records.iter().any(|r| r.path == path));
        FilePlaces {
            id: current.map(|r| r.id.clone()).unwrap_or_default(),
            places: current.map(|r| r.places.clone()).unwrap_or_default(),
            last_page: current.and_then(|r| r.last_page),
            earlier,
            status: if changed {
                FileRefStatus::Changed
            } else {
                FileRefStatus::Found
            },
        }
    }

    /// The default reply contains only the count of earlier marks. Reading them
    /// requires the separate action in the open document.
    pub fn for_path(&self, path: &Path) -> Result<FilePlaces> {
        if !self.on.load(Ordering::Relaxed) || self.is_scratch(path) {
            return Ok(Self::view(&[], path, ""));
        }
        let (canon, hash, _) = self.fingerprint(path)?;
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        Ok(Self::view(&self.load()?, &canon, &hash))
    }

    pub fn earlier(&self, path: &Path) -> Result<FilePlaces> {
        let (canon, hash, _) = self.fingerprint(path)?;
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        let records = self.load()?;
        let old = Self::previous(&records, &canon, &hash).ok_or(FfError::InputChanged)?;
        Ok(FilePlaces {
            id: old.id.clone(),
            status: FileRefStatus::Changed,
            places: old.places.clone(),
            last_page: None,
            earlier: None,
        })
    }

    fn join_marks(current: &mut Record, previous: Record) -> Result<()> {
        current.places.extend(previous.places);
        current
            .places
            .sort_by(|a, b| a.page.cmp(&b.page).then_with(|| a.note.cmp(&b.note)));
        current.places.dedup();
        if current.places.len() > MAX_PLACES {
            return Err(FfError::invalid("too many places for this file"));
        }
        current.last_page = current.last_page.or(previous.last_page);
        Ok(())
    }

    /// Move only the reviewed version, leaving newer notes and other files alone.
    pub fn resolve(&self, path: &Path, id: &str, keep: bool) -> Result<FilePlaces> {
        let (canon, hash, bytes) = self.fingerprint(path)?;
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        let mut records = self.load()?;
        let i = records
            .iter()
            .position(|r| r.path == canon && r.sha256 != hash && !r.places.is_empty())
            .ok_or(FfError::InputChanged)?;
        if !self.on.load(Ordering::Relaxed) || records[i].id != id {
            return Err(FfError::InputChanged);
        }
        let mut old = records.remove(i);
        if old.linked || !old.tables.is_empty() {
            // The marks may move to the new version. A link still means the file it was made for.
            let id = ff_jobs::id();
            records.push(Record {
                places: vec![],
                last_page: None,
                ..old.clone()
            });
            old.id = id;
            old.linked = false;
            old.detach_tables();
        }
        if keep {
            if let Some(i) = Self::find_index(&records, &canon, &hash) {
                Self::join_marks(&mut records[i], old)?;
                records[i].updated_at = now_secs();
            } else {
                old.sha256 = hash.clone();
                old.bytes = bytes;
                old.updated_at = now_secs();
                records.push(old);
            }
        }
        self.save_notes(&mut records)?;
        Ok(Self::view(&records, &canon, &hash))
    }

    /// Only the record for the exact source may follow a replacement. A second
    /// path to the same file is a different destination for reading places.
    pub fn before_replace(&self, path: &Path, to: &Path) -> Option<String> {
        if !self.on.load(Ordering::Relaxed) || !self.file().is_file() || canonical(path) != canonical(to) {
            return None;
        }
        let current = self.for_path(path).ok()?;
        (!current.id.is_empty()).then_some(current.id)
    }

    /// Use the verified output's digest. Reading the destination again could
    /// instead attach the notes to a subsequent edit by a different program.
    pub fn replaced(&self, to: &Path, id: &str, hash: String, bytes: u64) -> Result<()> {
        let path = canonical(to);
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        let mut records = self.load()?;
        let Some(i) = records.iter().position(|r| r.id == id && r.path == path) else {
            // Clearing notes during a save must not recreate them.
            return Ok(());
        };
        let mut current = records.remove(i);
        current.detach_tables();
        let mut other = None;
        if let Some(j) = Self::find_index(&records, &path, &hash) {
            let mut same = records.remove(j);
            let twin = same.linked && current.linked;
            if same.linked && !current.linked {
                (current.id, current.linked) = (same.id.clone(), true);
            }
            Self::join_marks(&mut current, same.clone())?;
            if twin {
                // Each of the two links keeps its own record. The marks are together in the newer one.
                same.places.clear();
                same.last_page = None;
                other = Some(same);
            }
        }
        current.sha256 = hash;
        current.bytes = bytes;
        current.updated_at = now_secs();
        records.push(current);
        // Behind the one with the marks, also when both were used in the same second.
        records.extend(other);
        self.save_notes(&mut records)
    }

    /// Saves all marked pages, including any no longer present in the PDF.
    pub fn set_places(&self, path: &Path, places: Vec<ReadingPlace>) -> Result<FilePlaces> {
        if places.len() > MAX_PLACES {
            return Err(FfError::invalid("too many places for this file"));
        }
        let cleaned = clean_places(places);
        if !self.on.load(Ordering::Relaxed) || self.is_scratch(path) {
            return Ok(FilePlaces {
                places: cleaned,
                ..Self::view(&[], path, "")
            });
        }
        let (canon, hash, bytes) = self.fingerprint(path)?;
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        if !self.on.load(Ordering::Relaxed) {
            return Ok(Self::view(&[], path, ""));
        }
        let mut records = self.load()?;
        if let Some(i) = Self::find_index(&records, &canon, &hash) {
            if cleaned.is_empty()
                && records[i].last_page.is_none()
                && !records[i].linked
                && records[i].tables.is_empty()
            {
                records.remove(i);
            } else {
                records[i].places = cleaned;
                records[i].updated_at = now_secs();
            }
        } else if !cleaned.is_empty() {
            records.push(Record {
                id: ff_jobs::id(),
                sha256: hash.clone(),
                bytes,
                path: canon.clone(),
                places: cleaned,
                last_page: None,
                updated_at: now_secs(),
                linked: false,
                tables: vec![],
                table_file: None,
            });
        }
        self.save_notes(&mut records)?;
        Ok(Self::view(&records, &canon, &hash))
    }

    /// Records the page where a person stopped reading, following the same privacy setting.
    pub fn set_last_page(&self, path: &Path, page: Option<u32>) -> Result<()> {
        if !self.on.load(Ordering::Relaxed) {
            return Ok(());
        }
        let (canon, sha256, bytes) = self.fingerprint(path)?;
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        if !self.on.load(Ordering::Relaxed) || self.is_scratch(&canon) {
            return Ok(());
        }
        let mut records = self.load()?;
        let at = now_secs();
        if let Some(i) = Self::find_index(&records, &canon, &sha256) {
            records[i].path = canon;
            records[i].sha256 = sha256;
            records[i].bytes = bytes;
            records[i].last_page = page;
            records[i].updated_at = at;
            if records[i].unused() && records[i].last_page.is_none() {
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
                updated_at: at,
                linked: false,
                tables: vec![],
                table_file: None,
            });
        } else {
            return Ok(());
        }
        self.save(&mut records)
    }

    /// Assign an opaque reference without inventing a page mark. A replacement at
    /// the same path must never inherit the old file's links.
    pub fn link(&self, path: &Path) -> Result<String> {
        if !self.on.load(Ordering::Relaxed) || self.is_scratch(path) {
            return Err(FfError::invalid(
                "Turn on recent files to remember a place in a saved file.",
            ));
        }
        let (path, sha256, bytes) = self.fingerprint(path)?;
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        let mut records = self.load()?;
        let id = if let Some(i) = Self::find_index(&records, &path, &sha256) {
            let r = &mut records[i];
            r.linked = true;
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
                tables: vec![],
                table_file: None,
            });
            id
        };
        self.save(&mut records)?;
        Ok(id)
    }

    // Equal bytes can be saved again with different links. Only the latest save can attach them, once.
    pub(crate) fn published_tables(
        &self,
        path: &Path,
        file: Identity,
        revision: String,
        positions: Vec<usize>,
    ) -> Option<String> {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        if !self.on.load(Ordering::Relaxed)
            || self.is_scratch(path)
            || file.file_key().is_none()
            || file.modified().is_none()
        {
            return None;
        }
        // Publication can finish out of order. Never let a late receipt supersede a newer file.
        file.check(path).ok()?;
        let mut published = self.published.lock().unwrap_or_else(|e| e.into_inner());
        let path = canonical(path);
        published.remove(&path);
        if published.len() >= 32 {
            published.clear();
        }
        let token = ff_jobs::id();
        published.insert(
            path,
            TableReceipt {
                token: token.clone(),
                revision,
                file,
                positions,
            },
        );
        Some(token)
    }

    pub(crate) fn remember_tables(&self, path: &Path, token: &str, tables: Vec<TableSource>) -> Result<()> {
        let (path, hash, bytes) = self.fingerprint(path)?;
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        let mut published = self.published.lock().unwrap_or_else(|e| e.into_inner());
        if !self.on.load(Ordering::Relaxed) || published.get(&path).is_none_or(|p| p.token != token) {
            return Err(FfError::PermissionDenied);
        }
        let saved = published.remove(&path).ok_or(FfError::PermissionDenied)?;
        drop(published);
        saved.file.check(&path)?;
        if hash != saved.revision {
            return Err(FfError::InputChanged);
        }
        let mut records = self.load()?;
        let mut positions = HashSet::new();
        if tables.len() > 50
            || tables.iter().any(|t| {
                !saved.positions.contains(&t.at)
                    || !positions.insert(t.at)
                    || t.cells.len() > 23
                    || t.sheet.as_ref().is_some_and(|s| s.len() > 1020)
                    || t.reading.as_ref().is_some_and(|r| r.encoding.len() > 32)
                    || !records.iter().any(|r| r.linked && r.id == t.id)
            })
        {
            return Err(FfError::InputChanged);
        }
        // A detached copy can have identical bytes. The most recent explicit save wins.
        let had_tables = records.iter().any(|r| r.path == path && !r.tables.is_empty());
        if !had_tables && tables.is_empty() {
            return Ok(());
        }
        for record in records.iter_mut().filter(|r| r.path == path) {
            record.detach_tables();
        }
        let table_file = (!tables.is_empty()).then_some(saved.file);
        if let Some(i) = Self::find_index(&records, &path, &hash) {
            records[i].tables = tables;
            records[i].table_file = table_file;
        } else if !tables.is_empty() {
            records.push(Record {
                id: ff_jobs::id(),
                sha256: hash,
                bytes,
                path,
                places: vec![],
                last_page: None,
                updated_at: now_secs(),
                linked: false,
                tables,
                table_file,
            });
        }
        self.save(&mut records)
    }

    pub(crate) fn clear_tables(&self) -> Result<()> {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        self.published.lock().unwrap_or_else(|e| e.into_inner()).clear();
        let mut records = self.load()?;
        if records.iter().any(|r| !r.tables.is_empty()) {
            records.retain_mut(|record| {
                if record.tables.is_empty() {
                    return true;
                }
                record.detach_tables();
                !record.unused() || record.last_page.is_some()
            });
            self.save(&mut records)?;
        }
        Ok(())
    }

    pub(crate) fn table_sources(&self, path: &Path, revision: &str) -> Result<Vec<serde_json::Value>> {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        if !self.on.load(Ordering::Relaxed) || self.is_scratch(path) {
            return Ok(vec![]);
        }
        let records = self.load()?;
        let Some(i) = Self::find_index(&records, &canonical(path), revision) else {
            return Ok(vec![]);
        };
        // A replacement can have identical bytes, even when the private update never ran.
        if records[i]
            .table_file
            .as_ref()
            .is_none_or(|file| file.check(path).is_err())
        {
            return Ok(vec![]);
        }
        Ok(records[i]
            .tables
            .iter()
            .take(50)
            .filter_map(|table| {
                let source = records.iter().find(|r| r.linked && r.id == table.id)?;
                let mut value = serde_json::to_value(table).ok()?;
                value["name"] = source.path.file_name()?.to_str()?.into();
                Some(value)
            })
            .collect())
    }

    /// The file a link leads to, while it is the same file at the same place.
    pub fn linked(&self, id: &str) -> Result<PathBuf> {
        let missing = || FfError::invalid("The linked file was moved or deleted.");
        if !self.on.load(Ordering::Relaxed) {
            return Err(missing());
        }
        let records = {
            let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
            self.load()?
        };
        let r = records.into_iter().find(|r| r.id == id).ok_or_else(missing)?;
        if !r.path.is_file() || self.is_scratch(&r.path) {
            return Err(missing());
        }
        let (path, hash, size) = self.fingerprint(&r.path)?;
        if path != r.path || hash != r.sha256 || size != r.bytes {
            return Err(FfError::InputChanged);
        }
        Ok(path)
    }

    /// Lets a link lead to the file a person chose, if it has the same content.
    pub fn locate(&self, id: &str, selected: &Path) -> Result<FileRefStatus> {
        if !self.on.load(Ordering::Relaxed) || self.is_scratch(selected) {
            return Ok(FileRefStatus::Missing);
        }
        let (path, hash, size) = self.fingerprint(selected)?;
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        let mut records = self.load()?;
        let Some(record) = records.iter_mut().find(|r| r.id == id) else {
            return Ok(FileRefStatus::Missing);
        };
        if hash != record.sha256 || size != record.bytes {
            return Ok(FileRefStatus::Changed);
        }
        record.path = path;
        record.updated_at = now_secs();
        self.save_notes(&mut records)?;
        Ok(FileRefStatus::Found)
    }

    /// Checks whether a stored file reference can be found again after a restart.
    pub fn status(&self, id: &str) -> FileRefStatus {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        if id.is_empty() || !self.on.load(Ordering::Relaxed) {
            return FileRefStatus::Missing;
        }
        let Ok(records) = self.load() else {
            return FileRefStatus::Missing;
        };
        let Some(rec) = records.iter().find(|r| r.id == id) else {
            return FileRefStatus::Missing;
        };
        drop(_turn);
        match self.fingerprint(&rec.path) {
            Ok((_, hash, _)) if hash == rec.sha256 => FileRefStatus::Found,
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
        let Ok(mut records) = self.load() else { return };
        let mut changed = false;
        for rec in &mut records {
            if let Some((_, to)) = moved.iter().find(|(from, _)| rec.path == *from) {
                rec.path = to.clone();
                rec.updated_at = now_secs();
                changed = true;
            }
        }
        if changed {
            let _ = self.save_notes(&mut records);
        }
    }

    fn counts(&self) -> Result<PlaceReview> {
        let records = match self.saved()? {
            Saved::Records(records) => records,
            Saved::Damaged(content) => {
                // Other damage needs another review, although there is nothing to count in either.
                let mut seen = self.damage.lock().unwrap_or_else(|e| e.into_inner());
                if seen.replace(content) != Some(content) {
                    self.revision.fetch_add(1, Ordering::Relaxed);
                }
                return Ok(PlaceReview {
                    notes: 0,
                    files: 0,
                    revision: self.revision.load(Ordering::Relaxed),
                    damaged: true,
                });
            }
        };
        let marked = records.iter().filter(|r| !r.places.is_empty());
        Ok(PlaceReview {
            notes: marked.clone().map(|r| r.places.len()).sum(),
            files: marked.map(|r| &r.path).collect::<HashSet<_>>().len(),
            revision: self.revision.load(Ordering::Relaxed),
            damaged: false,
        })
    }

    pub fn review(&self) -> Result<PlaceReview> {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        self.counts()
    }

    // Keep the lock from the final count through deletion. A new mark must
    // never be cleared on the strength of an earlier confirmation.
    pub fn approve(&self, review: Option<&PlaceReview>) -> Result<MutexGuard<'_, ()>> {
        let turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        let current = self.counts()?;
        // Notes that can be read again were not part of a confirmation for damaged ones.
        let asks = current.notes > 0 || current.damaged || review.is_some_and(|r| r.damaged);
        if asks && review != Some(&current) {
            return Err(FfError::InputChanged);
        }
        Ok(turn)
    }

    pub fn clear(&self) -> Result<()> {
        self.published.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.digests.lock().unwrap_or_else(|e| e.into_inner()).clear();
        match fs::remove_file(self.file()) {
            Ok(()) => {
                self.revision.fetch_add(1, Ordering::Relaxed);
                Ok(())
            }
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(unavailable(e)),
        }
    }

    pub fn keep(&self, on: bool) -> Result<()> {
        if !on {
            self.clear()?;
        }
        self.on.store(on, Ordering::Relaxed);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(pages: &[u32]) -> Vec<ReadingPlace> {
        let place = |page: &u32| ReadingPlace {
            page: *page,
            note: String::new(),
        };
        pages.iter().map(place).collect()
    }

    #[test]
    fn a_table_link_belongs_only_to_the_saved_word_copy_and_can_be_detached() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config");
        let scratch = dir.path().join("scratch");
        let source = dir.path().join("May.csv");
        let target = dir.path().join("Report.docx");
        let copy = dir.path().join("Copy.docx");
        fs::write(&source, b"000123,42").unwrap();
        fs::write(&target, b"visible values").unwrap();
        fs::copy(&target, &copy).unwrap();
        let store = ReadingStore::new(&config, &scratch, true);
        let revision = ff_export::sha256_file(&target).unwrap();
        let table = TableSource {
            at: 1,
            id: store.link(&source).unwrap(),
            cells: "A2:B2".into(),
            sheet: None,
            reading: None,
        };
        assert!(store.remember_tables(&target, &revision, vec![table.clone()]).is_err());
        let original = Identity::of(&target).unwrap();
        let receipt = store
            .published_tables(&target, original.clone(), revision.clone(), vec![1])
            .unwrap();
        store.remember_tables(&target, &receipt, vec![table.clone()]).unwrap();
        assert!(store.remember_tables(&target, &receipt, vec![]).is_err());
        let store = ReadingStore::new(&config, &scratch, true);
        assert_eq!(store.table_sources(&target, &revision).unwrap()[0]["name"], "May.csv");
        assert!(store.table_sources(&copy, &revision).unwrap().is_empty());
        assert!(store.table_sources(&target, "external revision").unwrap().is_empty());
        // An identical detached copy was published just before an interruption. No second command ran.
        fs::rename(&copy, &target).unwrap();
        let store = ReadingStore::new(&config, &scratch, true);
        assert!(store.table_sources(&target, &revision).unwrap().is_empty());
        let publish = || {
            store
                .published_tables(&target, Identity::of(&target).unwrap(), revision.clone(), vec![1])
                .unwrap()
        };
        let stale = publish();
        let newest = publish();
        assert!(store
            .published_tables(&target, original, revision.clone(), vec![1])
            .is_none());
        store.remember_tables(&target, &newest, vec![]).unwrap();
        assert!(store.remember_tables(&target, &stale, vec![table.clone()]).is_err());
        let mut imported = table.clone();
        imported.at = 0;
        assert!(store.remember_tables(&target, &publish(), vec![imported]).is_err());
        assert!(store.table_sources(&target, &revision).unwrap().is_empty());
        store.remember_tables(&target, &publish(), vec![table.clone()]).unwrap();
        let stale = publish();
        store.clear_tables().unwrap();
        assert!(store.remember_tables(&target, &stale, vec![table.clone()]).is_err());
        assert!(store.table_sources(&target, &revision).unwrap().is_empty());
        assert_eq!(store.linked(&table.id).unwrap(), canonical(&source));
        store.clear().unwrap();
        assert!(store.remember_tables(&target, &publish(), vec![table.clone()]).is_err());
        assert!(store.table_sources(&target, &revision).unwrap().is_empty());
        store.keep(false).unwrap();
        assert!(store.remember_tables(&target, &revision, vec![table]).is_err());
        assert!(!store.file().exists());
    }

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
        assert_eq!(store.linked(&id).unwrap(), canonical(&original));
        fs::rename(&original, &other).unwrap();
        assert!(store.linked(&id).is_err());
        fs::write(&original, b"two").unwrap();
        assert!(store.linked(&id).is_err());
        assert_eq!(store.locate(&id, &original).unwrap(), FileRefStatus::Changed);
        assert!(store.linked(&id).is_err());
        let next = store.link(&original).unwrap();
        assert_ne!(id, next);
        assert_eq!(store.locate(&id, &other).unwrap(), FileRefStatus::Found);
        assert_eq!(store.linked(&id).unwrap(), canonical(&other));
        assert_eq!(store.linked(&next).unwrap(), canonical(&original));
        store.keep(false).unwrap();
        assert!(store.link(&original).is_err());
        assert!(store.linked(&id).is_err());
    }

    #[test]
    fn marks_that_move_to_a_new_version_leave_the_link_behind() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("report.pdf");
        let store = ReadingStore::new(&dir.path().join("cfg"), &dir.path().join("scratch"), true);
        for keep in [true, false] {
            fs::write(&file, b"one").unwrap();
            let id = store.link(&file).unwrap();
            store.set_places(&file, places(&[1, 4])).unwrap();
            fs::write(&file, b"another version").unwrap();
            let old = store.earlier(&file).unwrap();
            let now = store.resolve(&file, &old.id, keep).unwrap();
            assert_eq!(now.places, if keep { places(&[1, 4]) } else { vec![] });
            assert_ne!(now.id, id);
            assert_eq!(store.status(&id), FileRefStatus::Changed);
            fs::write(&file, b"one").unwrap();
            assert_eq!(store.linked(&id).unwrap(), canonical(&file));
            fs::write(&file, b"another version").unwrap();
            store.set_places(&file, vec![]).unwrap();
        }
    }

    #[test]
    fn links_follow_a_file_that_quirehut_saves_also_when_two_meet() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("report.pdf");
        let store = ReadingStore::new(&dir.path().join("cfg"), &dir.path().join("scratch"), true);
        fs::write(&file, b"two").unwrap();
        let later = store.link(&file).unwrap();
        store.set_places(&file, places(&[7])).unwrap();
        fs::write(&file, b"one").unwrap();
        let id = store.link(&file).unwrap();
        store.set_places(&file, places(&[1])).unwrap();
        assert_eq!(store.before_replace(&file, &file), Some(id.clone()));
        fs::write(&file, b"two").unwrap();
        store
            .replaced(&file, &id, ff_export::sha256_file(&file).unwrap(), 3)
            .unwrap();
        for link in [&id, &later] {
            assert_eq!(store.linked(link).unwrap(), canonical(&file));
        }
        assert_eq!(store.for_path(&file).unwrap().places, places(&[1, 7]));
    }

    #[test]
    fn fifty_page_turns_read_the_open_file_only_once() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("long.pdf");
        let store = ReadingStore::new(&dir.path().join("cfg"), &dir.path().join("scratch"), true);
        fs::write(&file, b"%PDF-1.4 long").unwrap();
        // A file that changed just now is read each time. This one has been at rest for a while.
        let written = fs::File::options().write(true).open(&file).unwrap();
        written
            .set_modified(SystemTime::now() - Duration::from_secs(60))
            .unwrap();
        drop(written);
        store.for_path(&file).unwrap();
        store.for_path(&file).unwrap();
        for n in 1..=50 {
            store.set_last_page(&file, Some(n)).unwrap();
        }
        let reads = store.reads.load(Ordering::Relaxed);
        assert_eq!(reads, 1);
        assert_eq!(store.for_path(&file).unwrap().last_page, Some(50));
        fs::write(&file, b"different size").unwrap();
        assert_eq!(store.for_path(&file).unwrap().status, FileRefStatus::Changed);
        assert_eq!(store.reads.load(Ordering::Relaxed), 2);
        let other = dir.path().join("next.pdf");
        fs::write(&other, b"different size").unwrap();
        fs::remove_file(&file).unwrap();
        fs::rename(&other, &file).unwrap();
        store.for_path(&file).unwrap();
        assert_eq!(store.reads.load(Ordering::Relaxed), 3);
        let output = fs::File::options().write(true).open(&file).unwrap();
        output
            .set_modified(UNIX_EPOCH + Duration::from_secs(1_600_000_000))
            .unwrap();
        store.for_path(&file).unwrap();
        assert_eq!(store.reads.load(Ordering::Relaxed), 4);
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
        store.keep(true).unwrap();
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
        store.keep(false).unwrap();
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
    fn replacing_a_file_does_not_transfer_private_notes_even_after_turning_a_page() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("report.pdf");
        let store = ReadingStore::new(&dir.path().join("cfg"), &dir.path().join("scratch"), true);
        fs::write(&file, b"one").unwrap();
        store
            .set_places(
                &file,
                vec![ReadingPlace {
                    page: 0,
                    note: "Private".into(),
                }],
            )
            .unwrap();
        store.set_last_page(&file, Some(4)).unwrap();
        fs::write(&file, b"two").unwrap();
        let changed = store.for_path(&file).unwrap();
        assert_eq!(changed.status, FileRefStatus::Changed);
        assert!(changed.places.is_empty());
        assert_eq!(changed.last_page, None);
        store.set_last_page(&file, Some(2)).unwrap();
        assert!(store.for_path(&file).unwrap().places.is_empty());
        fs::write(&file, b"one").unwrap();
        assert_eq!(store.for_path(&file).unwrap().places[0].note, "Private");
        fs::rename(&file, dir.path().join("copy.pdf")).unwrap();
        assert!(store.for_path(&dir.path().join("copy.pdf")).unwrap().places.is_empty());
    }

    // Some systems give two quick saves the same time. With the same length nothing but the content differs.
    #[test]
    fn a_file_replaced_within_the_same_moment_is_read_again() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("report.pdf");
        let store = ReadingStore::new(&dir.path().join("cfg"), &dir.path().join("scratch"), true);
        let moment = SystemTime::now();
        let save = |content: &[u8]| {
            fs::write(&file, content).unwrap();
            fs::File::options()
                .write(true)
                .open(&file)
                .unwrap()
                .set_modified(moment)
                .unwrap();
        };
        save(b"one");
        let place = ReadingPlace {
            page: 0,
            note: "Private".into(),
        };
        store.set_places(&file, vec![place]).unwrap();
        save(b"two");
        let changed = store.for_path(&file).unwrap();
        assert_eq!(changed.status, FileRefStatus::Changed);
        assert!(changed.places.is_empty());
        save(b"one");
        assert_eq!(store.for_path(&file).unwrap().places[0].note, "Private");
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

        store.clear().unwrap();
        assert!(!cfg.join("places.json").exists());
        let after = store.for_path(&pdf).unwrap();
        assert!(after.places.is_empty());
        assert_eq!(after.last_page, None);
    }
}
