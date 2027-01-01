//! Earlier values of linked data, kept on this computer so that a refresh can be taken back.
//! They hold what a person reviewed, so they follow the history setting and Clear history like every recent file.
use crate::{notebook::read_bytes, settings, store::to_json, Broker, Reply};
use ff_core::{FfError, LinkedSnapshot, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    io::Write,
    path::Path,
    sync::{Mutex, MutexGuard},
};
use ts_rs::TS;

pub(crate) const FILE: &str = "linked-data.json";
const FORMAT: u32 = 1;
const LINKS: usize = 100;
/// Snapshots of one link.
const EACH: usize = 10;
const CELLS: usize = 10_000;
const COLUMNS: usize = 256;
/// As many as a cell of a spreadsheet can hold.
const LETTERS: usize = 32_767;
/// Bytes for one snapshot, and for all of them together.
const ONE: usize = 1 << 20;
const ALL: usize = 8 << 20;

// Clearing waits for a save that has begun, so that nothing is written back afterwards.
static TURN: Mutex<()> = Mutex::new(());
fn turn() -> MutexGuard<'static, ()> {
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}

/// `key` is the key of the link, which stays the same when its source is changed.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(
    tag = "act",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
#[ts(export)]
pub enum LinkedDataAsk {
    /// Keeps the values from before a refresh.
    Keep {
        key: String,
        snapshot: LinkedSnapshot,
    },
    /// Kept snapshots of a link, from the newest.
    List {
        key: String,
    },
    Forget {
        key: String,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Link {
    key: String,
    /// From the newest.
    snapshots: Vec<LinkedSnapshot>,
}
/// The link that was refreshed last comes last.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Book {
    format: u32,
    links: Vec<Link>,
}
impl Default for Book {
    fn default() -> Self {
        Self {
            format: FORMAT,
            links: vec![],
        }
    }
}

fn damaged() -> FfError {
    FfError::damaged("The earlier values on this computer can’t be read. Clear history to start again.")
}
fn plain_id(text: &str) -> bool {
    (1..=64).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}
fn size(snapshot: &LinkedSnapshot) -> Result<usize> {
    serde_json::to_vec(snapshot)
        .map(|v| v.len())
        .map_err(|_| FfError::invalid("linked data"))
}
fn check(snapshot: &LinkedSnapshot) -> Result<()> {
    let source = &snapshot.source;
    let word = |text: &str, most: usize| text.len() <= most && !text.chars().any(char::is_control);
    let named = word(&source.name, 1024)
        && !source.name.contains(['/', '\\'])
        && [&source.revision, &source.sheet, &source.cells]
            .into_iter()
            .flatten()
            .all(|t| word(t, 1024));
    let width = snapshot.rows.first().map_or(0, Vec::len);
    let even = width > 0 && snapshot.rows.iter().all(|r| r.len() == width);
    if !plain_id(&snapshot.id) || !named || !even {
        return Err(FfError::invalid("These earlier values can’t be kept."));
    }
    let small = width <= COLUMNS
        && snapshot.rows.len() * width <= CELLS
        && snapshot.rows.iter().flatten().all(|c| c.chars().count() <= LETTERS);
    if !small || size(snapshot)? > ONE {
        return Err(FfError::invalid("These earlier values are too large to keep."));
    }
    Ok(())
}
fn read(config: &Path) -> Result<Book> {
    let path = config.join(FILE);
    match path.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Book::default()),
        Err(e) => return Err(e.into()),
        Ok(_) => {}
    }
    let (_, bytes) = read_bytes(&path, 2 * ALL).map_err(|_| damaged())?;
    let book: Book = serde_json::from_slice(&bytes).map_err(|_| damaged())?;
    let mut seen = HashSet::new();
    let sound = book.format == FORMAT
        && book.links.len() <= LINKS
        && book.links.iter().all(|l| {
            plain_id(&l.key)
                && seen.insert(l.key.as_str())
                && (1..=EACH).contains(&l.snapshots.len())
                && l.snapshots.iter().all(|s| check(s).is_ok())
        });
    if sound {
        Ok(book)
    } else {
        Err(damaged())
    }
}
fn write(config: &Path, book: &Book) -> Result<()> {
    let path = config.join(FILE);
    if book.links.is_empty() {
        return crate::sheet::kept::remove(&path);
    }
    let bytes = serde_json::to_vec(book).map_err(|_| FfError::invalid("linked data"))?;
    settings::write_with(&path, |f| Ok(f.write_all(&bytes)?))
}
fn keep(config: &Path, key: &str, snapshot: LinkedSnapshot) -> Result<()> {
    if !plain_id(key) {
        return Err(FfError::PermissionDenied);
    }
    check(&snapshot)?;
    let mut book = read(config)?;
    let mut link = match book.links.iter().position(|l| l.key == key) {
        Some(at) => book.links.remove(at),
        None => Link {
            key: key.to_owned(),
            snapshots: vec![],
        },
    };
    // Going back and forth between two states does not fill the list with copies of them.
    link.snapshots
        .retain(|s| s.id != snapshot.id && (s.rows != snapshot.rows || s.source != snapshot.source));
    link.snapshots.insert(0, snapshot);
    link.snapshots.truncate(EACH);
    book.links.push(link);
    let many = book.links.len().saturating_sub(LINKS);
    book.links.drain(..many);
    let mut sizes = Vec::with_capacity(book.links.len());
    for link in &book.links {
        let each = link.snapshots.iter().map(size).collect::<Result<Vec<_>>>()?;
        sizes.push(each);
    }
    let mut all: usize = sizes.iter().flatten().sum();
    // The oldest values of the link that waited longest go first. What was just kept always stays.
    while all > ALL {
        let last = book.links.len() == 1;
        if last && sizes[0].len() == 1 {
            break;
        }
        all -= sizes[0].pop().unwrap_or(0);
        book.links[0].snapshots.pop();
        if sizes[0].is_empty() {
            sizes.remove(0);
            book.links.remove(0);
        }
    }
    write(config, &book)
}
fn list(config: &Path, key: &str) -> Result<Vec<LinkedSnapshot>> {
    let found = read(config)?.links.into_iter().find(|l| l.key == key);
    Ok(found.map_or_else(Vec::new, |l| l.snapshots))
}
fn forget(config: &Path, key: &str) -> Result<()> {
    let mut book = read(config)?;
    let before = book.links.len();
    book.links.retain(|l| l.key != key);
    if book.links.len() == before {
        return Ok(());
    }
    write(config, &book)
}

