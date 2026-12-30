//! Saved searches are explicit choices. The last note is history and is kept
//! separately so Clear history removes it without losing the saved searches.
use super::*;

pub(super) fn owner(book: &Book) -> String {
    format!("{:016x}", stamp(&book.folder))
}

fn valid(searches: &[String]) -> bool {
    searches.len() <= 64
        && searches.iter().enumerate().all(|(i, text)| {
            !text.trim().is_empty()
                && text.trim() == text
                && text.chars().count() <= 512
                && !text.chars().any(char::is_control)
                && !searches[..i].contains(text)
        })
}

impl Broker {
    pub(crate) fn clear_note_recents(&self) -> Result<()> {
        let _active = self.notebook.0.lock().unwrap_or_else(|e| e.into_inner());
        match fs::remove_file(self.config().join("last-note.json")) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    pub(super) fn note_preferences(&self, book: &Book) -> Result<Reply> {
        let key = owner(book);
        let queries = self.config().join(format!("note-searches-{key}.json"));
        let searches = settings::read_up_to::<Vec<String>>(&queries, 256 << 10)
            .filter(|s| valid(s))
            .unwrap_or_default();
        let last = if self.keep_note_recents() {
            settings::read_up_to::<(String, String)>(&self.config().join("last-note.json"), 256)
                .filter(|(k, id)| {
                    k == &key
                        && book
                            .index
                            .get(id)
                            .is_some_and(|(path, _)| path.parent() == Some(&book.folder))
                })
                .map(|(_, id)| id)
        } else {
            None
        };
        to_json(serde_json::json!({"book":key,"searches":searches,"lastNote":last}))
    }

    pub(super) fn remember_note(
        &self,
        book: &Book,
        key: String,
        searches: Option<Vec<String>>,
        last_note: Option<String>,
    ) -> Result<Reply> {
        if key != owner(book) {
            return Err(FfError::InputChanged);
        }
        match (searches, last_note) {
            (Some(items), None) if valid(&items) => {
                settings::write(&self.config().join(format!("note-searches-{key}.json")), &items)?
            }
            (None, Some(id))
                if is_id(&id)
                    && book
                        .index
                        .get(&id)
                        .is_some_and(|(path, _)| path.parent() == Some(&book.folder)) =>
            {
                if self.keep_note_recents() {
                    settings::write(&self.config().join("last-note.json"), &(key, id))?;
                }
            }
            _ => {
                return Err(FfError::invalid(
                    "Use up to 64 different saved searches, each up to 512 characters.",
                ))
            }
        }
        to_json(())
    }
}
