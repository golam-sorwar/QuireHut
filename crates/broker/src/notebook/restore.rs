//! Puts a backup back into the notebook. The ZIP can come from anybody: it is unpacked into a private folder, every file
//! is looked at there, and a person sees the result before the notebook changes. What the restore will do is written
//! down first, so that one that was stopped is taken back when the notebook is next opened.
use super::*;
use attachments::{ATTACHMENT, ATTACHMENTS};
use backup::{is_project, Kept, CONTENTS, FORMAT, PROJECT, PROJECTS, REMINDERS};
use ff_core::{BackupChoice, BackupContents, BackupEntry, BackupKind, BackupState, Reminder};
use ff_export::archive::{detect_format, extract_archive, ArchiveFormat, ExtractOptions};
use std::collections::HashSet;

const ASSETS: &str = "assets";
const DELETED: &str = "Deleted";
/// The steps of a restore that has not ended. Without this file the folder beside it only serves the undo.
const STEPS: &str = "steps.json";
const LIST: u64 = 32 << 20;
const LIMITS: ExtractOptions = ExtractOptions {
    selected: None,
    max_total_bytes: 1 << 30,
    max_entry_bytes: ATTACHMENT as u64,
    max_entries: 100_000,
    max_expansion_ratio: 1_000,
};

/// A private folder that goes with whoever owns it.
struct Private(PathBuf);
impl Private {
    fn new(path: PathBuf) -> Result<Self> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new().mode(0o700).create(&path)?;
        }
        #[cfg(not(unix))]
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}
impl Drop for Private {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(super) struct Plan {
    token: String,
    out: PathBuf,
    items: Vec<Item>,
    kept: Option<Kept>,
    /// Holds the unpacked files.
    _work: Private,
}
struct Item {
    entry: BackupEntry,
    file: PathBuf,
    note: Option<NoteFile>,
    /// What is in the notebook in its place.
    here: Option<Here>,
    /// The backup has another note with the same id, so this one needs its own.
    double: bool,
}
#[derive(Clone, PartialEq)]
struct Here {
    /// The place inside the notebook, with `/` after a folder.
    at: String,
    digest: String,
}

/// One change of the notebook. Each says enough to take it back and to know that nobody changed the file since.
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "camelCase", deny_unknown_fields)]
enum Step {
    New {
        at: String,
        digest: String,
    },
    Move {
        from: String,
        to: String,
        digest: String,
    },
    /// The words of a note from before are in the file `old`. A note without an id of its own gets `made`.
    Replace {
        at: String,
        old: String,
        before: String,
        digest: String,
        made: Option<String>,
    },
}

pub(super) struct Undo {
    token: String,
    /// Holds the words from before.
    _old: Private,
    left: Vec<Back>,
    reminders_failed: bool,
    reminders: crate::reminders::Merged,
}
enum Back {
    /// A note that came from the backup, or came back from Deleted.
    Note { id: String, revision: String },
    /// A project, or a file that took the place of another one, which waits among the deleted ones.
    File {
        at: String,
        digest: String,
        instead: Option<(String, String)>,
    },
    Words {
        id: String,
        revision: String,
        old: PathBuf,
        /// It was among the deleted ones.
        deleted: bool,
    },
}

fn unusable() -> FfError {
    FfError::invalid("This backup is not complete or was changed. Nothing was restored.")
}
fn digest(path: &Path) -> Result<String> {
    open_regular(path)?;
    Ok(ff_export::sha256_file(path)?)
}
/// Two names that a computer could take for the same file.
fn same_name(at: &str) -> String {
    at.to_lowercase()
}

/// The folder and the name of a place inside the notebook.
fn split(at: &str) -> Result<(Option<&str>, &str)> {
    let (dir, name) = match at.split_once('/') {
        Some((dir, name)) => (Some(dir), name),
        None => (None, at),
    };
    let known = dir.is_none_or(|d| [ASSETS, ATTACHMENTS, PROJECTS, DELETED].contains(&d));
    let mut parts = Path::new(name).components();
    let plain = matches!(
        (parts.next(), parts.next()),
        (Some(std::path::Component::Normal(_)), None)
    );
    if !known || !plain || name.contains(['/', '\\']) {
        return Err(FfError::InputChanged);
    }
    Ok((dir, name))
}
fn inside(folder: &Path, at: &str, make: bool) -> Result<(PathBuf, String)> {
    let (dir, name) = split(at)?;
    let dir = match dir {
        None => folder.to_owned(),
        Some(dir) if make => subfolder(folder, dir)?,
        Some(dir) => folder.join(dir),
    };
    check_folder(&dir)?;
    Ok((dir, name.to_owned()))
}
fn place_in(folder: &Path, at: &str) -> Result<PathBuf> {
    let (dir, name) = inside(folder, at, false)?;
    Ok(dir.join(name))
}
fn relative(folder: &Path, path: &Path) -> Result<String> {
    let parts = path.strip_prefix(folder).map_err(|_| FfError::InputChanged)?.iter();
    let parts: Option<Vec<_>> = parts.map(|p| p.to_str()).collect();
    let at = parts
        .ok_or_else(|| FfError::invalid("Use a Unicode file name."))?
        .join("/");
    split(&at)?;
    Ok(at)
}

