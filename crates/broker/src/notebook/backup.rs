//! A reviewed copy of saved Markdown, not a recursive copy of everything beside it.
use super::*;
use ff_export::transfer::{open_inside, Root};
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Preview {
    token: String,
    root: Root,
    snapshot: Snapshot,
    /// When a folder of notes was chosen, only that folder belongs to this copy.
    chosen: Option<String>,
}

#[derive(Default, PartialEq)]
struct Snapshot {
    files: BTreeMap<String, (Identity, u64)>,
    notes: usize,
    unread: usize,
    missing: usize,
    bytes: u64,
}

/// The same limits and revision checks apply to the preview and the bytes that enter the ZIP.
fn read(folder: &Path, name: &str, max: usize) -> Result<(Identity, Vec<u8>)> {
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
    if bytes.len() as u64 != id.len || Identity::of_file(&file)? != id {
        return Err(FfError::InputChanged);
    }
    Ok((id, bytes))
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
            .filter(|n| ff_export::sanitise(n) == *n)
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
        let Ok((identity, bytes)) = read(folder, name, BODY + HEADER) else {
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
        copy.notes += 1;
        copy.bytes += identity.len;
        copy.files.insert(name.into(), (identity, stamp(&bytes)));
    }
    // Never enumerate assets: an unreferenced picture may belong to a draft, history or Deleted.
    if !pictures.is_empty() && check_folder(&folder.join("assets")).is_err() {
        copy.missing = pictures.len();
        return Ok(copy);
    }
    let mut size = 0;
    for name in pictures {
        let Ok((identity, bytes)) = read(folder, &name, PICTURE) else {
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
        copy.bytes += identity.len;
        copy.files.insert(name, (identity, stamp(&bytes)));
    }
    Ok(copy)
}

impl Book {
    pub(super) fn preview_backup(&mut self, key: &str, wanted: Option<&str>) -> Result<Reply> {
        if key != preferences::owner(self) {
            return Err(FfError::InputChanged);
        }
        self.backup = None;
        let root = Root::new(&self.folder)?;
        let chosen = chosen_folder(wanted)?;
        let snapshot = snapshot(&self.folder, chosen.as_deref())?;
        root.check()?;
        let token = ff_jobs::id();
        let reply = to_json(serde_json::json!({
            "token": token, "folder": root.name(), "notes": snapshot.notes,
            "pictures": snapshot.files.len() - snapshot.notes, "bytes": snapshot.bytes,
            "unread": snapshot.unread, "missing": snapshot.missing,
            "names": snapshot.files.keys().filter(|n| !n.contains('/')).collect::<Vec<_>>()
        }))?;
        if snapshot.notes > 0 {
            self.backup = Some(Preview {
                token,
                root,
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
        for (entry, (expected, hash)) in &self.snapshot.files {
            if entry.starts_with("assets/") {
                check_folder(&self.root.path.join("assets")).map_err(|_| FfError::InputChanged)?;
            }
            let (identity, bytes) =
                read(&self.root.path, entry, expected.len as usize).map_err(|_| FfError::InputChanged)?;
            if identity != *expected || stamp(&bytes) != *hash {
                return Err(FfError::InputChanged);
            }
            let path = work.join(parts.len().to_string());
            File::create_new(&path)?.write_all(&bytes)?;
            parts.push((path, entry.clone()));
            guards.push((self.root.path.join(entry), identity));
        }
        let staged = work.join("backup.zip");
        ff_export::pack::pack(&parts, &staged)?;
        let zip = ff_export::archive::list_archive(&staged, None)?;
        // Pack numbers colliding names, which would break the links in a notebook.
        if zip.entries.len() != parts.len()
            || zip
                .entries
                .iter()
                .zip(&self.snapshot.files)
                .any(|(item, (path, (id, _)))| item.path != *path || item.size != id.len)
        {
            return Err(FfError::invalid(
                "Check for note names that look alike on other computers.",
            ));
        }
        self.root.check()?;
        if snapshot(&self.root.path, self.chosen.as_deref())? != self.snapshot {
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
        match book.preview_backup(&key, folder).unwrap() {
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
        assert_eq!(packed.entries.len(), 2);
        assert!(packed.entries.iter().all(|e| !e.path.contains('/')));
        // A folder that is not among the notes exports nothing, and a malformed name is refused.
        assert_eq!(checked(&mut book, Some("Nowhere"))["notes"], 0);
        assert!(book.preview_backup(&preferences::owner(&book), Some("/Work")).is_err());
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
        assert_eq!(ff_export::archive::list_archive(&to, None).unwrap().entries.len(), 1);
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
