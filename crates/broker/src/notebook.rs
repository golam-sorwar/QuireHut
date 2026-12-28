//! Markdown in one user-chosen folder. Only IDs and relative references to pasted pictures leave the broker.
mod import;
mod preferences;
mod versions;
use crate::{settings, store::to_json, Broker, Reply};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use ff_core::{recipe::Conflict, FfError, NoteFile, Result};
use ff_export::{publish::place, Identity, Outcome};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    hash::{DefaultHasher, Hash, Hasher},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::UNIX_EPOCH,
};
use ts_rs::TS;

const BODY: usize = 2 << 20;
const HEADER: usize = 64 << 10;
const PICTURE: usize = 8 << 20;
const NOTES: usize = 20_000;
const BOOK_BYTES: u64 = 128 << 20;
const PREFIX: &str = ".note-saving-";

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(
    tag = "act",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
#[ts(export)]
pub enum NotebookAsk {
    Choose {},
    Preferences {},
    Remember {
        book: String,
        #[ts(optional)]
        searches: Option<Vec<String>>,
        #[ts(optional)]
        last_note: Option<String>,
    },
    List {},
    Versions {
        id: String,
    },
    ReadVersion {
        id: String,
        key: String,
    },
    PreviewImport {
        handles: Vec<String>,
    },
    Import {
        token: String,
    },
    UndoImport {
        token: String,
    },
    Search {
        query: String,
    },
    Asset {
        data: String,
    },
    Image {
        reference: String,
    },
    Read {
        id: String,
    },
    Save {
        note: ff_core::NoteFile,
        #[ts(optional)]
        session: Option<String>,
    },
    Delete {
        id: String,
        revision: String,
    },
    Restore {
        id: String,
    },
}

/// Serialize writes against scans and remember only the names needed for direct lookups.
#[derive(Default)]
pub(crate) struct Notebook(Mutex<Option<Book>>);

// Search the whole text, but return only the title and one line to know the note by.
// Reads and writes still validate the on-disk file, even for cached search hits.
struct Entry {
    preview: NoteFile,
    search: String,
    deleted: bool,
}
impl Entry {
    fn from_note(note: &NoteFile, deleted: bool) -> Self {
        let mut preview = note.clone();
        preview.text = glance(&note.title, &note.text);
        Self {
            preview,
            search: format!("{}\n{}\n{}", note.title, note.tags.join("\n"), note.text).to_lowercase(),
            deleted,
        }
    }
}
/// The first line that says more than the title does, without the Markdown signs around its words.
fn glance(title: &str, text: &str) -> String {
    let mut first = String::new();
    for line in text.lines() {
        let line = line.trim().trim_start_matches(['#', '>']).trim_start();
        let line = ["- ", "* ", "+ "]
            .iter()
            .find_map(|m| line.strip_prefix(m))
            .unwrap_or(line);
        let line = ["[ ] ", "[x] ", "[X] "]
            .iter()
            .find_map(|m| line.strip_prefix(m))
            .unwrap_or(line);
        // The cut comes first, so that a line of many megabytes costs no more than a short one.
        let words: String = line.chars().take(200).collect();
        let words = words.replace("**", "").replace("[[", "").replace("]]", "");
        let words = words.replace(['*', '`', '|'], " ");
        let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
        if !words.chars().any(char::is_alphanumeric) {
            continue;
        }
        let words: String = words.chars().take(160).collect();
        if words != title.trim() {
            return words;
        }
        first = words;
    }
    first
}
struct Book {
    cache: HashMap<String, Entry>,
    refreshed: Option<std::time::Instant>,
    preview: Option<import::Preview>,
    undo: Option<import::Undo>,
    folder: PathBuf,
    index: HashMap<String, (PathBuf, u64)>,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Listing {
    folder_name: String,
    notes: Vec<NoteFile>,
    deleted: Vec<NoteFile>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    id: String,
    title: String,
    tags: Vec<String>,
    pinned: bool,
    links: Vec<String>,
}

impl Header {
    fn check(&self) -> Result<()> {
        if !is_id(&self.id) || self.title.chars().count() > 240 || self.tags.len() > 100 || self.links.len() > 100 {
            return Err(FfError::invalid(
                "Use a title up to 240 characters, up to 100 tags and up to 100 links.",
            ));
        }
        Ok(())
    }
}

fn is_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

fn encoded(note: &NoteFile) -> Result<Vec<u8>> {
    if note.text.len() > BODY {
        return Err(FfError::invalid(
            "Keep a note within 2 MiB. Put pictures in the notebook's assets folder.",
        ));
    }
    let header = Header {
        id: note.id.clone(),
        title: note.title.clone(),
        tags: note.tags.clone(),
        pinned: note.pinned,
        links: note.links.clone(),
    };
    header.check()?;
    // A JSON object is also a YAML flow mapping, so newlines and punctuation in titles stay quoted.
    let fields = serde_json::to_string(&header).map_err(|_| FfError::invalid("Check this note's title and tags."))?;
    let mut text = format!("---\nnote: {fields}\n---\n");
    if text.len() > HEADER {
        return Err(FfError::invalid("Keep the title, tags and links within 64 KiB."));
    }
    text.push_str(&note.text);
    Ok(text.into_bytes())
}

fn stamp(value: impl Hash) -> u64 {
    let mut hash = DefaultHasher::new();
    value.hash(&mut hash);
    hash.finish()
}

/// Read only our small header. The rest passes through as plain text, including any Markdown syntax.
fn parse(path: &Path, identity: &Identity, text: &str) -> Result<NoteFile> {
    let bad = || FfError::invalid("Check the header at the top of this note.");
    let mut lines = text.splitn(4, '\n');
    let first = lines.next().unwrap_or_default().trim_end_matches('\r');
    let second = lines.next().unwrap_or_default().trim_end_matches('\r');
    let stored = first == "---" && second.starts_with("note: {\"id\":");
    let (mut header, body) = if stored {
        let raw = &second["note: ".len()..];
        if raw.len() > HEADER || lines.next().unwrap_or_default().trim_end_matches('\r') != "---" {
            return Err(bad());
        }
        let header: Header = serde_json::from_str(raw).map_err(|_| bad())?;
        header.check()?;
        (header, lines.next().unwrap_or_default())
    } else {
        let title = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let id = match identity.file_key() {
            Some(key) => format!("{:032x}", stamp(key)),
            None => format!("{:032x}", stamp(path.file_name())),
        };
        (
            Header {
                id,
                title,
                tags: vec![],
                pinned: false,
                links: vec![],
            },
            text,
        )
    };
    if body.len() > BODY {
        return Err(FfError::invalid("Keep each note within 2 MiB."));
    }
    if let Some(id) = recovery_id(path, identity.len) {
        header.id = id.to_owned();
        header.title = format!("{} (recovered)", header.title.chars().take(228).collect::<String>());
    }
    let source = if stored { "" } else { "import-" };
    let revision = format!("{source}{}{:016x}", crate::store::revision(identity), stamp(text));
    let modified = identity
        .modified()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |duration| duration.as_millis() as u64);
    Ok(NoteFile {
        id: header.id,
        title: header.title,
        tags: header.tags,
        pinned: header.pinned,
        links: header.links,
        text: body.to_owned(),
        revision,
        modified,
    })
}

fn recovery_id(path: &Path, len: u64) -> Option<&str> {
    let (id, count) = path.file_stem()?.to_str()?.strip_prefix(PREFIX)?.split_once('-')?;
    (is_id(id) && count.parse::<u64>().ok() == Some(len)).then_some(id)
}

fn check_folder(path: &Path) -> Result<()> {
    if !path.symlink_metadata()?.is_dir() || fs::canonicalize(path)? != path {
        return Err(FfError::invalid("Choose the notebook folder again."));
    }
    Ok(())
}

fn subfolder(folder: &Path, name: &str) -> Result<PathBuf> {
    let dir = folder.join(name);
    if !dir.try_exists()? {
        fs::create_dir(&dir)?;
    }
    check_folder(&dir)?;
    Ok(dir)
}

fn open_regular(path: &Path) -> Result<File> {
    if !path.symlink_metadata()?.is_file() {
        return Err(FfError::InputChanged);
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path)?;
    let metadata = file.metadata()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.nlink() != 1 {
            return Err(FfError::PermissionDenied);
        }
    }
    if !metadata.is_file() {
        return Err(FfError::InputChanged);
    }
    Ok(file)
}

