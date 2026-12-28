//! Markdown in one user-chosen folder. Only IDs and relative references to pasted pictures leave the broker.
mod facts;
mod import;
mod preferences;
mod relink;
mod versions;
use crate::{settings, store::to_json, Broker, Reply};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use facts::{glance, hit, Fact};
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
    time::{Duration, SystemTime, UNIX_EPOCH},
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
    /// Copies a picture that a person chose or dropped into the notebook.
    KeepPicture {
        handle: String,
    },
    /// Lets a Markdown session that was made of notes use the pictures of this notebook.
    Place {
        session: String,
    },
    Read {
        id: String,
    },
    /// Several notes at once, as many of the first ones as fit in one answer.
    ReadMany {
        ids: Vec<String>,
    },
    /// Gives links that name a note its new title.
    Relink {
        id: String,
        from: String,
        to: String,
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
    fact: Option<Fact>,
    /// The file as it was read. Nothing when it had only just changed, as a second change could then look the same.
    file: Option<Identity>,
}
impl Entry {
    fn from_note(note: &NoteFile, deleted: bool, identity: &Identity) -> Self {
        let settled = identity
            .modified()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .is_some_and(|age| age > Duration::from_secs(2));
        let mut preview = note.clone();
        preview.text = glance(&note.title, &note.text);
        Self {
            preview,
            search: format!("{}\n{}\n{}", note.title, note.tags.join("\n"), note.text).to_lowercase(),
            deleted,
            fact: Fact::of(note),
            file: settled.then(|| identity.clone()),
        }
    }
}
struct Book {
    cache: HashMap<String, Entry>,
    refreshed: Option<std::time::Instant>,
    preview: Option<import::Preview>,
    undo: Option<import::Undo>,
    folder: PathBuf,
    index: HashMap<String, (PathBuf, u64)>,
    unread: usize,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Listing {
    folder_name: String,
    notes: Vec<NoteFile>,
    deleted: Vec<NoteFile>,
    /// What else the list shows, by the note's id.
    #[serde(skip_serializing_if = "Option::is_none")]
    facts: Option<HashMap<String, Fact>>,
    /// Files that cannot be shown, for example because they are no text or a copy with the same id.
    #[serde(skip_serializing_if = "none")]
    unread: usize,
}
fn none(n: &usize) -> bool {
    *n == 0
}
impl Listing {
    fn add(&mut self, entry: &Entry) {
        // A page that finds no facts at all cannot know whether there are none, so notes always come with them.
        let facts = self.facts.get_or_insert_default();
        if let Some(fact) = &entry.fact {
            facts.insert(entry.preview.id.clone(), fact.clone());
        }
        let group = if entry.deleted {
            &mut self.deleted
        } else {
            &mut self.notes
        };
        group.push(entry.preview.clone());
    }
    fn sort(&mut self) {
        for group in [&mut self.notes, &mut self.deleted] {
            group.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.id.cmp(&b.id)));
        }
    }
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
    let end = if note
        .text
        .split_inclusive('\n')
        .next()
        .is_some_and(|l| l.ends_with("\r\n"))
    {
        "\r\n"
    } else {
        "\n"
    };
    let (mut text, rest) = match properties(&note.text) {
        // Another program keeps its own lines at the top. Ours stands among them, so that they stay what they are.
        Some(at) => (format!("---{end}note: {fields}{end}"), &note.text[at..]),
        None => (format!("---{end}note: {fields}{end}---{end}"), note.text.as_str()),
    };
    if text.len() > HEADER {
        return Err(FfError::invalid("Keep the title, tags and links within 64 KiB."));
    }
    text.push_str(rest);
    Ok(text.into_bytes())
}

/// Where the lines of another program's header start, when the text has one that ours can be part of.
fn properties(text: &str) -> Option<usize> {
    let mut lines = text.split_inclusive('\n');
    let bare = |line: &str| line.trim_end_matches('\n').trim_end_matches('\r').to_owned();
    let first = lines.next()?;
    if bare(first) != "---" || !first.ends_with('\n') {
        return None;
    }
    let mut any = false;
    for line in lines {
        let line = bare(line);
        if line == "---" {
            return any.then_some(first.len());
        }
        if line.starts_with("note:") {
            return None;
        }
        any = true;
    }
    None
}