/// What a file of a backup is, by its place and its content. Anything else is left out and counted.
fn recognise(at: &str, file: &Path) -> Option<(BackupKind, Option<NoteFile>)> {
    let (dir, name) = split(at).ok()?;
    let size = file.symlink_metadata().ok().filter(|m| m.is_file())?.len();
    let bytes = |most: usize| (size <= most as u64).then(|| fs::read(file).ok()).flatten();
    match dir {
        None if attachments::plain_name(name) && name.to_ascii_lowercase().ends_with(".md") => {
            let (_, mut note) = read_note(file).ok()?;
            if is_foreign(&note) {
                note.title = Path::new(name).file_stem()?.to_str()?.to_owned();
            }
            Some((BackupKind::Note, Some(note)))
        }
        Some(ASSETS) => {
            let (id, ext) = name.split_once('.')?;
            let fits = is_id(id) && picture_extension(&bytes(PICTURE)?).is_ok_and(|e| e == ext);
            fits.then_some((BackupKind::Picture, None))
        }
        Some(ATTACHMENTS) => {
            (attachments::plain_name(name) && size <= ATTACHMENT as u64).then_some((BackupKind::Attachment, None))
        }
        Some(PROJECTS) => is_project(name, &bytes(PROJECT)?).then_some((BackupKind::ApiProject, None)),
        _ => None,
    }
}

struct Found {
    items: Vec<Item>,
    kept: Option<Kept>,
    unread: usize,
    missing: usize,
    left_out: usize,
}
/// Reads the unpacked files. With a list of contents, every file on it has to be there with the same bytes.
fn look(files: &Path) -> Result<Found> {
    let mut found = Found {
        items: vec![],
        kept: None,
        unread: 0,
        missing: 0,
        left_out: 0,
    };
    let mut places = vec![];
    for item in fs::read_dir(files)? {
        let item = item?;
        let name = item.file_name().to_string_lossy().into_owned();
        if !item.file_type()?.is_dir() {
            places.push((name, item.path()));
        } else if [ASSETS, ATTACHMENTS, PROJECTS].contains(&name.as_str()) {
            for inner in fs::read_dir(item.path())? {
                let inner = inner?;
                places.push((format!("{name}/{}", inner.file_name().to_string_lossy()), inner.path()));
            }
        } else {
            found.left_out += 1;
        }
    }
    places.sort();
    let small = |name: &str| -> Result<Option<Vec<u8>>> {
        let file = files.join(name);
        match file.symlink_metadata() {
            Ok(m) if m.is_file() && m.len() <= LIST => Ok(Some(fs::read(file)?)),
            Ok(_) => Err(unusable()),
            Err(_) => Ok(None),
        }
    };
    // A backup of an earlier version has no list. Its files are looked at all the same.
    let list = match small(CONTENTS)? {
        None => None,
        Some(bytes) => {
            #[derive(Deserialize)]
            struct Version {
                format: u32,
            }
            let version: Version = serde_json::from_slice(&bytes).map_err(|_| unusable())?;
            if version.format != FORMAT {
                return Err(FfError::invalid(
                    "This backup was made by a newer version. Update before restoring it.",
                ));
            }
            let list: BackupContents = serde_json::from_slice(&bytes).map_err(|_| unusable())?;
            (found.unread, found.missing) = (list.unread, list.missing);
            Some(list.entries)
        }
    };
    let mut listed: Option<HashMap<String, BackupEntry>> =
        list.map(|entries| entries.into_iter().map(|e| (e.name.clone(), e)).collect());
    for (at, file) in places {
        if at == CONTENTS {
            continue;
        }
        let is = if at == REMINDERS {
            Some((BackupKind::Reminders, None))
        } else {
            recognise(&at, &file)
        };
        let entry = match &mut listed {
            Some(list) => list.remove(&at),
            None => None,
        };
        let Some((kind, note)) = is.filter(|_| listed.is_none() || entry.is_some()) else {
            if entry.is_some() {
                return Err(unusable());
            }
            found.left_out += 1;
            continue;
        };
        let (bytes, digest) = (fs::metadata(&file)?.len(), digest(&file)?);
        if entry.is_some_and(|e| e.kind != kind || e.bytes != bytes || e.digest != digest) {
            return Err(unusable());
        }
        if kind == BackupKind::Reminders {
            let kept = small(REMINDERS)?.and_then(|b| serde_json::from_slice::<Kept>(&b).ok());
            let mut kept = kept.filter(|k| k.format == FORMAT).ok_or_else(unusable)?;
            kept.reminders = crate::reminders::usable(kept.reminders);
            found.kept = Some(kept);
        }
        found.items.push(Item {
            entry: BackupEntry {
                name: at,
                kind,
                bytes,
                digest,
                title: note.as_ref().map(|n| n.title.clone()),
                state: None,
            },
            file,
            note,
            here: None,
            double: false,
        });
    }
    if listed.is_some_and(|rest| !rest.is_empty()) {
        return Err(unusable());
    }
    Ok(found)
}

/// Where the words of a restore wait, one folder for each notebook.
fn journal(config: &Path, folder: &Path) -> PathBuf {
    config.join(format!("note-restore-{:016x}", stamp(folder)))
}