fn read_bytes(path: &Path, max: usize) -> Result<(Identity, Vec<u8>)> {
    let file = open_regular(path)?;
    let identity = Identity::of_file(&file)?;
    let mut bytes = Vec::new();
    file.take(max as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > max {
        return Err(FfError::invalid("This notebook file is too large."));
    }
    identity.check(path)?;
    Ok((identity, bytes))
}

fn read_note(path: &Path) -> Result<(Identity, NoteFile)> {
    let (identity, bytes) = read_bytes(path, HEADER + BODY)?;
    let raw = std::str::from_utf8(&bytes).map_err(|_| FfError::invalid("Save notes as UTF-8 Markdown."))?;
    let note = parse(path, &identity, raw)?;
    Ok((identity, note))
}

fn place_file(from: &Path, folder: &Path, name: &str, conflict: Conflict) -> Result<PathBuf> {
    match place(from, folder, name, conflict)? {
        Outcome::Saved(path) => Ok(path),
        Outcome::Skipped => Err(FfError::DestinationExists),
    }
}

/// A complete staged note left by an interrupted save reopens as a separate draft.
/// It never replaces a newer copy that another program might have written in the meantime.
fn write_file(folder: &Path, name: &str, bytes: &[u8], previous: Option<&Identity>) -> Result<PathBuf> {
    write_at(folder, name, bytes, previous, None)
}
fn write_at(
    folder: &Path,
    name: &str,
    bytes: &[u8],
    previous: Option<&Identity>,
    modified: Option<std::time::SystemTime>,
) -> Result<PathBuf> {
    check_folder(folder)?;
    let ext = if name.to_ascii_lowercase().ends_with(".md") {
        "md"
    } else {
        "tmp"
    };
    let temp = folder.join(format!("{PREFIX}{}-{}.{ext}", ff_jobs::id(), bytes.len()));
    let mut opts = OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(&temp)?;
    let result = (|| {
        file.write_all(bytes)?;
        if let Some(time) = modified {
            file.set_modified(time)?;
        }
        file.sync_all()?;
        let staged = Identity::of_file(&file)?;
        drop(file);
        let (on_disk, verified) = read_bytes(&temp, bytes.len())?;
        if on_disk != staged || verified != bytes {
            return Err(FfError::verify("The saved bytes differ. Try again."));
        }
        check_folder(folder)?;
        let conflict = if let Some(before) = previous {
            let path = folder.join(name);
            let meta = path.symlink_metadata()?;
            if !meta.is_file() || meta.permissions().readonly() {
                return Err(FfError::PermissionDenied);
            }
            fs::set_permissions(&temp, meta.permissions())?;
            before.check(&path)?;
            Conflict::Replace
        } else {
            Conflict::Number
        };
        place_file(&temp, folder, name, conflict)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

fn note_name(title: &str) -> String {
    let title = title.trim().trim_start_matches(|c: char| c == '.' || c.is_whitespace());
    ff_export::sanitise(&format!("{}.md", if title.is_empty() { "Untitled" } else { title }))
}

impl Book {
    fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            cache: HashMap::new(),
            refreshed: None,
            preview: None,
            undo: None,
            index: HashMap::new(),
        }
    }

    fn list(&mut self, query: &str) -> Result<Listing> {
        if query.chars().count() > 512 {
            return Err(FfError::invalid("Use a shorter search."));
        }
        let query = query.trim().to_lowercase();
        let mut results = Listing {
            folder_name: self
                .folder
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            ..Listing::default()
        };
        // Explicit List always notices external edits. Expire the search
        // snapshot while typing so an outside change cannot stay hidden indefinitely.
        if !query.is_empty() && self.refreshed.is_some_and(|t| t.elapsed().as_secs() < 30) {
            for entry in self.cache.values().filter(|e| e.search.contains(&query)) {
                let group = if entry.deleted {
                    &mut results.deleted
                } else {
                    &mut results.notes
                };
                group.push(entry.preview.clone());
            }
            for group in [&mut results.notes, &mut results.deleted] {
                group.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.id.cmp(&b.id)));
            }
            return Ok(results);
        }
        self.refreshed = None;
        let mut cache = HashMap::new();
        let mut index = HashMap::new();
        let mut size = 0;
        for (dir, group) in [
            (&self.folder, &mut results.notes),
            (&self.folder.join("Deleted"), &mut results.deleted),
        ] {
            if dir != &self.folder && !dir.try_exists()? {
                continue;
            }
            check_folder(dir)?;
            for item in fs::read_dir(dir)? {
                let item = item?;
                let path = item.path();
                if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("md")) || !item.file_type()?.is_file() {
                    continue;
                }
                let len = item.metadata()?.len();
                if item.file_name().to_string_lossy().starts_with('.') && recovery_id(&path, len).is_none() {
                    continue;
                }
                size += len.min((HEADER + BODY + 1) as u64);
                if index.len() >= NOTES || size > BOOK_BYTES {
                    return Err(FfError::invalid(
                        "Use a notebook of at most 20,000 notes and 128 MiB of Markdown.",
                    ));
                }
                let (_, mut note) = read_note(&path)?;
                if index.insert(note.id.clone(), (path, len)).is_some() {
                    return Err(FfError::invalid(
                        "Two notes share an identifier. Check the copied note's header.",
                    ));
                }
                let record = Entry::from_note(&note, dir != &self.folder);
                let found = record.search.contains(&query);
                note = record.preview.clone();
                cache.insert(note.id.clone(), record);
                if !found {
                    continue;
                }
                group.push(note);
            }
            group.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.id.cmp(&b.id)));
        }
        self.cache = cache;
        self.refreshed = Some(std::time::Instant::now());
        self.index = index;
        Ok(results)
    }

    fn current(&self, id: &str) -> Result<(PathBuf, Identity, NoteFile)> {
        let (path, _) = self.index.get(id).ok_or(FfError::InputChanged)?;
        check_folder(path.parent().ok_or(FfError::InputChanged)?)?;
        let (identity, note) = read_note(path)?;
        if note.id != id {
            return Err(FfError::InputChanged);
        }
        Ok((path.clone(), identity, note))
    }

    fn remember(&mut self, path: PathBuf) -> Result<NoteFile> {
        let (identity, note) = read_note(&path)?;
        self.cache.insert(
            note.id.clone(),
            Entry::from_note(&note, path.parent() != Some(&self.folder)),
        );
        self.index.insert(note.id.clone(), (path, identity.len));
        Ok(note)
    }

    fn save(&mut self, mut note: NoteFile) -> Result<NoteFile> {
        let name = note_name(&note.title);
        let previous = if note.id.is_empty() {
            if !note.revision.is_empty() {
                return Err(FfError::InputChanged);
            }
            None
        } else {
            let (path, identity, old) = self.current(&note.id)?;
            if old.revision != note.revision || path.parent() != Some(&self.folder) {
                return Err(FfError::InputChanged);
            }
            // An existing Markdown file is a source, never an implicit replacement grant.
            (!old.revision.starts_with("import-")).then_some((path, identity, old))
        };
        if previous.is_none() {
            note.id = ff_jobs::id();
        }
        let bytes = encoded(&note)?;
        let existing = self
            .index
            .iter()
            .filter(|(id, _)| **id != note.id)
            .map(|(_, (_, size))| *size)
            .sum::<u64>();
        if existing + bytes.len() as u64 > BOOK_BYTES || (previous.is_none() && self.index.len() >= NOTES) {
            return Err(FfError::invalid(
                "Use a notebook of at most 20,000 notes and 128 MiB of Markdown.",
            ));
        }
        let Some((path, identity, old)) = previous else {
            let path = write_file(&self.folder, &name, &bytes, None)?;
            return self.remember(path);
        };
        let prior = path
            .file_name()
            .and_then(|f| f.to_str())
            .ok_or_else(|| FfError::invalid("Use a Unicode file name."))?;
        // Commit the typed text first. If renaming is interrupted the old name still holds every edit.
        let mut saved = self.replace_note(&old, prior, &bytes, &identity)?;
        if (note.title != old.title || recovery_id(&path, identity.len).is_some()) && name != prior {
            saved = place_file(&saved, &self.folder, &name, Conflict::Number)?;
        }
        self.remember(saved)
    }

    fn move_note(&mut self, id: &str, delete_revision: Option<&str>) -> Result<NoteFile> {
        let (path, identity, note) = self.current(id)?;
        let deleted = path.parent() != Some(&self.folder);
        if delete_revision.is_some() == deleted || delete_revision.is_some_and(|r| r != note.revision) {
            return Err(FfError::InputChanged);
        }
        let dir = if deleted {
            self.folder.clone()
        } else {
            subfolder(&self.folder, "Deleted")?
        };
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| FfError::invalid("Use a Unicode file name."))?;
        identity.check(&path)?;
        let moved = place_file(&path, &dir, name, Conflict::Number)?;
        self.remember(moved)
    }
}

