//! Downloads is a separate, opt-in file operation. Map entries never grant permission to move files.
use super::{
    catalog, changed, invalid, label, lock_vault, move_file, now, settings, valid_id, vault, Broker, Cleanup, HashMap,
    HashSet, Identity, Instant, Mutex, Path, Permit, Read, Result, Root, Target, COPY_LIFETIME, MAX_BYTES,
};
use serde::{Deserialize, Serialize};
use std::{fs, io::Write, time::Duration};
use ts_rs::TS;

const MAX_ROWS: usize = 256;
const MAX_CHECKED: usize = 4096;
const MAX_RECORDS: usize = 2048;
const MAX_BOOK: usize = 4 << 20;
const BOOK: &str = "downloads-undo.json";

#[derive(Serialize, TS)]
#[ts(export)]
pub(crate) struct CareTidyPreview {
    plan: String,
    items: Vec<CareTidyItem>,
    skipped: usize,
    limited: bool,
}

#[derive(Serialize, TS)]
#[ts(export)]
struct CareTidyItem {
    id: String,
    name: String,
    folder: String,
    bytes: u64,
    status: CareTidyStatus,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
enum CareTidyStatus {
    Ready,
    Moved,
    Restored,
    Changed,
    Conflict,
    Unverified,
    Protected,
}

use CareTidyStatus as Status;

#[derive(Serialize, TS)]
#[ts(export)]
pub(crate) struct CareTidyHistory {
    batches: Vec<CareTidyResult>,
}

#[derive(Serialize, TS)]
#[ts(export)]
pub(crate) struct CareTidyResult {
    batch: String,
    when: u64,
    items: Vec<CareTidyItem>,
}

#[derive(Default)]
pub(super) struct Tidy {
    plans: Mutex<HashMap<String, Review>>,
}

struct Review {
    at: Instant,
    root: Root,
    files: Vec<Candidate>,
}

struct Candidate {
    id: String,
    target: Target,
    destination: Option<Root>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    batch: String,
    when: u64,
    root: Root,
    files: Vec<Position>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Position {
    id: String,
    leaf: String,
    identity: Identity,
    destination: Root,
}

fn category(leaf: &str) -> Option<&'static str> {
    if !move_file::leaf_safe(leaf)
        || leaf.starts_with(['.', '~'])
        || leaf.trim() != leaf
        || label(leaf.as_ref()) != leaf
        || leaf
            .chars()
            .any(|c| matches!(c, '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{feff}'))
    {
        return None;
    }
    let lower = leaf.to_ascii_lowercase();
    if lower.contains("backup") || lower.contains(".part.") || lower.contains(".tmp.") {
        return None;
    }
    // Archives, scripts, installers and project metadata may be someone's only working copy.
    match lower.rsplit_once('.')?.1 {
        "pdf" | "docx" | "odt" | "rtf" | "txt" => Some("Documents"),
        "csv" | "xlsx" | "ods" => Some("Spreadsheets"),
        "pptx" | "odp" => Some("Presentations"),
        "jpg" | "jpeg" | "png" | "gif" | "heic" | "heif" | "webp" | "avif" | "tif" | "tiff" | "bmp" => Some("Pictures"),
        "mp4" | "mov" | "avi" | "m4v" | "mkv" | "webm" | "mpeg" | "mpg" => Some("Movies"),
        "mp3" | "m4a" | "wav" | "flac" | "ogg" | "aac" | "aiff" | "opus" => Some("Music"),
        _ => None,
    }
}

fn local_directory(path: &Path) -> Result<Root> {
    if !catalog::local(path) {
        return Err(changed());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = fs::symlink_metadata(path)?;
        // SAFETY: geteuid has no arguments or preconditions.
        if meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o022 != 0 {
            return Err(changed());
        }
    }
    let dir = Root::new(path)?;
    if dir.path != path {
        return Err(changed());
    }
    Ok(dir)
}

fn downloads() -> Result<Root> {
    local_directory(&catalog::home()?.join("Downloads"))
}

fn missing(p: &Path) -> bool {
    matches!(fs::symlink_metadata(p), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

#[cfg(unix)]
fn create_folder(root: &Root, name: &str) -> Result<()> {
    use std::{ffi::CString, os::fd::AsRawFd};
    let parent = move_file::directory(root)?;
    let name = CString::new(name).map_err(|_| invalid())?;
    // SAFETY: the live descriptor identifies the reviewed parent. The name is a fixed single component.
    if unsafe { libc::mkdirat(parent.as_raw_fd(), name.as_ptr(), 0o700) } != 0 {
        return Err(changed());
    }
    parent.sync_all()?;
    Ok(())
}

#[cfg(windows)]
fn create_folder(root: &Root, name: &str) -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    let _parent = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&root.path)?;
    root.check()?;
    fs::create_dir(root.path.join(name))?;
    Ok(())
}

fn propose(root: &Root, path: &Path, available: &impl Fn(&Path) -> bool) -> Result<Candidate> {
    let name = path.file_name().and_then(|v| v.to_str()).ok_or_else(invalid)?;
    let folder = category(name).ok_or_else(invalid)?;
    let target = Target::new(path)?;
    if target.parent != *root || !move_file::selectable(&target) || !available(path) {
        return Err(changed());
    }
    let parent = root.path.join(folder);
    let destination = if missing(&parent) {
        None
    } else {
        Some(local_directory(&parent)?)
    };
    if !missing(&parent.join(name)) || !available(&parent.join(name)) {
        return Err(changed());
    }
    Ok(Candidate {
        id: ff_jobs::id(),
        target,
        destination,
    })
}

fn item(id: &str, name: &str, identity: &Identity, status: Status) -> CareTidyItem {
    CareTidyItem {
        id: id.into(),
        name: name.into(),
        folder: category(name).unwrap_or_default().into(),
        bytes: identity.len,
        status,
    }
}

impl Tidy {
    pub(super) fn revoke(&self) {
        self.plans.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    fn preview(&self, root: Root, grant: Permit<'_>, available: impl Fn(&Path) -> bool) -> Result<CareTidyPreview> {
        grant.check()?;
        root.check()?;
        let mut files = vec![];
        let mut skipped = 0;
        let mut limited = false;
        let until = Instant::now() + Duration::from_secs(3);
        for (index, entry) in fs::read_dir(&root.path)?.enumerate() {
            grant.check()?;
            if index >= MAX_CHECKED || files.len() == MAX_ROWS || Instant::now() >= until {
                limited = true;
                break;
            }
            if entry.as_ref().is_ok_and(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
                continue;
            }
            match entry.ok().and_then(|e| propose(&root, &e.path(), &available).ok()) {
                Some(file) => files.push(file),
                None => skipped += 1,
            }
        }
        root.check()?;
        files.sort_by(|a, b| {
            (category(&a.target.leaf), &a.target.leaf).cmp(&(category(&b.target.leaf), &b.target.leaf))
        });
        let items = files
            .iter()
            .map(|f| item(&f.id, &f.target.leaf, &f.target.identity, Status::Ready))
            .collect();
        let plan = ff_jobs::id();
        grant.run(|| {
            if !files.is_empty() {
                let mut plans = self.plans.lock().unwrap_or_else(|e| e.into_inner());
                plans.retain(|_, v| v.at.elapsed() < COPY_LIFETIME);
                if plans.len() >= 4 {
                    return Err(invalid());
                }
                plans.insert(
                    plan.clone(),
                    Review {
                        at: Instant::now(),
                        root,
                        files,
                    },
                );
            }
            Ok(CareTidyPreview {
                plan,
                items,
                skipped,
                limited,
            })
        })
    }

    fn take(&self, plan: &str, root: &Root, ids: &[String]) -> Result<Vec<Candidate>> {
        let review = self
            .plans
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(plan)
            .ok_or_else(invalid)?;
        if review.root != *root || review.at.elapsed() >= COPY_LIFETIME {
            return Err(changed());
        }
        let selected = selection(ids, &review.files, |f| &f.id)?;
        Ok(review
            .files
            .into_iter()
            .filter(|f| selected.contains(f.id.as_str()))
            .collect())
    }
}

fn selection<'a, T>(ids: &'a [String], files: &[T], id: impl Fn(&T) -> &str) -> Result<HashSet<&'a str>> {
    if ids.is_empty() || ids.len() > MAX_ROWS || ids.iter().any(|s| !valid_id(s)) {
        return Err(invalid());
    }
    let chosen = ids.iter().map(String::as_str).collect::<HashSet<_>>();
    if chosen.len() != ids.len() || files.iter().filter(|f| chosen.contains(id(f))).count() != chosen.len() {
        return Err(invalid());
    }
    Ok(chosen)
}

