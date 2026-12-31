//! A reviewed copy of saved Markdown and what belongs to it, not a recursive copy of everything beside it.
use super::*;
use ff_core::{ApiProject, BackupContents, BackupEntry, BackupKind, Reminder};
use ff_export::transfer::{hash, open_inside, Root};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Seek;

/// The list of contents inside a backup, and the reminders. Notes end in `.md`, so neither can meet one.
pub(super) const CONTENTS: &str = "contents.json";
pub(super) const REMINDERS: &str = "reminders.json";
pub(super) const PROJECTS: &str = "projects";
/// The version of the list. A later one can hold things that this program would lose.
pub(super) const FORMAT: u32 = 1;
pub(super) const PROJECT: usize = 4 << 20;
const ATTACHED_BYTES: u64 = 512 << 20;
const PROJECT_FILES: usize = 1_000;

pub(super) struct Preview {
    token: String,
    root: Root,
    snapshot: Snapshot,
    /// Projects from other places, with the name each one gets.
    projects: Vec<(String, PathBuf, Part)>,
    reminders: Option<Vec<u8>>,
    contents: BackupContents,
    /// When a folder of notes was chosen, only that folder belongs to this copy.
    chosen: Option<String>,
}

#[derive(Default)]
struct Snapshot {
    files: BTreeMap<String, Part>,
    notes: usize,
    unread: usize,
    missing: usize,
    bytes: u64,
}

#[derive(Clone, PartialEq)]
struct Part {
    identity: Identity,
    digest: String,
    kind: BackupKind,
    title: Option<String>,
}
impl Part {
    fn entry(&self, name: &str) -> BackupEntry {
        BackupEntry {
            name: name.to_owned(),
            kind: self.kind,
            bytes: self.identity.len,
            digest: self.digest.clone(),
            title: self.title.clone(),
            state: None,
        }
    }
}

/// The reminders of a backup. A note without an id of its own is known by its file name, because the id it has here
/// means nothing on another drive.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Kept {
    pub(super) format: u32,
    pub(super) reminders: Vec<Reminder>,
    pub(super) files: BTreeMap<String, String>,
}

/// A saved project that can be opened again and holds no credentials.
pub(super) fn is_project(name: &str, bytes: &[u8]) -> bool {
    attachments::plain_name(name)
        && name.to_ascii_lowercase().ends_with(".api.json")
        && bytes.len() <= PROJECT
        && serde_json::from_slice::<ApiProject>(bytes).is_ok_and(|p| p.check_opening().is_ok())
}

/// The same limits and revision checks apply to the preview and the bytes that enter the ZIP.
fn read(folder: &Path, name: &str, max: usize) -> Result<(Identity, String, Vec<u8>)> {
    let (_, mut file) = open_inside(folder, Path::new(name))?;
    let id = Identity::of_file(&file)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if file.metadata()?.nlink() != 1 {
            return Err(FfError::PermissionDenied);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT,
        };
        // SAFETY: the file stays open and the structure is filled by this call.
        let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0
            || info.nNumberOfLinks != 1
            || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        {
            return Err(FfError::PermissionDenied);
        }
    }
    if id.len > max as u64 {
        return Err(FfError::InputChanged);
    }
    let mut bytes = Vec::new();
    (&mut file).take(id.len + 1).read_to_end(&mut bytes)?;
    file.rewind()?;
    let (sha, _) = hash(&mut file, id.len, &mut |_| Ok(()))?;
    if bytes.len() as u64 != id.len || Identity::of_file(&file)? != id {
        return Err(FfError::InputChanged);
    }
    Ok((id, sha.iter().map(|b| format!("{b:02x}")).collect(), bytes))
}

/// A folder of notes is a folder tag, the same one the list of notes groups by.
fn own_folder(note: &NoteFile) -> Option<&str> {
    note.tags
        .iter()
        .find(|t| t.starts_with("folder/") && t.len() > 7)
        .map(|t| &t[7..])
}

