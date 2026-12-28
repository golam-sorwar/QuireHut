//! The words that text recognition found in the pictures of notes. They help the search and are kept with the settings,
//! so nothing is added to the folder of the notes.
use super::{facts::hit, is_id};
use crate::settings;
use ff_core::Result;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const LETTERS: usize = 8_000;
const PICTURES: usize = 5_000;
const FILE: u64 = 32 << 20;

/// The oldest come first. A picture without words is kept too, so that it is not read again.
#[derive(Default)]
pub(super) struct Seen {
    path: PathBuf,
    /// The name of a picture, its words, and what the file was like then.
    list: Vec<(String, String, String)>,
    /// The folder of the notes, as it is named in the list.
    folder: String,
}
impl Seen {
    /// Words of a picture that is gone or was replaced are not kept. Those of another folder wait until it is chosen again.
    pub(super) fn open(config: &Path, notes: &Path) -> Self {
        let path = config.join("note-pictures.json");
        let mut seen = Self {
            list: settings::read_up_to(&path, FILE).unwrap_or_default(),
            path,
            folder: notes.to_string_lossy().into_owned(),
        };
        // The folder can be on a drive that is not connected.
        if !seen.list.is_empty() && notes.is_dir() {
            let now: HashMap<String, String> = std::fs::read_dir(notes.join("assets"))
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|f| Some((f.file_name().to_str()?.get(..32)?.to_owned(), stamp(&f.path())?)))
                .collect();
            let before = seen.list.len();
            seen.list.retain(|(id, _, was)| {
                let (file, folder) = was.split_once(' ').unwrap_or_default();
                folder != seen.folder || now.get(id).is_some_and(|f| f == file)
            });
            if seen.list.len() < before {
                let _ = settings::write(&seen.path, &seen.list);
            }
        }
        seen
    }
    pub(super) fn knows(&self, picture: &str, file: &Path) -> bool {
        let now = self.mark(file);
        self.list.iter().any(|(id, _, was)| id == picture && now == *was)
    }
    fn mark(&self, file: &Path) -> String {
        format!("{} {}", stamp(file).unwrap_or_default(), self.folder)
    }
    pub(super) fn keep(&mut self, picture: &str, file: &Path, words: &str) -> Result<()> {
        self.list.retain(|(id, ..)| id != picture);
        let words = words.trim().chars().take(LETTERS).collect();
        self.list.push((picture.to_owned(), words, self.mark(file)));
        let many = self.list.len().saturating_sub(PICTURES);
        self.list.drain(..many);
        let mut size: usize = self.list.iter().map(|(_, w, _)| w.len()).sum();
        while size > FILE as usize / 4 {
            size -= self.list.remove(0).1.len();
        }
        settings::write(&self.path, &self.list)
    }
    /// The pictures whose words have this in them.
    pub(super) fn having(&self, query: &str) -> Vec<&str> {
        let found = self.list.iter().filter(|(_, w, _)| w.to_lowercase().contains(query));
        found.map(|(id, ..)| id.as_str()).collect()
    }
    pub(super) fn line(&self, pictures: &[String], query: &str) -> Option<String> {
        let mut words = self.list.iter().filter(|(id, ..)| pictures.contains(id));
        words
            .find_map(|(_, w, _)| hit("", w, query))
            .map(|l| format!("In a picture: {l}"))
    }
}
/// The size of a file and when it changed.
fn stamp(file: &Path) -> Option<String> {
    let meta = file.symlink_metadata().ok().filter(|m| m.is_file())?;
    let time = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(format!("{}-{}", meta.len(), time.as_nanos()))
}
/// The pictures of the notebook that a text shows.
pub(super) fn pictures(text: &str) -> Vec<String> {
    let after = text
        .match_indices("assets/")
        .filter_map(|(at, s)| text.get(at + s.len()..at + s.len() + 32));
    let mut list: Vec<String> = after.filter(|id| is_id(id)).map(str::to_owned).collect();
    list.sort();
    list.dedup();
    list
}
