//! What the toolbar shows about a download, where files go, and which names they may get.
use super::backend::public_destination;
use crate::browser_process::{encode_file, opens, unchanged};
use ff_broker::Identity;
use std::{io::Write, path::PathBuf};
use tauri::Url;

pub(super) const WRITE_ERROR: &str = "This file could not be saved. Check the free space of your Downloads folder.";
pub(super) const NO_FOLDER: &str = "Your Downloads folder is not available. Nothing was saved.";
const MOVED: &str = "This download moved or changed. Check the file in Downloads.";
const NOT_TAKEN: &str = "QuireHut can’t take this file from here. Open it from its folder.";
const APP_GONE: &str = "QuireHut is not running any more. Start it again and open this file there.";
/// A page could start any number of files. More than these at once, or in one list, are refused.
const MOST_BUSY: usize = 10;
const MOST_LISTED: usize = 100;
pub(super) const NOT_MADE: &str =
    "This page could not be saved as a file. Reload it and try again. A very long page may only fit in a PDF.";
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
    /// In QuireHut.
    Open,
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
    /// The final name and the file saved there. The toolbar learns only whether QuireHut opens it.
    #[serde(rename = "opens", serialize_with = "known")]
    pub path: Option<(PathBuf, Identity)>,
}

/// The toolbar could not hold every number exactly.
fn text<S: serde::Serializer>(id: &u64, to: S) -> Result<S::Ok, S::Error> {
    to.collect_str(id)
}

fn known<S: serde::Serializer>(file: &Option<(PathBuf, Identity)>, to: S) -> Result<S::Ok, S::Error> {
    to.serialize_bool(file.as_ref().is_some_and(|(path, _)| opens(path)))
}

impl Status {
    /// Gives a finished file to QuireHut, which looks at it again and comes to the front.
    pub fn open(&mut self) {
        self.give(std::io::stdout().lock());
    }

    fn give(&mut self, mut app: impl Write) {
        let Some((path, saved)) = self
            .path
            .as_ref()
            .filter(|(path, _)| self.phase == Phase::Done && opens(path))
        else {
            return;
        };
        self.message = if !unchanged(path, saved) {
            MOVED
        } else if let Some(line) = encode_file(path, saved) {
            let sent = app.write_all(line.as_bytes()).and_then(|()| app.flush());
            sent.map_or(APP_GONE, |()| "")
        } else {
            NOT_TAKEN
        };
    }

    /// Shows a finished file in its folder. It never opens the file itself.
    pub fn reveal(&mut self) {
        let Some((path, saved)) = self.path.as_ref().filter(|_| self.phase == Phase::Done) else {
            return;
        };
        if unchanged(path, saved) {
            self.message = "";
            // The file manager may take its time to answer.
            let path = path.clone();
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

#[cfg(test)]
mod tests {
    use super::*;

    struct Broken;
    impl Write for Broken {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_finished_file_goes_to_quirehut_only_while_it_is_there() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().canonicalize().unwrap().join("Report.pdf");
        let mut item = Status {
            id: 1,
            phase: Phase::Done,
            origin: "https://example.org".into(),
            name: "Report.pdf".into(),
            #[cfg(target_os = "linux")]
            pdf: true,
            bytes: 1,
            total: None,
            message: "",
            path: None,
        };
        let opens = |item: &Status| serde_json::to_value(item).unwrap()["opens"].clone();
        assert_eq!(opens(&item), false);
        std::fs::write(&path, "x").unwrap();
        let saved = Identity::of(&path).unwrap();
        item.path = Some((path.clone(), saved.clone()));
        assert_eq!(opens(&item), true);
        assert!(!serde_json::to_string(&item)
            .unwrap()
            .contains(home.path().to_str().unwrap()));

        let mut line = Vec::new();
        item.give(&mut line);
        assert_eq!(item.message, "");
        assert_eq!(line, encode_file(&path, &saved).unwrap().into_bytes());
        item.give(Broken);
        assert_eq!(item.message, APP_GONE);
        line.clear();
        std::fs::rename(&path, path.with_extension("old")).unwrap();
        item.give(&mut line);
        assert_eq!((line.is_empty(), item.message), (true, MOVED));
        std::fs::write(&path, "y").unwrap();
        item.message = "";
        item.give(&mut line);
        assert_eq!((line.is_empty(), item.message), (true, MOVED));
        assert_eq!(std::fs::read(&path).unwrap(), b"y");
        // A program is never offered, whatever the toolbar asks for.
        let program = path.with_extension("sh");
        std::fs::write(&program, "x").unwrap();
        item.path = Some((program.clone(), Identity::of(&program).unwrap()));
        item.give(&mut line);
        assert_eq!((opens(&item), line.is_empty()), (false.into(), true));
    }

    #[test]
    fn the_name_of_a_saved_page_is_always_a_safe_one() {
        use web_engine::Export;
        let long = "ক".repeat(300);
        for address in [
            "https://example.org/",
            "https://xn--p1ai.example.org/a/../b?c=%2F",
            &format!("https://{}example.org/", "a234567890.".repeat(20)),
        ] {
            let url = Url::parse(address).unwrap();
            for title in [
                "",
                "  ",
                "A page",
                "../../etc/passwd",
                "..\\..\\start.lnk",
                "C:\\Windows\\x.exe",
                "-rf .",
                ".hidden",
                "CON",
                "aux.js docs",
                "con . x",
                "COM1.txt",
                "a\u{202e}fdp.exe\0\n\r",
                "\u{feff}\u{200b}. -",
                "x.desktop",
                "Ends with a point.",
                &long,
            ] {
                for what in [Export::Pdf, Export::View, Export::Page] {
                    let name = what.name(title, &url);
                    assert!(safe(&name), "{title:?} gives {name:?}");
                    assert!(opens(name.as_ref()), "{name:?}");
                }
            }
        }
    }
}