impl Book {
    /// Compares each file of a backup with what is in the notebook now.
    fn compare(&self, items: &mut [Item], kept: Option<&Kept>, reminders: &[Reminder]) -> Result<()> {
        let mut ids = HashSet::new();
        for item in items {
            (item.here, item.double) = (None, false);
            if item.entry.kind == BackupKind::Reminders {
                item.entry.state = kept.map(|k| compare_reminders(self, k, reminders));
                continue;
            }
            let at = &item.entry.name;
            let beside = match place_in(&self.folder, at) {
                Ok(path) if path.symlink_metadata().is_ok() => Some(Here {
                    at: at.clone(),
                    digest: digest(&path)?,
                }),
                _ => None,
            };
            let own = item.note.as_ref().filter(|n| !is_foreign(n));
            item.double = own.is_some_and(|n| !ids.insert(n.id.clone()));
            item.here = match own {
                _ if beside.as_ref().is_some_and(|h| h.digest == item.entry.digest) => beside,
                None => beside,
                Some(_) if item.double => None,
                Some(note) => match self.index.get(&note.id) {
                    None => None,
                    Some((path, _)) => Some(Here {
                        at: relative(&self.folder, path)?,
                        digest: digest(path)?,
                    }),
                },
            };
            item.entry.state = Some(match &item.here {
                None => BackupState::New,
                Some(h) if h.digest != item.entry.digest => BackupState::Conflict,
                // The same words are among the deleted ones, so to a person only the backup has the note.
                Some(h) if h.at.starts_with("Deleted/") => BackupState::New,
                Some(_) => BackupState::Same,
            });
        }
        Ok(())
    }

    /// Does one step. Nothing is written over a file that is not the one that was reviewed.
    fn step(&mut self, step: &Step, source: &Path, old: &Path) -> Result<()> {
        match step {
            Step::New { at, .. } => {
                let (dir, name) = inside(&self.folder, at, true)?;
                let bytes = fs::read(source)?;
                let path = write_file(&dir, &name, &bytes, None)?;
                if path != dir.join(&name) {
                    // Another file took the name after the review.
                    let _ = fs::remove_file(path);
                    return Err(FfError::InputChanged);
                }
            }
            Step::Move { from, to, digest: sha } => {
                let path = place_in(&self.folder, from)?;
                if digest(&path)? != *sha {
                    return Err(FfError::InputChanged);
                }
                let (dir, name) = inside(&self.folder, to, true)?;
                place_file(&path, &dir, &name, Conflict::Ask)?;
            }
            Step::Replace {
                at,
                old: words,
                before,
                made,
                ..
            } => {
                let path = place_in(&self.folder, at)?;
                // A note that came back from Deleted a step before is not in the index at its new place.
                let id = self
                    .index
                    .iter()
                    .find(|(_, (p, _))| *p == path)
                    .map(|(id, _)| id.clone());
                let (identity, note) = match id {
                    Some(id) => Self::read_as(&path, &id)?,
                    None => read_note(&path)?,
                };
                if digest(&path)? != *before || digest(&old.join(words))? != *before {
                    return Err(FfError::InputChanged);
                }
                let id = made.clone().unwrap_or_else(|| note.id.clone());
                self.commit((&path, &identity), note, &id, &fs::read(source)?)?;
            }
        }
        Ok(())
    }

