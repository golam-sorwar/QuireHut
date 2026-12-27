//! The worker only prepares drafts. The user approves a snapshot, never a path.
//! Import writes fresh files. Undo moves those unchanged files to Deleted.
use super::*;
use ff_core::protocol::{Answer, Ask};
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Deserialize)]
struct Draft {
    title: String,
    text: String,
    tags: Vec<String>,
    modified: u64,
    pinned: bool,
    pictures: Vec<String>,
    picture_offsets: Vec<usize>,
    links: usize,
    targets: Vec<String>,
}
impl Draft {
    fn valid_pictures(&self) -> bool {
        if self.pictures.len() != self.picture_offsets.len() || self.pictures.len() > 100 {
            return false;
        }
        let mut previous = 0;
        for (i, &at) in self.picture_offsets.iter().enumerate() {
            if at < previous || !self.text.get(..at).is_some_and(|s| s.ends_with("](")) {
                return false;
            }
            let marker = format!("import-picture-{i})");
            if !self.text[at..].starts_with(&marker) {
                return false;
            }
            previous = at + marker.len();
        }
        true
    }
}

#[derive(Deserialize)]
struct Batch {
    notes: Vec<Draft>,
    skipped: Vec<String>,
}

pub(super) struct Preview {
    token: String,
    batch: Batch,
}
pub(super) struct Undo {
    token: String,
    revisions: Vec<(String, String)>,
}

impl Broker {
    pub(super) fn preview_notes(&self, book: &mut Book, handles: Vec<String>) -> Result<Reply> {
        if handles.is_empty() || handles.len() > 2_000 {
            return Err(FfError::invalid("Choose up to 2,000 files."));
        }
        let files = handles.iter().map(|h| self.file(h)).collect::<Result<Vec<_>>>()?;
        let mut size = 0u64;
        for f in &files {
            f.identity.check(&f.path)?;
            size = size.saturating_add(f.identity.len);
            if size > 32 << 20 || f.copy {
                return Err(FfError::invalid("Choose up to 32 MiB of exports."));
            }
        }
        let ask = Ask::RunTool {
            kind: "notes.preview".into(),
            inputs: files.iter().map(Self::input).collect(),
            params: Value::Null,
            out: None,
        };
        let (Answer::Tool(data), _) = self.compares.ask(None, ask)? else {
            return Err(FfError::WorkerCrashed);
        };
        for f in &files {
            f.identity.check(&f.path)?;
        }
        let batch: Batch = serde_json::from_value(data).map_err(|_| FfError::WorkerCrashed)?;
        book.preview(batch)
    }
}

impl Book {
    fn preview(&mut self, batch: Batch) -> Result<Reply> {
        if batch.notes.len() > 2_000
            || batch.skipped.len() > 10_000
            || batch.notes.iter().any(|d| {
                !d.valid_pictures()
                    || d.targets.len() > 100
                    || d.text.len() > BODY
                    || d.tags.len() > 100
                    || d.title.chars().count() > 240
            })
        {
            return Err(FfError::WorkerCrashed);
        }
        let token = ff_jobs::id();
        let summaries = batch
            .notes
            .iter()
            .map(|d| {
                json!({
                    "title":d.title,"modified":d.modified,"tags":d.tags,"pictures":d.pictures.len(),"links":d.links
                })
            })
            .collect::<Vec<_>>();
        let result = json!({"notes":summaries,"skipped":batch.skipped,"token":token});
        self.preview = Some(Preview { token, batch });
        Ok(Reply::Json(result))
    }

    pub(super) fn import(&mut self, token: &str) -> Result<Reply> {
        if !self
            .preview
            .as_ref()
            .is_some_and(|p| p.token == token && !p.batch.notes.is_empty())
        {
            return Err(FfError::invalid("Preview the notes again before importing."));
        }
        self.list("")?;
        let drafts = self.preview.take().ok_or(FfError::InputChanged)?.batch.notes;
        let mut size = self.index.values().map(|entry| entry.1).sum::<u64>();
        if drafts.len() + self.index.len() > NOTES {
            return Err(FfError::invalid("This notebook would have over 20,000 notes."));
        }
        let mut titles = HashMap::<String, Option<String>>::new();
        let mut notes = Vec::new();
        for d in drafts {
            let id = ff_jobs::id();
            titles
                .entry(d.title.clone())
                .and_modify(|v| *v = None)
                .or_insert(Some(id.clone()));
            let note = NoteFile {
                id,
                title: d.title,
                text: d.text,
                tags: d.tags,
                modified: d.modified,
                pinned: d.pinned,
                revision: String::new(),
                links: vec![],
            };
            notes.push((note, d.targets, d.pictures, d.picture_offsets));
        }
        for (note, targets, pictures, _) in &mut notes {
            for alias in targets.iter() {
                if let Some(Some(id)) = titles.get(alias) {
                    note.links
                        .push(json!({"version":1,"note":id,"alias":alias}).to_string());
                }
            }
            // Reserve room for the generated asset names before writing any picture.
            if note.text.len() + pictures.len() * 64 > BODY {
                return Err(FfError::invalid(
                    "Shorten the note or remove a picture before importing.",
                ));
            }
            size += encoded(note)?.len() as u64 + pictures.len() as u64 * 64;
            if size > BOOK_BYTES {
                return Err(FfError::invalid("This notebook would have over 128 MiB of Markdown."));
            }
        }
        let mut undo = Undo {
            token: ff_jobs::id(),
            revisions: vec![],
        };
        for (mut note, _, pictures, offsets) in notes {
            let result = (|| -> Result<NoteFile> {
                // Work backwards so replacing one marker cannot shift another offset.
                for (i, (picture, at)) in pictures.iter().zip(offsets).enumerate().rev() {
                    let path = asset(&self.folder, picture)?;
                    let end = at + format!("import-picture-{i}").len();
                    note.text.replace_range(at..end, &path);
                }
                let when = (note.modified != 0 && note.modified <= 253402300799999)
                    .then(|| UNIX_EPOCH + Duration::from_millis(note.modified));
                let path = write_at(&self.folder, &note_name(&note.title), &encoded(&note)?, None, when)?;
                self.remember(path)
            })();
            match result {
                Ok(saved) => undo.revisions.push((saved.id, saved.revision)),
                Err(e) => {
                    for (id, revision) in &undo.revisions {
                        let _ = self.move_note(id, Some(revision));
                    }
                    return Err(e);
                }
            }
        }
        let result = json!({"count":undo.revisions.len(),"token":undo.token});
        self.undo = Some(undo);
        Ok(Reply::Json(result))
    }