fn picture_extension(bytes: &[u8]) -> Result<&'static str> {
    match image::guess_format(bytes) {
        Ok(image::ImageFormat::Png) => Ok("png"),
        Ok(image::ImageFormat::Jpeg) => Ok("jpeg"),
        Ok(image::ImageFormat::WebP) => Ok("webp"),
        _ => Err(FfError::invalid("Paste a PNG, JPEG or WebP picture.")),
    }
}

fn asset(folder: &Path, data: &str) -> Result<String> {
    let (prefix, raw) = data
        .split_once(',')
        .ok_or_else(|| FfError::invalid("Paste a picture."))?;
    if raw.len() > PICTURE.div_ceil(3) * 4 {
        return Err(FfError::invalid("Paste a picture up to 8 MiB."));
    }
    let bytes = STANDARD
        .decode(raw)
        .map_err(|_| FfError::invalid("Paste a complete picture."))?;
    let ext = picture_extension(&bytes)?;
    if bytes.len() > PICTURE || prefix != format!("data:image/{ext};base64") {
        return Err(FfError::invalid("Check the picture type and size."));
    }
    let dir = subfolder(folder, "assets")?;
    let path = write_file(&dir, &format!("{}.{ext}", ff_jobs::id()), &bytes, None)?;
    let name = path.file_name().and_then(|s| s.to_str()).ok_or(FfError::InputChanged)?;
    Ok(format!("assets/{name}"))
}

