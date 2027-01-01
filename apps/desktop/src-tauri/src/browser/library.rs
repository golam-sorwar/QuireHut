//! Ordinary tabs only. Store cleaned addresses, never site content.
//! A lookup can propose a destination for review, but cannot open it.
use super::{
    address,
    profile_id::{spell, Id},
};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File, Metadata};
use std::io::{ErrorKind, Read, Seek, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::Url;

// The toolbar receives a complete list. Bound both untrusted disk input
// and the memory needed to build a single toolbar update.
const FILE: &str = "bookmarks-v1.txt";
const MAX_BYTES: usize = 256 * 1024;
const RECENT: usize = 100;
const HISTORY_LIMIT: usize = 20_000;
const HISTORY_BYTES: usize = 8 * 1024 * 1024;
const HISTORY_ERROR: &str = "Saved history is unavailable. Check your Browser data folder and reopen Browser.";
const HISTORY_CHANGED: &str = "History changed elsewhere. Reopen Browser before changing it.";
const UNAVAILABLE: &str = "Bookmarks are unavailable. Check your Browser data folder and reopen Browser.";
const READ_ONLY: &str =
    "Some older bookmarks are hidden for privacy. Bookmarks are read-only to keep the original list intact.";
const CHANGED: &str = "Bookmarks changed elsewhere. Reopen Browser before saving.";
const FULL: &str = "The bookmark list is too large to save. Remove an unused bookmark first.";
const PRIVATE: &str = "Only public HTTPS addresses without private details can be bookmarked.";
const SITE_SAVED: &str = "This page has a private or unusual address, so its site was bookmarked instead.";
const SITE_THERE: &str =
    "The site of this page is already bookmarked. The page itself has a private or unusual address.";
const DUPLICATE: &str = "This address is already bookmarked.";
const STALE: &str = "This item is no longer available. Choose another address.";

type Result<T> = std::result::Result<T, &'static str>;

// Restrict saved paths more than ordinary navigation. Encoded segments,
// invitation links and opaque identifiers may carry access to a private page.
pub(super) fn opaque(segment: &str) -> bool {
    opaque_v1(segment)
        || segment.to_ascii_lowercase().split(['.', '-', '_', '~']).any(|word| {
            matches!(
                word,
                "join" | "share" | "shared" | "redirect" | "passcode" | "passphrase" | "pin"
            )
        })
}

// The original v1 writer refused these segments. They indicate invalid data,
// not just a bookmark hidden by today's stricter privacy checks.
fn opaque_v1(segment: &str) -> bool {
    let lower = segment.to_ascii_lowercase();
    segment.len() > 48
        || !segment
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'))
        || lower.split(['.', '-', '_', '~']).any(|word| {
            matches!(
                word,
                "invite"
                    | "invitation"
                    | "reset"
                    | "recovery"
                    | "signin"
                    | "login"
                    | "oauth"
                    | "verify"
                    | "activation"
                    | "magic"
                    | "ticket"
                    | "code"
                    | "key"
                    | "nonce"
                    | "access"
                    | "sid"
            ) || word.len() >= 24
                || (word.len() >= 12 && word.bytes().all(|c| c.is_ascii_hexdigit()))
                || word.bytes().filter(u8::is_ascii_digit).count() >= 6
        })
        || (segment.len() >= 16
            && segment.bytes().any(|c| c.is_ascii_digit())
            && (segment.contains('_') || segment.bytes().any(|c| c.is_ascii_uppercase())))
}

// Short IDs can look harmless to the credential checks. Keep only simple
// page names and named sections of public collections, never arbitrary routes.
fn public_path(path: &str) -> bool {
    let path = path.strip_prefix('/').unwrap_or(path);
    let path = path.strip_suffix('/').unwrap_or(path);
    let name = |part: &str| {
        !part.is_empty() && part.len() <= 12 && part.bytes().all(|b| b.is_ascii_lowercase()) && !opaque(part)
    };
    match path.split_once('/') {
        None => path.is_empty() || name(path),
        Some(("articles" | "blog" | "docs" | "guides" | "help" | "papers" | "products" | "topics" | "wiki", page)) => {
            name(page)
        }
        _ => false,
    }
}

pub(super) fn clean(url: &Url) -> Option<Url> {
    // Check the original transition before stripping its query and fragment.
    if !address::allowed(url) || super::project::sign_in(url) || !public_path(url.path()) {
        return None;
    }
    let mut address = url.clone();
    address.set_query(None);
    address.set_fragment(None);
    if address.domain()?.split('.').any(opaque)
        || !matches!(address::classify(address.as_str(), ""), address::Intent::Open(_))
    {
        return None;
    }
    Some(address)
}

#[derive(Clone, Serialize)]
struct Entry {
    id: String,
    url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    visited: Option<u64>,
}

fn position(entries: &[Entry], id: &str) -> Result<usize> {
    entries.iter().position(|e| e.id == id).ok_or(STALE)
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

// A missing file means off. Even an empty list needs an explicit choice and a row count.
fn history_bytes(entries: &[Entry]) -> Vec<u8> {
    let mut bytes = format!("keep-history-v1\t{}\n", entries.len()).into_bytes();
    for entry in entries {
        bytes.extend_from_slice(entry.visited.unwrap_or_default().to_string().as_bytes());
        bytes.push(b'\t');
        bytes.extend_from_slice(entry.url.as_bytes());
        bytes.push(b'\n');
    }
    bytes
}

fn load_history(bytes: &[u8]) -> Result<Vec<Entry>> {
    let text = std::str::from_utf8(bytes).map_err(|_| HISTORY_ERROR)?;
    let mut rows = text.split_terminator('\n');
    let count = rows
        .next()
        .and_then(|line| line.strip_prefix("keep-history-v1\t"))
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|n| *n <= HISTORY_LIMIT)
        .ok_or(HISTORY_ERROR)?;
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    for row in rows {
        let (time, address) = row.split_once('\t').ok_or(HISTORY_ERROR)?;
        let visited = time.parse::<u64>().map_err(|_| HISTORY_ERROR)?;
        if entries.len() >= count
            || address.len() > 4096
            || !seen.insert(address)
            || !(1..=8_640_000_000_000_000).contains(&visited)
        {
            return Err(HISTORY_ERROR);
        }
        let url = Url::parse(address).map_err(|_| HISTORY_ERROR)?;
        if clean(&url).as_ref().map(Url::as_str) != Some(address) {
            return Err(HISTORY_ERROR);
        }
        entries.push(Entry {
            id: String::new(),
            url: address.into(),
            visited: Some(visited),
        });
    }
    if history_bytes(&entries) != bytes {
        return Err(HISTORY_ERROR);
    }
    Ok(entries)
}

#[derive(Default)]
struct History {
    entries: Vec<Entry>,
    recording: bool,
    original: Option<Vec<u8>>,
    problem: Option<&'static str>,
}

pub(super) struct Library {
    root: Option<PathBuf>,
    history_root: Option<PathBuf>,
    present: bool,
    read_only: bool,
    bookmarks: Vec<Entry>,
    history: Vec<Entry>,
    recording: bool,
    original: Option<Vec<u8>>,
    problem: Option<&'static str>,
    profile: Option<Id>,
    others: HashMap<Option<Id>, History>,
    serial: u64,
    /// What the person should know about the last change, which succeeded.
    pub(super) note: Option<&'static str>,
}

impl Library {
    pub(super) fn new(root: Option<PathBuf>) -> Self {
        let mut library = Self {
            root: None,
            history_root: root.clone(),
            present: false,
            read_only: false,
            bookmarks: Vec::new(),
            history: Vec::new(),
            recording: false,
            original: None,
            problem: None,
            profile: None,
            others: HashMap::new(),
            serial: 0,
            note: None,
        };
        if let Some(dir) = root {
            if let Ok(urls) = load(&dir) {
                library.root = Some(dir);
                library.present = urls.is_some();
                for url in urls.unwrap_or_default() {
                    let Some(address) = clean(&url) else {
                        library.read_only = true;
                        continue;
                    };
                    let entry = library.entry(address.into());
                    library.bookmarks.push(entry);
                }
            }
        }
        library
    }

    fn entry(&mut self, url: String) -> Entry {
        // An old command must never target a replacement address.
        self.serial += 1;
        Entry {
            id: self.serial.to_string(),
            url,
            visited: None,
        }
    }

    fn bookmark_entry(&mut self, input: &str) -> Result<Entry> {
        if input.len() > 4096 {
            return Err(PRIVATE);
        }
        let parsed = Url::parse(input).map_err(|_| PRIVATE)?;
        let url = clean(&parsed).ok_or(PRIVATE)?;
        // Unlike the current-page star, never silently shorten a typed address.
        // Allow case folding of the host and the implicit slash at the site root.
        let implicit_slash = url
            .as_str()
            .strip_suffix('/')
            .is_some_and(|root| root.eq_ignore_ascii_case(input));
        if !implicit_slash && !url.as_str().eq_ignore_ascii_case(input) {
            return Err(PRIVATE);
        }
        if self.bookmarks.iter().any(|b| b.url == url.as_str()) {
            return Err(DUPLICATE);
        }
        Ok(self.entry(url.into()))
    }

    pub(super) fn saved(&self, current: Option<&Url>) -> bool {
        current
            .and_then(clean)
            .is_some_and(|url| self.bookmarks.iter().any(|b| b.url == url.as_str()))
    }
    pub(super) fn snapshot(&self, current: Option<&Url>) -> Value {
        let saved = self.saved(current);
        json!({
            "bookmarks": self.bookmarks,
            "history": &self.history[..self.history.len().min(RECENT)],
            "kept": self.original.is_some(),
            "canKeep": self.profile.is_some() && self.history_root.is_some() && self.problem.is_none() && self.original.is_none(),
            "historyProblem": self.problem,
            "saved": saved,
            "recording": self.recording,
            "available": self.root.is_some(),
            "readOnly": self.read_only,
        })
    }

    pub(super) fn full_history(&self) -> Value {
        json!(self.history)
    }

    fn history_file(&self) -> Option<String> {
        self.profile.map(|id| format!("history-{}-v1.txt", spell(id)))
    }

    fn open_history(&mut self) {
        let (Some(dir), Some(name)) = (self.history_root.as_deref(), self.history_file()) else {
            return;
        };
        match read(dir, &name, HISTORY_BYTES) {
            Ok(None) => (),
            Ok(Some(bytes)) => match load_history(&bytes) {
                Ok(mut entries) => {
                    for entry in &mut entries {
                        self.serial += 1;
                        entry.id = self.serial.to_string();
                    }
                    self.history = entries;
                    self.original = Some(bytes);
                    self.recording = true;
                }
                Err(why) => self.problem = Some(why),
            },
            Err(_) => self.problem = Some(HISTORY_ERROR),
        }
    }

    // Background pages can finish in another profile. Keep each profile's choice
    // and visits together, with one sequence of item identifiers across profiles.
    pub(super) fn select(&mut self, profile: Option<Id>) {
        if self.profile == profile {
            return;
        }
        let found = self.others.remove(&profile);
        let load = found.is_none();
        let mut next = found.unwrap_or_default();
        std::mem::swap(&mut self.history, &mut next.entries);
        std::mem::swap(&mut self.recording, &mut next.recording);
        std::mem::swap(&mut self.original, &mut next.original);
        std::mem::swap(&mut self.problem, &mut next.problem);
        self.others.insert(self.profile, next);
        self.profile = profile;
        if load {
            self.open_history();
        }
    }

    fn write_history(&mut self, next: Option<Vec<u8>>) -> Result<()> {
        let result = self.publish_history(next.as_deref());
        self.problem = result.err();
        result?;
        self.original = next;
        Ok(())
    }

    fn publish_history(&self, next: Option<&[u8]>) -> Result<()> {
        let dir = self.history_root.as_deref().ok_or(HISTORY_ERROR)?;
        let name = self.history_file().ok_or(HISTORY_ERROR)?;
        let staged = next
            .map(|bytes| {
                if bytes.len() > HISTORY_BYTES {
                    return Err(HISTORY_ERROR);
                }
                stage(dir, bytes).map_err(|_| HISTORY_ERROR)
            })
            .transpose()?;
        if read(dir, &name, HISTORY_BYTES).map_err(|_| HISTORY_ERROR)? != self.original {
            return Err(HISTORY_CHANGED);
        }
        if let Some(staged) = staged {
            publish(staged, dir.join(name), self.original.is_some()).map_err(|_| HISTORY_ERROR)?;
        } else {
            fs::remove_file(dir.join(name)).map_err(|_| HISTORY_ERROR)?;
        }
        Ok(())
    }

    fn replace_history(&mut self, next: Vec<Entry>) -> Result<()> {
        if self.original.is_some() {
            self.write_history(Some(history_bytes(&next)))?;
        }
        self.history = next;
        Ok(())
    }

    /// The caller records successful ordinary loads only. Private tabs, failed
    /// requests, pending destinations and samples must never call this method.
    #[cfg(any(test, feature = "project-preview"))]
    pub(super) fn visit(&mut self, url: &Url) {
        if !self.recording || (self.original.is_some() && self.problem.is_some()) {
            return;
        }
        if let Some(url) = clean(url).map(String::from) {
            let mut entry = self.entry(url);
            entry.visited = Some(now());
            let limit = if self.original.is_some() { HISTORY_LIMIT } else { RECENT };
            let displaced = self
                .history
                .iter()
                .position(|old| old.url == entry.url)
                .or_else(|| (self.history.len() == limit).then_some(limit - 1))
                .map(|index| (index, self.history.remove(index)));
            self.history.insert(0, entry);
            if self.original.is_some() && self.write_history(Some(history_bytes(&self.history))).is_err() {
                self.history.remove(0);
                if let Some((index, old)) = displaced {
                    self.history.insert(index, old);
                }
            }
        }
    }

    pub(super) fn handle(&mut self, command: &str, current: Option<&Url>) -> Result<Option<Url>> {
        match command {
            "history-on" => self.recording = true,
            "history-keep" if self.original.is_none() && self.problem.is_none() => {
                self.write_history(Some(history_bytes(&self.history)))?;
                self.recording = true;
            }
            "history-off" => {
                if self.original.is_some() {
                    self.write_history(None)?;
                }
                self.recording = false;
                self.history.clear();
            }
            "clear-history" => self.replace_history(Vec::new())?,
            "clear-history-hour" | "clear-history-day" => {
                let hours = if command == "clear-history-hour" { 1 } else { 24 };
                let cutoff = now().saturating_sub(hours * 3_600_000);
                let mut next = self.history.clone();
                next.retain(|entry| entry.visited.is_some_and(|time| time < cutoff));
                self.replace_history(next)?;
            }
            "bookmark" => {
                let current = current.ok_or(PRIVATE)?;
                let page = clean(current);
                let whole = page.is_some();
                let url = String::from(page.or_else(|| super::project::site(current)).ok_or(PRIVATE)?);
                let mut next = self.bookmarks.clone();
                if !whole && next.iter().any(|b| b.url == url) {
                    return Err(SITE_THERE);
                }
                if let Some(index) = next.iter().position(|b| b.url == url) {
                    next.remove(index);
                } else {
                    next.insert(0, self.entry(url));
                }
                self.save(next)?;
                self.note = (!whole).then_some(SITE_SAVED);
            }
            _ => {
                let (action, value) = command.split_once(':').ok_or(STALE)?;
                match action {
                    "add-bookmark" => {
                        let entry = self.bookmark_entry(value)?;
                        let mut next = self.bookmarks.clone();
                        next.insert(0, entry);
                        self.save(next)?;
                    }
                    "edit-bookmark" => {
                        let (id, input) = value.split_once(':').ok_or(STALE)?;
                        let index = position(&self.bookmarks, id)?;
                        let entry = self.bookmark_entry(input)?;
                        let mut next = self.bookmarks.clone();
                        next[index] = entry;
                        self.save(next)?;
                    }
                    "move-bookmark" => {
                        let (id, target) = value.split_once(':').ok_or(STALE)?;
                        let from = position(&self.bookmarks, id)?;
                        let to = position(&self.bookmarks, target)?;
                        let mut next = self.bookmarks.clone();
                        let entry = next.remove(from);
                        next.insert(to, entry);
                        self.save(next)?;
                    }
                    "forget-bookmark" => {
                        let index = position(&self.bookmarks, value)?;
                        let mut next = self.bookmarks.clone();
                        next.remove(index);
                        self.save(next)?;
                    }
                    "forget-history" | "forget-site" => {
                        let index = position(&self.history, value)?;
                        let mut next = self.history.clone();
                        if action == "forget-site" {
                            let site = Url::parse(&self.history[index].url).map_err(|_| STALE)?;
                            next.retain(|entry| {
                                !Url::parse(&entry.url).is_ok_and(|url| url.host_str() == site.host_str())
                            });
                        } else {
                            next.remove(index);
                        }
                        self.replace_history(next)?;
                    }
                    "visit-bookmark" | "visit-history" => {
                        let list = if action == "visit-history" {
                            &self.history
                        } else {
                            &self.bookmarks
                        };
                        let entry = &list[position(list, value)?];
                        return Url::parse(&entry.url).map(Some).map_err(|_| STALE);
                    }
                    _ => return Err(STALE),
                }
            }
        }
        Ok(None)
    }

    fn save(&mut self, next: Vec<Entry>) -> Result<()> {
        if self.read_only {
            return Err(READ_ONLY);
        }
        let dir = self.root.as_deref().ok_or(UNAVAILABLE)?;
        let mut bytes = Vec::new();
        for entry in &next {
            bytes.extend_from_slice(entry.url.as_bytes());
            bytes.push(b'\n');
            if bytes.len() > MAX_BYTES {
                return Err(FULL);
            }
        }
        let stage = stage(dir, &bytes)?;
        // Compare every row, including any hidden bookmark added elsewhere.
        let current = load(dir)?;
        if current.is_some() != self.present
            || current
                .iter()
                .flatten()
                .map(Url::as_str)
                .ne(self.bookmarks.iter().map(|b| b.url.as_str()))
        {
            return Err(CHANGED);
        }
        publish(stage, dir.join(FILE), self.present)?;
        self.present = true;
        self.bookmarks = next;
        Ok(())
    }
}

pub(super) fn linked(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.is_file() && meta.nlink() != 1 {
            return true;
        }
    }
    meta.is_symlink()
}

