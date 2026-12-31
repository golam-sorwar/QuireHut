//! A foreign note gets an id of its own with its first save, and its reminders have to follow. The note and the
//! reminders are two files, so the step is written down before the first one changes. After a stop in between it is
//! finished when the notebook is next opened.
use super::*;
use std::collections::HashSet;
use std::io::Write;

/// One step on each line. A step is only added at the end, so a thousand of them cost no more than one does each.
const FILE: &str = "note-ids.jsonl";
const MAX: u64 = 32 << 20;
#[derive(Serialize, Deserialize)]
struct Step {
    folder: PathBuf,
    from: String,
    to: String,
}
#[derive(Default)]
pub(super) struct Moves {
    /// Where the steps are written down, and the reminders. Nothing for a notebook without an app around it.
    config: Option<PathBuf>,
    /// The notes that have a reminder, read once for each request that needs them.
    reminded: Option<HashSet<String>>,
    /// The new ids of the steps on the disk that can go as soon as the reminders are right.
    noted: Vec<String>,
    /// Steps from before were looked at.
    resumed: bool,
}
impl Moves {
    fn steps(&self) -> Vec<Step> {
        let Some(file) = self.config.as_ref().map(|c| c.join(FILE)) else {
            return vec![];
        };
        if fs::metadata(&file).map_or(true, |m| m.len() > MAX) {
            return vec![];
        }
        // A line that a stop cut off, or that something else damaged, is no step.
        let lines = fs::read(file).unwrap_or_default();
        lines
            .split(|b| *b == b'\n')
            .filter_map(|line| serde_json::from_slice(line).ok())
            .collect()
    }

    /// Comes before the save. Saving the words counts more than this note, so a failure here does not stop it.
    pub(super) fn announce(&mut self, folder: &Path, from: &str, to: &str) {
        let Some(config) = &self.config else { return };
        let reminded = self
            .reminded
            .get_or_insert_with(|| crate::reminders::reminded(config).unwrap_or_default());
        if !reminded.contains(from) {
            return;
        }
        let step = Step {
            folder: folder.to_owned(),
            from: from.to_owned(),
            to: to.to_owned(),
        };
        if add(&config.join(FILE), &step).is_ok() {
            self.noted.push(to.to_owned());
        }
    }

    /// Writes a step down in any case and has it on the drive, for one that nothing else remembers.
    pub(super) fn note(&mut self, folder: &Path, from: &str, to: &str) -> Result<()> {
        let Some(config) = &self.config else { return Ok(()) };
        let step = Step {
            folder: folder.to_owned(),
            from: from.to_owned(),
            to: to.to_owned(),
        };
        add(&config.join(FILE), &step)?;
        self.noted.push(to.to_owned());
        restore::sync(config)
    }

    fn clear(&mut self) {
        let Some(config) = &self.config else { return };
        let mut steps = self.steps();
        steps.retain(|s| !self.noted.contains(&s.to));
        let file = config.join(FILE);
        let done = if steps.is_empty() {
            fs::remove_file(&file).is_ok()
        } else {
            settings::write_with(&file, |f| steps.iter().try_for_each(|s| line(f, s))).is_ok()
        };
        if done || !file.exists() {
            self.noted.clear();
        }
    }
}