impl Broker {
    /// Keeping answers whether the values were kept. With the history off nothing is kept and nothing is shown.
    pub(crate) fn linked_data(&self, ask: LinkedDataAsk) -> Result<Reply> {
        let _turn = turn();
        let on = self.keep_note_recents();
        match ask {
            LinkedDataAsk::Keep { key, snapshot } => {
                if on {
                    keep(self.config(), &key, snapshot)?;
                }
                to_json(on)
            }
            LinkedDataAsk::List { key } if on => to_json(list(self.config(), &key)?),
            LinkedDataAsk::List { .. } => to_json(Vec::<LinkedSnapshot>::new()),
            LinkedDataAsk::Forget { key } => {
                forget(self.config(), &key)?;
                to_json(true)
            }
        }
    }
}

pub(crate) fn clear(config: &Path) -> Result<()> {
    let _turn = turn();
    crate::sheet::kept::remove(&config.join(FILE))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ff_core::HandOffSource;
    use serde_json::{json, Value};
    use std::{fs, path::PathBuf};

    fn shot(id: &str, rows: &[&[&str]]) -> LinkedSnapshot {
        LinkedSnapshot {
            id: id.into(),
            taken: 1_800_000_000_000,
            source: HandOffSource {
                name: "Orders.csv".into(),
                revision: None,
                page: None,
                sheet: None,
                cells: Some("A1:B2".into()),
            },
            rows: rows.iter().map(|r| r.iter().map(|c| c.to_string()).collect()).collect(),
        }
    }
    fn ids(config: &Path, key: &str) -> Vec<String> {
        list(config, key).unwrap().into_iter().map(|s| s.id).collect()
    }

    #[test]
    fn earlier_values_come_back_from_the_newest_and_each_link_has_its_own() {
        let t = tempfile::tempdir().unwrap();
        let first = shot("one", &[&["ID", "Cost"], &["0004", "23"]]);
        keep(t.path(), "a", first.clone()).unwrap();
        keep(t.path(), "a", shot("two", &[&["ID", "Cost"], &["0004", "42"]])).unwrap();
        keep(t.path(), "b", shot("three", &[&["x"]])).unwrap();
        assert_eq!(ids(t.path(), "a"), ["two", "one"]);
        assert_eq!(list(t.path(), "a").unwrap()[1], first);
        // The same values again are moved to the front and not kept twice.
        keep(
            t.path(),
            "a",
            LinkedSnapshot {
                id: "four".into(),
                ..first
            },
        )
        .unwrap();
        assert_eq!(ids(t.path(), "a"), ["four", "two"]);
        forget(t.path(), "a").unwrap();
        assert!(ids(t.path(), "a").is_empty());
        assert_eq!(ids(t.path(), "b"), ["three"]);
        clear(t.path()).unwrap();
        assert!(!t.path().join(FILE).exists());
    }

    #[test]
    fn the_oldest_values_make_room_and_what_is_too_large_is_refused() {
        let t = tempfile::tempdir().unwrap();
        for i in 0..EACH + 3 {
            keep(t.path(), "a", shot(&format!("s{i}"), &[&[&i.to_string()]])).unwrap();
        }
        assert_eq!(ids(t.path(), "a").len(), EACH);
        assert_eq!(ids(t.path(), "a")[0], format!("s{}", EACH + 2));
        for i in 0..LINKS {
            keep(t.path(), &format!("k{i}"), shot("s", &[&["x"]])).unwrap();
        }
        assert!(ids(t.path(), "a").is_empty());
        assert_eq!(read(t.path()).unwrap().links.len(), LINKS);

        let text = "x".repeat(30_000);
        let wide: Vec<&str> = vec![&text; 33];
        for i in 0..12 {
            keep(
                t.path(),
                "large",
                shot(
                    &format!("l{i}"),
                    &[
                        &wide,
                        &vec![["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l"][i]; 33],
                    ],
                ),
            )
            .unwrap();
        }
        assert!(fs::metadata(t.path().join(FILE)).unwrap().len() <= ALL as u64 + 10_000);
        assert_eq!(ids(t.path(), "large")[0], "l11");

        let before = fs::read(t.path().join(FILE)).unwrap();
        let row = vec!["x"; COLUMNS + 1];
        let many: Vec<&[&str]> = vec![&["x", "y"]; CELLS / 2 + 1];
        let long = "x".repeat(LETTERS + 1);
        for bad in [
            shot("wide", &[&row]),
            shot("many", &many),
            shot("long", &[&[&long]]),
            shot("bytes", &[&vec![text.as_str(); 40]]),
            shot("uneven", &[&["a", "b"], &["c"]]),
            shot("empty", &[]),
            shot("../id", &[&["x"]]),
        ] {
            assert!(keep(t.path(), "a", bad).is_err());
        }
        let mut path = shot("path", &[&["x"]]);
        path.source.name = "/home/person/Orders.csv".into();
        assert!(keep(t.path(), "a", path).is_err());
        assert!(keep(t.path(), "../a", shot("key", &[&["x"]])).is_err());
        assert_eq!(fs::read(t.path().join(FILE)).unwrap(), before);
    }

    #[test]
    fn a_damaged_or_newer_file_is_refused_and_left_as_it_is_until_the_history_is_cleared() {
        let t = tempfile::tempdir().unwrap();
        let at = t.path().join(FILE);
        let row = r#"{"id":"s","taken":1,"source":{"name":"a.csv"},"rows":[["x"]]}"#;
        for text in [
            "[{".to_owned(),
            "{}".into(),
            r#"{"format":2,"links":[]}"#.into(),
            format!(r#"{{"format":1,"links":[{{"key":"a","snapshots":[{row}]}},{{"key":"a","snapshots":[{row}]}}]}}"#),
            r#"{"format":1,"links":[{"key":"a","snapshots":[]}]}"#.into(),
            format!(
                r#"{{"format":1,"links":[{{"key":"a","snapshots":[{}]}}]}}"#,
                row.replace("a.csv", "/a.csv")
            ),
        ] {
            fs::write(&at, &text).unwrap();
            assert!(list(t.path(), "a").is_err(), "{text}");
            assert!(keep(t.path(), "b", shot("s", &[&["x"]])).is_err());
            assert!(forget(t.path(), "a").is_err());
            assert_eq!(fs::read_to_string(&at).unwrap(), text);
        }
        clear(t.path()).unwrap();
        keep(t.path(), "b", shot("s", &[&["x"]])).unwrap();
        assert_eq!(ids(t.path(), "b"), ["s"]);
        // A link to another file is not followed.
        #[cfg(unix)]
        {
            let other = t.path().join("other.json");
            fs::rename(&at, &other).unwrap();
            std::os::unix::fs::symlink(&other, &at).unwrap();
            assert!(list(t.path(), "b").is_err());
        }
    }

    struct Quiet;
    impl crate::Shell for Quiet {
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

    #[test]
    fn nothing_is_kept_or_shown_while_the_history_is_off_and_turning_it_off_deletes_all() {
        let t = tempfile::tempdir().unwrap();
        let places = crate::Places {
            worker: t.path().join("unused"),
            config: t.path().join("settings"),
            cache: t.path().join("cache"),
            version: "test".into(),
        };
        let app = Broker::new(std::sync::Arc::new(Quiet), places).unwrap();
        let ask = |ask: Value| match app.run(serde_json::from_value(json!({"do":"linkedData","ask":ask})).unwrap()) {
            Ok(Reply::Json(v)) => v,
            _ => panic!("an answer was expected"),
        };
        let keep = json!({"act":"keep","key":"a","snapshot":shot("s", &[&["x"]])});
        let list = json!({"act":"list","key":"a"});
        let at = app.config().join(FILE);
        let set = |on: bool| {
            let Ok(Reply::Json(mut settings)) = app.run(crate::Command::Settings) else {
                panic!("settings were expected")
            };
            settings["keepRecents"] = json!(on);
            app.run(serde_json::from_value(json!({"do":"setSettings","settings":settings})).unwrap())
                .unwrap();
        };
        assert_eq!(ask(keep.clone()), json!(true));
        assert_eq!(ask(list.clone())[0]["rows"], json!([["x"]]));
        set(false);
        assert!(!at.exists());
        assert_eq!(ask(keep.clone()), json!(false));
        assert_eq!(ask(list.clone()), json!([]));
        assert!(!at.exists());
        set(true);
        assert_eq!(ask(keep), json!(true));
        app.run(serde_json::from_value(json!({"do":"clearHistory"})).unwrap())
            .unwrap();
        assert!(!at.exists());
        assert_eq!(ask(list), json!([]));
    }
}