// The shell chooses this absolute directory. Only the last component may
// be absent. Reading an empty library should not create anything on disk.
pub(super) fn directory(dir: &Path, create: bool) -> Result<bool> {
    if !dir.is_absolute() || dir.file_name().is_none() || dir.components().any(|c| c == Component::ParentDir) {
        return Err(UNAVAILABLE);
    }
    // Validate parents first so a linked parent cannot redirect the leaf lookup.
    for path in dir.ancestors().collect::<Vec<_>>().into_iter().rev() {
        match fs::symlink_metadata(path) {
            Ok(meta) if meta.is_dir() && !linked(&meta) => (),
            Err(e) if path == dir && e.kind() == ErrorKind::NotFound => {
                if !create {
                    return Ok(false);
                }
                #[cfg(unix)]
                let builder = {
                    use std::os::unix::fs::DirBuilderExt;
                    let mut builder = fs::DirBuilder::new();
                    builder.mode(0o700);
                    builder
                };
                #[cfg(not(unix))]
                let builder = fs::DirBuilder::new();
                builder.create(dir).map_err(|_| UNAVAILABLE)?;
            }
            _ => return Err(UNAVAILABLE),
        }
    }
    Ok(true)
}

/// Missing and unreadable files must never have the same meaning to a writer.
pub(super) fn read(dir: &Path, name: &str, limit: usize) -> Result<Option<Vec<u8>>> {
    if !directory(dir, false)? {
        return Ok(None);
    }
    let path = dir.join(name);
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() && !linked(&meta) && meta.len() <= limit as u64 => (),
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        _ => return Err(UNAVAILABLE),
    }
    let mut options = File::options();
    options.read(true);
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.open(path).map_err(|_| UNAVAILABLE)?;
    let meta = file.metadata().map_err(|_| UNAVAILABLE)?;
    if !meta.is_file() || linked(&meta) || meta.len() > limit as u64 {
        return Err(UNAVAILABLE);
    }
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| UNAVAILABLE)?;
    if bytes.len() as u64 != meta.len() {
        return Err(UNAVAILABLE);
    }
    Ok(Some(bytes))
}

