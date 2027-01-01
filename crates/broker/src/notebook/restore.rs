//! Puts a backup back into the notebook. The ZIP can come from anybody: it is unpacked into a private folder, every file
//! is looked at there, and a person sees the result before the notebook changes. What the restore will do is written
//! down first. One that is stopped before all files are in their places is taken back when the notebook is next opened.
//! One that is stopped later only has reminders left to add, and is finished then.
use super::*;
use crate::reminders::Merged;
use attachments::{ATTACHMENT, ATTACHMENTS};
use backup::{is_project, Kept, CONTENTS, FORMAT, PROJECT, PROJECTS, REMINDERS};
use ff_core::{BackupChoice, BackupContents, BackupEntry, BackupKind, BackupState, Reminder};
use ff_export::archive::{detect_format, extract_archive, ArchiveFormat, ExtractOptions};
use std::collections::HashSet;

const ASSETS: &str = "assets";
const DELETED: &str = "Deleted";
/// The steps of a restore that has not ended. Without this file the folder beside it only serves the undo.
const STEPS: &str = "steps.json";
/// Lists are never longer than this. Tests reach the limit with a shorter one.
const LIST: u64 = if cfg!(test) { 1 << 20 } else { 32 << 20 };
/// A folder of a restore that was given up. It stays in the settings, because it can hold the only copy of some words.
const KEPT: &str = "kept-note-restore-";
/// A folder in the notebook where files wait until each gets its name. The rest of the name is random.
const STAGE: &str = ".note-restore-";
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

/// Has the names in a folder written to the drive. Some file systems can't be asked for that, and say so.
pub(super) fn sync(_dir: &Path) -> Result<()> {
    #[cfg(unix)]
    if let Err(e) = File::open(_dir)?.sync_all() {
        if !matches!(
            e.raw_os_error(),
            Some(libc::EINVAL | libc::ENOTSUP | libc::ENOSYS | libc::EBADF)
        ) {
            return Err(e.into());
        }
    }
    Ok(())
}

/// Whether a backup with these files, and a list of this length, can be restored again.
pub(super) fn fits(entries: &[BackupEntry], list: u64) -> Result<()> {
    let most = |e: &BackupEntry| match e.kind {
        BackupKind::Reminders => LIST,
        _ => LIMITS.max_entry_bytes,
    };
    let total = entries.iter().fold(list, |all, e| all.saturating_add(e.bytes));
    // The list itself and the reminders are files too.
    if entries.len() + 2 > LIMITS.max_entries
        || list > LIST
        || total > LIMITS.max_total_bytes
        || entries.iter().any(|e| e.bytes > most(e))
    {
        return Err(FfError::invalid(
            "This backup would be too large to restore. Keep it within 1 GiB: add fewer projects, or back up one folder of notes at a time.",
        ));
    }
    Ok(())
}