fn image_data(folder: &Path, reference: &str) -> Result<String> {
    let invalid = || FfError::invalid("This picture is not in the notebook.");
    let name = reference.strip_prefix("assets/").ok_or_else(invalid)?;
    let (id, ext) = name.split_once('.').ok_or_else(invalid)?;
    if !is_id(id) || !matches!(ext, "png" | "jpeg" | "webp") {
        return Err(invalid());
    }
    let dir = folder.join("assets");
    check_folder(&dir)?;
    let (_, bytes) = read_bytes(&dir.join(name), PICTURE)?;
    if ext != picture_extension(&bytes)? {
        return Err(invalid());
    }
    Ok(format!("data:image/{ext};base64,{}", STANDARD.encode(bytes)))
}

impl Broker {
    pub(crate) fn notebook(&self, ask: NotebookAsk) -> Result<Reply> {
        let config = self.config().join("notebook.json");
        if let NotebookAsk::Choose {} = ask {
            let Some(chosen) = self.shell.pick_folder() else {
                return to_json(());
            };
            let mut active = self.notebook.0.lock().unwrap_or_else(|e| e.into_inner());
            let mut book = Book::new(fs::canonicalize(chosen)?);
            let listing = book.list("")?;
            settings::write(&config, &book.folder)?;
            *active = Some(book);
            return to_json(listing);
        }
        let mut active = self.notebook.0.lock().unwrap_or_else(|e| e.into_inner());
        if active.is_none() {
            let Some(folder) = settings::read::<PathBuf>(&config) else {
                if matches!(ask, NotebookAsk::List {} | NotebookAsk::Search { .. }) {
                    return to_json(());
                }
                return Err(FfError::invalid("Choose where to keep your notes."));
            };
            let mut book = Book::new(folder);
            if !matches!(ask, NotebookAsk::List {} | NotebookAsk::Search { .. }) {
                book.list("")?;
            }
            *active = Some(book);
        }
        let book = active.as_mut().ok_or(FfError::InputChanged)?;
        check_folder(&book.folder)?;
        match ask {
            NotebookAsk::Choose {} => unreachable!(),
            NotebookAsk::Preferences {} => self.note_preferences(book),
            NotebookAsk::Remember {
                book: key,
                searches,
                last_note,
            } => self.remember_note(book, key, searches, last_note),
            NotebookAsk::PreviewImport { handles } => self.preview_notes(book, handles),
            NotebookAsk::Import { token } => book.import(&token),
            NotebookAsk::UndoImport { token } => book.undo_import(&token),
            NotebookAsk::Versions { id } => to_json(book.versions(&id)?),
            NotebookAsk::ReadVersion { id, key } => to_json(book.read_version(&id, &key)?),
            NotebookAsk::List {} => to_json(book.list("")?),
            NotebookAsk::Search { query } => to_json(book.list(&query)?),
            NotebookAsk::Read { id } => to_json(book.current(&id)?.2),
            NotebookAsk::Save { note, session } => {
                let saved = book.save(note)?;
                drop(active);
                if let Some(session) = session {
                    self.saved_note(&session, &saved.text)
                }
                to_json(saved)
            }
            NotebookAsk::Delete { id, revision } => to_json(book.move_note(&id, Some(&revision))?),
            NotebookAsk::Restore { id } => to_json(book.move_note(&id, None)?),
            NotebookAsk::Asset { data } => to_json(asset(&book.folder, &data)?),
            NotebookAsk::Image { reference } => to_json(image_data(&book.folder, &reference)?),
        }
    }
}

#[cfg(test)]
mod glance_tests {
    use super::glance;

    #[test]
    fn a_note_is_known_by_its_first_line_after_the_title() {
        for (title, text, want) in [
            (
                "Garden",
                "# Garden\n\nWhat to do *before* spring.",
                "What to do before spring.",
            ),
            ("Garden", "# Garden\n", "Garden"),
            ("Shopping", "- [ ] **Milk** and [[Bread]]", "Milk and Bread"),
            ("Hours", "| --- | ---: |\n| Work | 6 |", "Work 6"),
            ("Mine", "snake_case stays", "snake_case stays"),
            ("Empty", "\n---\n", ""),
        ] {
            assert_eq!(glance(title, text), want);
        }
        assert_eq!(glance("", &"ż".repeat(5_000_000)).chars().count(), 160);
    }
}