/// The name of a folder as the page shows it. A note is in it when its folder is the same or inside it.
fn chosen_folder(wanted: Option<&str>) -> Result<Option<String>> {
    let Some(wanted) = wanted else { return Ok(None) };
    let name = wanted.trim();
    let unfit = name.is_empty()
        || name.len() > 240
        || name.starts_with('/')
        || name.ends_with('/')
        || name.chars().any(char::is_control);
    if unfit {
        return Err(FfError::invalid("Choose a folder of notes from the list."));
    }
    Ok(Some(name.to_owned()))
}

fn snapshot(folder: &Path, chosen: Option<&str>) -> Result<Snapshot> {
    check_folder(folder)?;
    let mut copy = Snapshot::default();
    let mut pictures = BTreeSet::new();
    let mut attached = BTreeSet::new();
    let mut total = 0;
    for (i, item) in fs::read_dir(folder)?.enumerate() {
        if i >= 100_000 {
            return Err(FfError::invalid("Choose a notebook with fewer files in its folder."));
        }
        let item = item?;
        let path = item.path();
        if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
            || item.file_name().to_string_lossy().starts_with('.')
        {
            continue;
        }
        if copy.notes + copy.unread >= NOTES {
            return Err(FfError::invalid("Back up at most 20,000 notes at a time."));
        }
        let Some(name) = path
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| attachments::plain_name(n))
        else {
            copy.unread += 1;
            continue;
        };
        if !item.file_type()?.is_file() {
            copy.unread += 1;
            continue;
        }
        total += item.metadata()?.len().min((BODY + HEADER + 1) as u64);
        if total > BOOK_BYTES {
            return Err(FfError::invalid("Back up at most 128 MiB of Markdown at a time."));
        }
        let Ok((identity, digest, bytes)) = read(folder, name, BODY + HEADER) else {
            copy.unread += 1;
            continue;
        };
        let Some(note) = std::str::from_utf8(&bytes)
            .ok()
            .and_then(|s| parse(&path, &identity, s).ok())
        else {
            copy.unread += 1;
            continue;
        };
        // A file that cannot be read says nothing about its folder, so it is reported wherever it was found.
        if chosen.is_some_and(|want| {
            own_folder(&note).is_none_or(|own| own != want && !own.starts_with(&format!("{want}/")))
        }) {
            continue;
        }
        for reference in facts::pictures(&note.text, usize::MAX) {
            pictures.insert(reference.to_owned());
            if pictures.len() > NOTES {
                return Err(FfError::invalid("Back up at most 20,000 notebook pictures at a time."));
            }
        }
        attached.extend(attachments::named(&note.links));
        copy.missing += attachments::unusable(&note.links);
        copy.notes += 1;
        copy.add(name.into(), BackupKind::Note, Some(note.title), (identity, digest));
    }
    copy.attachments(folder, attached)?;
    if chosen.is_none() {
        copy.projects(folder)?;
    }
    // Never enumerate assets: an unreferenced picture may belong to a draft, history or Deleted.
    if !pictures.is_empty() && check_folder(&folder.join("assets")).is_err() {
        copy.missing += pictures.len();
        return Ok(copy);
    }
    let mut size = 0;
    for name in pictures {
        let Ok((identity, digest, bytes)) = read(folder, &name, PICTURE) else {
            copy.missing += 1;
            continue;
        };
        size += identity.len;
        if size > BOOK_BYTES {
            return Err(FfError::invalid(
                "Back up at most 128 MiB of notebook pictures at a time.",
            ));
        }
        if !picture_extension(&bytes).is_ok_and(|ext| name.ends_with(ext)) {
            copy.missing += 1;
            continue;
        }
        copy.add(name, BackupKind::Picture, None, (identity, digest));
    }
    Ok(copy)
}

impl Snapshot {
    fn add(&mut self, name: String, kind: BackupKind, title: Option<String>, (identity, digest): (Identity, String)) {
        self.bytes += identity.len;
        self.files.insert(
            name,
            Part {
                identity,
                digest,
                kind,
                title,
            },
        );
    }
    /// The files are the ones that were reviewed. Projects from other places are checked one by one.
    fn same(&self, reviewed: &Self) -> bool {
        self.files == reviewed.files && self.unread == reviewed.unread && self.missing == reviewed.missing
    }
    fn count(&self, kind: BackupKind) -> usize {
        self.files.values().filter(|p| p.kind == kind).count()
    }