/// What a restore that was stopped left for a person to know.
#[derive(Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Unfinished {
    state: Option<State>,
    /// Files that wait or stay, or reminders that stay.
    count: usize,
    /// Earlier words of a note are only in the folder that was kept in the settings.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    words: bool,
    /// What is still to be taken back, when that could not be written down.
    #[serde(skip)]
    rest: Option<Files>,
    /// The reminders were added, but that could not be written down. Gives how many stayed. They are not added again.
    #[serde(skip)]
    added: Option<usize>,
}
#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
enum State {
    /// Files could not be put back yet.
    Waiting,
    /// What the restore did can't be read.
    Unreadable,
    /// All was taken back, except files that are not as the restore left them.
    Ended,
    /// The reminders could not be added yet.
    RemindersWaiting,
    /// The reminders were added now.
    Finished,
    /// An undo was stopped, so some of the restore is still there.
    UndoStopped,
}
impl Unfinished {
    pub(super) fn nothing(&self) -> bool {
        self.state.is_none()
    }
    /// Whether another try can help.
    pub(super) fn waits(&self) -> bool {
        matches!(
            self.state,
            Some(State::Waiting | State::Unreadable | State::RemindersWaiting)
        )
    }
    fn set(&mut self, state: State, count: usize) {
        (self.state, self.count, self.words) = (Some(state), count, false);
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

/// What is written down of a restore that is under way.
#[derive(Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "camelCase")]
enum Journal {
    Files(Files),
    /// Every file is in its place. Only the reminders are left.
    Reminders {
        changes: Merged,
    },
    /// The reminders were added too. Only this folder is left to be removed.
    RemindersDone {},
    /// The restore had ended, and its undo has begun.
    Undo {},
}
#[derive(Clone, Serialize, Deserialize)]
struct Files {
    /// The folder where the new files wait, each under the number of its step.
    stage: String,
    steps: Vec<Step>,
    /// The numbers of the steps that were taken back, or stay for good. They are never touched again. They are still
    /// listed, because one step can only be understood with the others at its place.
    #[serde(default)]
    done: HashSet<usize>,
    /// How many files stay because they are not as the restore left them.
    #[serde(default)]
    left: usize,
    /// The words of a note from before are nowhere else that a person could find.
    #[serde(default)]
    words: bool,
}
impl Files {
    fn new(stage: String, steps: Vec<Step>) -> Self {
        Self {
            stage,
            steps,
            done: HashSet::new(),
            left: 0,
            words: false,
        }
    }
    /// Whether a later step at the same place has to be taken back before this one.
    fn held(&self, i: usize) -> bool {
        let Step::Move { from, to, .. } = &self.steps[i] else {
            return false;
        };
        let mut later = self.steps.iter().enumerate().skip(i + 1);
        later.any(|(n, s)| {
            let same = match s {
                Step::New { at, .. } => at == from,
                Step::Replace { at, .. } => at == to,
                Step::Move { .. } => false,
            };
            same && !self.done.contains(&n)
        })
    }
    /// Whether a note without an id of its own was replaced here, and has gone since. The history of its words is kept
    /// under an id that no note has then.
    fn lost(&self, i: usize, book: &Book) -> bool {
        let Step::Replace { at, made: Some(_), .. } = &self.steps[i] else {
            return false;
        };
        let moved = |s: &Step| matches!(s, Step::Move { to, .. } if to == at);
        !self.steps.iter().any(moved) && book.find(at).is_ok_and(|p| p.is_none())
    }
}

/// One change of the notebook. Each says enough to take it back and to know that nobody changed the file since. `own`
/// is the file that the restore made. Another program can bring one with the same name and the same bytes.
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "camelCase", deny_unknown_fields)]
enum Step {
    New {
        at: String,
        digest: String,
        own: Option<Identity>,
    },
    Move {
        from: String,
        to: String,
        digest: String,
        own: Identity,
    },
    /// The words of a note from before are in the file `old`. A note without an id of its own gets `made`, and was
    /// known as `was` until then.
    Replace {
        at: String,
        old: String,
        before: String,
        digest: String,
        own: Option<Identity>,
        made: Option<String>,
        was: String,
    },
}

