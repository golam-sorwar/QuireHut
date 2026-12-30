//! The small window has one draft, even before a notebook folder has been chosen.
use crate::{notebook::read_bytes, settings, store::revision, Broker, NotebookAsk};
use ff_core::{recipe::Conflict, FfError, NoteFile, Result};
use ff_export::{publish::place, Identity};
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};

pub(super) const FILE: &str = "quick-note.json";
// The text area counts UTF-16 units. Allow for JSON escaping even when every character is a control.
const UNITS: usize = 50_000;
const RECORD: usize = 6 * UNITS + 256;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Draft {
    version: u8,
    text: String,
}

fn read(path: &Path) -> Result<(Identity, String)> {
    let (identity, bytes) = read_bytes(path, RECORD)?;
    let invalid = || FfError::damaged("Check the quick note recovery copy.");
    if !bytes.trim_ascii_start().starts_with(b"{") {
        return Err(invalid());
    }
    let draft: Draft = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    if draft.version != 1 || draft.text.is_empty() || draft.text.encode_utf16().count() > UNITS {
        return Err(invalid());
    }
    Ok((identity, draft.text))
}

impl Broker {
    /// Returns (revision, text), empty when starting fresh, or None when recovery is off.
    /// An edit carries the last revision the window saw. Only finishing can remove it.
    pub fn quick_draft(&self, edit: Option<(&str, String)>) -> Result<Option<(String, String)>> {
        let _turn = self.recovery.writers.write().unwrap_or_else(|e| e.into_inner());
        if !self.keeps_unsaved() {
            return Ok(None);
        }
        let root = self.recovery.root();
        match root.symlink_metadata() {
            Ok(m) if m.is_dir() => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            _ => return Err(FfError::PermissionDenied),
        }
        let path = root.join(FILE);
        let (before, old) = match path.symlink_metadata() {
            Ok(_) => {
                let (id, text) = read(&path)?;
                (Some(id), text)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => (None, String::new()),
            Err(e) => return Err(e.into()),
        };
        let known = before.as_ref().map(revision).unwrap_or_default();
        let Some((expected, text)) = edit else {
            return Ok(Some((known, old)));
        };
        // The window can retry closing after the copy was already removed, including by opting out.
        if text.is_empty() && before.is_none() {
            return Ok(Some(Default::default()));
        }
        if expected != known {
            return Err(FfError::InputChanged);
        }
        if text.is_empty() {
            if let Some(id) = before {
                id.check(&path)?;
                fs::remove_file(path)?;
            }
            return Ok(Some(Default::default()));
        }
        if text.len() > 3 * UNITS || text.encode_utf16().count() > UNITS {
            return Err(FfError::invalid("Shorten this quick note."));
        }
        self.recovery.ready()?;
        let staged = self.recovery.own().join("quick-note.part");
        let draft = Draft { version: 1, text };
        settings::write(&staged, &draft)?;
        let publish = || {
            let (id, checked) = read(&staged)?;
            if checked != draft.text {
                return Err(FfError::verify("The quick note recovery copy differs. Try again."));
            }
            let conflict = if let Some(before) = before {
                before.check(&path)?;
                Conflict::Replace
            } else {
                Conflict::Ask
            };
            place(&staged, root, FILE, conflict)?;
            Ok(Some((revision(&id), checked)))
        };
        let result = publish();
        if result.is_err() {
            let _ = fs::remove_file(staged);
        }
        result
    }

    /// False means the note was saved but its recovery copy still needs attention. Do not save it twice.
    pub fn finish_quick_note(&self, title: String, text: String, revision: &str) -> Result<bool> {
        if text.len() > 100_000 {
            return Err(FfError::invalid("Shorten this note, or write it in QuireHut."));
        }
        let save = !text.trim().is_empty();
        if save {
            let note = NoteFile {
                id: String::new(),
                revision: String::new(),
                title,
                text,
                pinned: false,
                modified: 0,
                tags: vec![],
                links: vec![],
            };
            self.notebook(NotebookAsk::Save { note, session: None })?;
        }
        if !revision.is_empty() {
            if let Err(error) = self.quick_draft(Some((revision, String::new()))) {
                return if save { Ok(false) } else { Err(error) };
            }
        }
        Ok(true)
    }
}