    pub(super) fn undo_import(&mut self, token: &str) -> Result<Reply> {
        let undo = self
            .undo
            .as_ref()
            .filter(|u| u.token == token)
            .ok_or(FfError::InputChanged)?;
        // Preflight every revision so a changed note blocks the whole undo.
        for (id, revision) in &undo.revisions {
            let (path, _, note) = self.current(id)?;
            if path.parent() != Some(&self.folder) || note.revision != *revision {
                return Err(FfError::invalid("An imported note changed. No notes were moved."));
            }
        }
        let undo = self.undo.take().ok_or(FfError::InputChanged)?;
        for (i, (id, revision)) in undo.revisions.iter().enumerate() {
            if let Err(e) = self.move_note(id, Some(revision)) {
                for (previous, _) in undo.revisions.iter().take(i) {
                    let _ = self.move_note(previous, None);
                }
                return Err(e);
            }
        }
        to_json(undo.revisions.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn preview(book: &mut Book) -> String {
        let d = |title: &str, targets: Vec<String>| Draft {
            title: title.into(),
            text: "A note".into(),
            modified: 1709200800000,
            tags: vec!["work".into()],
            pinned: false,
            links: targets.len(),
            pictures: vec![],
            picture_offsets: vec![],
            targets,
        };
        book.preview(Batch {
            notes: vec![d("First", vec!["Other".into()]), d("Other", vec![])],
            skipped: vec![],
        })
        .unwrap();
        book.preview.as_ref().unwrap().token.clone()
    }
    #[test]
    fn asset_placement_only_replaces_the_registered_marker() {
        let t = tempfile::tempdir().unwrap();
        let mut b = Book::new(t.path().canonicalize().unwrap());
        let before = "Café [example](import-picture-0) ![Picture](";
        let after = ") [example](import-picture-0)";
        let batch = |offset| Batch {
            notes: vec![Draft {
                title: "Sample".into(),
                text: format!("{before}import-picture-0{after}"),
                pictures: vec!["data:image/png;base64,iVBORw0KGgo=".into()],
                picture_offsets: vec![offset],
                modified: 0,
                pinned: false,
                targets: vec![],
                tags: vec![],
                links: 2,
            }],
            skipped: vec![],
        };
        for offset in [0, usize::MAX, 4] {
            assert!(b.preview(batch(offset)).is_err());
        }
        b.preview(batch(before.len())).unwrap();
        let token = b.preview.as_ref().unwrap().token.clone();
        b.import(&token).unwrap();
        let list = b.list("").unwrap();
        let body = b.current(&list.notes[0].id).unwrap().2.text;
        let asset = body.strip_prefix(before).unwrap().strip_suffix(after).unwrap();
        assert_eq!(
            image_data(&b.folder, asset).unwrap(),
            "data:image/png;base64,iVBORw0KGgo="
        );
    }

    #[test]
    fn preview_undo_and_external_edits_are_scoped_to_the_batch() {
        let t = tempfile::tempdir().unwrap();
        let mut b = Book::new(t.path().canonicalize().unwrap());
        fs::write(b.folder.join("First.md"), "Original").unwrap();
        let token = preview(&mut b);
        assert_eq!(b.list("").unwrap().notes.len(), 1);
        assert!(b.import("wrong").is_err());
        b.import(&token).unwrap();
        assert!(b.import(&token).is_err());
        let list = b.list("").unwrap();
        assert_eq!(list.notes.len(), 3);
        let first = list.notes.iter().find(|n| !n.links.is_empty()).unwrap();
        let other = list.notes.iter().find(|n| n.title == "Other").unwrap();
        assert!(first.links[0].contains(&other.id));
        assert_eq!(first.modified, 1709200800000);
        let undo = b.undo.as_ref().unwrap().token.clone();
        b.undo_import(&undo).unwrap();
        assert!(b.undo_import(&undo).is_err());
        let list = b.list("").unwrap();
        assert_eq!(list.notes.len(), 1);
        assert_eq!(list.deleted.len(), 2);
        let token = preview(&mut b);
        b.import(&token).unwrap();
        let undo = b.undo.as_ref().unwrap();
        let key = undo.token.clone();
        let id = &undo.revisions[1].0;
        fs::write(&b.index[id].0, "Changed").unwrap();
        assert!(b.undo_import(&key).is_err());
        assert_eq!(b.list("").unwrap().notes.len(), 3);
        assert_eq!(fs::read_to_string(b.folder.join("First.md")).unwrap(), "Original");
    }
}
