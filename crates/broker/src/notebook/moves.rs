//! A foreign note gets an id of its own with its first save, and its reminders have to follow. The note and the
//! reminders are two files, so the step is written down before the first one changes. After a stop in between it is
//! finished when the notebook is next opened.
use super::*;
use std::collections::HashSet;

const FILE: &str = "note-ids.json";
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
        let config = self.config.as_ref();
        config.and_then(|c| settings::read(&c.join(FILE))).unwrap_or_default()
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
        let file = config.join(FILE);
        let mut steps = self.steps();
        steps.push(Step {
            folder: folder.to_owned(),
            from: from.to_owned(),
            to: to.to_owned(),
        });
        if settings::write(&file, &steps).is_ok() {
            self.noted.push(to.to_owned());
        }
    }

    fn clear(&mut self) {
        let Some(config) = &self.config else { return };
        let mut steps = self.steps();
        steps.retain(|s| !self.noted.contains(&s.to));
        let file = config.join(FILE);
        let done = if steps.is_empty() {
            fs::remove_file(&file).is_ok()
        } else {
            settings::write(&file, &steps).is_ok()
        };
        if done || !file.exists() {
            self.noted.clear();
        }
    }
}

impl Book {
    /// Finds out how far the steps came that a sudden stop left behind. A step whose note was never saved is no step.
    fn resume(&mut self) -> Result<()> {
        let mut steps = self.moves.steps();
        steps.retain(|s| s.folder == self.folder);
        if !steps.is_empty() {
            self.scan()?;
            for Step { from, to, .. } in steps {
                if self.index.contains_key(&to) {
                    self.known.insert(from.clone(), to.clone());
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
        // An id from before means the same note as long as the app runs, also in another folder.
        book.known = self.note_ids();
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

    /// Whether a stop left something to do before the reminders are read.
    pub(crate) fn unfinished_moves(&self) -> bool {
        self.config().join(FILE).exists()
    }
}

#[cfg(test)]
mod tests {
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
    fn app(dir: &Path) -> Arc<Broker> {
        let places = Places {
            worker: dir.join("unused"),
            config: dir.join("settings"),
            cache: dir.join("cache"),
            version: "test".into(),
        };
        Broker::new(Arc::new(Quiet), places).unwrap()
    }
    fn json(reply: Reply) -> serde_json::Value {
        match reply {
            Reply::Json(v) => v,
            _ => unreachable!(),
        }
    }
    fn reminders(app: &Broker, ask: serde_json::Value) -> serde_json::Value {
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
}