pub(super) struct Undo {
    token: String,
    /// Holds the words from before.
    old: Private,
    /// Something may have been undone already.
    begun: bool,
    left: Vec<Back>,
    reminders: Merged,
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
    /// The second half of that: the restored file has gone, and the one from before is still to come back.
    Return { at: String, from: String, digest: String },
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
/// The same file with the same time of its last change. The number of a drive can differ after a start of the computer.
fn same_file(a: &Identity, b: &Identity) -> bool {
    let number = |i: &Identity| i.file_key().map(|(_, file)| file);
    a.looks_like(b) && number(a) == number(b)
}
/// Whether this is the very file that a restore made, with the bytes it had then.
fn is_own(path: &Path, own: Option<&Identity>, sha: &str) -> Result<bool> {
    let Some(own) = own else { return Ok(false) };
    Ok(path.symlink_metadata()?.is_file() && same_file(&Identity::of(path)?, own) && digest(path)? == sha)
}
/// Whether two names are the same file. A drive that can't rename without replacing gives a file its new name first and
/// takes the one from before away after that, and a stop can fall in between.
fn one_file(a: &Path, b: &Path) -> Result<bool> {
    if !there(a)? || !a.symlink_metadata()?.is_file() || !b.symlink_metadata()?.is_file() {
        return Ok(false);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if b.symlink_metadata()?.nlink() < 2 {
            return Ok(false);
        }
    }
    let (a, b) = (Identity::of(a)?, Identity::of(b)?);
    Ok(a.file_key().is_some() && a.file_key() == b.file_key() && a.looks_like(&b))
}
/// Whether something has this name.
fn there(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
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
    config.join(format!("{JOURNAL}{:016x}", stamp(folder)))
}
const JOURNAL: &str = "note-restore-";
/// Whether a restore of any notebook was stopped.
pub(super) fn stopped(config: &Path) -> bool {
    let all = fs::read_dir(config).into_iter().flatten().flatten();
    all.filter(|e| e.file_name().to_string_lossy().starts_with(JOURNAL))
        .any(|e| e.path().join(STEPS).exists())
}
fn write_down(old: &Path, journal: &Journal) -> Result<()> {
    put_down(old, journal)?;
    sync(old)
}
/// Steps that are too long to be read again are refused here. The numbers of those that are done come on top later.
fn put_down(old: &Path, journal: &Journal) -> Result<()> {
    let most = match journal {
        Journal::Files(files) if !files.done.is_empty() => 2 * LIST,
        _ => LIST,
    };
    let bytes = serde_json::to_vec(journal).map_err(|_| FfError::invalid("settings"))?;
    if bytes.len() as u64 > most {
        return Err(FfError::invalid(
            "This backup changes too much at once. Nothing was restored. Keep more of what is here, or restore a smaller backup.",
        ));
    }
    settings::write_with(&old.join(STEPS), |f| Ok(f.write_all(&bytes)?))
}
/// Takes a restore out of the way and deletes nothing of it.
fn set_aside(old: &Path) -> Result<()> {
    let config = old.parent().ok_or(FfError::InputChanged)?;
    fs::rename(old, config.join(format!("{KEPT}{}", ff_jobs::id())))?;
    let _ = sync(config);
    Ok(())
}
/// From here on nothing is taken back or finished any more.
fn forget_steps(old: &Path) -> Result<()> {
    fs::remove_file(old.join(STEPS))?;
    // The name is gone. A drive that can't be asked to remember that must not undo the restore.
    let _ = sync(old);
    Ok(())
}
/// The reminders were added. When the steps can't be removed, they say so, or a reminder that a person deletes later
/// would come back at the next start.
fn end_steps(old: &Path) -> Result<()> {
    forget_steps(old).or_else(|_| write_down(old, &Journal::RemindersDone {}))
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
            // A folder, a link or a note that nobody can read may have the name. It stays, and the file of the backup
            // gets another name, because there is nothing to compare or to replace.
            let beside = place_in(&self.folder, at)
                .and_then(|path| digest(&path))
                .ok()
                .map(|digest| Here { at: at.clone(), digest });
            let own = item.note.as_ref().filter(|n| !is_foreign(n));
            item.double = own.is_some_and(|n| !ids.insert(n.id.clone()));
            item.here = match own {
                _ if beside.as_ref().is_some_and(|h| h.digest == item.entry.digest) => beside,
                None => beside.filter(|h| item.note.is_none() || id_at(self, &h.at).is_some()),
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

    /// Writes down what is going to happen, and puts every new file into the notebook under a name that nobody sees.
    /// After that each step only gives a file its name.
    fn begin(&self, files: &mut Files, sources: &[(Step, PathBuf)], old: &Path) -> Result<()> {
        // The folder is known before it is there, so that a stop in between leaves nothing behind.
        write_down(old, &Journal::Files(Files::new(files.stage.clone(), vec![])))?;
        let dir = self.folder.join(&files.stage);
        fs::create_dir(&dir)?;
        for (i, (step, (_, source))) in files.steps.iter_mut().zip(sources).enumerate() {
            let (sha, own) = match step {
                Step::New { digest, own, .. } | Step::Replace { digest, own, .. } => (digest, own),
                Step::Move { .. } => continue,
            };
            let path = dir.join(i.to_string());
            let made = stage(&path, &fs::read(source)?, None)?;
            if digest(&path)? != *sha {
                return Err(FfError::InputChanged);
            }
            *own = Some(made);
        }
        sync(&dir)?;
        sync(&self.folder)?;
        write_down(old, &Journal::Files(files.clone()))
    }

    /// Does one step. Nothing is written over a file that is not the one that was reviewed.
    fn step(&mut self, i: usize, files: &Files, old: &Path) -> Result<()> {
        let waiting = self.folder.join(&files.stage).join(i.to_string());
        match &files.steps[i] {
            Step::New { at, own, .. } => {
                let (dir, name) = inside(&self.folder, at, true)?;
                own.as_ref().ok_or(FfError::InputChanged)?.check(&waiting)?;
                place_file(&waiting, &dir, &name, Conflict::Ask)?;
            }
            Step::Move {
                from, to, digest: sha, ..
            } => {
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
                own,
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
                let own = own.as_ref().ok_or(FfError::InputChanged)?;
                let (_, bytes) = read_bytes(&waiting, HEADER + BODY)?;
                self.commit((&path, &identity), note, &id, &bytes, Some((&waiting, own)))?;
            }
        }
        Ok(())
    }

    /// A place in the notebook, when something is there.
    fn find(&self, at: &str) -> Result<Option<PathBuf>> {
        let (dir, name) = split(at)?;
        let dir = dir.map_or(self.folder.clone(), |d| self.folder.join(d));
        if !there(&dir)? {
            return Ok(None);
        }
        check_folder(&dir)?;
        let path = dir.join(name);
        Ok(there(&path)?.then_some(path))
    }

    /// Whether a file still has both names of its move. The step after it at that place was never reached then, or was
    /// taken back already.
    fn half_moved(&self, files: &Files, here: impl Fn(&str, &str) -> bool) -> Result<bool> {
        let mut moves = files.steps.iter().filter_map(|s| match s {
            Step::Move { from, to, .. } if here(from, to) => Some((from, to)),
            _ => None,
        });
        let Some((from, to)) = moves.next() else {
            return Ok(false);
        };
        match (self.find(from)?, self.find(to)?) {
            (Some(from), Some(to)) => one_file(&from, &to),
            _ => Ok(false),
        }
    }

    /// Takes one step back, also one that was never reached or was taken back before. Gives whether that is done. A
    /// file that is not as the restore left it stays, and is not.
    fn take_step(&mut self, i: usize, files: &Files, old: &Path) -> Result<bool> {
        match &files.steps[i] {
            Step::New { at, digest: sha, own } => {
                let Some(path) = self.find(at)? else { return Ok(true) };
                let stage = self.folder.join(&files.stage);
                let waiting = stage.join(i.to_string());
                if check_folder(&stage).is_ok() && one_file(&waiting, &path)? {
                    fs::remove_file(&waiting)?;
                    sync(&stage)?;
                }
                if self.half_moved(files, |from, _| from == at)? {
                    return Ok(true);
                }
                if !is_own(&path, own.as_ref(), sha)? {
                    // The file whose place it was going to take can still be there, or be back.
                    let first = files.steps.iter().find_map(|s| match s {
                        Step::Move { from, digest, .. } if from == at => Some(digest),
                        _ => None,
                    });
                    return Ok(match first {
                        Some(first) => path.symlink_metadata()?.is_file() && digest(&path)? == *first,
                        None => false,
                    });
                }
                fs::remove_file(&path)?;
                sync(path.parent().unwrap_or(&self.folder))?;
            }
            Step::Move {
                from,
                to,
                digest: sha,
                own,
            } => {
                let Some(path) = self.find(to)? else { return Ok(true) };
                if let Some(first) = self.find(from)? {
                    if one_file(&first, &path)? {
                        fs::remove_file(&path)?;
                        sync(path.parent().unwrap_or(&self.folder))?;
                        return Ok(true);
                    }
                }
                // Taking back a note that was replaced after it was moved gives it a new file. That step has spoken for
                // the place already when the words are others.
                let replaced = files
                    .steps
                    .iter()
                    .any(|s| matches!(s, Step::Replace { at, .. } if at == to));
                let same = path.symlink_metadata()?.is_file() && digest(&path)? == *sha;
                if !same {
                    return Ok(replaced);
                }
                if self.find(from)?.is_some() || !(replaced || same_file(&Identity::of(&path)?, own)) {
                    return Ok(false);
                }
                let (dir, name) = inside(&self.folder, from, true)?;
                place_file(&path, &dir, &name, Conflict::Ask)?;
            }
            Step::Replace {
                at,
                old: words,
                before,
                digest: sha,
                own,
                made,
                was,
            } => {
                let Some(path) = self.find(at)? else { return Ok(true) };
                if self.half_moved(files, |_, to| to == at)? {
                    return Ok(true);
                }
                if !path.symlink_metadata()?.is_file() {
                    return Ok(false);
                }
                let now = Identity::of(&path)?;
                if !is_own(&path, own.as_ref(), sha)? {
                    let done = digest(&path)? == *before;
                    if let Some(made) = made.as_ref().filter(|_| done) {
                        self.give_back(made);
                    }
                    return Ok(done);
                }
                let words = old.join(words);
                if digest(&words)? != *before {
                    return Err(FfError::damaged("The earlier words of a note"));
                }
                let (_, bytes) = read_bytes(&words, HEADER + BODY)?;
                let dir = subfolder(&self.folder, &files.stage)?;
                let waiting = dir.join(format!("back-{i}"));
                if there(&waiting)? {
                    fs::remove_file(&waiting)?;
                }
                let staged = stage(&waiting, &bytes, None)?;
                let place = match made {
                    Some(made) => Some((made, self.returned(&path, &staged, &bytes, was, made)?)),
                    None => None,
                };
                let (dir, name) = inside(&self.folder, at, false)?;
                settle((&waiting, &staged), &dir, &name, Some(&now))?;
                if let Some((made, id)) = place {
                    self.give_back(made);
                    self.moved.retain(|(_, to)| to != made);
                    self.known.retain(|_, to| to != made);
                    self.known.remove(&id);
                    for from in [was, made].into_iter().filter(|from| **from != id) {
                        self.known.insert(from.clone(), id.clone());
                        self.moved.push((from.clone(), id.clone()));
                    }
                }
            }
        }
        Ok(true)
    }

    /// A note without an id of its own goes by its place on the disk, and its words from before come back in another
    /// place. Writes down where, before that happens, so that its reminders find it.
    fn returned(&mut self, path: &Path, staged: &Identity, bytes: &[u8], was: &str, made: &str) -> Result<String> {
        let text = std::str::from_utf8(bytes).map_err(|_| FfError::invalid("Save notes as UTF-8 Markdown."))?;
        let note = parse(path, staged, text)?;
        let id = if is_foreign(&note) {
            note.id
        } else {
            // It shares the id in its file with another note.
            second(&note.id, path, staged)
        };
        for from in [was, made].into_iter().filter(|from| *from != id) {
            self.moves.note(&self.folder, from, &id)?;
        }
        Ok(id)
    }

    /// Takes the steps of a restore back, the last one first. One that fails does not keep the others from it, except
    /// those that need it. Marks what is done, and gives how many failed.
    fn take_back(&mut self, files: &mut Files, old: &Path) -> usize {
        let mut failed = 0;
        for i in (0..files.steps.len()).rev() {
            if files.done.contains(&i) || files.held(i) {
                continue;
            }
            let lost = files.lost(i, self);
            match self.take_step(i, files, old) {
                Ok(done) => {
                    files.left += usize::from(!done);
                    files.words |= lost || (!done && matches!(files.steps[i], Step::Replace { made: Some(_), .. }));
                    files.done.insert(i);
                }
                Err(_) => failed += 1,
            }
        }
        if failed == 0 && self.clean(&files.stage).is_err() {
            failed = 1;
        }
        failed
    }

    /// Takes back what can be taken back now. What is left is written down, so that nothing is done twice: a person
    /// can have worked on in between. Gives whether all of it has ended.
    fn go_back(&mut self, mut files: Files, old: &Path) -> bool {
        let failed = self.take_back(&mut files, old);
        let ended = failed == 0
            && if files.words {
                set_aside(old).is_ok()
            } else {
                forget_steps(old).is_ok() || !old.join(STEPS).exists()
            };
        if ended {
            self.unfinished.set(State::Ended, files.left);
            self.unfinished.words = files.words;
            return true;
        }
        self.unfinished.set(State::Waiting, failed);
        let rest = Journal::Files(files);
        if write_down(old, &rest).is_err() {
            if let Journal::Files(files) = rest {
                self.unfinished.rest = Some(files);
            }
        }
        false
    }

    /// Lets the notebook stay as it is when a restore can't be taken back. Everything that was kept for it stays.
    pub(super) fn leave_restore(&mut self, config: &Path) -> Result<()> {
        if !self.unfinished.waits() {
            return Ok(());
        }
        let dir = journal(config, &self.folder);
        if there(&dir)? {
            let steps = settings::read_up_to(&dir.join(STEPS), 2 * LIST);
            set_aside(&dir)?;
            if let Some(Journal::Files(files)) = steps {
                let _ = self.clean(&files.stage);
            }
        }
        self.unfinished = Default::default();
        Ok(())
    }

    /// Removes the files that never got a name, and their folder when nothing else is in it.
    fn clean(&self, stage: &str) -> Result<()> {
        let dir = self.folder.join(stage);
        if !stage.strip_prefix(STAGE).is_some_and(is_id) || !there(&dir)? {
            return Ok(());
        }
        check_folder(&dir)?;
        for item in fs::read_dir(&dir)? {
            let item = item?;
            let name = item.file_name().to_string_lossy().into_owned();
            let number = name.strip_prefix("back-").unwrap_or(&name);
            if number.parse::<usize>().is_ok() && item.file_type()?.is_file() {
                fs::remove_file(item.path())?;
            }
        }
        let _ = fs::remove_dir(dir);
        Ok(())
    }

    /// Ends a restore that can't go on. What could not be taken back is tried again with the next list of notes.
    fn abandon(&mut self, files: &Files, old: Private, e: FfError) -> FfError {
        if !self.go_back(files.clone(), &old.0) {
            // Its folder is needed to take the rest back later.
            std::mem::forget(old);
        } else if self.unfinished.count == 0 && !self.unfinished.words {
            // The person hears of the failure itself, and nothing is left of it.
            self.unfinished = Default::default();
        }
        let _ = self.scan();
        e
    }

    /// Takes back a restore that a sudden stop left half done. Gives the reminders of one that only misses those. The
    /// words from an undo that was never used go.
    pub(super) fn end_restore(&mut self, config: &Path) -> Result<Option<Merged>> {
        let dir = journal(config, &self.folder);
        if !dir.exists() || self.restored.is_some() {
            if self.unfinished.waits() {
                self.unfinished = Default::default();
            }
            return Ok(None);
        }
        let waits = || {
            FfError::invalid("An earlier restore was stopped and could not be taken back yet. Check that the notebook folder can be changed, then try again.")
        };
        if dir.join(STEPS).exists() {
            if check_folder(&self.folder).is_err() {
                self.unfinished.set(State::Waiting, 0);
                return Err(waits());
            }
            let rest = self.unfinished.rest.take().map(Journal::Files);
            match rest.or_else(|| settings::read_up_to(&dir.join(STEPS), 2 * LIST)) {
                Some(Journal::Files(files)) => {
                    if !self.go_back(files, &dir) {
                        return Err(waits());
                    }
                }
                Some(Journal::Undo {}) => self.unfinished.set(State::UndoStopped, 0),
                Some(Journal::Reminders { changes }) => return Ok(Some(changes)),
                Some(Journal::RemindersDone {}) => {
                    if self.unfinished.waits() {
                        let left = self.unfinished.added.take().unwrap_or(0);
                        self.unfinished.set(State::Finished, left);
                    }
                    let _ = fs::remove_dir_all(dir);
                    return Ok(None);
                }
                None => {
                    self.unfinished.set(State::Unreadable, 0);
                    return Err(FfError::invalid(
                        "An earlier restore could not be checked. Keep a copy of your notes before you go on.",
                    ));
                }
            }
        }
        if there(&dir)? {
            fs::remove_dir_all(dir)?;
        }
        Ok(None)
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
    fn create(&mut self, at: &str, digest: &str, file: PathBuf) {
        let step = Step::New {
            at: at.to_owned(),
            digest: digest.to_owned(),
            own: None,
        };
        self.steps.push((step, file));
    }
    fn shift(&mut self, here: &Here, to: &str) -> Result<()> {
        let step = Step::Move {
            from: here.at.clone(),
            to: to.to_owned(),
            digest: here.digest.clone(),
            own: Identity::of(&place_in(&self.book.folder, &here.at)?)?,
        };
        self.steps.push((step, PathBuf::new()));
        Ok(())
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
            self.shift(here, &to)?;
            self.create(&here.at, &entry.digest, item.file.clone());
            self.back.push(Planned::File {
                at: here.at.clone(),
                digest: entry.digest.clone(),
                instead: Some((to, here.digest.clone())),
            });
            return Ok(());
        }
        let mut at = self.book.free(&mut self.taken, &entry.name)?;
        if entry.kind == BackupKind::Picture && (conflict || at != entry.name) {
            // Notes only show pictures that have an id for a name.
            let ext = entry.name.rsplit('.').next().unwrap_or("png");
            at = format!("{ASSETS}/{}.{ext}", ff_jobs::id());
        }
        self.count.both += usize::from(conflict);
        self.create(&at, &entry.digest, item.file.clone());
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
            self.shift(here, &to)?;
            self.back.push(Planned::Note(to.clone()));
            self.landed.insert(name.clone(), to);
            self.count.notes += 1;
        } else if choice == BackupChoice::UseBackup {
            let at = if deleted {
                let to = self.book.free(&mut self.taken, file_name)?;
                self.shift(here, &to)?;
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
        self.create(&at, &sha, file);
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
            let id = made.clone().unwrap_or_else(|| id.clone());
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
            own: None,
            made,
            was: id,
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

    /// Does all steps or none. They can still be taken back until `keep_restore`.
    fn carry_out(&mut self, steps: &[(Step, PathBuf)], old: Private) -> Result<(Private, Files)> {
        let mut files = Files::new(
            format!("{STAGE}{}", ff_jobs::id()),
            steps.iter().map(|(s, _)| s.clone()).collect(),
        );
        let mut result = self.begin(&mut files, steps, &old.0);
        for i in 0..files.steps.len() {
            result = result.and_then(|()| self.step(i, &files, &old.0));
        }
        match result.and_then(|()| sync(&self.folder)) {
            Ok(()) => Ok((old, files)),
            Err(e) => Err(self.abandon(&files, old, e)),
        }
    }

    /// The files stay from here on. When reminders are to follow, they are written down in the same moment.
    fn keep_restore(&mut self, (old, files): (Private, Files), changes: &Merged) -> Result<Private> {
        // Goes first: once the steps are written over, nobody knows the name of this folder any more.
        let _ = self.clean(&files.stage);
        let result = if changes.count() == 0 {
            forget_steps(&old.0)
        } else {
            let journal = Journal::Reminders {
                changes: changes.clone(),
            };
            let written = put_down(&old.0, &journal);
            let _ = sync(&old.0);
            written
        };
        if let Err(e) = result {
            return Err(self.abandon(&files, old, e));
        }
        Ok(old)
    }

    fn revision_at(&self, at: &str) -> Option<(String, String)> {
        let id = id_at(self, at)?;
        let revision = self.cache.get(&id)?.preview.revision.clone();
        Some((id, revision))
    }

    /// Undoes one part. When only its first half succeeds, `back` becomes the other half.
    fn undone(&mut self, back: &mut Back) -> Result<()> {
        match back {
            Back::Note { id, revision } => {
                self.move_note(id, Some(revision))?;
            }
            Back::File { at, instead, .. } => {
                let path = place_in(&self.folder, at)?;
                let (_, name) = split(at)?;
                let dir = subfolder(&self.folder, DELETED)?;
                place_file(&path, &dir, name, Conflict::Number)?;
                if let Some((from, digest)) = instead.take() {
                    *back = Back::Return {
                        at: at.clone(),
                        from,
                        digest,
                    };
                    self.undone(back)?;
                }
            }
            Back::Return { at, from, digest: sha } => {
                let (dir, name) = inside(&self.folder, at, false)?;
                let path = place_in(&self.folder, from)?;
                if digest(&path)? != *sha {
                    return Err(FfError::InputChanged);
                }
                place_file(&path, &dir, &name, Conflict::Ask)?;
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
                let path = self.commit((&path, &identity), now, &id, &encoded(&before)?, None)?;
                let NoteFile { id, revision, .. } = self.remember(path)?;
                if *deleted {
                    *back = Back::Note { id, revision };
                    self.undone(back)?;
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
            Back::Return { at, from, digest } => is(from, digest) && self.find(at).is_ok_and(|p| p.is_none()),
        })
    }
}

impl Undo {
    /// Writes down that the undo begins, so that the next start can say that a stop left it half done.
    fn begin(&mut self) -> Result<()> {
        if !self.begun {
            if let Err(e) = write_down(&self.old.0, &Journal::Undo {}) {
                let _ = forget_steps(&self.old.0);
                return Err(e);
            }
            self.begun = true;
        }
        Ok(())
    }
}

impl Broker {
    /// Ends a restore that was stopped: takes it back, or adds the reminders when only those are missing.
    pub(super) fn end_restore(&self, book: &mut Book) -> Result<()> {
        let Some(changes) = book.end_restore(self.config())? else {
            return Ok(());
        };
        // The changes know the notes by the ids that they have since the restore.
        self.follow(book);
        let dir = journal(self.config(), &book.folder);
        let added = match book.unfinished.added {
            Some(left) => Ok(left),
            None => self.change_reminders(&changes, false),
        };
        book.unfinished.added = added.as_ref().ok().copied();
        match added.and_then(|left| end_steps(&dir).map(|()| left)) {
            Ok(left) => {
                book.unfinished.added = None;
                book.unfinished.set(State::Finished, left);
                let _ = fs::remove_dir_all(dir);
                Ok(())
            }
            Err(e) => {
                book.unfinished.set(State::RemindersWaiting, 0);
                Err(e)
            }
        }
    }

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
        self.end_restore(book)?;
        book.unfinished = Default::default();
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
        sync(self.config())?;
        let old_dir = old.0.clone();
        let Work {
            steps,
            landed,
            back,
            mut count,
            ..
        } = book.prepare(&plan, choices, &old_dir)?;
        let done = book.carry_out(&steps, old)?;
        let _ = book.scan();
        let planned = self.restored_reminders(book, &plan, choices, &landed);
        let (mut failed, mut changes) = (planned.is_err(), planned.unwrap_or_default());
        let old = book.keep_restore(done, &changes)?;
        // Links in other notes change only now. A restore that is taken back would not know those files again.
        self.follow(book);
        // The notes are safe from here on. The reminders can fail without taking them back.
        match self.change_reminders(&changes, false) {
            Ok(left) => {
                count.reminders = changes.count() - left;
                if old_dir.join(STEPS).exists() && end_steps(&old_dir).is_err() {
                    book.unfinished.added = Some(left);
                }
            }
            Err(_) => {
                (failed, changes) = (true, Merged::default());
                if old_dir.join(STEPS).exists() {
                    let _ = forget_steps(&old_dir);
                }
            }
        }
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
            reminders: changes,
            begun: false,
            old,
        };
        let reply = to_json(serde_json::json!({
            "token": undo.token, "count": count, "remindersFailed": failed,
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
    ) -> Result<Merged> {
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
        self.plan_reminders(&book.known, incoming, choice == BackupChoice::UseBackup)
    }

    pub(super) fn undo_restore(&self, book: &mut Book, token: &str) -> Result<Reply> {
        let mut undo = book
            .restored
            .take_if(|u| u.token == token)
            .ok_or(FfError::InputChanged)?;
        let result = (|| {
            // Left behind when it could not be removed, it would bring the reminders back at the next start.
            if !undo.begun && undo.old.0.join(STEPS).exists() {
                end_steps(&undo.old.0)?;
            }
            book.scan()?;
            if !book.untouched(&undo.left) {
                return Err(FfError::invalid("A restored file changed since. Nothing was undone."));
            }
            undo.begin()?;
            // Each part that is done is not done again when a later one fails and the person tries once more.
            while let Some(back) = undo.left.last_mut() {
                book.undone(back)?;
                undo.left.pop();
            }
            let left = self.change_reminders(&undo.reminders, true)?;
            let _ = forget_steps(&undo.old.0);
            Ok(left)
        })();
        if result.is_err() {
            book.restored = Some(undo);
        }
        to_json(serde_json::json!({ "remindersLeft": result? }))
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
mod tests;