    /// As with pictures, only the copies that a note names come along.
    fn attachments(&mut self, folder: &Path, names: BTreeSet<String>) -> Result<()> {
        if names.len() > NOTES {
            return Err(FfError::invalid("Back up at most 20,000 attachments at a time."));
        }
        if !names.is_empty() && check_folder(&folder.join(attachments::ATTACHMENTS)).is_err() {
            self.missing += names.len();
            return Ok(());
        }
        let mut size = 0;
        for name in names {
            let Ok((identity, digest, _)) = read(folder, &name, attachments::ATTACHMENT) else {
                self.missing += 1;
                continue;
            };
            size += identity.len;
            if size > ATTACHED_BYTES {
                return Err(FfError::invalid("Back up at most 512 MiB of attachments at a time."));
            }
            self.add(name, BackupKind::Attachment, None, (identity, digest));
        }
        Ok(())
    }

    /// Projects that were restored into the notebook, or that a person keeps there.
    fn projects(&mut self, folder: &Path) -> Result<()> {
        let dir = folder.join(PROJECTS);
        if check_folder(&dir).is_err() {
            return Ok(());
        }
        for (i, item) in fs::read_dir(&dir)?.enumerate() {
            let name = item?.file_name();
            let Some(name) = name.to_str().filter(|n| n.to_ascii_lowercase().ends_with(".api.json")) else {
                continue;
            };
            if i >= PROJECT_FILES {
                return Err(FfError::invalid("Keep at most 1,000 projects in a notebook."));
            }
            let place = format!("{PROJECTS}/{name}");
            match read(folder, &place, PROJECT) {
                Ok((identity, digest, bytes)) if is_project(name, &bytes) => {
                    self.add(place, BackupKind::ApiProject, None, (identity, digest))
                }
                _ => self.unread += 1,
            }
        }
        Ok(())
    }
}

impl Broker {
    pub(super) fn preview_backup(
        &self,
        book: &mut Book,
        key: &str,
        wanted: Option<&str>,
        handles: Vec<String>,
    ) -> Result<Reply> {
        if handles.len() > PROJECT_FILES {
            return Err(FfError::invalid("Add at most 1,000 projects."));
        }
        let mut projects = vec![];
        for handle in &handles {
            let file = self.file(handle)?;
            file.identity.check(&file.path)?;
            projects.push((file.name, file.path));
        }
        book.preview_backup(key, wanted, projects, self.all_reminders())
    }
}

/// Reminders of the notes in a backup. Those without a note belong to the whole notebook.
fn reminders_of(book: &Book, snapshot: &Snapshot, whole: bool, all: Vec<Reminder>) -> Kept {
    let mut files = BTreeMap::new();
    let reminders = all
        .into_iter()
        .filter(|r| {
            let Some(id) = &r.note else { return whole };
            let name = book
                .index
                .get(id)
                .filter(|(path, _)| path.parent() == Some(&book.folder))
                .and_then(|(path, _)| path.file_name()?.to_str());
            let Some(name) = name.filter(|n| snapshot.files.contains_key(*n)) else {
                return false;
            };
            if book.cache.get(id).is_some_and(|e| is_foreign(&e.preview)) {
                files.insert(id.clone(), name.to_owned());
            }
            true
        })
        .collect();
    Kept {
        format: FORMAT,
        reminders,
        files,
    }
}