#[derive(Clone, Copy)]
enum Direction<'a> {
    Organise(Permit<'a>),
    Undo,
}

impl Position {
    fn pair(&self, root: &Root) -> (Target, Target) {
        let original = Target {
            parent: root.clone(),
            leaf: self.leaf.clone(),
            identity: self.identity.clone(),
            thumbnail_of: None,
            dir: None,
            bytes: None,
        };
        let sorted = Target {
            parent: self.destination.clone(),
            ..original.clone()
        };
        (original, sorted)
    }

    fn locations(&self, root: &Root, undo: bool) -> (Target, Target) {
        let (original, sorted) = self.pair(root);
        if undo {
            (sorted, original)
        } else {
            (original, sorted)
        }
    }

    fn status(&self, root: &Root) -> Status {
        let (original, sorted) = self.pair(root);
        if local_directory(&self.destination.path).as_ref().ok() != Some(&self.destination) {
            return Status::Changed;
        }
        if sorted.open().is_err() {
            return if missing(&sorted.path()) && original.open().is_ok() {
                Status::Restored
            } else {
                Status::Changed
            };
        }
        if missing(&original.path()) {
            Status::Moved
        } else {
            Status::Conflict
        }
    }

    fn result(&self, status: Status) -> CareTidyItem {
        item(&self.id, &self.leaf, &self.identity, status)
    }

