//! A reviewed copy of saved Markdown, not a recursive copy of everything beside it.
use super::*;
use ff_export::transfer::{open_inside, Root};
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Preview {
    token: String,
    root: Root,
    snapshot: Snapshot,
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

fn snapshot(folder: &Path) -> Result<Snapshot> {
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
    pub(super) fn preview_backup(&mut self, key: &str) -> Result<Reply> {
        if key != preferences::owner(self) {
            return Err(FfError::InputChanged);
        }
        self.backup = None;
        let root = Root::new(&self.folder)?;
        let snapshot = snapshot(&self.folder)?;
        root.check()?;
        let token = ff_jobs::id();
        let reply = to_json(serde_json::json!({
            "token": token, "folder": root.name(), "notes": snapshot.notes,
            "pictures": snapshot.files.len() - snapshot.notes, "bytes": snapshot.bytes,
            "unread": snapshot.unread, "missing": snapshot.missing,
            "names": snapshot.files.keys().filter(|n| !n.contains('/')).collect::<Vec<_>>()
        }))?;
        if snapshot.notes > 0 {
            self.backup = Some(Preview { token, root, snapshot });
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
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&work)?;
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
        if snapshot(&self.root.path)? != self.snapshot {
            return Err(FfError::InputChanged);
        }
        dir.check()?;
        ff_export::publish(&staged, &dir.path, name, Conflict::Ask, &guards)?;
        Ok(())
    }
}