impl Book {
    pub(super) fn preview_backup(
        &mut self,
        key: &str,
        wanted: Option<&str>,
        projects: Vec<(String, PathBuf)>,
        reminders: Result<Vec<Reminder>>,
    ) -> Result<Reply> {
        if key != preferences::owner(self) {
            return Err(FfError::InputChanged);
        }
        self.backup = None;
        self.scan()?;
        let root = Root::new(&self.folder)?;
        let chosen = chosen_folder(wanted)?;
        let mut snapshot = snapshot(&self.folder, chosen.as_deref())?;
        root.check()?;
        let mut unread = snapshot.unread;
        let kept = match reminders {
            Ok(all) => reminders_of(self, &snapshot, chosen.is_none(), all),
            Err(_) => {
                // The notes can still be backed up when only the list of reminders is damaged.
                unread += 1;
                reminders_of(self, &snapshot, false, vec![])
            }
        };
        let mut entries: Vec<_> = snapshot.files.iter().map(|(name, part)| part.entry(name)).collect();
        let mut added = vec![];
        for (name, path) in projects {
            let (dir, file) = (path.parent(), path.file_name().and_then(|n| n.to_str()));
            let read = dir.zip(file).map(|(dir, file)| read(dir, file, PROJECT));
            let Some(Ok((identity, digest, bytes))) = read else {
                return Err(FfError::invalid(format!("{name} could not be read. Choose it again.")));
            };
            if !is_project(&name, &bytes) {
                return Err(FfError::invalid(format!(
                    "{name} is not a saved API Studio project. Choose files ending in .api.json."
                )));
            }
            // The same project can already be in the notebook, or be chosen twice.
            if entries
                .iter()
                .any(|e| e.kind == BackupKind::ApiProject && e.digest == digest)
            {
                continue;
            }
            let stem = &name[..name.len() - ".api.json".len()];
            let place = (1..)
                .map(|n| match n {
                    1 => format!("{PROJECTS}/{name}"),
                    n => format!("{PROJECTS}/{stem} ({n}).api.json"),
                })
                .find(|p| !entries.iter().any(|e| e.name.to_lowercase() == p.to_lowercase()))
                .unwrap_or_default();
            let part = Part {
                identity,
                digest,
                kind: BackupKind::ApiProject,
                title: None,
            };
            snapshot.bytes += part.identity.len;
            entries.push(part.entry(&place));
            added.push((place, path, part));
        }
        restore::fits(&entries, 0)?;
        let kept_count = kept.reminders.len();
        let token = ff_jobs::id();
        let reply = to_json(serde_json::json!({
            "token": token, "folder": root.name(), "notes": snapshot.notes,
            "pictures": snapshot.count(BackupKind::Picture),
            "attachments": snapshot.count(BackupKind::Attachment),
            "projects": snapshot.count(BackupKind::ApiProject) + added.len(),
            "reminders": kept_count, "bytes": snapshot.bytes,
            "unread": unread, "missing": snapshot.missing,
            "names": snapshot.files.keys().filter(|n| !n.contains('/')).collect::<Vec<_>>()
        }))?;
        if !entries.is_empty() {
            let reminders = (kept_count > 0)
                .then(|| serde_json::to_vec(&kept).map_err(|_| FfError::invalid("Check the reminders.")))
                .transpose()?;
            self.backup = Some(Preview {
                token,
                root,
                contents: BackupContents {
                    format: FORMAT,
                    entries,
                    unread,
                    missing: snapshot.missing,
                },
                projects: added,
                reminders,
                snapshot,
                chosen,
            });
        }
        Ok(reply)
    }

    pub(super) fn backup(&mut self, token: &str, to: &Path, scratch: &Path) -> Result<()> {
        let preview = self.backup.take_if(|p| p.token == token).ok_or(FfError::InputChanged)?;
        let invalid = || FfError::invalid("Choose a new ZIP file outside the notebook.");
        let name = to.file_name().and_then(|n| n.to_str()).ok_or_else(invalid)?;
        let dir = Root::new(to.parent().ok_or_else(invalid)?)?;
        if dir.path.starts_with(&self.folder)
            || !to.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
            || ff_export::sanitise(name) != name
        {
            return Err(invalid());
        }
        if dir.path.join(name).symlink_metadata().is_ok() {
            return Err(FfError::DestinationExists);
        }
        preview.root.check()?;
        // Pack private copies, never paths that can turn into links between inspection and packing.
        let work = scratch.join(ff_jobs::id());
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new().mode(0o700).create(&work)?;
        }
        #[cfg(not(unix))]
        fs::create_dir(&work)?;
        let result = preview.save(&work, &dir, name);
        let _ = fs::remove_dir_all(work);
        result
    }
}