fn stamp(value: impl Hash) -> u64 {
    let mut hash = DefaultHasher::new();
    value.hash(&mut hash);
    hash.finish()
}

/// Read only our small header. The rest passes through as plain text, including any Markdown syntax.
fn parse(path: &Path, identity: &Identity, text: &str) -> Result<NoteFile> {
    let bad = || FfError::invalid("Check the header at the top of this note.");
    let mut lines = text.splitn(3, '\n');
    let first = lines.next().unwrap_or_default();
    let second = lines.next().unwrap_or_default().trim_end_matches('\r');
    let stored = first.trim_end_matches('\r') == "---" && second.starts_with("note: {\"id\":");
    let (mut header, body) = if stored {
        let raw = &second["note: ".len()..];
        if raw.len() > HEADER {
            return Err(bad());
        }
        let rest = lines.next().unwrap_or_default();
        let (third, body) = rest.split_once('\n').unwrap_or((rest, ""));
        let body = if third.trim_end_matches('\r') == "---" {
            body.to_owned()
        } else {
            let body = format!("{first}\n{rest}");
            properties(&body).ok_or_else(bad)?;
            body
        };
        let header: Header = serde_json::from_str(raw).map_err(|_| bad())?;
        header.check()?;
        (header, body)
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
            text.to_owned(),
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
        text: body,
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
            unread: 0,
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
        if query.is_empty() || !self.refreshed.is_some_and(|t| t.elapsed().as_secs() < 30) {
            self.unread = self.scan()?;
        }
        for entry in self.cache.values().filter(|e| e.search.contains(&query)) {
            results.add(entry);
        }
        results.unread = self.unread;
        results.sort();
        if !query.is_empty() {
            self.mark(&mut results, &query);
        }
        Ok(results)
    }

    /// Shows for the first hits where the words are. Reading stops early, so that huge notes cannot hold up a search.
    fn mark(&self, results: &mut Listing, query: &str) {
        let mut left = 8 << 20;
        for note in results.notes.iter().chain(&results.deleted).take(160) {
            let Some((path, size)) = self.index.get(&note.id) else {
                continue;
            };
            if *size > left {
                continue;
            }
            left -= size;
            if let Some(words) = read_note(path).ok().and_then(|(_, n)| hit(&n.title, &n.text, query)) {
                let facts = results.facts.get_or_insert_default();
                facts.entry(note.id.clone()).or_default().hit = Some(words);
            }
        }
    }

    /// Reads what changed since the last time. Gives the number of files that cannot be shown.
    fn scan(&mut self) -> Result<usize> {
        self.refreshed = None;
        let mut old = std::mem::take(&mut self.cache);
        let known: HashMap<PathBuf, String> = std::mem::take(&mut self.index)
            .into_iter()
            .map(|(id, (path, _))| (path, id))
            .collect();
        let mut index: HashMap<String, (PathBuf, u64)> = HashMap::new();
        let mut cache = HashMap::new();
        let (mut size, mut files, mut unread) = (0, 0, 0);
        for dir in [self.folder.clone(), self.folder.join("Deleted")] {
            let deleted = dir != self.folder;
            if deleted && !dir.try_exists()? {
                continue;
            }
            check_folder(&dir)?;
            for item in fs::read_dir(&dir)? {
                let item = item?;
                let path = item.path();
                if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("md")) || !item.file_type()?.is_file() {
                    continue;
                }
                let Ok(len) = item.metadata().map(|m| m.len()) else {
                    continue;
                };
                if item.file_name().to_string_lossy().starts_with('.') && recovery_id(&path, len).is_none() {
                    continue;
                }
                size += len.min((HEADER + BODY + 1) as u64);
                files += 1;
                if files > NOTES || size > BOOK_BYTES {
                    return Err(FfError::invalid(
                        "Use a notebook of at most 20,000 notes and 128 MiB of Markdown.",
                    ));
                }
                let same = known.get(&path).filter(|id| {
                    old.get(*id)
                        .and_then(|e| e.file.as_ref())
                        .is_some_and(|before| Identity::of(&path).is_ok_and(|now| now == *before))
                });
                let entry = match same.and_then(|id| old.remove(id)) {
                    Some(entry) => entry,
                    // A file that is being replaced at this moment can be read right after.
                    None => match read_note(&path).or_else(|_| read_note(&path)) {
                        Ok((identity, note)) => Entry::from_note(&note, deleted, &identity),
                        Err(_) => {
                            unread += 1;
                            continue;
                        }
                    },
                };
                let id = entry.preview.id.clone();
                if let Some((other, _)) = index.get(&id) {
                    unread += 1;
                    // Of a note and its copy, the one that was open before stays, and otherwise the one with the shorter name.
                    let was = |p: &Path| known.get(p).is_some_and(|k| *k == id);
                    let order = |p: &Path| (!was(p), p.as_os_str().len(), p.to_owned());
                    if order(other) <= order(&path) {
                        continue;
                    }
                }
                index.insert(id.clone(), (path, len));
                cache.insert(id, entry);
            }
        }
        self.cache = cache;
        self.index = index;
        self.refreshed = Some(std::time::Instant::now());
        Ok(unread)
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

    fn read_many(&self, ids: &[String]) -> Result<Vec<NoteFile>> {
        if ids.len() > 500 {
            return Err(FfError::invalid("Ask for fewer notes at once."));
        }
        let (mut notes, mut size) = (vec![], 0);
        for id in ids {
            let note = self.current(id)?.2;
            size += note.text.len();
            notes.push(note);
            if size > 4 << 20 {
                break;
            }
        }
        Ok(notes)
    }

    fn remember(&mut self, path: PathBuf) -> Result<NoteFile> {
        let (identity, note) = read_note(&path)?;
        self.cache.insert(
            note.id.clone(),
            Entry::from_note(&note, path.parent() != Some(&self.folder), &identity),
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
            Some((path, identity, old))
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
            return self.written(path, &note);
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
        self.written(saved, &note)
    }

    /// Another program can write right after this one. Its words must not pass for the ones that were saved.
    fn written(&mut self, path: PathBuf, note: &NoteFile) -> Result<NoteFile> {
        let saved = self.remember(path)?;
        if saved.id != note.id || saved.text != note.text || saved.title != note.title || saved.tags != note.tags {
            return Err(FfError::InputChanged);
        }
        Ok(saved)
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
    keep_picture(folder, &bytes, ext)
}

fn keep_picture(folder: &Path, bytes: &[u8], ext: &str) -> Result<String> {
    let dir = subfolder(folder, "assets")?;
    let path = write_file(&dir, &format!("{}.{ext}", ff_jobs::id()), bytes, None)?;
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
            NotebookAsk::ReadMany { ids } => to_json(book.read_many(&ids)?),
            NotebookAsk::Relink { id, from, to } => to_json(book.relink(&id, &from, &to)?),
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
            NotebookAsk::KeepPicture { handle } => {
                let file = self.file(&handle)?;
                file.identity.check(&file.path)?;
                if file.identity.len > PICTURE as u64 {
                    return Err(FfError::invalid("Use a picture up to 8 MiB."));
                }
                let mut bytes = Vec::new();
                File::open(&file.path)?
                    .take(PICTURE as u64 + 1)
                    .read_to_end(&mut bytes)?;
                file.identity.check(&file.path)?;
                to_json(keep_picture(&book.folder, &bytes, picture_extension(&bytes)?)?)
            }
            NotebookAsk::Place { session } => to_json(self.place_notes(&session, &book.folder)?),
            NotebookAsk::Image { reference } => to_json(image_data(&book.folder, &reference)?),
        }
    }
}