/// The line begins with its own end, so that it stands alone also after one that was cut off.
fn line(file: &mut fs::File, step: &Step) -> Result<()> {
    let mut line = b"\n".to_vec();
    line.extend(serde_json::to_vec(step).map_err(|_| FfError::invalid("settings"))?);
    file.write_all(&line)?;
    Ok(())
}
fn add(path: &Path, step: &Step) -> Result<()> {
    let mut options = fs::OpenOptions::new();
    options.append(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    line(&mut file, step)?;
    file.sync_data()?;
    Ok(())
}

impl Book {
    /// Finds out how far the steps came that a sudden stop left behind. A step whose note was never saved is no step.
    fn resume(&mut self) -> Result<()> {
        let mut steps = self.moves.steps();
        if steps.is_empty() {
            // Nothing in it can be read, so it would only be looked at in vain each time.
            self.moves.clear();
        }
        steps.retain(|s| s.folder == self.folder);
        if !steps.is_empty() {
            self.scan()?;
            for Step { from, to, .. } in steps {
                if self.index.contains_key(&to) {
                    self.known.insert(from.clone(), to.clone());
                    self.known.remove(&to);
                    self.moved.push((from, to.clone()));
                }
                self.moves.noted.push(to);
            }
            // The first id can stand for another file by now, which must not be taken for the note.
            self.scan()?;
        }
        self.moves.resumed = true;
        Ok(())
    }
}

impl Broker {
    pub(super) fn open_book(&self, folder: PathBuf) -> Book {
        let mut book = Book::new(folder);
        book.moves.config = Some(self.config().to_owned());
        book.seen = super::seen::Seen::open(self.config(), &book.folder);
        // An id from before means the same note as long as the app runs, also in another folder.
        book.known = self.note_ids();
        // A restore that was stopped is ended before anybody sees the notes. The list of notes says what could not be
        // done yet, and tries that again.
        let _ = self.end_restore(&mut book);
        self.follow(&mut book);
        book
    }

    /// Lets the reminders and the links in other notes know which notes have another id now. What fails is tried again with the next request.
    pub(super) fn follow(&self, book: &mut Book) {
        if !book.moves.resumed {
            let _ = book.resume();
        }
        loop {
            let moved: HashMap<_, _> = std::mem::take(&mut book.moved).into_iter().collect();
            let told = (moved.is_empty() && book.moves.noted.is_empty()) || self.follow_notes(&moved).is_ok();
            if told && !book.moves.noted.is_empty() {
                book.moves.clear();
            }
            if moved.is_empty() {
                break;
            }
            // A note whose link changes can get its own id with that.
            book.point_links(&moved);
        }
        book.moves.reminded = None;
    }

    /// Whether a stop left something to do before the reminders are read. Once the notebook was looked at, the steps that
    /// are left belong to another folder and wait until that one is opened.
    pub(crate) fn unfinished_moves(&self) -> bool {
        let moves = self.config().join(FILE).exists();
        let active = self.notebook.0.lock().unwrap_or_else(|e| e.into_inner());
        match active.as_ref() {
            Some(b) => moves && (!b.moves.resumed || !b.moves.noted.is_empty()),
            None => moves || restore::stopped(self.config()),
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::{Places, Shell};
    use std::sync::Arc;

    struct Quiet;
    impl Shell for Quiet {
        fn pick_folder(&self) -> Option<PathBuf> {
            None
        }
        fn pick_files(&self, _: bool, _: &[&str]) -> Vec<PathBuf> {
            vec![]
        }
        fn pick_save(&self, _: &str) -> Option<PathBuf> {
            None
        }
        fn clipboard_image(&self) -> Option<(u32, u32, Vec<u8>)> {
            None
        }
        fn open(&self, _: &Path) -> std::io::Result<()> {
            Ok(())
        }
        fn reveal(&self, _: &Path) -> std::io::Result<()> {
            Ok(())
        }
        fn open_website(&self) -> std::io::Result<()> {
            Ok(())
        }
        fn emit(&self, _: crate::Event) {}
    }
    pub fn app(dir: &Path) -> Arc<Broker> {
        let places = Places {
            worker: dir.join("unused"),
            config: dir.join("settings"),
            cache: dir.join("cache"),
            version: "test".into(),
        };
        Broker::new(Arc::new(Quiet), places).unwrap()
    }
    pub fn json(reply: Reply) -> serde_json::Value {
        match reply {
            Reply::Json(v) => v,
            _ => unreachable!(),
        }
    }
    pub fn reminders(app: &Broker, ask: serde_json::Value) -> serde_json::Value {
        json(app.reminders(serde_json::from_value(ask).unwrap()).unwrap())
    }
    /// Saves the only note as the app does, up to the moment before the reminders hear of it.
    fn stopped_after(app: &Broker, change: impl FnOnce(&mut Book, NoteFile)) {
        let mut active = app.notebook.0.lock().unwrap();
        let book = active.as_mut().unwrap();
        let id = book.index.keys().next().unwrap().clone();
        let note = book.current(&id).unwrap().2;
        change(book, note);
    }

    #[test]
    fn a_stop_between_a_note_and_its_reminder_leaves_neither_with_the_first_id() {
        for saved in [true, false] {
            let tmp = tempfile::tempdir().unwrap();
            let dir = tmp.path().canonicalize().unwrap();
            let folder = dir.join("Notes");
            fs::create_dir_all(dir.join("settings")).unwrap();
            fs::create_dir(&folder).unwrap();
            fs::write(folder.join("Call.md"), "Call mum").unwrap();
            settings::write(&dir.join("settings/notebook.json"), &folder).unwrap();
            let first = app(&dir);
            let place = json(first.notebook(NotebookAsk::List {}).unwrap())["notes"][0]["id"].clone();
            let reminder = serde_json::json!({"id":"a","note":place,"title":"Read","date":"2099-04-04","time":null,
                "zone":"UTC","repeat":"once","state":"waiting","laterUntil":null,"shown":[]});
            reminders(&first, serde_json::json!({"act":"save","reminder":reminder}));
            stopped_after(&first, |book, mut note| {
                note.text = "Changed".into();
                if saved {
                    book.save(note).unwrap();
                    // Another file may stand in the place of the first one by now.
                    fs::write(folder.join("Other.md"), "Other").unwrap();
                } else {
                    book.moves.announce(&folder, &note.id, &ff_jobs::id());
                }
            });
            drop(first);

            let again = app(&dir);
            // The page asks for the reminders before anybody opens the notebook.
            let kept = reminders(&again, serde_json::json!({"act":"list"}))[0]["note"].clone();
            let list = json(again.notebook(NotebookAsk::List {}).unwrap());
            let notes = list["notes"].as_array().unwrap();
            let own = notes.iter().find(|n| n["title"] == "Call").unwrap();
            assert_eq!(kept, own["id"]);
            assert_eq!(kept != place, saved);
            assert_eq!(notes.len(), if saved { 2 } else { 1 });
            assert!(!again.unfinished_moves());
        }
    }

    #[test]
    fn steps_of_another_folder_wait_and_a_damaged_line_is_no_step() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().canonicalize().unwrap();
        let (folder, file) = (dir.join("Notes"), dir.join("settings").join(FILE));
        fs::create_dir_all(dir.join("settings")).unwrap();
        fs::create_dir(&folder).unwrap();
        settings::write(&dir.join("settings/notebook.json"), &folder).unwrap();
        let step = |from: &str| Step {
            folder: dir.join("Elsewhere"),
            from: from.into(),
            to: ff_jobs::id(),
        };
        fs::write(&file, "\n{\"folder\":\"/a").unwrap();
        add(&file, &step("a")).unwrap();
        add(&file, &step("b")).unwrap();
        let first = app(&dir);
        assert!(first.unfinished_moves());
        reminders(&first, serde_json::json!({"act":"list"}));
        // Reading the reminders again does not read the whole notebook again.
        assert!(!first.unfinished_moves());
        let steps = first.notebook.0.lock().unwrap().as_ref().unwrap().moves.steps();
        assert_eq!(steps.iter().map(|s| s.from.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        drop(first);
        fs::write(&file, "[damaged").unwrap();
        reminders(&app(&dir), serde_json::json!({"act":"list"}));
        assert!(!file.exists());
    }
}