impl Preview {
    fn save(&self, work: &Path, dir: &Root, name: &str) -> Result<()> {
        let mut parts = Vec::new();
        let mut guards = Vec::new();
        let mut contents = self.contents.clone();
        let put = |parts: &mut Vec<(PathBuf, String)>, name: &str, bytes: &[u8]| -> Result<()> {
            let path = work.join(parts.len().to_string());
            File::create_new(&path)?.write_all(bytes)?;
            parts.push((path, name.to_owned()));
            Ok(())
        };
        let own = self.snapshot.files.iter().map(|(entry, part)| (entry, None, part));
        let added = self
            .projects
            .iter()
            .map(|(entry, path, part)| (entry, Some(path), part));
        for (entry, elsewhere, part) in own.chain(added) {
            let (inside, file) = match elsewhere {
                Some(path) => path
                    .parent()
                    .zip(path.file_name().and_then(|n| n.to_str()))
                    .ok_or(FfError::InputChanged)?,
                None => {
                    if let Some((folder, _)) = entry.split_once('/') {
                        check_folder(&self.root.path.join(folder)).map_err(|_| FfError::InputChanged)?;
                    }
                    (self.root.path.as_path(), entry.as_str())
                }
            };
            let (identity, digest, bytes) =
                read(inside, file, part.identity.len as usize).map_err(|_| FfError::InputChanged)?;
            if identity != part.identity || digest != part.digest {
                return Err(FfError::InputChanged);
            }
            put(&mut parts, entry, &bytes)?;
            guards.push((inside.join(file), identity));
        }
        if let Some(bytes) = &self.reminders {
            put(&mut parts, REMINDERS, bytes)?;
            contents.entries.push(BackupEntry {
                name: REMINDERS.into(),
                kind: BackupKind::Reminders,
                bytes: bytes.len() as u64,
                digest: ff_export::sha256_file(&parts[parts.len() - 1].0)?,
                title: None,
                state: None,
            });
        }
        let list = serde_json::to_vec_pretty(&contents).map_err(|_| FfError::invalid("Check the note names."))?;
        restore::fits(&contents.entries, list.len() as u64)?;
        put(&mut parts, CONTENTS, &list)?;
        let staged = work.join("backup.zip");
        ff_export::pack::pack(&parts, &staged)?;
        let zip = ff_export::archive::list_archive(&staged, None)?;
        // Pack numbers colliding names, which would break the links in a notebook.
        if zip.entries.len() != parts.len()
            || zip.entries.iter().zip(&parts).any(|(item, (path, name))| {
                item.path != *name || fs::metadata(path).map_or(true, |m| m.len() != item.size)
            })
        {
            return Err(FfError::invalid(
                "Check for note names that look alike on other computers.",
            ));
        }
        self.root.check()?;
        if !snapshot(&self.root.path, self.chosen.as_deref())?.same(&self.snapshot) {
            return Err(FfError::InputChanged);
        }
        dir.check()?;
        ff_export::publish(&staged, &dir.path, name, Conflict::Ask, &guards)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(book: &mut Book, title: &str, tags: &[&str], text: &str) -> String {
        let saved = book
            .save(NoteFile {
                id: String::new(),
                title: title.into(),
                tags: tags.iter().map(|t| t.to_string()).collect(),
                pinned: false,
                links: vec![],
                text: text.into(),
                revision: String::new(),
                modified: 0,
            })
            .unwrap();
        saved.id
    }

    fn checked(book: &mut Book, folder: Option<&str>) -> serde_json::Value {
        let key = preferences::owner(book);
        match book.preview_backup(&key, folder, vec![], Ok(vec![])).unwrap() {
            Reply::Json(value) => value,
            _ => unreachable!(),
        }
    }

    #[test]
    fn a_chosen_folder_of_notes_is_exported_and_the_rest_of_the_notebook_stays_out() {
        let dir = tempfile::tempdir().unwrap();
        let mut book = Book::new(fs::canonicalize(dir.path()).unwrap());
        note(&mut book, "Plan", &["folder/Work"], "First");
        note(&mut book, "Deep", &["folder/Work/Later"], "Second");
        note(&mut book, "Home", &["folder/Home"], "Third");
        note(&mut book, "Loose", &[], "Fourth");
        assert_eq!(checked(&mut book, None)["notes"], 4);
        let preview = checked(&mut book, Some("Work"));
        assert_eq!(preview["notes"], 2);
        let names: Vec<String> = serde_json::from_value(preview["names"].clone()).unwrap();
        assert_eq!(names.len(), 2);
        assert!(names.iter().all(|n| n.ends_with(".md")));
        let scratch2 = tempfile::tempdir().unwrap();
        let to = scratch2.path().join("work.zip");
        let scratch = tempfile::tempdir().unwrap();
        book.backup(preview["token"].as_str().unwrap(), &to, scratch.path())
            .unwrap();
        let packed = ff_export::archive::list_archive(&to, None).unwrap();
        assert_eq!(packed.entries.len(), 3);
        assert_eq!(packed.entries[2].path, CONTENTS);
        assert!(packed.entries.iter().all(|e| !e.path.contains('/')));
        // A folder that is not among the notes exports nothing, and a malformed name is refused.
        assert_eq!(checked(&mut book, Some("Nowhere"))["notes"], 0);
        let key = preferences::owner(&book);
        assert!(book.preview_backup(&key, Some("/Work"), vec![], Ok(vec![])).is_err());
    }

    #[test]
    fn a_backup_that_could_not_be_restored_is_not_saved() {
        let dir = tempfile::tempdir().unwrap();
        let mut book = Book::new(fs::canonicalize(dir.path()).unwrap());
        note(&mut book, "Plan", &[], "First");
        let preview = checked(&mut book, None);
        // Stands for projects of up to 4 GiB, which the limits of the parts allow.
        book.backup.as_mut().unwrap().contents.entries[0].bytes = 2 << 30;
        let out = tempfile::tempdir().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let to = out.path().join("a.zip");
        let saved = book.backup(preview["token"].as_str().unwrap(), &to, scratch.path());
        assert!(matches!(saved, Err(FfError::InvalidRequest { detail }) if detail.contains("1 GiB")));
        assert!(!to.exists());
    }

    #[test]
    fn a_change_outside_the_chosen_folder_does_not_spoil_a_folder_export_and_one_inside_still_does() {
        let dir = tempfile::tempdir().unwrap();
        let mut book = Book::new(fs::canonicalize(dir.path()).unwrap());
        let plan = note(&mut book, "Plan", &["folder/Work"], "First");
        let home = note(&mut book, "Home", &["folder/Home"], "Second");
        let header = |id: &str, title: &str, tag: &str, text: &str| {
            format!(
                "---\nnote: {{\"id\":\"{id}\",\"title\":\"{title}\",\"tags\":[\"folder/{tag}\"],\"pinned\":false,\"links\":[]}}\n---\n{text}\n"
            )
        };
        let preview = checked(&mut book, Some("Work"));
        let scratch = tempfile::tempdir().unwrap();
        let scratch2 = tempfile::tempdir().unwrap();
        let to = scratch2.path().join("work.zip");
        // Another note of the notebook changed after the review. It is not part of this copy.
        let (path, _) = book.index.get(&home).unwrap().clone();
        fs::write(&path, header(&home, "Home", "Home", "Changed")).unwrap();
        book.backup(preview["token"].as_str().unwrap(), &to, scratch.path())
            .unwrap();
        assert_eq!(ff_export::archive::list_archive(&to, None).unwrap().entries.len(), 2);
        // A note that is exported must stay exactly as it was reviewed.
        let preview = checked(&mut book, Some("Work"));
        let to = scratch2.path().join("again.zip");
        let (path, _) = book.index.get(&plan).unwrap().clone();
        fs::write(&path, header(&plan, "Plan", "Work", "Changed")).unwrap();
        assert!(matches!(
            book.backup(preview["token"].as_str().unwrap(), &to, scratch.path()),
            Err(FfError::InputChanged)
        ));
        assert!(!to.exists());
    }
}
