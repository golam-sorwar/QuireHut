//! What the toolbar shows about a download, where files go, and which names they may get.
use super::backend::public_destination;
use std::path::PathBuf;
use tauri::Url;

pub(super) const WRITE_ERROR: &str = "This file could not be saved. Check the free space of your Downloads folder.";
pub(super) const NO_FOLDER: &str = "Your Downloads folder is not available. Nothing was saved.";
const MOVED: &str = "This file is no longer where it was saved.";
/// A page could start any number of files. More than these at once, or in one list, are refused.
const MOST_BUSY: usize = 10;
const MOST_LISTED: usize = 100;
pub(super) const INCOMPLETE: &str = "The download was interrupted or could not be verified. No copy was saved.";

#[derive(Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Phase {
    Receiving,
    #[cfg_attr(
        not(target_os = "linux"),
        expect(dead_code, reason = "Only on Linux is the file read again before it gets its name")
    )]
    Verifying,
    Done,
    Failed,
    Cancelled,
}

/// What the person does with a file in the list.
#[derive(Clone, Copy)]
pub(super) enum Step {
    Cancel,
    Dismiss,
    Show,
}

impl Phase {
    pub fn busy(self) -> bool {
        matches!(self, Self::Receiving | Self::Verifying)
    }
}

#[derive(serde::Serialize)]
pub(super) struct Status {
    #[serde(serialize_with = "text")]
    pub id: u64,
    pub phase: Phase,
    pub origin: String,
    pub name: String,
    #[cfg(target_os = "linux")]
    pub pdf: bool,
    pub bytes: u64,
    pub total: Option<u64>,
    pub message: &'static str,
    /// Where the finished file is. The toolbar never learns this.
    #[serde(skip)]
    pub path: Option<PathBuf>,
}

/// The toolbar could not hold every number exactly.
fn text<S: serde::Serializer>(id: &u64, to: S) -> Result<S::Ok, S::Error> {
    to.collect_str(id)
}

impl Status {
    /// Shows a finished file in its folder. It never opens the file itself.
    pub fn reveal(&mut self) {
        let Some(path) = self.path.clone().filter(|_| self.phase == Phase::Done) else {
            return;
        };
        if path.symlink_metadata().is_ok() {
            self.message = "";
            // The file manager may take its time to answer.
            std::thread::spawn(move || tauri_plugin_opener::reveal_item_in_dir(path));
        } else {
            self.message = MOVED;
        }
    }
}

/// Whether one more file may start beside those of the same tab.
pub(super) fn room<'a>(listed: impl Iterator<Item = &'a Status>) -> bool {
    let (mut busy, mut all) = (0, 0);
    for item in listed {
        busy += usize::from(item.phase.busy());
        all += 1;
    }
    busy < MOST_BUSY && all < MOST_LISTED
}

/// Windows lets a person move the folder, for example to another disk.
#[cfg(target_os = "windows")]
fn chosen() -> Option<PathBuf> {
    use windows::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KF_FLAG_DEFAULT},
    };
    // SAFETY: the id is a constant. The returned text is copied and then freed once.
    unsafe {
        let text = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
        let path = text.to_string().ok();
        CoTaskMemFree(Some(text.0 as *const _));
        path.map(PathBuf::from)
    }
}

/// The Downloads folder of the person. A link to another disk is followed once, here.
pub(super) fn folder() -> Option<PathBuf> {
    let usual = || std::env::home_dir().map(|home| home.join("Downloads"));
    #[cfg(target_os = "linux")]
    let folder = gtk::glib::user_special_dir(gtk::glib::UserDirectory::Downloads).or_else(|| {
        // A small system has no list of such folders, and maybe no folder yet.
        let folder = usual()?;
        let _ = std::fs::create_dir(&folder);
        Some(folder)
    });
    #[cfg(target_os = "windows")]
    let folder = chosen().or_else(usual);
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    let folder = usual();
    folder?.canonicalize().ok().filter(|folder| folder.is_dir())
}

/// In bytes, as `NAME_MAX` of Linux. macOS and Windows allow at least as much.
const LONGEST: usize = 255;

/// The name for a file whose own name is taken. A very long name loses its end, never the number or the extension.
pub(super) fn numbered(stem: &str, number: u32, extension: &str) -> String {
    let end = format!(" ({number}){extension}");
    let room = stem.floor_char_boundary(LONGEST.saturating_sub(end.len()));
    format!("{}{end}", stem[..room].trim_end())
}

pub(super) fn safe(name: &str) -> bool {
    if name.is_empty()
        || name.len() > LONGEST
        || name.trim() != name
        || name.starts_with(['.', '-'])
        || name.ends_with('.')
        || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || name.chars().any(|c| {
            c.is_control()
                || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
        })
    {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    let stem = lower.split('.').next().unwrap_or_default().trim_end();
    !matches!(stem, "con" | "nul" | "aux" | "prn")
        && !matches!(
            stem.as_bytes(),
            [b'c', b'o', b'm', b'1'..=b'9'] | [b'l', b'p', b't', b'1'..=b'9']
        )
        && ![".desktop", ".directory", ".lnk", ".url"]
            .iter()
            .any(|suffix| lower.ends_with(suffix))
}

pub(super) fn suggested(raw: &str) -> String {
    if safe(raw) {
        raw.to_owned()
    } else {
        "download.bin".into()
    }
}

/// The site that a file comes from. A page can also make a file itself, which then belongs to the site of the page.
pub(super) fn source(uri: &str, page: &str) -> Option<String> {
    let url = Url::parse(uri).ok()?;
    let site = if matches!(url.scheme(), "blob" | "data") {
        Url::parse(page).ok()?
    } else {
        url
    };
    public_destination(&site).then(|| site.origin().ascii_serialization())
}