    /// Takes the steps of a restore back, the last one first. A file that somebody changed since stays as it is.
    fn take_back(&mut self, steps: &[Step], old: &Path) -> Result<()> {
        for step in steps.iter().rev() {
            match step {
                Step::New { at, digest: sha } => {
                    let path = place_in(&self.folder, at);
                    if let Some(path) = path.ok().filter(|p| digest(p).is_ok_and(|d| d == *sha)) {
                        fs::remove_file(path)?;
                    }
                }
                Step::Move { from, to, digest: sha } => {
                    let Ok(path) = place_in(&self.folder, to) else { continue };
                    let (dir, name) = inside(&self.folder, from, true)?;
                    if dir.join(&name).symlink_metadata().is_err() && digest(&path).is_ok_and(|d| d == *sha) {
                        place_file(&path, &dir, &name, Conflict::Ask)?;
                    }
                }
                Step::Replace {
                    at,
                    old: words,
                    digest: sha,
                    made,
                    ..
                } => {
                    let Ok(path) = place_in(&self.folder, at) else { continue };
                    if !digest(&path).is_ok_and(|d| d == *sha) {
                        continue;
                    }
                    let (_, bytes) = read_bytes(&old.join(words), HEADER + BODY)?;
                    let (dir, name) = inside(&self.folder, at, false)?;
                    write_file(&dir, &name, &bytes, Some(&Identity::of(&path)?))?;
                    if let Some(made) = made {
                        self.give_back(made);
                        // The note goes by its place on the disk again, and its reminders follow it there.
                        let now = read_note(&path)?.1.id;
                        for (_, to) in self.moved.iter_mut().filter(|(_, to)| to == made) {
                            to.clone_from(&now);
                        }
                        for to in self.known.values_mut().filter(|to| *to == made) {
                            to.clone_from(&now);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Takes back a restore that a sudden stop left half done. The words from an undo that was never used go.
    pub(super) fn end_restore(&mut self, config: &Path) -> Result<()> {
        let dir = journal(config, &self.folder);
        if !dir.exists() || self.restored.is_some() {
            return Ok(());
        }
        check_folder(&self.folder)?;
        if let Some(steps) = settings::read_up_to::<Vec<Step>>(&dir.join(STEPS), LIST) {
            self.take_back(&steps, &dir)?;
            fs::remove_file(dir.join(STEPS))?;
        } else if dir.join(STEPS).exists() {
            return Err(FfError::invalid(
                "An earlier restore could not be checked. Keep a copy of your notes before you go on.",
            ));
        }
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    fn free(&self, taken: &mut HashSet<String>, at: &str) -> Result<String> {
        let (dir, name) = split(at)?;
        let whole = |name: String| dir.map_or(name.clone(), |d| format!("{d}/{name}"));
        for n in 1..100_000 {
            let at = whole(if n == 1 {
                name.to_owned()
            } else {
                ff_export::names::numbered(name, n)
            });
            if self.folder.join(&at).symlink_metadata().is_err() && taken.insert(same_name(&at)) {
                return Ok(at);
            }
        }
        Err(FfError::DestinationExists)
    }
}

fn compare_reminders(book: &Book, kept: &Kept, now: &[Reminder]) -> BackupState {
    let mut state = BackupState::Same;
    for r in &kept.reminders {
        let Some(old) = now.iter().find(|old| old.id == r.id) else {
            state = BackupState::New;
            continue;
        };
        let mut r = r.clone();
        if let Some(name) = r.note.as_ref().and_then(|id| kept.files.get(id)) {
            r.note = id_at(book, name).or(r.note);
        }
        if *old != r {
            return BackupState::Conflict;
        }
    }
    state
}
/// The id that the note in a file has now.
fn id_at(book: &Book, at: &str) -> Option<String> {
    let path = book.folder.join(at);
    let found = book.index.iter().find(|(_, (p, _))| *p == path);
    found.map(|(id, _)| id.clone())
}

/// What a restore is going to do, all of it known before the first change.
struct Work<'a> {
    book: &'a Book,
    /// Where files with changed names inside, and the words from before, are put.
    out: &'a Path,
    old: &'a Path,
    taken: HashSet<String>,
    /// Each step with the file it reads.
    steps: Vec<(Step, PathBuf)>,
    /// Where the notes of the backup are afterwards, by their names in it.
    landed: HashMap<String, String>,
    /// Names that pictures and attachments of the backup get.
    names: HashMap<String, String>,
    back: Vec<Planned>,
    count: Count,
}
#[derive(Clone, Copy, Default, Serialize)]
struct Count {
    notes: usize,
    files: usize,
    both: usize,
    reminders: usize,
}
enum Planned {
    Note(String),
    File {
        at: String,
        digest: String,
        instead: Option<(String, String)>,
    },
    Words {
        at: String,
        old: String,
        deleted: bool,
    },
}

impl Work<'_> {
    fn new(&mut self, at: &str, digest: &str, file: PathBuf) {
        let step = Step::New {
            at: at.to_owned(),
            digest: digest.to_owned(),
        };
        self.steps.push((step, file));
    }
    fn shift(&mut self, here: &Here, to: &str) {
        let step = Step::Move {
            from: here.at.clone(),
            to: to.to_owned(),
            digest: here.digest.clone(),
        };
        self.steps.push((step, PathBuf::new()));
    }

    /// A picture, an attachment or a project.
    fn file(&mut self, item: &Item, choice: BackupChoice) -> Result<()> {
        let entry = &item.entry;
        let conflict = entry.state == Some(BackupState::Conflict);
        if entry.state == Some(BackupState::Same) || (conflict && choice == BackupChoice::KeepCurrent) {
            return Ok(());
        }
        self.count.files += 1;
        if let Some(here) = item
            .here
            .as_ref()
            .filter(|_| conflict && choice == BackupChoice::UseBackup)
        {
            let (_, name) = split(&here.at)?;
            let to = self.book.free(&mut self.taken, &format!("{DELETED}/{name}"))?;
            self.shift(here, &to);
            self.new(&here.at, &entry.digest, item.file.clone());
            self.back.push(Planned::File {
                at: here.at.clone(),
                digest: entry.digest.clone(),
                instead: Some((to, here.digest.clone())),
            });
            return Ok(());
        }
        let at = if conflict && entry.kind == BackupKind::Picture {
            // Notes only show pictures that have an id for a name.
            let ext = entry.name.rsplit('.').next().unwrap_or("png");
            format!("{ASSETS}/{}.{ext}", ff_jobs::id())
        } else {
            self.book.free(&mut self.taken, &entry.name)?
        };
        self.count.both += usize::from(conflict);
        self.new(&at, &entry.digest, item.file.clone());
        if entry.kind == BackupKind::ApiProject {
            self.back.push(Planned::File {
                at: at.clone(),
                digest: entry.digest.clone(),
                instead: None,
            });
        }
        if at != entry.name {
            self.names.insert(entry.name.clone(), at);
        }
        Ok(())
    }

    /// Leads a note of the backup to the names that its pictures and attachments get.
    fn renamed(&self, note: &mut NoteFile) -> bool {
        let mut any = attachments::point(&mut note.links, &self.names);
        for (from, to) in self.names.iter().filter(|(from, _)| from.starts_with("assets/")) {
            if note.text.contains(from.as_str()) {
                note.text = note.text.replace(from.as_str(), to);
                any = true;
            }
        }
        any
    }
    fn written(&self, name: &str, bytes: &[u8]) -> Result<(PathBuf, String)> {
        let path = self.out.join(name);
        File::create_new(&path)?.write_all(bytes)?;
        let sha = digest(&path)?;
        Ok((path, sha))
    }

    fn note(&mut self, i: usize, item: &Item, note: &NoteFile, choice: BackupChoice) -> Result<()> {
        let name = &item.entry.name;
        let conflict = item.entry.state == Some(BackupState::Conflict);
        let Some(here) = &item.here else {
            let id = item.double.then(ff_jobs::id);
            let at = self.add(i, item, note.clone(), id, false)?;
            self.landed.insert(name.clone(), at);
            return Ok(());
        };
        let deleted = here.at.starts_with("Deleted/");
        let (_, file_name) = split(&here.at)?;
        if !conflict && !deleted {
            self.landed.insert(name.clone(), here.at.clone());
        } else if !conflict {
            let to = self.book.free(&mut self.taken, file_name)?;
            self.shift(here, &to);
            self.back.push(Planned::Note(to.clone()));
            self.landed.insert(name.clone(), to);
            self.count.notes += 1;
        } else if choice == BackupChoice::UseBackup {
            let at = if deleted {
                let to = self.book.free(&mut self.taken, file_name)?;
                self.shift(here, &to);
                to
            } else {
                here.at.clone()
            };
            self.replace(i, item, note.clone(), here, &at, deleted)?;
            self.landed.insert(name.clone(), at);
        } else {
            if choice == BackupChoice::KeepBoth {
                let id = (!is_foreign(note)).then(ff_jobs::id);
                self.add(i, item, note.clone(), id, true)?;
                self.count.both += 1;
            }
            // Reminders go on with the note that is here.
            self.landed.insert(name.clone(), here.at.clone());
        }
        Ok(())
    }

    /// The note comes beside the ones that are here. A second version says in its title where it is from.
    fn add(&mut self, i: usize, item: &Item, mut note: NoteFile, id: Option<String>, second: bool) -> Result<String> {
        let foreign = is_foreign(&note);
        let mut changed = self.renamed(&mut note);
        let mut name = item.entry.name.clone();
        if let Some(id) = id {
            note.id = id;
            changed = true;
        }
        if second && !foreign {
            note.title = format!("{} (backup)", note.title.chars().take(230).collect::<String>());
            name = note_name(&note.title);
        }
        let at = self.book.free(&mut self.taken, &name)?;
        let (file, sha) = if !changed {
            (item.file.clone(), item.entry.digest.clone())
        } else if foreign {
            self.written(&i.to_string(), note.text.as_bytes())?
        } else {
            self.written(&i.to_string(), &encoded(&note)?)?
        };
        self.new(&at, &sha, file);
        self.back.push(Planned::Note(at.clone()));
        self.count.notes += 1;
        Ok(at)
    }

    /// The note of the backup takes the place of the one that is here, whose words go into its history.
    fn replace(
        &mut self,
        i: usize,
        item: &Item,
        mut note: NoteFile,
        here: &Here,
        at: &str,
        deleted: bool,
    ) -> Result<()> {
        let id = id_at(self.book, &here.at).ok_or(FfError::InputChanged)?;
        let (path, _, now) = self.book.current(&id)?;
        let made = is_foreign(&now).then(ff_jobs::id);
        let changed = self.renamed(&mut note);
        let (file, sha) = if is_foreign(&note) {
            let id = made.clone().unwrap_or_else(|| now.id.clone());
            let next = NoteFile {
                id,
                text: note.text,
                ..now
            };
            self.written(&i.to_string(), &encoded(&next)?)?
        } else if changed {
            self.written(&i.to_string(), &encoded(&note)?)?
        } else {
            (item.file.clone(), item.entry.digest.clone())
        };
        let old = format!("old-{i}");
        let (_, bytes) = read_bytes(&path, HEADER + BODY)?;
        let mut copy = File::create_new(self.old.join(&old))?;
        copy.write_all(&bytes)?;
        copy.sync_all()?;
        let step = Step::Replace {
            at: at.to_owned(),
            old: old.clone(),
            before: here.digest.clone(),
            digest: sha,
            made,
        };
        self.steps.push((step, file));
        self.back.push(Planned::Words {
            at: at.to_owned(),
            old,
            deleted,
        });
        self.count.notes += 1;
        Ok(())
    }
}

type Choices = HashMap<String, BackupChoice>;

impl Book {
    fn prepare<'a>(&'a self, plan: &'a Plan, choices: &Choices, old: &'a Path) -> Result<Work<'a>> {
        let mut work = Work {
            book: self,
            out: &plan.out,
            old,
            taken: HashSet::new(),
            steps: vec![],
            landed: HashMap::new(),
            names: HashMap::new(),
            back: vec![],
            count: Count::default(),
        };
        let choice = |item: &Item| choices.get(&item.entry.name).copied().unwrap_or_default();
        // Notes come last, because a file that gets another name changes the notes that show it.
        for item in &plan.items {
            if item.note.is_none() && item.entry.kind != BackupKind::Reminders {
                work.file(item, choice(item))?;
            }
        }
        for (i, item) in plan.items.iter().enumerate() {
            if let Some(note) = &item.note {
                work.note(i, item, note, choice(item))?;
            }
        }
        let (mut notes, mut words, mut all) = (0, 0, 0);
        for (step, file) in work.steps.iter().filter(|(s, _)| !matches!(s, Step::Move { .. })) {
            let size = fs::metadata(file)?.len();
            all += size;
            let at = match step {
                Step::New { at, .. } | Step::Replace { at, .. } => at,
                Step::Move { .. } => continue,
            };
            if !at.contains('/') {
                notes += usize::from(matches!(step, Step::New { .. }));
                words += size;
            }
        }
        let have = self.index.values().map(|(_, size)| *size).sum::<u64>();
        if self.index.len() + notes > NOTES || have + words > BOOK_BYTES {
            return Err(FfError::invalid(
                "This notebook would have over 20,000 notes or 128 MiB of Markdown.",
            ));
        }
        ff_export::disk::room(&self.folder, all, false)?;
        Ok(work)
    }

    /// Does all steps or none. What is left of a failed one is tried again when the notebook is next opened.
    fn carry_out(&mut self, steps: &[(Step, PathBuf)], old: Private) -> Result<Private> {
        let list: Vec<&Step> = steps.iter().map(|(s, _)| s).collect();
        settings::write(&old.0.join(STEPS), &list)?;
        let mut done = 0;
        let mut result = Ok(());
        for (step, source) in steps {
            done += 1;
            result = self.step(step, source, &old.0);
            if result.is_err() {
                break;
            }
        }
        let Err(e) = result.and_then(|()| Ok(fs::remove_file(old.0.join(STEPS))?)) else {
            return Ok(old);
        };
        let list: Vec<Step> = list.into_iter().take(done).cloned().collect();
        if self.take_back(&list, &old.0).is_err() {
            // Its folder is needed to take the rest back later.
            std::mem::forget(old);
        }
        let _ = self.scan();
        Err(e)
    }

    fn revision_at(&self, at: &str) -> Option<(String, String)> {
        let id = id_at(self, at)?;
        let revision = self.cache.get(&id)?.preview.revision.clone();
        Some((id, revision))
    }

    fn undone(&mut self, back: &Back) -> Result<()> {
        match back {
            Back::Note { id, revision } => {
                self.move_note(id, Some(revision))?;
            }
            Back::File { at, instead, .. } => {
                let path = place_in(&self.folder, at)?;
                let (_, name) = split(at)?;
                let dir = subfolder(&self.folder, DELETED)?;
                place_file(&path, &dir, name, Conflict::Number)?;
                if let Some((from, _)) = instead {
                    let (dir, name) = inside(&self.folder, at, false)?;
                    place_file(&place_in(&self.folder, from)?, &dir, &name, Conflict::Ask)?;
                }
            }
            Back::Words { id, old, deleted, .. } => {
                let (path, identity, now) = self.current(id)?;
                let before = read_note(old)?.1;
                let before = if is_foreign(&before) {
                    NoteFile {
                        text: before.text,
                        ..now.clone()
                    }
                } else {
                    before
                };
                let id = now.id.clone();
                let path = self.commit((&path, &identity), now, &id, &encoded(&before)?)?;
                let saved = self.remember(path)?;
                if *deleted {
                    self.move_note(&id, Some(&saved.revision))?;
                }
            }
        }
        Ok(())
    }

    /// Whether everything that the undo would touch is still as the restore left it.
    fn untouched(&self, left: &[Back]) -> bool {
        let is = |at: &str, sha: &str| {
            let path = place_in(&self.folder, at);
            path.and_then(|p| digest(&p)).is_ok_and(|d| d == sha)
        };
        left.iter().all(|back| match back {
            Back::Note { id, revision } | Back::Words { id, revision, .. } => self
                .current(id)
                .is_ok_and(|(path, _, note)| path.parent() == Some(&self.folder) && note.revision == *revision),
            Back::File { at, digest, instead } => {
                is(at, digest) && instead.as_ref().is_none_or(|(from, sha)| is(from, sha))
            }
        })
    }
}

impl Broker {
    pub(super) fn preview_restore(&self, book: &mut Book, key: &str, handle: &str) -> Result<Reply> {
        if key != preferences::owner(book) {
            return Err(FfError::InputChanged);
        }
        book.restore = None;
        let file = self.file(handle)?;
        file.identity.check(&file.path)?;
        if !detect_format(&file.path).is_ok_and(|f| f == ArchiveFormat::Zip) {
            return Err(FfError::invalid(
                "Choose a ZIP file that was saved with Back up notebook.",
            ));
        }
        let work = Private::new(self.scratch.join(ff_jobs::id()))?;
        let mut plan = unpack(&file.path, work)?;
        file.identity.check(&file.path)?;
        book.scan()?;
        // A damaged list of reminders does not stop the notes. The restore says that it left them out.
        let now = self.all_reminders().unwrap_or_default();
        book.compare(&mut plan.0.items, plan.0.kept.as_ref(), &now)?;
        let (plan, found) = plan;
        let reply = to_json(serde_json::json!({
            "token": plan.token,
            "entries": plan.items.iter().map(|i| &i.entry).collect::<Vec<_>>(),
            "unread": found.0, "missing": found.1, "leftOut": found.2,
        }))?;
        book.restore = Some(plan);
        Ok(reply)
    }

    pub(super) fn restore_backup(&self, book: &mut Book, token: &str, choices: &Choices) -> Result<Reply> {
        let mut plan = book
            .restore
            .take_if(|p| p.token == token)
            .ok_or(FfError::InputChanged)?;
        // Only the last restore can be undone.
        book.restored = None;
        book.end_restore(self.config())?;
        book.scan()?;
        let seen = |items: &[Item]| -> Vec<_> { items.iter().map(|i| (i.entry.state, i.here.clone())).collect() };
        let before = seen(&plan.items);
        let now = self.all_reminders().unwrap_or_default();
        book.compare(&mut plan.items, plan.kept.as_ref(), &now)?;
        let differs = |name: &String| {
            let mut items = plan.items.iter();
            items.any(|i| i.entry.name == *name && i.entry.state == Some(BackupState::Conflict))
        };
        if before != seen(&plan.items) || !choices.keys().all(differs) {
            return Err(FfError::InputChanged);
        }
        let old = Private::new(journal(self.config(), &book.folder))?;
        let old_dir = old.0.clone();
        let Work {
            steps,
            landed,
            back,
            mut count,
            ..
        } = book.prepare(&plan, choices, &old_dir)?;
        let old = book.carry_out(&steps, old)?;
        // The notes are safe from here on. What follows can fail without taking them back.
        let _ = book.scan();
        self.follow(book);
        let reminders = self.restored_reminders(book, &plan, choices, &landed);
        count.reminders = reminders.as_ref().map_or(0, |m| m.count());
        let left = back.into_iter().filter_map(|b| match b {
            Planned::Note(at) => {
                let (id, revision) = book.revision_at(&at)?;
                Some(Back::Note { id, revision })
            }
            Planned::File { at, digest, instead } => Some(Back::File { at, digest, instead }),
            Planned::Words { at, old, deleted } => {
                let (id, revision) = book.revision_at(&at)?;
                Some(Back::Words {
                    id,
                    revision,
                    old: old_dir.join(old),
                    deleted,
                })
            }
        });
        let undo = Undo {
            token: ff_jobs::id(),
            left: left.collect(),
            reminders_failed: reminders.is_err(),
            reminders: reminders.unwrap_or_default(),
            _old: old,
        };
        let reply = to_json(serde_json::json!({
            "token": undo.token, "count": count, "remindersFailed": undo.reminders_failed,
        }))?;
        book.restored = Some(undo);
        Ok(reply)
    }

    fn restored_reminders(
        &self,
        book: &Book,
        plan: &Plan,
        choices: &Choices,
        landed: &HashMap<String, String>,
    ) -> Result<crate::reminders::Merged> {
        let Some(kept) = &plan.kept else {
            return Ok(Default::default());
        };
        let choice = choices.get(REMINDERS).copied().unwrap_or_default();
        if choice == BackupChoice::KeepCurrent {
            return Ok(Default::default());
        }
        let own = |mut r: Reminder| {
            if let Some(name) = r.note.as_ref().and_then(|id| kept.files.get(id)) {
                r.note = Some(id_at(book, landed.get(name)?)?);
            }
            Some(r)
        };
        let incoming = kept.reminders.iter().cloned().filter_map(own).collect();
        self.merge_reminders(incoming, choice == BackupChoice::UseBackup)
    }

    pub(super) fn undo_restore(&self, book: &mut Book, token: &str) -> Result<Reply> {
        let mut undo = book
            .restored
            .take_if(|u| u.token == token)
            .ok_or(FfError::InputChanged)?;
        let result = (|| {
            book.scan()?;
            if !book.untouched(&undo.left) {
                return Err(FfError::invalid("A restored file changed since. Nothing was undone."));
            }
            // Each part that is done is not done again when a later one fails and the person tries once more.
            while let Some(back) = undo.left.last() {
                book.undone(back)?;
                undo.left.pop();
            }
            self.unmerge_reminders(&undo.reminders)
        })();
        if result.is_err() {
            book.restored = Some(undo);
        }
        result?;
        to_json(())
    }
}

/// Unpacks a backup into a private folder. Gives what is in it, with how many files were unread, missing and left out.
fn unpack(zip: &Path, work: Private) -> Result<(Plan, (usize, usize, usize))> {
    let files = work.0.join("files");
    let out = work.0.join("out");
    extract_archive(zip, &files, None, &LIMITS)?;
    fs::create_dir(&out)?;
    let found = look(&files)?;
    if found.items.is_empty() {
        return Err(FfError::invalid("There are no notes in this ZIP file."));
    }
    let plan = Plan {
        token: ff_jobs::id(),
        out,
        items: found.items,
        kept: found.kept,
        _work: work,
    };
    Ok((plan, (found.unread, found.missing, found.left_out)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(folder: &Path) -> Vec<(String, Vec<u8>)> {
        let mut all = vec![];
        for dir in ["", ASSETS, ATTACHMENTS, PROJECTS, DELETED] {
            for item in fs::read_dir(folder.join(dir)).into_iter().flatten().flatten() {
                if item.path().is_file() {
                    let name = format!("{dir}/{}", item.file_name().to_string_lossy());
                    all.push((name, fs::read(item.path()).unwrap()));
                }
            }
        }
        all.sort();
        all
    }
    fn note(id: char, title: &str, text: &str) -> String {
        let id = id.to_string().repeat(32);
        format!("---\nnote: {{\"id\":\"{id}\",\"title\":\"{title}\",\"tags\":[],\"pinned\":false,\"links\":[]}}\n---\n{text}")
    }

    /// A notebook in which a restore does one of everything: a new note, a second one, two that are replaced, one that
    /// comes back from Deleted, one that does so with other words, and a file that takes the place of another.
    fn scene(dir: &Path) -> (Book, Plan, Choices) {
        let folder = dir.join("Notes");
        let files = dir.join("files");
        for made in [
            &folder.join(ATTACHMENTS),
            &folder.join(DELETED),
            &files.join(ATTACHMENTS),
        ] {
            fs::create_dir_all(made).unwrap();
        }
        for (name, now, then) in [
            ("One.md", note('1', "One", "New"), note('1', "One", "Old")),
            ("Two.md", note('2', "Two", "New"), note('2', "Two", "Old")),
            ("Loose.md", "New".into(), "Old".into()),
            ("attachments/a.txt", "New".into(), "Old".into()),
        ] {
            fs::write(folder.join(name), now).unwrap();
            fs::write(files.join(name), then).unwrap();
        }
        for (id, name, now) in [('3', "Three", "Old"), ('4', "Four", "New")] {
            fs::write(folder.join(format!("Deleted/{name}.md")), note(id, name, now)).unwrap();
            fs::write(files.join(format!("{name}.md")), note(id, name, "Old")).unwrap();
        }
        fs::write(files.join("Five.md"), note('5', "Five", "Old")).unwrap();
        let work = Private::new(dir.join("work")).unwrap();
        let out = work.0.join("out");
        fs::create_dir(&out).unwrap();
        let mut plan = Plan {
            token: "token".into(),
            out,
            items: look(&files).unwrap().items,
            kept: None,
            _work: work,
        };
        let mut book = Book::new(fs::canonicalize(&folder).unwrap());
        book.scan().unwrap();
        book.compare(&mut plan.items, None, &[]).unwrap();
        let use_backup = ["Two.md", "Loose.md", "Four.md", "attachments/a.txt"];
        let choices = use_backup.map(|n| (n.to_owned(), BackupChoice::UseBackup)).into();
        (book, plan, choices)
    }

    #[test]
    fn a_restore_that_is_stopped_after_any_step_leaves_the_notebook_as_it_was() {
        for stop in 0.. {
            let tmp = tempfile::tempdir().unwrap();
            let config = tmp.path().join("settings");
            fs::create_dir(&config).unwrap();
            let (mut book, plan, choices) = scene(tmp.path());
            let before = tree(&book.folder);
            let old = journal(&config, &book.folder);
            let kept = Private::new(old.clone()).unwrap();
            let steps = book.prepare(&plan, &choices, &old).unwrap().steps;
            assert_eq!(steps.len(), 9);
            if stop > steps.len() {
                break;
            }
            let list: Vec<&Step> = steps.iter().map(|(s, _)| s).collect();
            settings::write(&old.join(STEPS), &list).unwrap();
            for (step, source) in &steps[..stop] {
                book.step(step, source, &old).unwrap();
            }
            assert_eq!(tree(&book.folder) == before, stop == 0);
            // The program is gone here. The next one opens the same notebook.
            std::mem::forget(kept);
            let mut next = Book::new(book.folder.clone());
            drop(book);
            next.end_restore(&config).unwrap();
            assert_eq!(tree(&next.folder), before, "stopped after {stop}");
            assert!(!old.exists());
            next.end_restore(&config).unwrap();
        }
    }

    #[test]
    fn a_step_that_fails_takes_back_the_ones_before_it() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut book, plan, choices) = scene(tmp.path());
        let before = tree(&book.folder);
        let old = tmp.path().join("old");
        let kept = Private::new(old.clone()).unwrap();
        let mut steps = book.prepare(&plan, &choices, &old).unwrap().steps;
        // The unpacked file of the last step is gone, as after a drive that failed.
        steps.last_mut().unwrap().1 = tmp.path().join("nothing");
        assert!(book.carry_out(&steps, kept).is_err());
        assert_eq!(tree(&book.folder), before);
        assert!(!old.exists());
        // Without the failure the same plan goes through.
        let kept = Private::new(old.clone()).unwrap();
        fs::remove_dir_all(&plan.out).unwrap();
        fs::create_dir(&plan.out).unwrap();
        book.scan().unwrap();
        let steps = book.prepare(&plan, &choices, &old).unwrap().steps;
        let kept = book.carry_out(&steps, kept).unwrap();
        assert!(!kept.0.join(STEPS).exists());
        book.scan().unwrap();
        let words = |at: &str| read_note(&book.folder.join(at)).unwrap().1.text;
        assert_eq!(
            ["One.md", "Two.md", "Three.md", "Four.md", "Five.md"].map(words),
            ["New", "Old", "Old", "Old", "Old"]
        );
        assert_eq!(words("One (backup).md"), "Old");
        assert_eq!(words("Loose.md"), "Old");
        assert_eq!(book.unread, 0);
    }

    #[test]
    fn a_file_that_somebody_changed_after_a_stop_is_never_taken_back() {
        let tmp = tempfile::tempdir().unwrap();
        let config = tmp.path().join("settings");
        fs::create_dir(&config).unwrap();
        let (mut book, plan, choices) = scene(tmp.path());
        let old = journal(&config, &book.folder);
        std::mem::forget(Private::new(old.clone()).unwrap());
        let steps = book.prepare(&plan, &choices, &old).unwrap().steps;
        let list: Vec<&Step> = steps.iter().map(|(s, _)| s).collect();
        settings::write(&old.join(STEPS), &list).unwrap();
        for (step, source) in &steps {
            book.step(step, source, &old).unwrap();
        }
        fs::write(book.folder.join("Two.md"), "Mine").unwrap();
        fs::write(book.folder.join("Five.md"), "Mine too").unwrap();
        book.end_restore(&config).unwrap();
        assert_eq!(fs::read(book.folder.join("Two.md")).unwrap(), b"Mine");
        assert_eq!(fs::read(book.folder.join("Five.md")).unwrap(), b"Mine too");
        assert_eq!(fs::read(book.folder.join("Loose.md")).unwrap(), b"New");
    }
}