    fn move_file(&self, root: &Root, direction: Direction<'_>, available: &impl Fn(&Path) -> bool) -> Status {
        if let Direction::Organise(grant) = direction {
            if grant.check().is_err() {
                return Status::Protected;
            }
        }
        let undo = matches!(direction, Direction::Undo);
        let (from, to) = self.locations(root, undo);
        if local_directory(&root.path).as_ref().ok() != Some(root)
            || local_directory(&self.destination.path).as_ref().ok() != Some(&self.destination)
            || from.open().is_err()
        {
            return Status::Changed;
        }
        if !move_file::selectable(&from)
            || !move_file::selectable(&to)
            || !available(&from.path())
            || !available(&to.path())
        {
            return Status::Protected;
        }
        if !missing(&to.path()) {
            return Status::Conflict;
        }
        let result = match direction {
            Direction::Organise(grant) => grant.run(|| move_file::move_one(&from, &to)),
            Direction::Undo => move_file::move_one(&from, &to),
        };
        if matches!(result, Err(ff_core::FfError::Cancelled)) {
            return Status::Protected;
        }
        if result.is_err() {
            return if from.open().is_ok() {
                Status::Protected
            } else {
                Status::Unverified
            };
        }
        if undo {
            Status::Restored
        } else {
            Status::Moved
        }
    }
}