pub(super) fn stage(dir: &Path, bytes: &[u8]) -> Result<tempfile::NamedTempFile> {
    directory(dir, true)?;
    let mut stage = tempfile::NamedTempFile::new_in(dir).map_err(|_| UNAVAILABLE)?;
    let mut copy = Vec::with_capacity(bytes.len());
    stage
        .write_all(bytes)
        .and_then(|()| stage.as_file().sync_all())
        .and_then(|()| stage.rewind())
        .and_then(|()| stage.as_file().take(bytes.len() as u64 + 1).read_to_end(&mut copy))
        .map_err(|_| UNAVAILABLE)?;
    if copy != bytes {
        return Err(UNAVAILABLE);
    }
    Ok(stage)
}

pub(super) fn publish(stage: tempfile::NamedTempFile, path: PathBuf, replace: bool) -> Result<()> {
    if replace {
        stage.persist(path).map_err(|_| UNAVAILABLE)?;
    } else {
        stage.persist_noclobber(path).map_err(|_| UNAVAILABLE)?;
    }
    Ok(())
}

fn load(dir: &Path) -> Result<Option<Vec<Url>>> {
    let Some(bytes) = read(dir, FILE, MAX_BYTES)? else {
        return Ok(None);
    };
    let text = std::str::from_utf8(&bytes).map_err(|_| UNAVAILABLE)?;
    if !text.is_empty() && !text.ends_with('\n') {
        return Err(UNAVAILABLE);
    }
    let mut seen = HashSet::new();
    let mut urls = Vec::new();
    for line in text.split_terminator('\n') {
        if line.len() > 4096 || !seen.insert(line) {
            return Err(UNAVAILABLE);
        }
        let url = Url::parse(line).map_err(|_| UNAVAILABLE)?;
        if url.as_str() != line
            || url.query().is_some()
            || url.fragment().is_some()
            || !address::allowed(&url)
            || url.domain().ok_or(UNAVAILABLE)?.split('.').any(opaque_v1)
            || url.path_segments().ok_or(UNAVAILABLE)?.any(opaque_v1)
            || !address::saved(line)
        {
            return Err(UNAVAILABLE);
        }
        urls.push(url);
    }
    Ok(Some(urls))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> (tempfile::TempDir, PathBuf) {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().canonicalize().unwrap().join("Browser বাংলা");
        (home, dir)
    }

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn older_saved_names_stay_readable_after_tighter_rules() {
        let (_home, dir) = root();
        fs::create_dir_all(&dir).unwrap();
        // The second name was valid when it was saved; a newer rule refuses
        // it today. The whole list must not become unreadable because of it.
        fs::write(
            dir.join(FILE),
            "https://example.org/news\nhttps://example.org/idToken\n",
        )
        .unwrap();
        // The list stays readable: the entry a newer rule would refuse today
        // is hidden and the library is read-only, so the file keeps its bytes.
        let library = Library::new(Some(dir.clone()));
        let view = library.snapshot(None);
        assert_eq!(view["bookmarks"].as_array().map(|list| list.len()), Some(1));
        assert_eq!(view["readOnly"], true);
        assert_eq!(
            fs::read_to_string(dir.join(FILE)).unwrap(),
            "https://example.org/news\nhttps://example.org/idToken\n"
        );
    }

    #[test]
    fn only_a_clean_address_survives_restart_and_a_remove_stays_removed() {
        let (_home, dir) = root();
        let mut library = Library::new(Some(dir.clone()));
        let page = url("https://Example.org/docs/start?filter=personal#private");
        assert_eq!(library.snapshot(Some(&page))["saved"], false);
        assert!(library.handle("bookmark", None).is_err());
        assert!(!dir.exists());
        library.handle("bookmark", Some(&page)).unwrap();
        assert_eq!(
            fs::read_to_string(dir.join(FILE)).unwrap(),
            "https://example.org/docs/start\n"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for path in [dir.clone(), dir.join(FILE)] {
                assert_eq!(fs::metadata(path).unwrap().permissions().mode() & 0o077, 0);
            }
        }
        let mut reopened = Library::new(Some(dir.clone()));
        let view = reopened.snapshot(Some(&page));
        assert_eq!(view["saved"], true);
        assert_eq!(view["readOnly"], false);
        let id = view["bookmarks"][0]["id"].as_str().unwrap();
        assert_eq!(
            reopened.handle(&format!("visit-bookmark:{id}"), None).unwrap(),
            Some(url("https://example.org/docs/start"))
        );
        reopened.handle(&format!("forget-bookmark:{id}"), None).unwrap();
        assert!(reopened.handle(&format!("visit-bookmark:{id}"), None).is_err());
        assert!(Library::new(Some(dir.clone())).bookmarks.is_empty());
        reopened.handle("bookmark", Some(&page)).unwrap();
        reopened.handle("bookmark", Some(&page)).unwrap();
        assert!(Library::new(Some(dir)).bookmarks.is_empty());
    }

    #[test]
    fn shortcuts_keep_their_order_on_disk_and_an_edit_retires_the_old_address() {
        let (_home, dir) = root();
        let mut library = Library::new(Some(dir.clone()));
        for name in ["one", "two", "three"] {
            let command = format!("add-bookmark:https://example.org/{name}");
            assert_eq!(library.handle(&command, None), Ok(None));
        }
        library.handle("move-bookmark:3:1", None).unwrap();
        assert_eq!(
            fs::read_to_string(dir.join(FILE)).unwrap(),
            "https://example.org/two\nhttps://example.org/one\nhttps://example.org/three\n"
        );
        library.handle("move-bookmark:1:2", None).unwrap();
        library.handle("edit-bookmark:2:https://Example.org", None).unwrap();
        for stale in [
            "edit-bookmark:2:https://example.org/news",
            "move-bookmark:2:1",
            "move-bookmark:1:2",
            "visit-bookmark:2",
            "forget-bookmark:2",
        ] {
            assert_eq!(library.handle(stale, None), Err(STALE));
        }
        assert_eq!(
            fs::read_to_string(dir.join(FILE)).unwrap(),
            "https://example.org/one\nhttps://example.org/\nhttps://example.org/three\n"
        );
        assert!(Library::new(Some(dir)).saved(Some(&url("https://example.org/"))));
    }

    #[test]
    fn typed_bookmarks_cannot_be_duplicated_or_silently_shortened() {
        let (_home, dir) = root();
        let mut library = Library::new(Some(dir.clone()));
        library.handle("add-bookmark:https://example.org/help", None).unwrap();
        library.handle("add-bookmark:https://example.org/", None).unwrap();
        let before = library.snapshot(None);
        for action in ["add-bookmark", "edit-bookmark:1"] {
            assert_eq!(
                library.handle(&format!("{action}:https://Example.org"), None),
                Err(DUPLICATE)
            );
            for input in [
                "https://example.org/news?q=words",
                "https://example.org/news#today",
                "https://example.org/login/../news",
                "https://example.org/login",
                "https://user@example.org/",
            ] {
                assert_eq!(library.handle(&format!("{action}:{input}"), None), Err(PRIVATE));
            }
        }
        assert_eq!(library.snapshot(None), before);
        assert_eq!(
            fs::read_to_string(dir.join(FILE)).unwrap(),
            "https://example.org/\nhttps://example.org/help\n"
        );
    }

    #[test]
    fn history_must_be_enabled_and_is_never_written_or_reused() {
        let (_home, dir) = root();
        let mut library = Library::new(Some(dir.clone()));
        let first = url("https://example.org/help?a=personal");
        library.visit(&first);
        assert!(library.history.is_empty());
        library.handle("history-on", None).unwrap();
        let now = || SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64;
        let start = now();
        library.visit(&first);
        let visited = library.snapshot(None)["history"][0]["visited"].as_u64().unwrap();
        assert!((start..=now()).contains(&visited));
        let id = library.history[0].id.clone();
        let visit = format!("visit-history:{id}");
        assert_eq!(library.handle(&visit, None), Ok(Some(url("https://example.org/help"))));
        assert!(library.handle(&format!("visit-bookmark:{id}"), None).is_err());
        library.visit(&url("https://example.org/guides"));
        library.visit(&url("https://example.org/help?q=private"));
        assert_eq!(library.history.len(), 2);
        assert!(library.handle(&visit, None).is_err());
        assert_eq!(library.history[0].url, "https://example.org/help");
        assert_eq!(library.handle(&format!("forget-history:{id}"), None), Err(STALE));
        let forget = format!("forget-history:{}", library.history[0].id);
        assert_eq!(library.handle(&forget, None), Ok(None));
        assert_eq!(library.handle(&forget, None), Err(STALE));
        assert_eq!(library.history.len(), 1);
        assert_eq!(library.history[0].url, "https://example.org/guides");
        library.handle("clear-history", None).unwrap();
        assert!(library.history.is_empty() && library.recording);
        library.visit(&first);
        library.handle("history-off", None).unwrap();
        assert!(library.history.is_empty() && !library.recording);
        assert!(!dir.exists());
        assert!(!Library::new(Some(dir)).recording);
    }

    #[test]
    fn unsafe_addresses_and_command_supplied_paths_cannot_enter_the_library() {
        let (_home, dir) = root();
        let mut library = Library::new(Some(dir.clone()));
        library.handle("history-on", None).unwrap();
        for address in [
            "http://example.org/",
            "https://127.0.0.1/",
            "https://test.local/",
            "file:///tmp/secret.txt",
            "https://person:key@example.org/",
            "https://example.org/verify/value",
            "https://example.org/%74oken",
            "https://example.org/auth/user",
            "https://second.example.org/portal?action=login",
            "https://second.example.org/portal?mode=sign%2Din",
            "https://second.example.org/portal?route=%2Fsso%2Fcallback",
            "https://second.example.org/portal?route=%2Fsign%20in",
            "https://example.org/?token=secret",
            "https://example.org/invite/abc",
            "https://example.org/4af061ed-1877-4e31-bb11-4628b22a1003",
            "https://example.org/0123456789abcdef",
            "https://example.org/abcdefghijklmnopqrstuvwxy",
        ] {
            let item = url(address);
            assert!(clean(&item).is_none(), "{address}");
            assert_eq!(library.handle(&format!("add-bookmark:{address}"), None), Err(PRIVATE));
            library.visit(&item);
        }
        for command in [
            "visit-history:../../other",
            "bookmark:https://example.org/",
            "visit-bookmark:0",
        ] {
            assert!(library.handle(command, None).is_err());
        }
        assert!(library.history.is_empty() && !dir.exists());
    }

    #[test]
    fn the_star_keeps_only_the_site_of_a_page_with_a_private_address() {
        let (_home, dir) = root();
        for address in [
            "http://example.org/",
            "https://127.0.0.1/",
            "https://test.local/",
            "file:///tmp/secret.txt",
            "https://person:key@example.org/",
            "https://example.org/auth/user",
            "https://second.example.org/portal?action=login",
            "https://second.example.org/portal?route=%2Fsign%20in",
        ] {
            let mut library = Library::new(Some(dir.clone()));
            assert_eq!(
                library.handle("bookmark", Some(&url(address))),
                Err(PRIVATE),
                "{address}"
            );
        }
        assert!(!dir.exists());
        for address in [
            "https://example.org/invite/abc",
            "https://example.org/4af061ed-1877-4e31-bb11-4628b22a1003",
            "https://example.org/wiki/Ink?page=2#end",
        ] {
            let mut library = Library::new(Some(dir.clone()));
            library.handle("bookmark", Some(&url(address))).unwrap();
            assert_eq!(library.note.take(), Some(SITE_SAVED));
            assert!(!library.saved(Some(&url(address))));
            assert_eq!(fs::read_to_string(dir.join(FILE)).unwrap(), "https://example.org/\n");
            // A second click must not take the site away again.
            assert_eq!(library.handle("bookmark", Some(&url(address))), Err(SITE_THERE));
            library.handle("bookmark", Some(&url("https://example.org/"))).unwrap();
            assert!(library.bookmarks.is_empty() && library.note.is_none());
        }
    }

    #[test]
    fn older_bookmarks_leave_only_safe_rows_available_for_review_and_never_get_rewritten() {
        let (_home, dir) = root();
        fs::create_dir(&dir).unwrap();
        let file = dir.join(FILE);
        let first = url("https://example.org/docs/start");
        let second = url("https://example.org/news");
        let legacy = url("https://example.org/getting-started");
        fs::write(&file, format!("{first}\n{second}\n")).unwrap();
        let mut stale = Library::new(Some(dir.clone()));
        let original =
            format!("{first}\n{legacy}\nhttps://example.org/share/abc\nhttps://accounts.example.org/\n{second}\n");
        fs::write(&file, &original).unwrap();
        assert_eq!(stale.handle("bookmark", Some(&first)), Err(CHANGED));

        let mut library = Library::new(Some(dir.clone()));
        let view = library.snapshot(Some(&legacy));
        assert_eq!(view["available"], true);
        assert_eq!(view["readOnly"], true);
        assert_eq!(view["saved"], false);
        assert_eq!(
            view["bookmarks"],
            json!([{"id":"1","url":first.as_str()}, {"id":"2","url":second.as_str()}])
        );
        assert!(library.saved(Some(&first)));
        assert_eq!(library.handle("visit-bookmark:2", None), Ok(Some(second)));
        assert_eq!(library.handle("visit-bookmark:3", None), Err(STALE));
        for command in [
            "add-bookmark:https://example.org/new",
            "edit-bookmark:1:https://example.org/new",
            "move-bookmark:1:2",
        ] {
            assert_eq!(library.handle(command, None), Err(READ_ONLY));
        }
        assert_eq!(library.handle("forget-bookmark:1", None), Err(READ_ONLY));
        assert_eq!(library.handle("bookmark", Some(&first)), Err(READ_ONLY));
        assert_eq!(
            library.handle("bookmark", Some(&url("https://example.org/new"))),
            Err(READ_ONLY)
        );
        assert_eq!(library.handle("bookmark", Some(&legacy)), Err(READ_ONLY));
        assert_eq!(library.snapshot(None), view);
        library.handle("history-on", None).unwrap();
        library.visit(&legacy);
        library.visit(&first);
        assert_eq!(library.history.len(), 1);
        assert_eq!(library.history[0].url, first.as_str());
        assert_eq!(fs::read_to_string(&file).unwrap(), original);
        assert_eq!(Library::new(Some(dir)).snapshot(None), view);
    }

    #[test]
    fn forgetting_a_bookmark_does_not_replace_a_newer_library() {
        let (_home, dir) = root();
        let mut library = Library::new(Some(dir.clone()));
        library
            .handle("bookmark", Some(&url("https://example.org/one")))
            .unwrap();
        let mut newer = Library::new(Some(dir.clone()));
        newer.handle("bookmark", Some(&url("https://example.org/two"))).unwrap();
        let file = dir.join(FILE);
        let before = fs::read(&file).unwrap();
        assert_eq!(
            library.handle("edit-bookmark:1:https://example.org/news", None),
            Err(CHANGED)
        );
        assert_eq!(library.handle("forget-bookmark:1", None), Err(CHANGED));
        assert_eq!(fs::read(&file).unwrap(), before);
        assert_eq!(library.bookmarks.len(), 1);
        fs::remove_file(&file).unwrap();
        assert_eq!(library.handle("forget-bookmark:1", None), Err(CHANGED));
        assert!(!file.exists());
    }

    #[test]
    fn corrupt_changed_or_oversized_storage_is_never_overwritten() {
        let (_home, dir) = root();
        fs::create_dir(&dir).unwrap();
        let file = dir.join(FILE);
        let mut stale = Library::new(Some(dir.clone()));
        let page = url("https://example.org/one");
        let another = "https://example.org/two\n";
        fs::write(&file, "").unwrap();
        assert_eq!(stale.handle("bookmark", Some(&page)), Err(CHANGED));
        assert_eq!(fs::read(&file).unwrap(), b"");
        fs::write(&file, another).unwrap();
        assert_eq!(stale.handle("bookmark", Some(&page)), Err(CHANGED));
        assert_eq!(fs::read_to_string(&file).unwrap(), another);
        assert!(stale.bookmarks.is_empty());
        let mixed = format!("{another}https://example.org/getting-started\n");
        for malformed in [
            "https://example.org/incomplete".to_owned(),
            "https://example.org/path?private=yes\n".to_owned(),
            format!("{mixed}https://example.org/getting-started\n"),
            format!("{mixed}https://Example.org/\n"),
            format!("{mixed}https://example.org/path#private\n"),
            format!("{mixed}https://user:pass@example.org/\n"),
            format!("{mixed}https://example.org/invite/abc\n"),
            format!("{mixed}https://127.0.0.1/\n"),
            format!("{mixed}not a URL\n"),
            another.repeat(2),
            "x".repeat(MAX_BYTES + 1),
        ] {
            fs::write(&file, &malformed).unwrap();
            let mut reopened = Library::new(Some(dir.clone()));
            assert_eq!(reopened.snapshot(None)["available"], false);
            assert_eq!(reopened.snapshot(None)["readOnly"], false);
            assert!(reopened.bookmarks.is_empty());
            assert!(reopened.handle("bookmark", Some(&page)).is_err());
            assert!(stale.handle("bookmark", Some(&page)).is_err());
            assert_eq!(fs::read_to_string(&file).unwrap(), malformed);
        }
    }

    #[cfg(unix)]
    #[test]
    fn refuse_linked_storage_even_when_changed_after_launch() {
        use std::os::unix::fs::symlink;
        let (home, dir) = root();
        let mut library = Library::new(Some(dir.clone()));
        let outside = home.path().join("other");
        fs::create_dir(&outside).unwrap();
        symlink(&outside, &dir).unwrap();
        let page = url("https://example.org/");
        assert!(library.handle("bookmark", Some(&page)).is_err());
        assert!(!outside.join(FILE).exists());
        fs::remove_file(&dir).unwrap();
        fs::create_dir(&dir).unwrap();
        fs::write(outside.join(FILE), "").unwrap();
        symlink(outside.join(FILE), dir.join(FILE)).unwrap();
        assert!(library.handle("bookmark", Some(&page)).is_err());
        assert!(dir.join(FILE).is_symlink());
        assert_eq!(fs::read_to_string(outside.join(FILE)).unwrap(), "");
    }
}