// The only legal endpoints are the current Downloads folder and the one child derived from the exact leaf.
// Even a changed record cannot introduce an arbitrary path into an undo request.
fn load_book(config: &Path, root: &Root) -> Result<Vec<Batch>> {
    let path = config.join(BOOK);
    if missing(&path) {
        return Ok(vec![]);
    }
    let note = Target::new(&path)?;
    if note.identity.len > MAX_BOOK as u64 {
        return Err(invalid());
    }
    let mut bytes = vec![];
    note.open()?.take(MAX_BOOK as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != note.identity.len {
        return Err(changed());
    }
    let mut book: Vec<Batch> = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    let mut known = HashSet::new();
    if book.iter().map(|b| b.files.len()).sum::<usize>() > MAX_RECORDS {
        return Err(invalid());
    }
    for batch in &book {
        if batch.root != *root
            || !valid_id(&batch.batch)
            || !known.insert(&batch.batch)
            || batch.files.is_empty()
            || batch.files.len() > MAX_ROWS
        {
            return Err(invalid());
        }
        for f in &batch.files {
            if !valid_id(&f.id)
                || !known.insert(&f.id)
                || f.identity.len > MAX_BYTES
                || f.identity.file_key().is_none()
                || f.destination.path != root.path.join(category(&f.leaf).ok_or_else(invalid)?)
            {
                return Err(invalid());
            }
        }
    }
    // Intent is durable before moving. A crash can leave some files at the original names.
    for batch in &mut book {
        batch.files.retain(|f| f.status(root) != Status::Restored);
    }
    book.retain(|b| !b.files.is_empty());
    Ok(book)
}

fn save_book(config: &Path, book: &[Batch]) -> Result<()> {
    let data = serde_json::to_vec(book).map_err(|_| invalid())?;
    if data.len() > MAX_BOOK || book.iter().map(|b| b.files.len()).sum::<usize>() > MAX_RECORDS {
        return Err(invalid());
    }
    settings::write_with(&config.join(BOOK), |f| {
        f.write_all(&data)?;
        Ok(())
    })?;
    let note = Target::new(&config.join(BOOK))?;
    let mut saved = vec![];
    note.open()?.take(MAX_BOOK as u64 + 1).read_to_end(&mut saved)?;
    if saved != data {
        return Err(changed());
    }
    move_file::sync(config)
}

fn prepare(
    root: &Root,
    file: Candidate,
    grant: Permit<'_>,
    made: &mut HashMap<&'static str, Root>,
    available: &impl Fn(&Path) -> bool,
) -> Result<Position> {
    grant.check()?;
    let t = file.target;
    let group = category(&t.leaf).ok_or_else(invalid)?;
    let dir = root.path.join(group);
    if t.parent != *root || !available(&t.path()) || !available(&dir.join(&t.leaf)) || !move_file::selectable(&t) {
        return Err(changed());
    }
    t.open()?;
    let destination = if let Some(expected) = file.destination {
        expected
    } else if let Some(created) = made.get(group) {
        created.clone()
    } else {
        root.check()?;
        grant.run(|| create_folder(root, group))?;
        let created = local_directory(&dir)?;
        made.insert(group, created.clone());
        created
    };
    if local_directory(&dir)? != destination || !missing(&dir.join(&t.leaf)) {
        return Err(changed());
    }
    Ok(Position {
        id: file.id,
        leaf: t.leaf,
        identity: t.identity,
        destination,
    })
}

fn organise(
    config: &Path,
    root: Root,
    files: Vec<Candidate>,
    grant: Permit<'_>,
    available: impl Fn(&Path) -> bool,
) -> Result<CareTidyResult> {
    grant.check()?;
    let mut book = load_book(config, &root)?;
    if book.iter().map(|b| b.files.len()).sum::<usize>() + files.len() > MAX_RECORDS {
        return Err(invalid());
    }
    let mut made = HashMap::new();
    let mut result = CareTidyResult {
        batch: ff_jobs::id(),
        when: now(),
        items: vec![],
    };
    let mut ready = vec![];
    for file in files {
        let skipped = item(&file.id, &file.target.leaf, &file.target.identity, Status::Changed);
        match prepare(&root, file, grant, &mut made, &available) {
            Ok(f) => ready.push(f),
            Err(_) => result.items.push(skipped),
        }
    }
    if !ready.is_empty() {
        book.insert(
            0,
            Batch {
                batch: result.batch.clone(),
                when: result.when,
                files: ready,
                root: root.clone(),
            },
        );
        save_book(config, &book)?;
        for f in &book[0].files {
            result
                .items
                .push(f.result(f.move_file(&root, Direction::Organise(grant), &available)));
        }
        // A failed compaction leaves the durable intent intact for the next reconciliation.
        if let Ok(remaining) = grant.check().and_then(|_| load_book(config, &root)) {
            let _ = save_book(config, &remaining);
        }
    }
    Ok(result)
}

fn undo(
    config: &Path,
    root: &Root,
    batch: &str,
    ids: &[String],
    available: impl Fn(&Path) -> bool,
) -> Result<CareTidyResult> {
    let book = load_book(config, root)?;
    let group = book.iter().find(|b| b.batch == batch).ok_or_else(invalid)?;
    let selected = selection(ids, &group.files, |f| &f.id)?;
    let items = group
        .files
        .iter()
        .filter(|f| selected.contains(f.id.as_str()))
        .map(|f| f.result(f.move_file(root, Direction::Undo, &available)))
        .collect();
    if let Ok(remaining) = load_book(config, root) {
        let _ = save_book(config, &remaining);
    }
    Ok(CareTidyResult {
        batch: batch.into(),
        when: group.when,
        items,
    })
}

fn available(broker: &Broker, path: &Path) -> bool {
    broker.care_available(path) && !broker.care_kept(path)
}

impl Cleanup {
    fn downloads_permission(&self, broker: &Broker) -> Result<Permit<'_>> {
        let grant = self.permit();
        if cfg!(target_os = "macos") && !broker.care_folders() {
            return Err(ff_core::FfError::invalid("allow folder sizes in Computer Care first"));
        }
        grant.check()?;
        Ok(grant)
    }

    pub(crate) fn tidy_preview(&self, broker: &Broker) -> Result<CareTidyPreview> {
        let grant = self.downloads_permission(broker)?;
        self.tidy.preview(downloads()?, grant, |path| available(broker, path))
    }

    pub(crate) fn tidy_dismiss(&self, plan: &str) {
        self.tidy.plans.lock().unwrap_or_else(|e| e.into_inner()).remove(plan);
    }

    pub(crate) fn tidy_apply(&self, broker: &Broker, plan: &str, ids: &[String]) -> Result<CareTidyResult> {
        let _guard = self.change.try_lock().map_err(|_| invalid())?;
        let grant = self.downloads_permission(broker)?;
        let root = downloads()?;
        let files = self.tidy.take(plan, &root, ids)?;
        let _lock = lock_vault(&vault(broker.config(), true)?)?;
        organise(broker.config(), root, files, grant, |p| available(broker, p))
    }

    pub(crate) fn tidy_history(&self, broker: &Broker) -> Result<CareTidyHistory> {
        let _guard = self.change.try_lock().map_err(|_| invalid())?;
        if missing(&broker.config().join(BOOK)) {
            return Ok(CareTidyHistory { batches: vec![] });
        }
        let grant = self.downloads_permission(broker)?;
        let root = downloads()?;
        let _lock = lock_vault(&vault(broker.config(), false)?)?;
        let batches = load_book(broker.config(), &root)?
            .into_iter()
            .map(|b| CareTidyResult {
                batch: b.batch,
                when: b.when,
                items: b.files.iter().map(|f| f.result(f.status(&root))).collect(),
            })
            .collect();
        grant.check()?;
        Ok(CareTidyHistory { batches })
    }

    // A verified, explicitly selected receipt can always be returned. It never grants a new move.
    pub(crate) fn tidy_undo(&self, broker: &Broker, batch: &str, ids: &[String]) -> Result<CareTidyResult> {
        let _guard = self.change.try_lock().map_err(|_| invalid())?;
        let _lock = lock_vault(&vault(broker.config(), false)?)?;
        undo(broker.config(), &downloads()?, batch, ids, |p| available(broker, p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> (tempfile::TempDir, Root) {
        // The normal TempDir prefix is hidden and is deliberately refused by move_file::user_file.
        let home = tempfile::Builder::new().prefix("tidy-home-").tempdir().unwrap();
        let path = home.path().canonicalize().unwrap().join("Downloads");
        super::super::new_directory(&path).unwrap();
        let root = local_directory(&path).unwrap();
        (home, root)
    }

    #[test]
    fn only_selected_downloads_move_and_the_same_objects_return_after_a_restart() {
        let (home, root) = sample();
        let cleanup = Cleanup::default();
        let tidy = &cleanup.tidy;
        for name in [
            "invoice.pdf",
            "second.pdf",
            "picture.jpg",
            "backup.pdf",
            ".hidden.txt",
            "setup.exe",
            "data.zip",
            "project.ts",
            "story.pdf.icloud",
        ] {
            fs::write(root.path.join(name), name).unwrap();
        }
        let preview = tidy.preview(root.clone(), cleanup.permit(), |_| true).unwrap();
        assert_eq!(preview.items.len(), 3);
        assert!(missing(&root.path.join("Documents")));
        let chosen = preview
            .items
            .iter()
            .filter(|i| i.folder == "Documents")
            .map(|i| i.id.clone())
            .collect::<Vec<_>>();
        let files = tidy.take(&preview.plan, &root, &chosen).unwrap();
        assert!(tidy.take(&preview.plan, &root, &chosen).is_err());
        let reply = organise(home.path(), root.clone(), files, cleanup.permit(), |_| true).unwrap();
        assert_eq!(reply.items.len(), 2);
        assert!(reply.items.iter().all(|i| i.status == Status::Moved));
        assert_eq!(fs::read(root.path.join("picture.jpg")).unwrap(), b"picture.jpg");
        assert_eq!(
            fs::read(root.path.join("Documents/invoice.pdf")).unwrap(),
            b"invoice.pdf"
        );
        assert_eq!(load_book(home.path(), &root).unwrap()[0].files.len(), 2);
        undo(home.path(), &root, &reply.batch, &chosen[..1], |_| true).unwrap();
        assert_eq!(load_book(home.path(), &root).unwrap()[0].files.len(), 1);
        undo(home.path(), &root, &reply.batch, &chosen[1..], |_| true).unwrap();
        assert!(load_book(home.path(), &root).unwrap().is_empty());
        assert_eq!(fs::read(root.path.join("invoice.pdf")).unwrap(), b"invoice.pdf");
        assert_eq!(fs::read(root.path.join("second.pdf")).unwrap(), b"second.pdf");
    }

    #[test]
    fn a_replacement_or_a_new_destination_cannot_receive_an_old_move_or_undo() {
        let (home, root) = sample();
        let cleanup = Cleanup::default();
        let tidy = &cleanup.tidy;
        let name = root.path.join("photo.jpg");
        fs::write(&name, "original").unwrap();
        let first = tidy.preview(root.clone(), cleanup.permit(), |_| true).unwrap();
        let files = tidy
            .take(&first.plan, &root, std::slice::from_ref(&first.items[0].id))
            .unwrap();
        fs::rename(&name, root.path.join("other.jpg")).unwrap();
        fs::write(&name, "replacement").unwrap();
        let result = organise(home.path(), root.clone(), files, cleanup.permit(), |_| true).unwrap();
        assert!(result.items[0].status == Status::Changed);
        assert_eq!(fs::read(&name).unwrap(), b"replacement");
        assert!(missing(&root.path.join("Pictures")));
        let checked = tidy.preview(root.clone(), cleanup.permit(), |_| true).unwrap();
        let selection = checked.items.iter().map(|f| f.id.clone()).collect::<Vec<_>>();
        let files = tidy.take(&checked.plan, &root, &selection).unwrap();
        let moved = organise(home.path(), root.clone(), files, cleanup.permit(), |_| true).unwrap();
        fs::write(&name, "new owner").unwrap();
        let retried = undo(home.path(), &root, &moved.batch, &selection, |_| true).unwrap();
        assert!(retried.items.iter().any(|i| i.status == Status::Conflict));
        assert_eq!(fs::read(name).unwrap(), b"new owner");
        assert_eq!(fs::read(root.path.join("Pictures/photo.jpg")).unwrap(), b"replacement");
        assert_eq!(fs::read(root.path.join("other.jpg")).unwrap(), b"original");
    }

    #[test]
    fn invalid_expired_and_unapproved_download_choices_are_rejected() {
        let (_home, root) = sample();
        let cleanup = Cleanup::default();
        let tidy = &cleanup.tidy;
        let name = root.path.join("draft.txt");
        fs::write(&name, "draft").unwrap();
        assert!(tidy
            .preview(root.clone(), cleanup.permit(), |_| false)
            .unwrap()
            .items
            .is_empty());
        let review = tidy.preview(root.clone(), cleanup.permit(), |_| true).unwrap();
        let id = review.items[0].id.clone();
        assert!(tidy.take(&review.plan, &root, &[id.clone(), id]).is_err());
        let review = tidy.preview(root.clone(), cleanup.permit(), |_| true).unwrap();
        assert!(tidy.take(&review.plan, &root, &[ff_jobs::id()]).is_err());
        let review = tidy.preview(root.clone(), cleanup.permit(), |_| true).unwrap();
        tidy.plans.lock().unwrap().get_mut(&review.plan).unwrap().at -= COPY_LIFETIME;
        assert!(tidy
            .take(&review.plan, &root, std::slice::from_ref(&review.items[0].id))
            .is_err());
        assert_eq!(fs::read(name).unwrap(), b"draft");
    }

    #[test]
    fn revocation_blocks_pending_late_and_already_consumed_requests_but_keeps_undo() {
        let (home, root) = sample();
        let cleanup = Cleanup::default();
        let tidy = &cleanup.tidy;
        let path = root.path.join("invoice.pdf");
        fs::write(&path, "original").unwrap();
        let old = cleanup.permit();
        let preview = tidy.preview(root.clone(), old, |_| true).unwrap();
        let ids = [preview.items[0].id.clone()];
        cleanup.revoke();
        assert!(tidy.take(&preview.plan, &root, &ids).is_err());
        assert!(tidy.preview(root.clone(), old, |_| true).is_err());
        let next = cleanup.permit();
        let preview = tidy.preview(root.clone(), next, |_| true).unwrap();
        let ids = [preview.items[0].id.clone()];
        let files = tidy.take(&preview.plan, &root, &ids).unwrap();
        // Simulate withdrawing consent during the last availability check.
        let result = organise(home.path(), root.clone(), files, next, |_| {
            cleanup.revoke();
            true
        })
        .unwrap();
        assert!(result.items[0].status != Status::Moved);
        assert!(missing(&root.path.join("Documents")));
        assert_eq!(fs::read(&path).unwrap(), b"original");
        let grant = cleanup.permit();
        let preview = tidy.preview(root.clone(), grant, |_| true).unwrap();
        let ids = [preview.items[0].id.clone()];
        let files = tidy.take(&preview.plan, &root, &ids).unwrap();
        let moved = organise(home.path(), root.clone(), files, grant, |_| true).unwrap();
        cleanup.revoke();
        assert!(missing(&path));
        undo(home.path(), &root, &moved.batch, &ids, |_| true).unwrap();
        assert_eq!(fs::read(path).unwrap(), b"original");
    }

    #[test]
    fn a_stopped_move_returns_only_actual_verified_destinations() {
        let (home, root) = sample();
        let cleanup = Cleanup::default();
        let mut made = HashMap::new();
        let files = ["a.pdf", "b.pdf"].map(|name| {
            let path = root.path.join(name);
            fs::write(&path, name).unwrap();
            let checked = propose(&root, &path, &|_| true).unwrap();
            prepare(&root, checked, cleanup.permit(), &mut made, &|_| true).unwrap()
        });
        let receipt = Batch {
            batch: ff_jobs::id(),
            when: now(),
            root: root.clone(),
            files: files.into(),
        };
        save_book(home.path(), std::slice::from_ref(&receipt)).unwrap();
        assert!(receipt.files[0].move_file(&root, Direction::Organise(cleanup.permit()), &|_| true) == Status::Moved);
        let book = load_book(home.path(), &root).unwrap();
        assert_eq!(book[0].files.len(), 1);
        assert_eq!(book[0].files[0].leaf, "a.pdf");
        let mut corrupted = book;
        corrupted[0].files[0].leaf = "../a.pdf".into();
        save_book(home.path(), &corrupted).unwrap();
        assert!(load_book(home.path(), &root).is_err());
        assert_eq!(fs::read(root.path.join("Documents/a.pdf")).unwrap(), b"a.pdf");
        assert_eq!(fs::read(root.path.join("b.pdf")).unwrap(), b"b.pdf");
    }

    #[cfg(unix)]
    #[test]
    fn links_and_a_redirected_destination_are_never_followed() {
        let (home, root) = sample();
        let name = root.path.join("picture.png");
        fs::write(&name, "image").unwrap();
        std::os::unix::fs::symlink(&name, root.path.join("linked.png")).unwrap();
        let cleanup = Cleanup::default();
        let tidy = &cleanup.tidy;
        let review = tidy.preview(root.clone(), cleanup.permit(), |_| true).unwrap();
        assert_eq!(review.items.len(), 1);
        let files = tidy
            .take(&review.plan, &root, std::slice::from_ref(&review.items[0].id))
            .unwrap();
        std::os::unix::fs::symlink(home.path(), root.path.join("Pictures")).unwrap();
        let reply = organise(home.path(), root.clone(), files, cleanup.permit(), |_| true).unwrap();
        assert!(reply.items[0].status == Status::Changed);
        assert_eq!(fs::read(name).unwrap(), b"image");
        assert!(missing(&home.path().join("picture.png")));
    }
}
