//! Exercise the notebook through the same requests sent by the page.
use ff_broker::{Broker, Command, Event, Places, Reply, Shell};
use ff_core::{FfError, Result};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

struct Folder(PathBuf, Arc<Mutex<Vec<Event>>>);
impl Shell for Folder {
    fn pick_folder(&self) -> Option<PathBuf> {
        Some(self.0.clone())
    }
    fn pick_files(&self, _: bool, _: &[&str]) -> Vec<PathBuf> {
        vec![]
    }
    fn pick_save(&self, name: &str) -> Option<PathBuf> {
        Some(self.0.parent()?.join(name))
    }
    fn clipboard_image(&self) -> Option<(u32, u32, Vec<u8>)> {
        None
    }
    fn open(&self, _: &Path) -> std::io::Result<()> {
        unreachable!()
    }
    fn reveal(&self, _: &Path) -> std::io::Result<()> {
        unreachable!()
    }
    fn open_website(&self) -> std::io::Result<()> {
        unreachable!()
    }
    fn emit(&self, event: Event) {
        self.1.lock().unwrap().push(event);
    }
}

struct Book {
    broker: Arc<Broker>,
    folder: PathBuf,
    events: Arc<Mutex<Vec<Event>>>,
}
impl Book {
    fn new(dir: &Path) -> Self {
        let folder = dir.join("Notes");
        fs::create_dir_all(&folder).unwrap();
        let places = Places {
            worker: dir.join("unused"),
            config: dir.join("settings"),
            cache: dir.join("cache"),
            version: "test".into(),
        };
        let events = Arc::default();
        let shell = Folder(folder.clone(), Arc::clone(&events));
        let broker = Broker::new(Arc::new(shell), places).unwrap();
        Self { broker, folder, events }
    }
    fn ask(&self, ask: Value) -> Result<Value> {
        let command = serde_json::from_value(json!({"do":"notebook","ask":ask})).unwrap();
        match self.broker.run(command)? {
            Reply::Json(v) => Ok(v),
            _ => unreachable!(),
        }
    }
    fn choose(&self) -> Value {
        self.ask(json!({"act":"choose"})).unwrap()
    }
    fn save(&self, note: &Value) -> Result<Value> {
        self.ask(json!({"act":"save","note":note}))
    }
    fn read(&self, note: &Value) -> Result<Value> {
        self.ask(json!({"act":"read","id":note["id"]}))
    }
    fn preview_backup(&self) -> Value {
        let key = &self.ask(json!({"act":"preferences"})).unwrap()["book"];
        self.ask(json!({"act":"previewBackup","book":key})).unwrap()
    }
    fn backup(&self, preview: &Value, name: &str) -> Result<Value> {
        let Reply::Json(choice) = self.broker.run(Command::PickSave { name: name.into() })? else {
            unreachable!()
        };
        self.ask(json!({"act":"backup","token":preview["token"],"grant":choice["grant"]}))
    }
}

fn draft(title: &str) -> Value {
    json!({"title":title,"id":"","revision":"","text":"## Packing\n\n- [ ] A mug\n- [x] Tea\n","modified":0,
        "tags":["tea", "home"],"pinned":true,"links":["sheet-reference"]})
}

#[test]
fn quick_note_survives_a_failed_save_and_restart_until_the_notebook_accepts_it() {
    let dir = tempfile::tempdir().unwrap();
    let first = Book::new(dir.path());
    let copy = dir.path().join("cache/unsaved/quick-note.json");
    let text = "Packing\n\nTea 🫖";
    let (revision, _) = first.broker.quick_draft(Some(("", text.into()))).unwrap().unwrap();
    // This profile has no notebook yet. Neither close nor a second quit can publish the note.
    for _ in 0..2 {
        assert!(first
            .broker
            .finish_quick_note("Packing".into(), text.into(), &revision)
            .is_err());
    }
    first.broker.close();
    drop(first);
    let record: Value = serde_json::from_slice(&fs::read(&copy).unwrap()).unwrap();
    assert_eq!(record, json!({"version":1,"text":text}));
    let next = Book::new(dir.path());
    let (restored, words) = next.broker.quick_draft(None).unwrap().unwrap();
    assert_eq!(words, text);
    assert_eq!(next.choose()["notes"], json!([]));
    assert!(next
        .broker
        .finish_quick_note("Packing".into(), words, &restored)
        .unwrap());
    assert!(fs::read_to_string(next.folder.join("Packing.md"))
        .unwrap()
        .ends_with(text));
    assert!(!copy.exists());
    assert_eq!(next.broker.quick_draft(None).unwrap().unwrap().1, "");
}

#[test]
fn quick_note_discard_only_removes_the_acknowledged_copy() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    let b = &app.broker;
    let (old, _) = b.quick_draft(Some(("", "first".into()))).unwrap().unwrap();
    let (current, _) = b.quick_draft(Some((&old, "second".into()))).unwrap().unwrap();
    assert!(b.quick_draft(Some((&old, "late".into()))).is_err());
    assert!(b.finish_quick_note(String::new(), String::new(), &old).is_err());
    assert!(b.quick_draft(Some((&current, "a".repeat(50_001)))).is_err());
    assert_eq!(b.quick_draft(None).unwrap().unwrap().1, "second");
    assert!(b.finish_quick_note(String::new(), String::new(), &current).unwrap());
    assert_eq!(fs::read_dir(&app.folder).unwrap().count(), 0);
    drop(app);
    assert_eq!(Book::new(dir.path()).broker.quick_draft(None).unwrap().unwrap().1, "");
}

#[test]
fn quick_note_opt_out_clears_the_copy_and_stops_late_writes_across_restarts() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    let (revision, _) = app.broker.quick_draft(Some(("", "first".into()))).unwrap().unwrap();
    let settings = ff_broker::Settings {
        keep_unsaved: false,
        ..Default::default()
    };
    app.broker
        .run(Command::SetSettings {
            settings: Box::new(settings),
            review: None,
        })
        .unwrap();
    assert!(!dir.path().join("cache/unsaved/quick-note.json").exists());
    assert!(app
        .broker
        .quick_draft(Some((&revision, "late".into())))
        .unwrap()
        .is_none());
    drop(app);
    let next = Book::new(dir.path());
    assert!(next.broker.quick_draft(None).unwrap().is_none());
    assert!(next.broker.quick_draft(Some(("", "off".into()))).unwrap().is_none());
    assert!(!dir.path().join("cache/unsaved/quick-note.json").exists());
    next.choose();
    assert!(next.broker.finish_quick_note("Saved".into(), "off".into(), "").unwrap());
    assert!(fs::read_to_string(next.folder.join("Saved.md"))
        .unwrap()
        .ends_with("off"));
}

#[test]
fn quick_note_profiles_leave_unknown_or_damaged_copies_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("cache/unsaved");
    fs::create_dir_all(&root).unwrap();
    let path = root.join("quick-note.json");
    for original in [
        r#"{"version":2,"text":"future"}"#,
        r#"{"version":1,"text":"extra","unknown":true}"#,
        r#"{"version":1,"text":"truncated"#,
    ] {
        fs::write(&path, original).unwrap();
        let app = Book::new(dir.path());
        assert!(app.broker.quick_draft(None).is_err());
        assert!(app.broker.quick_draft(Some(("", "replacement".into()))).is_err());
        assert!(app.broker.finish_quick_note(String::new(), String::new(), "").unwrap());
        app.broker.close_cleanly();
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
    }
}

#[test]
fn normal_markdown_keeps_its_identity_through_renaming_deletion_and_restore() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    assert!(app.ask(json!({"act":"list"})).unwrap().is_null());
    assert!(app.save(&draft("Kitchen")).is_err());
    assert_eq!(app.choose(), json!({"notes":[],"deleted":[],"folderName":"Notes"}));
    let mut first = app.save(&draft("Kitchen")).unwrap();
    let second = app.save(&draft("Kitchen")).unwrap();
    assert_ne!(first["id"], second["id"]);
    assert_eq!(app.read(&first).unwrap(), first);
    let source = fs::read_to_string(app.folder.join("Kitchen.md")).unwrap();
    assert!(source.starts_with("---\n"));
    assert!(source.ends_with(draft("")["text"].as_str().unwrap()));
    assert_eq!(fs::read_dir(&app.folder).unwrap().count(), 2);
    first["title"] = json!("Breakfast");
    first["text"] = json!("\n# Morning tea\n");
    let changed = app.save(&first).unwrap();
    assert!(!app.folder.join("Kitchen.md").exists());
    assert_eq!(changed["id"], first["id"]);
    assert_ne!(changed["revision"], first["revision"]);
    let deleted = app
        .ask(json!({"act":"delete","id":changed["id"],"revision":changed["revision"]}))
        .unwrap();
    assert_eq!(deleted["id"], changed["id"]);
    assert!(app.folder.join("Deleted/Breakfast.md").is_file());
    assert!(app.save(&changed).is_err());
    drop(app);
    let again = Book::new(dir.path());
    let list = again.ask(json!({"act":"list"})).unwrap();
    assert_eq!(list["deleted"][0]["id"], changed["id"]);
    assert_eq!(list["notes"][0]["id"], second["id"]);
    fs::write(again.folder.join("Breakfast.md"), "outside").unwrap();
    let restored = again.ask(json!({"act":"restore","id":changed["id"]})).unwrap();
    assert_eq!(restored["text"], first["text"]);
    assert_eq!(restored["id"], first["id"]);
    assert_eq!(again.read(&restored).unwrap(), restored);
    assert_eq!(
        fs::read_to_string(again.folder.join("Breakfast.md")).unwrap(),
        "outside"
    );
}

#[test]
fn an_outside_edit_or_a_missing_folder_never_gets_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    app.choose();
    let note = app.save(&draft("Cart")).unwrap();
    let file = app.folder.join("Cart.md");
    let changed = fs::read_to_string(&file).unwrap().replace("Tea", "Jam");
    fs::write(&file, &changed).unwrap();
    for answer in [
        app.save(&note),
        app.ask(json!({"act":"delete","id":note["id"],"revision":note["revision"]})),
    ] {
        assert!(matches!(answer, Err(FfError::InputChanged)));
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), changed);
    assert!(app.read(&note).unwrap()["text"].as_str().unwrap().contains("Jam"));
    fs::rename(&app.folder, dir.path().join("moved")).unwrap();
    assert!(app.ask(json!({"act":"list"})).is_err());
    assert!(app.save(&draft("Other")).is_err());
    assert!(!app.folder.exists());
}

#[test]
fn a_large_notebook_searches_text_past_the_preview_line() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    for i in 0..10_000 {
        fs::write(app.folder.join(format!("{i}.md")), format!("Heading\nNumber {i}")).unwrap();
    }
    let list = app.choose();
    assert_eq!(list["notes"].as_array().unwrap().len(), 10_000);
    let found = app.ask(json!({"act":"search","query":"NUMBER 8723"})).unwrap();
    assert_eq!(found["notes"].as_array().unwrap().len(), 1);
    assert_eq!(found["notes"][0]["text"], "Heading");
    assert_eq!(app.read(&found["notes"][0]).unwrap()["text"], "Heading\nNumber 8723");
}

#[test]
fn a_saved_note_survives_abrupt_exit_and_a_partial_sibling_file() {
    const CHILD: &str = "QUIREHUT_TEST_NOTE_DIR";
    if let Some(dir) = std::env::var_os(CHILD) {
        let app = Book::new(Path::new(&dir));
        app.choose();
        let mut note = app.save(&draft("")).unwrap();
        note["text"] = json!("## First entry\n\n中文\n");
        app.save(&note).unwrap();
        fs::write(app.folder.join(".interrupted.tmp"), "---\nquire").unwrap();
        std::process::exit(0);
    }
    let dir = tempfile::tempdir().unwrap();
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .env(CHILD, dir.path())
        .args([
            "--exact",
            "a_saved_note_survives_abrupt_exit_and_a_partial_sibling_file",
        ])
        .status()
        .unwrap();
    assert!(child.success());
    let app = Book::new(dir.path());
    let list = app.ask(json!({"act":"list"})).unwrap();
    assert_eq!(list["notes"].as_array().unwrap().len(), 1);
    assert_eq!(app.read(&list["notes"][0]).unwrap()["text"], "## First entry\n\n中文\n");
}

#[test]
fn only_generated_picture_references_work() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    app.choose();
    let pixel="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
    let reference = app.ask(json!({"act":"asset","data":pixel})).unwrap();
    assert!(reference.as_str().unwrap().starts_with("assets/"));
    assert!(app.folder.join(reference.as_str().unwrap()).is_file());
    assert_eq!(app.ask(json!({"act":"image","reference":reference})).unwrap(), pixel);
    let opened = app.ask(json!({"act":"openPicture","reference":reference})).unwrap();
    assert!(opened["handle"].is_string(), "{opened}");
    assert!(opened["error"].is_null(), "{opened}");
    for input in [
        "assets/../Cart.md",
        "../secret",
        "https://example.invalid",
        "assets/other.png",
    ] {
        assert!(app.ask(json!({"act":"image","reference":input})).is_err());
        assert!(app.ask(json!({"act":"openPicture","reference":input})).is_err());
    }
    assert!(app
        .ask(json!({"act":"asset","data":"data:image/png;base64,SGVsbG8="}))
        .is_err());
    assert!(app.ask(json!({"act":"read","id":"../secret"})).is_err());
    assert!(serde_json::from_value::<Command>(json!({"do":"notebook","ask":{"act":"choose","path":"other"}})).is_err());
    let note = app.save(&draft("../Outside")).unwrap();
    assert!(app.read(&note).is_ok());
    assert!(!dir.path().join("Outside.md").exists());
}

#[test]
fn a_backup_reopens_in_a_clean_profile_with_only_saved_notes_and_their_pictures() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    app.choose();
    let pixel = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
    let image = || app.ask(json!({"act":"asset","data":pixel})).unwrap();
    let picture = image();
    let reference = picture.as_str().unwrap();
    let unused = image();
    let mut note = app.save(&draft("Plans")).unwrap();
    note["text"] = json!(format!(
        "![one]({reference})\n![two]({reference})\n![outside](../other.png)"
    ));
    let saved = app.save(&note).unwrap();
    let foreign = "\u{feff}---\r\nkind: fact\r\n---\r\n[[Plans]]\r\n";
    fs::write(app.folder.join("Read me.md"), foreign).unwrap();
    fs::create_dir(app.folder.join("Deleted")).unwrap();
    for name in [
        "Deleted/Old.md",
        ".private.md",
        "credentials.json",
        ".note-saving-01.md",
    ] {
        fs::write(app.folder.join(name), "private").unwrap();
    }
    fs::write(app.folder.join("Unreadable.md"), [0xff]).unwrap();
    let preview = app.preview_backup();
    assert_eq!(preview["names"], json!(["Plans.md", "Read me.md"]));
    assert_eq!(preview["notes"], 2);
    assert_eq!(preview["pictures"], 1);
    assert_eq!(preview["unread"], 1);
    assert!(!preview.to_string().contains("outside"));
    assert!(!preview.to_string().contains(dir.path().to_str().unwrap()));
    app.backup(&preview, "Notes.zip").unwrap();
    assert_eq!(app.backup(&preview, "Again.zip"), Err(FfError::InputChanged));
    let fresh = Book::new(&dir.path().join("fresh"));
    let report =
        ff_export::archive::extract_archive(&dir.path().join("Notes.zip"), &fresh.folder, None, &Default::default())
            .unwrap();
    // Two notes, one picture and the list of contents.
    assert_eq!(report.extracted_files, 4);
    let list = fs::read(fresh.folder.join("contents.json")).unwrap();
    assert_eq!(preview["bytes"], report.bytes_written - list.len() as u64);
    assert!(!String::from_utf8(list).unwrap().to_lowercase().contains("quirehut"));
    assert_eq!(fresh.choose()["notes"].as_array().unwrap().len(), 2);
    assert_eq!(fresh.read(&saved).unwrap()["text"], saved["text"]);
    assert_eq!(fs::read_to_string(fresh.folder.join("Read me.md")).unwrap(), foreign);
    assert_eq!(fresh.ask(json!({"act":"image","reference":reference})).unwrap(), pixel);
    assert!(!fresh.folder.join(unused.as_str().unwrap()).exists());
    assert_eq!(app.read(&saved).unwrap(), saved);
}

#[test]
fn a_backup_refuses_a_stale_review_a_wrong_grant_and_an_existing_file() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    app.choose();
    let path = app.folder.join("One.md");
    fs::write(&path, "first").unwrap();
    assert_eq!(
        app.ask(json!({"act":"previewBackup","book":"another"})),
        Err(FfError::InputChanged)
    );
    let preview = app.preview_backup();
    let Reply::Json(folder) = app.broker.run(Command::PickFolder).unwrap() else {
        unreachable!()
    };
    assert!(app
        .ask(json!({"act":"backup","token":preview["token"],"grant":folder["grant"]}))
        .is_err());
    let modified = path.metadata().unwrap().modified().unwrap();
    fs::write(&path, "other").unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    assert_eq!(app.backup(&preview, "New.zip"), Err(FfError::InputChanged));
    let preview = app.preview_backup();
    fs::write(app.folder.join("Two.md"), "new").unwrap();
    assert_eq!(app.backup(&preview, "New.zip"), Err(FfError::InputChanged));
    assert!(!dir.path().join("New.zip").exists());
    let previous = dir.path().join("Old.zip");
    fs::write(&previous, "keep").unwrap();
    assert_eq!(
        app.backup(&app.preview_backup(), "Old.zip"),
        Err(FfError::DestinationExists)
    );
    assert_eq!(fs::read_to_string(previous).unwrap(), "keep");
    assert!(app.backup(&app.preview_backup(), "New.md").is_err());
    let preview = app.preview_backup();
    app.choose();
    assert_eq!(app.backup(&preview, "New.zip"), Err(FfError::InputChanged));
}

#[cfg(unix)]
#[test]
fn a_backup_never_follows_a_link_even_when_a_picture_folder_changes_after_review() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    app.choose();
    let secret = dir.path().join("Other.md");
    fs::write(&secret, "outside").unwrap();
    symlink(&secret, app.folder.join("Link.md")).unwrap();
    fs::hard_link(&secret, app.folder.join("Hard.md")).unwrap();
    let name = "0123456789abcdef0123456789abcdef.png";
    fs::write(app.folder.join("One.md"), format!("![photo](assets/{name})")).unwrap();
    let assets = app.folder.join("assets");
    fs::create_dir(&assets).unwrap();
    fs::write(assets.join(name), b"\x89PNG\r\n\x1a\n").unwrap();
    let preview = app.preview_backup();
    assert_eq!(preview["unread"], 2);
    assert_eq!(preview["pictures"], 1);
    let moved = dir.path().join("outside");
    fs::rename(&assets, &moved).unwrap();
    symlink(moved, assets).unwrap();
    assert_eq!(app.backup(&preview, "New.zip"), Err(FfError::InputChanged));
    assert!(!dir.path().join("New.zip").exists());
    let next = app.preview_backup();
    assert_eq!(next["pictures"], 0);
    assert_eq!(next["missing"], 1);
    assert_eq!(next["names"], json!(["One.md"]));
}

#[cfg(unix)]
#[test]
fn a_backup_that_runs_out_of_space_leaves_no_partial_zip() {
    const CHILD: &str = "QUIREHUT_TEST_BACKUP_LIMIT";
    if let Some(dir) = std::env::var_os(CHILD) {
        let app = Book::new(Path::new(&dir));
        app.choose();
        let preview = app.preview_backup();
        assert_eq!(preview["notes"], 4);
        assert!(app.backup(&preview, "Copy.zip").is_err());
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let notes = dir.path().join("Notes");
    fs::create_dir(&notes).unwrap();
    // Each staged note fits, but the ZIP cannot fit once it holds all four.
    let text = "x".repeat(24 << 10);
    for i in 0..4 {
        fs::write(notes.join(format!("{i}.md")), &text).unwrap();
    }
    let out = std::process::Command::new("sh")
        .args(["-c", "trap '' XFSZ; ulimit -f 64; exec \"$0\" \"$@\""])
        .arg(std::env::current_exe().unwrap())
        .args(["--exact", "a_backup_that_runs_out_of_space_leaves_no_partial_zip"])
        .env(CHILD, dir.path())
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
    assert!(!dir.path().join("Copy.zip").exists());
    for i in 0..4 {
        assert_eq!(fs::read_to_string(notes.join(format!("{i}.md"))).unwrap(), text);
    }
}

#[test]
fn a_note_is_found_by_the_words_in_its_pictures() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    app.choose();
    let pixel="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
    let reference = app.ask(json!({"act":"asset","data":pixel})).unwrap();
    let mut note = draft("Harbour");
    note["text"] = json!(format!("Our day out\n\n![Boat]({})\n", reference.as_str().unwrap()));
    let note = app.save(&note).unwrap();
    let words = |words: Option<&str>| {
        let mut ask = json!({"act":"pictureWords","reference":reference});
        if let Some(words) = words {
            ask["words"] = json!(words);
        }
        app.ask(ask).unwrap()
    };
    assert_eq!(words(None), false);
    assert_eq!(words(Some("  Ticket office\nFerry to Doolin 9:30  ")), true);
    let found = |app: &Book, query: &str| app.ask(json!({"act":"search","query":query})).unwrap();
    let list = found(&app, "doolin");
    assert_eq!(list["notes"].as_array().unwrap().len(), 1);
    let id = list["notes"][0]["id"].as_str().unwrap();
    assert_eq!(list["facts"][id]["hit"], "In a picture: Ferry to Doolin 9:30");
    assert!(found(&app, "galway")["notes"].as_array().unwrap().is_empty());
    // The words of the note itself come first, and the folder of the notes holds nothing new.
    assert_eq!(found(&app, "day out")["facts"][id]["hit"], "Our day out");
    assert_eq!(std::fs::read_dir(app.folder.join("assets")).unwrap().count(), 1);
    assert_eq!(app.read(&note).unwrap()["text"], note["text"]);
    // They are there after the application was closed.
    let app = Book::new(dir.path());
    assert_eq!(found(&app, "doolin")["notes"].as_array().unwrap().len(), 1);
    // A picture that was replaced or deleted takes its words with it.
    let count = |app: &Book| found(app, "doolin")["notes"].as_array().unwrap().len();
    let picture = app.folder.join(reference.as_str().unwrap());
    let bytes = fs::read(&picture).unwrap();
    let aside = dir.path().join("aside");
    fs::rename(&app.folder, &aside).unwrap();
    let away = Book::new(dir.path());
    fs::remove_dir(&app.folder).unwrap();
    assert!(away.ask(json!({"act":"list"})).is_err());
    fs::rename(&aside, &app.folder).unwrap();
    assert_eq!(count(&Book::new(dir.path())), 1, "a drive that was not connected");
    fs::write(&picture, [&bytes[..], b"other"].concat()).unwrap();
    let app = Book::new(dir.path());
    assert_eq!(count(&app), 0);
    let ask = |more: Value| {
        let mut ask = json!({"act":"pictureWords","reference":reference});
        ask.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        ask
    };
    assert_eq!(app.ask(ask(json!({}))).unwrap(), false);
    app.ask(ask(json!({"words":"Doolin"}))).unwrap();
    let stored = dir.path().join("settings/note-pictures.json");
    assert!(fs::read_to_string(&stored).unwrap().contains("Doolin"));
    fs::remove_file(&picture).unwrap();
    let app = Book::new(dir.path());
    found(&app, "x");
    assert!(!fs::read_to_string(&stored).unwrap().contains("Doolin"));
    let outside = json!({"act":"pictureWords","reference":"assets/../Cart.md","words":"x"});
    assert!(app.ask(outside).is_err());
}

#[test]
fn a_dropped_picture_is_copied_and_anything_else_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    app.choose();
    let drop = |name: &str, bytes: &[u8]| {
        fs::write(dir.path().join(name), bytes).unwrap();
        app.broker.dropped(vec![dir.path().join(name)]);
        let last = serde_json::to_value(app.events.lock().unwrap().last().unwrap()).unwrap();
        let handle = find(&last, "handle").unwrap();
        (json!({"act":"keepPicture","handle":handle}), dir.path().join(name))
    };
    let png = b"\x89PNG\r\n\x1a\nrest";
    let (ask, from) = drop("Bed.png", png);
    let kept = app.ask(ask).unwrap();
    assert!(kept.as_str().unwrap().starts_with("assets/"));
    assert_eq!(fs::read(app.folder.join(kept.as_str().unwrap())).unwrap(), png);
    assert_eq!(fs::read(from).unwrap(), png);
    assert!(app.ask(drop("Words.png", b"<svg onload='x'/>").0).is_err());
    let mut large = png.to_vec();
    large.resize((8 << 20) + 1, 0);
    assert!(app.ask(drop("Large.png", &large).0).is_err());
    // A file that became another one since it was dropped is not taken.
    let (ask, from) = drop("Changed.png", png);
    fs::write(&from, b"\x89PNG\r\n\x1a\nother words").unwrap();
    assert!(app.ask(ask).is_err());
    assert!(app.ask(json!({"act":"keepPicture","handle":"/etc/hostname"})).is_err());
    assert_eq!(fs::read_dir(app.folder.join("assets")).unwrap().count(), 1);
}

fn find(value: &Value, key: &str) -> Option<Value> {
    match value {
        Value::Object(map) => map
            .get(key)
            .cloned()
            .or_else(|| map.values().find_map(|v| find(v, key))),
        Value::Array(list) => list.iter().find_map(|v| find(v, key)),
        _ => None,
    }
}

#[cfg(unix)]
#[test]
fn symlinks_and_read_only_folders_are_never_written_through() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    let out = dir.path().join("outside.md");
    fs::write(&out, "secret").unwrap();
    symlink(&out, app.folder.join("outside.md")).unwrap();
    assert!(app.choose()["notes"].as_array().unwrap().is_empty());
    let note = app.save(&draft("Plans")).unwrap();
    symlink(dir.path(), app.folder.join("Deleted")).unwrap();
    assert!(app
        .ask(json!({"act":"delete","id":note["id"],"revision":note["revision"]}))
        .is_err());
    let mode = app.folder.metadata().unwrap().permissions();
    fs::set_permissions(&app.folder, fs::Permissions::from_mode(0o555)).unwrap();
    let result = app.save(&draft("Read only"));
    fs::set_permissions(&app.folder, mode).unwrap();
    assert!(result.is_err());
    assert_eq!(fs::read_to_string(out).unwrap(), "secret");
}

#[test]
fn an_interrupted_replace_keeps_both_the_staged_text_and_the_original() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    app.choose();
    let original = app.save(&draft("Kitchen")).unwrap();
    // Simulate exit after a complete sync, before the final replacement.
    let bytes = fs::read_to_string(app.folder.join("Kitchen.md"))
        .unwrap()
        .replace("Tea", "Coffee");
    let staged = format!(".note-saving-{}-{}.md", "a".repeat(32), bytes.len());
    fs::write(app.folder.join(staged), bytes).unwrap();
    drop(app);
    let next = Book::new(dir.path());
    let list = next.ask(json!({"act":"list"})).unwrap();
    let copy = list["notes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] != original["id"])
        .unwrap();
    assert_eq!(next.read(&original).unwrap()["text"], original["text"]);
    let recovered = next.read(copy).unwrap();
    assert!(recovered["text"].as_str().unwrap().contains("Coffee"));
    assert_eq!(next.save(&recovered).unwrap()["id"], copy["id"]);
    assert_eq!(next.read(&original).unwrap()["text"], original["text"]);
}

#[test]
fn a_change_to_a_note_of_another_program_stays_in_its_file_and_keeps_the_first_text() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    let original = "---\ntitle: Rain\n---\n\n**Very wet**";
    let path = app.folder.join("Weather.md");
    fs::write(&path, original).unwrap();
    let mut note = app.read(&app.choose()["notes"][0]).unwrap();
    assert_eq!(note["text"], original);
    let place = note["id"].clone();
    let mut ids = vec![];
    for i in 0..60 {
        note["text"] = json!(format!("---\ntitle: Rain\n---\n\nOn day {i}"));
        note = app.save(&note).unwrap();
        ids.push(note["id"].clone());
    }
    // Its place on the disk was only a name until the first save. From then on it has one of its own.
    ids.dedup();
    assert_eq!(ids.len(), 1);
    let id = ids.remove(0);
    assert_ne!(id, place);
    assert_eq!(app.ask(json!({"act":"read","id":place})).unwrap(), note);
    // Our line stands among those of the other program, which still finds its own.
    let source = fs::read_to_string(&path).unwrap();
    assert!(!source.to_ascii_lowercase().contains("quirehut"));
    assert!(source.starts_with("---\nnote: {\"id\":"));
    assert!(source.ends_with("}\ntitle: Rain\n---\n\nOn day 59"));
    let left = || {
        fs::read_dir(&app.folder)
            .unwrap()
            .filter(|f| f.as_ref().unwrap().path().extension().is_some())
            .count()
    };
    assert_eq!(left(), 1);
    // Many later versions never push out the text from before the first change.
    let versions = app.ask(json!({"act":"versions","id":id})).unwrap();
    let first = versions.as_array().unwrap().last().unwrap()["key"].clone();
    let mut old = app.ask(json!({"act":"readVersion","id":id,"key":first})).unwrap();
    assert_eq!(old["text"], original);
    old["revision"] = note["revision"].clone();
    assert_eq!(app.save(&old).unwrap()["text"], original);
    assert_eq!(left(), 1);
}

#[test]
fn a_thousand_foreign_notes_stay_a_thousand_files_with_their_words() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    let text = |i: usize| match i % 5 {
        0 => format!("# Note {i}\r\n\r\nWords\r\n"),
        1 => format!("---\r\ntags: [a]\r\n---\r\nWords {i}"),
        2 => format!("---\n---\nWords {i}\n"),
        3 => format!("---\nnote: mine\n---\nWords {i}\n"),
        _ => format!("\u{feff}Words {i}"),
    };
    for i in 0..1000 {
        fs::write(app.folder.join(format!("Note {i}.md")), text(i)).unwrap();
    }
    for item in app.choose()["notes"].as_array().unwrap() {
        let mut note = app.read(item).unwrap();
        note["text"] = json!(format!("{}!", note["text"].as_str().unwrap()));
        let saved = app.save(&note).unwrap();
        assert_eq!(saved["text"], note["text"]);
        assert_eq!(app.read(&saved).unwrap(), saved);
    }
    let files = fs::read_dir(&app.folder)
        .unwrap()
        .filter(|f| f.as_ref().unwrap().file_type().unwrap().is_file());
    assert_eq!(files.count(), 1000);
    let again = Book::new(dir.path());
    for item in again.ask(json!({"act":"list"})).unwrap()["notes"].as_array().unwrap() {
        let i = item["title"].as_str().unwrap()["Note ".len()..].parse().unwrap();
        assert_eq!(again.read(item).unwrap()["text"], format!("{}!", text(i)));
        let source = fs::read_to_string(again.folder.join(format!("Note {i}.md"))).unwrap();
        assert_eq!(source.contains("\r\n"), i % 5 < 2);
        assert_eq!(
            source.replace("\r\n", "").contains('\n'),
            i % 5 > 1,
            "one kind of line end"
        );
    }
}

fn names(list: &Value) -> Vec<String> {
    let mut names: Vec<String> = list["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["title"].as_str().unwrap().to_owned())
        .collect();
    names.sort();
    names
}
fn titled(list: &Value, title: &str) -> Value {
    let all = list["notes"].as_array().unwrap();
    all.iter().find(|n| n["title"] == title).unwrap().clone()
}
fn history(app: &Book, note: &Value) -> Vec<String> {
    let list = app.ask(json!({"act":"versions","id":note["id"]})).unwrap();
    let read = |v: &Value| {
        app.ask(json!({"act":"readVersion","id":note["id"],"key":v["key"]}))
            .unwrap()
    };
    let mut texts: Vec<String> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|v| read(v)["text"].as_str().unwrap().to_owned())
        .collect();
    texts.sort();
    texts
}

#[test]
fn an_unavailable_desktop_leaves_the_reminder_due_without_repeating_the_alert() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    let reminders = |ask: Value| {
        let command = serde_json::from_value(json!({"do":"reminders","ask":ask})).unwrap();
        match app.broker.run(command).unwrap() {
            Reply::Json(v) => v,
            _ => unreachable!(),
        }
    };
    let mut reminder = json!({"id":"a","note":null,"title":"Private","date":"2026-04-04","time":null,"zone":"UTC",
        "repeat":"daily","state":"waiting","laterUntil":null,"shown":[]});
    assert_eq!(reminders(json!({"act":"save","reminder":reminder})), reminder);
    reminder["state"] = json!("due");
    reminder["shown"] = json!(["2026-04-04"]);
    let ring = json!({"act":"show","reminder":reminder});
    let first = reminders(ring.clone());
    assert_eq!(first["desktopAlert"], "unavailable");
    assert!(first["desktopId"].is_number());
    assert!(reminders(ring.clone()).is_null());
    assert_eq!(reminders(json!({"act":"list"}))[0], reminder);

    reminder["state"] = json!("waiting");
    reminders(json!({"act":"save","reminder":reminder}));
    assert!(reminders(ring.clone()).is_null());
    reminder["laterUntil"] = json!(u64::MAX);
    reminders(json!({"act":"save","reminder":reminder}));
    assert!(reminders(ring.clone()).is_null());
    assert_eq!(reminders(json!({"act":"list"}))[0], reminder);
    reminder["laterUntil"] = json!(1);
    reminders(json!({"act":"save","reminder":reminder}));
    let second = reminders(ring.clone());
    assert_eq!(second["desktopAlert"], "unavailable");
    assert_ne!(second["desktopId"], first["desktopId"]);
    assert!(reminders(ring).is_null());
}

#[test]
fn reminders_and_links_follow_a_foreign_note_to_its_own_id() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    fs::write(app.folder.join("Alpha.md"), "First").unwrap();
    let mut alpha = app.read(&app.choose()["notes"][0]).unwrap();
    let place = alpha["id"].clone();
    let mut other = draft("Other");
    let link = |id: &Value| json!({"version":1,"note":id,"alias":"Alpha"}).to_string();
    other["links"] = json!([link(&place), "something else"]);
    let other = app.save(&other).unwrap();
    let reminders = |ask: Value| {
        let command = serde_json::from_value(json!({"do":"reminders","ask":ask})).unwrap();
        match app.broker.run(command).unwrap() {
            Reply::Json(v) => v,
            _ => unreachable!(),
        }
    };
    for (id, note) in [("a", &place), ("b", &other["id"])] {
        reminders(
            json!({"act":"save","reminder":{"id":id,"note":note,"title":"Read","date":"2099-04-04",
            "time":null,"zone":"UTC","repeat":"once","state":"waiting","laterUntil":null,"shown":[]}}),
        );
    }
    alpha["text"] = json!("Second");
    let saved = app.save(&alpha).unwrap();
    assert_ne!(saved["id"], place);
    let list = reminders(json!({"act":"list"}));
    assert_eq!(list[0]["note"], saved["id"]);
    assert_eq!(list[1]["note"], other["id"]);
    let other = app.read(&other).unwrap();
    let links = other["links"].as_array().unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(links[0].as_str().unwrap()).unwrap()["note"],
        saved["id"]
    );
    assert_eq!(links[1], "something else");
    assert_eq!(history(&app, &saved), ["First"]);
}

#[test]
fn a_reminder_that_is_saved_with_the_first_id_of_its_note_gets_the_new_one() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    fs::write(app.folder.join("Task.md"), "- [ ] Bins [[Old]]").unwrap();
    let list = app.choose();
    let place = list["notes"][0]["id"].clone();
    let mut old = draft("Old");
    old["text"] = json!("words");
    let mut old = app.save(&old).unwrap();
    let reminders = |ask: Value| {
        let command = serde_json::from_value(json!({"do":"reminders","ask":ask})).unwrap();
        match app.broker.run(command).unwrap() {
            Reply::Json(v) => v,
            _ => unreachable!(),
        }
    };
    let mut reminder = json!({"id":"a","note":place,"title":"Bins","date":"2099-04-04","time":null,"zone":"UTC",
        "repeat":"once","state":"waiting","laterUntil":null,"shown":[]});
    reminders(json!({"act":"save","reminder":reminder}));
    old["title"] = json!("New");
    let old = app.save(&old).unwrap();
    // The note gets its own id because a link in it changes. The page only knows the first one.
    let changed = app
        .ask(json!({"act":"relink","id":old["id"],"from":"Old","to":"New"}))
        .unwrap();
    let id = changed["changed"][0].clone();
    assert_ne!(id, place);
    reminder["laterUntil"] = json!(5000);
    assert_eq!(reminders(json!({"act":"save","reminder":reminder}))["note"], id);
    let kept = reminders(json!({"act":"list"}));
    assert_eq!((&kept[0]["note"], &kept[0]["laterUntil"]), (&id, &json!(5000)));
}

#[test]
fn many_reminders_do_not_slow_down_a_new_title() {
    let time = |many: usize| {
        let dir = tempfile::tempdir().unwrap();
        let app = Book::new(dir.path());
        app.choose();
        let mut index = app.save(&draft("Index")).unwrap();
        for i in 0..150 {
            fs::write(app.folder.join(format!("N{i}.md")), "see [[Index]]\n").unwrap();
        }
        app.ask(json!({"act":"list"})).unwrap();
        let reminders: Vec<Value> = (0..many)
            .map(|i| {
                json!({"id":format!("r{i}"),"note":"0123456789abcdef0123456789abcdef","title":"Read","date":"2099-04-04",
                "time":null,"zone":"UTC","repeat":"once","state":"waiting","laterUntil":null,"shown":[]})
            })
            .collect();
        let file = dir.path().join("settings/reminders.json");
        fs::write(file, serde_json::to_vec(&reminders).unwrap()).unwrap();
        index["title"] = json!("Contents");
        let index = app.save(&index).unwrap();
        let start = std::time::Instant::now();
        let done = app
            .ask(json!({"act":"relink","id":index["id"],"from":"Index","to":"Contents"}))
            .unwrap();
        assert_eq!(done["changed"].as_array().unwrap().len(), 150);
        start.elapsed()
    };
    // Reading the list for every note takes over fifteen seconds more, and reading it once well under one. The rest is
    // the time that the disk needs for 150 notes, which differs a lot between computers.
    let (without, with) = (time(0), time(3000));
    assert!(
        with < without * 2 + std::time::Duration::from_secs(4),
        "{without:?} {with:?}"
    );
}

#[test]
fn a_new_file_in_the_place_of_a_saved_note_hides_nothing_and_has_no_history() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    // The disk gives the place of a replaced file to the next one. This is what earlier versions left behind.
    fs::write(app.folder.join("N.md"), "New words").unwrap();
    let place = app.choose()["notes"][0]["id"].as_str().unwrap().to_owned();
    let head = |title: &str| {
        format!(
            "---\nnote: {{\"id\":\"{place}\",\"title\":\"{title}\",\"tags\":[],\"pinned\":false,\"links\":[]}}\n---\n"
        )
    };
    fs::write(app.folder.join("Alpha.md"), format!("{}Own words", head("Alpha"))).unwrap();
    let versions = app.folder.join(".versions").join(&place);
    fs::create_dir_all(&versions).unwrap();
    let first = versions.join(format!("snapshot-{}.md", "0".repeat(32)));
    fs::write(&first, format!("{}Before", head("Alpha"))).unwrap();
    for _ in 0..2 {
        // It makes no difference whether the notebook was open before.
        let next = Book::new(dir.path());
        for app in [&app, &next] {
            let list = app.ask(json!({"act":"list"})).unwrap();
            assert_eq!(names(&list), ["Alpha", "N"]);
            assert_eq!(list["unread"], Value::Null);
            assert_eq!(titled(&list, "Alpha")["id"], place);
            assert_eq!(app.read(&titled(&list, "Alpha")).unwrap()["text"], "Own words");
            assert_eq!(app.read(&titled(&list, "N")).unwrap()["text"], "New words");
            assert_eq!(history(app, &titled(&list, "Alpha")), ["Before"]);
            assert!(history(app, &titled(&list, "N")).is_empty());
        }
    }
    let list = app.ask(json!({"act":"list"})).unwrap();
    let mut new = app.read(&titled(&list, "N")).unwrap();
    new["text"] = json!("New words!");
    let new = app.save(&new).unwrap();
    let next = Book::new(dir.path());
    let list = next.ask(json!({"act":"list"})).unwrap();
    assert_eq!(names(&list), ["Alpha", "N"]);
    assert_eq!(titled(&list, "N")["id"], new["id"]);
    assert_eq!(history(&next, &new), ["New words"]);
    assert_eq!(history(&next, &titled(&list, "Alpha")), ["Before"]);
}

#[test]
fn two_saved_notes_with_one_id_are_both_shown_and_get_their_own_histories() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    let id = "ab".repeat(16);
    let file = |title: &str, text: &str| {
        format!("---\nnote: {{\"id\":\"{id}\",\"title\":\"{title}\",\"tags\":[],\"pinned\":false,\"links\":[]}}\n---\n{text}")
    };
    fs::write(app.folder.join("Alpha.md"), file("Alpha", "Alpha now")).unwrap();
    fs::write(app.folder.join("New.md"), file("New", "New now")).unwrap();
    let versions = app.folder.join(".versions").join(&id);
    fs::create_dir_all(&versions).unwrap();
    for (key, title, text) in [
        ("0", "Alpha", "Alpha 1"),
        ("1", "Alpha", "Alpha 2"),
        ("2", "New", "New 1"),
    ] {
        let name = format!("snapshot-{}.md", key.repeat(32));
        fs::write(versions.join(name), file(title, text)).unwrap();
    }
    let list = app.choose();
    assert_eq!(names(&list), ["Alpha", "New"]);
    let (alpha, new) = (titled(&list, "Alpha"), titled(&list, "New"));
    assert_ne!(alpha["id"], new["id"]);
    assert_eq!(history(&app, &alpha), ["Alpha 1", "Alpha 2"]);
    assert_eq!(history(&app, &new), ["New 1"]);
    // The one that stands aside can be deleted, brought back and saved as any other.
    let aside = if alpha["id"] == id { &new } else { &alpha };
    let gone = app
        .ask(json!({"act":"delete","id":aside["id"],"revision":aside["revision"]}))
        .unwrap();
    assert_eq!(names(&app.ask(json!({"act":"list"})).unwrap()).len(), 1);
    app.ask(json!({"act":"restore","id":gone["id"]})).unwrap();
    for title in ["Alpha", "New"] {
        let list = app.ask(json!({"act":"list"})).unwrap();
        let mut note = app.read(&titled(&list, title)).unwrap();
        note["text"] = json!(format!("{title} later"));
        app.save(&note).unwrap();
    }
    let next = Book::new(dir.path());
    let list = next.ask(json!({"act":"list"})).unwrap();
    assert_eq!(names(&list), ["Alpha", "New"]);
    assert_eq!(
        history(&next, &titled(&list, "Alpha")),
        ["Alpha 1", "Alpha 2", "Alpha now"]
    );
    assert_eq!(history(&next, &titled(&list, "New")), ["New 1", "New now"]);
}

#[cfg(unix)]
#[test]
fn a_folder_in_trouble_for_a_moment_keeps_the_open_note_savable() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    app.choose();
    let mut note = app.save(&draft("Cart")).unwrap();
    std::os::unix::fs::symlink(dir.path(), app.folder.join("Deleted")).unwrap();
    assert!(app.ask(json!({"act":"list"})).is_err());
    for text in ["While it lasts", "And after it"] {
        note["text"] = json!(text);
        note = app.save(&note).unwrap();
        assert_eq!(app.read(&note).unwrap()["text"], text);
        let _ = fs::remove_file(app.folder.join("Deleted"));
    }
    assert_eq!(app.ask(json!({"act":"list"})).unwrap()["notes"][0]["id"], note["id"]);
}

#[test]
fn the_properties_of_another_program_stay_the_first_thing_in_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    let files = [
        ("A", "\u{feff}---\r\ntags: [x]\r\n---\r\nWords"),
        ("B", "---\nnote: my own field\ntags: [x]\n---\nWords"),
        ("C", "---\nnote : {\"id\": 1}\nnote-entry: mine\n---\nWords"),
        ("D", "\u{feff}Words"),
    ];
    for (name, text) in files {
        fs::write(app.folder.join(format!("{name}.md")), text).unwrap();
    }
    let list = app.choose();
    for (name, text) in files {
        let mut note = app.read(&titled(&list, name)).unwrap();
        assert_eq!(note["text"], text);
        for _ in 0..2 {
            note["pinned"] = json!(!note["pinned"].as_bool().unwrap());
            note = app.save(&note).unwrap();
            assert_eq!(note["text"], text);
        }
        note["title"] = json!(format!("{name}2"));
        note = app.save(&note).unwrap();
        let source = fs::read_to_string(app.folder.join(format!("{name}2.md"))).unwrap();
        assert_eq!(source.matches('\u{feff}').count(), text.matches('\u{feff}').count());
        assert_eq!(source.starts_with('\u{feff}'), text.starts_with('\u{feff}'));
        if ["A", "B"].contains(&name) {
            // One block, with everything the other program wrote in it.
            assert_eq!(
                source
                    .lines()
                    .filter(|l| l.trim_start_matches('\u{feff}') == "---")
                    .count(),
                2
            );
            let block = source.split("---").nth(1).unwrap();
            assert!(block.contains("tags: [x]"));
            assert!(name == "A" || block.contains("note: my own field") && block.contains("note-entry: {"));
        }
    }
    let again = Book::new(dir.path());
    let list = again.ask(json!({"act":"list"})).unwrap();
    for (name, text) in files {
        assert_eq!(again.read(&titled(&list, &format!("{name}2"))).unwrap()["text"], text);
    }
}

#[test]
fn one_file_that_cannot_be_read_does_not_hide_the_others() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    app.choose();
    let note = app.save(&draft("Cart")).unwrap();
    fs::copy(app.folder.join("Cart.md"), app.folder.join("A.md")).unwrap();
    fs::write(app.folder.join("Broken.md"), [0xff, 0xfe, 0]).unwrap();
    fs::write(app.folder.join("Fine.md"), "Words").unwrap();
    let list = app.ask(json!({"act":"list"})).unwrap();
    assert_eq!(list["unread"], 2);
    assert_eq!(list["notes"].as_array().unwrap().len(), 2);
    // The note that was there first is still the one that is written, never its copy.
    assert_eq!(app.save(&note).unwrap()["id"], note["id"]);
    assert_eq!(list["facts"][note["id"].as_str().unwrap()], json!({"open":1,"done":1}));
}

#[test]
fn a_changed_file_is_read_again_and_an_unchanged_one_is_not_needed() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    let write = |name: &str, text: &str, back: u64| {
        fs::write(app.folder.join(name), text).unwrap();
        let file = fs::File::options().write(true).open(app.folder.join(name)).unwrap();
        file.set_modified(old - std::time::Duration::from_secs(back)).unwrap();
    };
    write("One.md", "first", 0);
    write("Two.md", "other", 0);
    app.choose();
    write("One.md", "again", 1);
    let find = |q: &str| app.ask(json!({"act":"search","query":q})).unwrap()["notes"].clone();
    app.ask(json!({"act":"list"})).unwrap();
    assert_eq!(find("again")[0]["title"], "One");
    assert_eq!(find("first"), json!([]));
    assert_eq!(find("other")[0]["title"], "Two");
    fs::remove_file(app.folder.join("Two.md")).unwrap();
    app.ask(json!({"act":"list"})).unwrap();
    assert_eq!(find("other"), json!([]));
}

#[test]
fn a_new_title_keeps_the_links_to_a_note_and_only_those() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    app.choose();
    let make = |title: &str, text: &str, links: Value| {
        let mut n = draft(title);
        n["text"] = json!(text);
        n["links"] = links;
        app.save(&n).unwrap()
    };
    let to = |note: &Value, alias: &str| json!(json!({"version":1,"note":note["id"],"alias":alias}).to_string());
    let mut plan = make("Plan", "Words", json!([]));
    let free = make("Free", "See [[plan]] and [[Plan|this]]", json!([]));
    let known = make("Known", "See [[Plan#Day]]", json!([to(&plan, "Plan#Day"), "other"]));
    let other = make("Other", "x", json!([]));
    let elsewhere = make("Elsewhere", "[[Plan]]", json!([to(&other, "Plan")]));
    plan["title"] = json!("Big plan");
    plan = app.save(&plan).unwrap();
    let relink = |from: &str, to: &str| {
        app.ask(json!({"act":"relink","id":plan["id"],"from":from,"to":to}))
            .unwrap()
    };
    let done = relink("Plan", "Big plan");
    assert_eq!(
        (done["changed"].as_array().unwrap().len(), &done["failed"]),
        (2, &json!(0))
    );
    assert_eq!(
        app.read(&free).unwrap()["text"],
        "See [[Big plan]] and [[Big plan|this]]"
    );
    let known = app.read(&known).unwrap();
    assert_eq!(known["text"], "See [[Big plan#Day]]");
    assert_eq!(known["links"][0], to(&plan, "Big plan#Day"));
    assert_eq!(known["links"][1], "other");
    assert_eq!(app.read(&elsewhere).unwrap()["text"], "[[Plan]]");
    // The earlier words are in the history like after any change.
    let versions = app.ask(json!({"act":"versions","id":known["id"]})).unwrap();
    assert_eq!(versions.as_array().unwrap().len(), 1);
    // With two notes of one title nobody can say which one a link means.
    make("Big plan", "y", json!([]));
    assert_eq!(relink("Big plan", "Bad ]] name")["changed"], json!([]));
    assert_eq!(relink("Big plan", "Small plan")["changed"], json!([known["id"]]));
    assert_eq!(
        app.read(&free).unwrap()["text"],
        "See [[Big plan]] and [[Big plan|this]]"
    );
}

#[test]
fn several_notes_come_in_one_answer_of_a_limited_size() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    app.choose();
    let mut ids = vec![];
    for i in 0..6 {
        let mut n = draft(&format!("{i}"));
        n["text"] = json!("x".repeat(1 << 20));
        ids.push(app.save(&n).unwrap()["id"].clone());
    }
    let many = |ids: &[Value]| app.ask(json!({"act":"readMany","ids":ids}));
    let first = many(&ids).unwrap().as_array().unwrap().len();
    assert!((4..6).contains(&first));
    assert_eq!(many(&ids[first..]).unwrap()[0]["id"], ids[first]);
    assert!(many(&[json!("../x")]).is_err());
}

/// The system stops every write past a size, as a full disk does in the middle of a file.
#[cfg(unix)]
#[test]
fn a_full_disk_keeps_the_note_its_versions_and_leaves_no_rest() {
    const CHILD: &str = "QUIREHUT_TEST_FULL_DISK";
    if let Some(dir) = std::env::var_os(CHILD) {
        let app = Book::new(Path::new(&dir));
        let mut note = app.ask(json!({"act":"list"})).unwrap()["notes"][0].clone();
        note = app.read(&note).unwrap();
        for add in ["new words ".repeat(20_000), "y".repeat(1 << 20)] {
            note["text"] = json!(add);
            assert!(app.save(&note).is_err());
        }
        assert!(app
            .save(
                &json!({"title":"More","id":"","revision":"","text":"z".repeat(1 << 20),"modified":0,
            "tags":[],"pinned":false,"links":[]})
            )
            .is_err());
        note["text"] = json!("short");
        assert_eq!(app.save(&note).unwrap()["text"], "short");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    app.choose();
    let note = app.save(&draft("Kitchen")).unwrap();
    let out = std::process::Command::new("sh")
        .args(["-c", "trap '' XFSZ; ulimit -f 64; exec \"$0\" \"$@\""])
        .arg(std::env::current_exe().unwrap())
        .args(["--exact", "a_full_disk_keeps_the_note_its_versions_and_leaves_no_rest"])
        .env(CHILD, dir.path())
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
    let names: Vec<_> = fs::read_dir(&app.folder)
        .unwrap()
        .map(|f| f.unwrap().file_name().into_string().unwrap())
        .filter(|n| n != ".versions")
        .collect();
    assert_eq!(names, ["Kitchen.md"]);
    let versions = fs::read_dir(app.folder.join(".versions").join(note["id"].as_str().unwrap())).unwrap();
    assert_eq!(versions.count(), 1, "only the text that was replaced");
}

#[test]
fn failed_edits_to_a_read_only_note_leave_its_versions_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    app.choose();
    let mut current = app.save(&draft("Archive")).unwrap();
    current["text"] = json!("Latest saved version");
    current = app.save(&current).unwrap();
    let versions = || app.ask(json!({"act":"versions","id":current["id"]})).unwrap();
    let before = versions();
    let path = app.folder.join("Archive.md");
    let original = fs::metadata(&path).unwrap().permissions();
    let mut protected = original.clone();
    protected.set_readonly(true);
    fs::set_permissions(&path, protected).unwrap();
    let mut edit = app.read(&current).unwrap();
    edit["text"] = json!("Unsaved edits");
    for _ in 0..3 {
        assert!(app.save(&edit).is_err());
    }
    fs::set_permissions(path, original).unwrap();
    assert_eq!(versions(), before);
    assert_eq!(app.read(&current).unwrap()["text"], "Latest saved version");
}

#[test]
fn previous_versions_survive_restart_and_require_the_current_revision() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    app.choose();
    let mut current = app.save(&draft("Days")).unwrap();
    let other = app.save(&draft("Other")).unwrap();
    for i in 0..52 {
        current["text"] = json!(format!("Version {i}"));
        current = app.save(&current).unwrap();
    }
    drop(app);
    let app = Book::new(dir.path());
    let versions = app.ask(json!({"act":"versions","id":current["id"]})).unwrap();
    assert_eq!(versions.as_array().unwrap().len(), 50);
    let read = |id: &Value, key: &Value| app.ask(json!({"act":"readVersion","id":id,"key":key}));
    assert!(read(&current["id"], &json!("../Days")).is_err());
    let key = &versions[0]["key"];
    assert!(read(&other["id"], key).is_err());
    let mut old = read(&current["id"], key).unwrap();
    assert_eq!(old["text"], "Version 50");
    assert!(app.save(&old).is_err());
    old["revision"] = current["revision"].clone();
    assert_eq!(app.save(&old).unwrap()["text"], "Version 50");
    let path = app
        .folder
        .join(".versions")
        .join(current["id"].as_str().unwrap())
        .join(format!("snapshot-{}.md", key.as_str().unwrap()));
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1709200800))
        .unwrap();
    assert!(read(&current["id"], key).is_err());
    assert!(!path.exists());
}

#[test]
fn versions_saved_in_the_same_moment_keep_their_order() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    app.choose();
    let mut current = app.save(&draft("Fast")).unwrap();
    for i in 0..12 {
        current["text"] = json!(format!("Version {i}"));
        current = app.save(&current).unwrap();
    }
    // The clock of files is coarse on some systems, on Windows up to 16 ms. Quick saves then have one time.
    let kept = app.folder.join(".versions").join(current["id"].as_str().unwrap());
    let moment = std::time::SystemTime::now();
    for item in fs::read_dir(&kept).unwrap() {
        let file = fs::File::options().write(true).open(item.unwrap().path()).unwrap();
        file.set_modified(moment).unwrap();
    }
    let versions = app.ask(json!({"act":"versions","id":current["id"]})).unwrap();
    let texts: Vec<_> = versions
        .as_array()
        .unwrap()
        .iter()
        .map(|v| {
            app.ask(json!({"act":"readVersion","id":current["id"],"key":v["key"]}))
                .unwrap()["text"]
                .clone()
        })
        .collect();
    assert_eq!(texts.len(), 12);
    let newest_first: Vec<_> = (0..11).rev().map(|i| json!(format!("Version {i}"))).collect();
    assert_eq!(texts[..11], newest_first[..]);
}

#[test]
fn a_long_session_of_writing_keeps_the_version_from_before_it() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    app.choose();
    let mut current = app.save(&draft("Plan")).unwrap();
    current["text"] = json!("Written yesterday");
    current = app.save(&current).unwrap();
    current["text"] = json!("Typed 0");
    current = app.save(&current).unwrap();
    // Both snapshots so far are from the day before.
    let kept = app.folder.join(".versions").join(current["id"].as_str().unwrap());
    let yesterday = std::time::SystemTime::now() - std::time::Duration::from_secs(24 * 60 * 60);
    for item in fs::read_dir(&kept).unwrap() {
        let file = fs::File::options().write(true).open(item.unwrap().path()).unwrap();
        file.set_modified(yesterday).unwrap();
    }
    // A note is saved at every short pause.
    for i in 1..120 {
        current["text"] = json!(format!("Typed {i}"));
        current = app.save(&current).unwrap();
    }
    let versions = app.ask(json!({"act":"versions","id":current["id"]})).unwrap();
    let texts: Vec<_> = versions
        .as_array()
        .unwrap()
        .iter()
        .map(|v| {
            app.ask(json!({"act":"readVersion","id":current["id"],"key":v["key"]}))
                .unwrap()["text"]
                .clone()
        })
        .collect();
    assert_eq!(texts.len(), 50);
    assert_eq!(texts[0], "Typed 118");
    assert!(texts.contains(&json!("Written yesterday")), "{texts:?}");
}

#[test]
fn search_tracks_edits_moves_and_explicit_rescans() {
    let t = tempfile::tempdir().unwrap();
    let app = Book::new(t.path());
    app.choose();
    let search = |s: &str| app.ask(json!({"act":"search","query":s})).unwrap();
    let mut note = app.save(&draft("Days")).unwrap();
    assert_eq!(search("mug")["notes"].as_array().unwrap().len(), 1);
    note["text"] = json!("Next trip");
    let changed = app.save(&note).unwrap();
    assert_eq!(search("mug")["notes"].as_array().unwrap().len(), 0);
    app.ask(json!({"act":"delete","id":changed["id"],"revision":changed["revision"]}))
        .unwrap();
    assert_eq!(search("TRIP")["deleted"][0]["id"], changed["id"]);
    fs::write(app.folder.join("Elsewhere.md"), "From outside").unwrap();
    app.ask(json!({"act":"list"})).unwrap();
    assert_eq!(search("outside")["notes"][0]["title"], "Elsewhere");
}

#[test]
fn explicit_searches_survive_history_clear_but_last_note_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    app.choose();
    let n = app.save(&draft("Journey")).unwrap();
    let key = app.ask(json!({"act":"preferences"})).unwrap()["book"].clone();
    let remember = |book: &Value, queries: Value| app.ask(json!({"act":"remember","book":book,"searches":queries}));
    assert!(remember(&json!("wrong"), json!(["test"])).is_err());
    assert!(remember(&key, json!(["a", "a"])).is_err());
    assert!(remember(&key, json!(["a".repeat(513)])).is_err());
    assert!(remember(&key, json!(["bad\nname"])).is_err());
    assert!(app
        .ask(json!({"act":"remember","book":key,"lastNote":"../../bad"}))
        .is_err());
    remember(&key, json!(["follow up"])).unwrap();
    app.ask(json!({"act":"remember","book":key,"lastNote":n["id"]}))
        .unwrap();
    drop(app);
    let app = Book::new(dir.path());
    let read = || app.ask(json!({"act":"preferences"})).unwrap();
    assert_eq!(read()["lastNote"], n["id"]);
    app.broker.run(Command::ClearHistory).unwrap();
    assert_eq!(read()["lastNote"], Value::Null);
    assert_eq!(read()["searches"], json!(["follow up"]));
}

impl Book {
    fn open(&self, path: &Path) -> String {
        self.broker.add(vec![path.to_owned()]).pop().unwrap().handle
    }
    fn review(&self, zip: &Path) -> Result<Value> {
        let key = &self.ask(json!({"act":"preferences"})).unwrap()["book"];
        self.ask(json!({"act":"previewRestore","book":key,"handle":self.open(zip)}))
    }
    fn restore(&self, review: &Value, choices: Value) -> Result<Value> {
        self.ask(json!({"act":"restoreBackup","token":review["token"],"choices":choices}))
    }
    fn list(&self) -> Value {
        self.ask(json!({"act":"list"})).unwrap()
    }
    fn reminders(&self, ask: Value) -> Value {
        let command = serde_json::from_value(json!({"do":"reminders","ask":ask})).unwrap();
        match self.broker.run(command).unwrap() {
            Reply::Json(v) => v,
            _ => unreachable!(),
        }
    }
    fn remind(&self, id: &str, note: &Value) {
        self.reminders(
            json!({"act":"save","reminder":{"id":id,"note":note,"title":"Call","date":"2099-04-04","time":null,
            "zone":"UTC","repeat":"once","state":"waiting","laterUntil":null,"shown":[]}}),
        );
    }
}
fn states(review: &Value) -> Vec<(String, String)> {
    let entries = review["entries"].as_array().unwrap().iter();
    let text = |v: &Value| v.as_str().unwrap().to_owned();
    entries.map(|e| (text(&e["name"]), text(&e["state"]))).collect()
}
fn state<'a>(all: &'a [(String, String)], name: &str) -> &'a str {
    &all.iter().find(|(n, _)| n == name).unwrap().1
}
/// Every file of a notebook with its bytes. Earlier versions and deleted notes are looked at on their own.
fn tree(folder: &Path) -> Vec<(String, Vec<u8>)> {
    let mut all = vec![];
    for dir in ["", "assets", "attachments", "projects"] {
        for item in fs::read_dir(folder.join(dir)).into_iter().flatten().flatten() {
            if item.path().is_file() {
                let name = format!("{dir}/{}", item.file_name().to_string_lossy());
                all.push((name, fs::read(item.path()).unwrap()));
            }
        }
    }
    all.sort();
    all
}
fn place(copy: &Value) -> String {
    json!({"version":1,"key":"47d57217-d353-46c8-a66c-ad48a85185cb","id":"0".repeat(32),"name":"Plan.txt","copy":copy})
        .to_string()
}

#[test]
fn a_copied_file_still_opens_after_the_notebook_was_moved_and_the_original_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(&dir.path().join("one"));
    app.choose();
    let original = dir.path().join("Plan.txt");
    fs::write(&original, "Seats").unwrap();
    let handle = app.open(&original);
    let copy = app.ask(json!({"act":"keepAttachment","handle":handle})).unwrap();
    assert_eq!(copy, "attachments/Plan.txt");
    fs::remove_file(&original).unwrap();
    let other = Book::new(&dir.path().join("two"));
    fs::remove_dir(&other.folder).unwrap();
    fs::rename(&app.folder, &other.folder).unwrap();
    other.choose();
    let opened = other.ask(json!({"act":"openAttachment","reference":copy})).unwrap();
    assert_eq!(opened["name"], "Plan.txt");
    assert_eq!(opened["bytes"], 5);
    assert!(!opened.to_string().contains(dir.path().to_str().unwrap()));
    for bad in ["attachments/../Plans.md", "attachments/Gone.txt", "/etc/hosts"] {
        assert!(other.ask(json!({"act":"openAttachment","reference":bad})).is_err());
    }
}

#[test]
fn a_backup_comes_back_in_another_notebook_with_all_that_belongs_to_it_and_can_be_undone() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(&dir.path().join("one"));
    app.choose();
    let pixel = "data:image/png;base64,iVBORw0KGgo=";
    let picture = app.ask(json!({"act":"asset","data":pixel})).unwrap();
    let file = dir.path().join("Plan.txt");
    fs::write(&file, "Seats").unwrap();
    let copy = app
        .ask(json!({"act":"keepAttachment","handle":app.open(&file)}))
        .unwrap();
    let mut note = draft("Plans");
    note["text"] = json!(format!("![one]({})", picture.as_str().unwrap()));
    // The second copy of a long name gets a number that no longer fits in the length of a new name.
    let long = dir.path().join(format!("{}.txt", "é".repeat(100)));
    fs::write(&long, "Long").unwrap();
    let again = || {
        app.ask(json!({"act":"keepAttachment","handle":app.open(&long)}))
            .unwrap()
    };
    note["links"] = json!([place(&copy), place(&again()), place(&again())]);
    let saved = app.save(&note).unwrap();
    fs::write(app.folder.join("Loose.md"), "Loose words").unwrap();
    let listed = app.list();
    let loose = listed["notes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["title"] == "Loose");
    app.remind("a", &saved["id"]);
    app.remind("b", &loose.unwrap()["id"]);
    app.remind("elsewhere", &json!("f".repeat(32)));
    let preview = app.preview_backup();
    assert_eq!(
        [
            &preview["notes"],
            &preview["pictures"],
            &preview["attachments"],
            &preview["reminders"]
        ],
        [2, 1, 3, 2]
    );
    assert_eq!(preview["missing"], 0);
    app.backup(&preview, "Notes.zip").unwrap();
    let zip = dir.path().join("one/Notes.zip");

    let fresh = Book::new(&dir.path().join("two"));
    fresh.choose();
    let review = fresh.review(&zip).unwrap();
    assert_eq!(review["entries"].as_array().unwrap().len(), 7);
    assert!(states(&review).iter().all(|(_, s)| s == "new"));
    assert!(!review.to_string().contains(dir.path().to_str().unwrap()));
    assert!(tree(&fresh.folder).is_empty(), "a preview writes nothing");
    let done = fresh.restore(&review, json!({})).unwrap();
    assert_eq!(done["count"], json!({"notes":2,"files":4,"both":0,"reminders":2}));
    assert_eq!(tree(&fresh.folder), tree(&app.folder));
    assert_eq!(fresh.read(&saved).unwrap()["links"], saved["links"]);
    assert_eq!(
        fresh.ask(json!({"act":"openAttachment","reference":copy})).unwrap()["name"],
        "Plan.txt"
    );
    let list = fresh.list();
    let ids: Vec<&Value> = list["notes"].as_array().unwrap().iter().map(|n| &n["id"]).collect();
    let kept = fresh.reminders(json!({"act":"list"}));
    // The reminder of a note without an id of its own follows it to its place on this drive.
    assert_eq!(kept.as_array().unwrap().len(), 2);
    assert!(kept.as_array().unwrap().iter().all(|r| ids.contains(&&r["note"])));
    // The plan is used up, and the same backup has nothing more to add.
    assert_eq!(fresh.restore(&review, json!({})), Err(FfError::InputChanged));
    assert!(states(&fresh.review(&zip).unwrap()).iter().all(|(_, s)| s == "same"));
    fresh.ask(json!({"act":"undoRestore","token":done["token"]})).unwrap();
    let list = fresh.list();
    assert_eq!(list["notes"], json!([]));
    assert_eq!(list["deleted"].as_array().unwrap().len(), 2);
    assert_eq!(fresh.reminders(json!({"act":"list"})), json!([]));
    assert!(fresh.ask(json!({"act":"undoRestore","token":done["token"]})).is_err());
    // What waits among the deleted notes comes back from there instead of beside it.
    let review = fresh.review(&zip).unwrap();
    assert_eq!(state(&states(&review), "Plans.md"), "new");
    fresh.restore(&review, json!({})).unwrap();
    assert_eq!(fresh.read(&saved).unwrap()["text"], saved["text"]);
    let left = fresh.list();
    assert!(left["deleted"]
        .as_array()
        .unwrap()
        .iter()
        .all(|n| n["title"] != "Plans"));
}

#[test]
fn a_restore_keeps_both_versions_until_a_person_chooses_and_its_undo_brings_the_words_back() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    app.choose();
    let file = dir.path().join("Plan.txt");
    fs::write(&file, "Old seats").unwrap();
    let copy = app
        .ask(json!({"act":"keepAttachment","handle":app.open(&file)}))
        .unwrap();
    let save = |title: &str, text: &str| {
        let mut note = draft(title);
        note["text"] = json!(text);
        note["links"] = json!([place(&copy)]);
        app.save(&note).unwrap()
    };
    let (one, two, three) = (
        save("One", "Old one"),
        save("Two", "Old two"),
        save("Three", "Old three"),
    );
    fs::write(app.folder.join("Loose.md"), "Old loose").unwrap();
    app.backup(&app.preview_backup(), "Notes.zip").unwrap();
    for (note, text) in [(&one, "New one"), (&two, "New two"), (&three, "New three")] {
        let mut note = note.clone();
        note["text"] = json!(text);
        app.save(&note).unwrap();
    }
    fs::write(app.folder.join("Loose.md"), "New loose").unwrap();
    fs::write(app.folder.join("attachments/Plan.txt"), "New seats").unwrap();
    let before = tree(&app.folder);
    let zip = dir.path().join("Notes.zip");
    let review = app.review(&zip).unwrap();
    assert!(states(&review).iter().all(|(_, s)| s == "conflict"));

    // A choice for something that is not in question, and a notebook that changed, end the restore before it begins.
    assert!(app.restore(&review, json!({"Other.md":"useBackup"})).is_err());
    let review = app.review(&zip).unwrap();
    fs::write(app.folder.join("Loose.md"), "Newer").unwrap();
    assert_eq!(app.restore(&review, json!({})), Err(FfError::InputChanged));
    fs::write(app.folder.join("Loose.md"), "New loose").unwrap();
    assert_eq!(tree(&app.folder), before);

    let review = app.review(&zip).unwrap();
    let choices = json!({"One.md":"useBackup","Two.md":"keepCurrent","Loose.md":"useBackup"});
    let done = app.restore(&review, choices).unwrap();
    assert_eq!(done["count"], json!({"notes":3,"files":1,"both":2,"reminders":0}));
    let words = |note: &Value| app.read(note).unwrap()["text"].clone();
    assert_eq!(
        [words(&one), words(&two), words(&three)],
        ["Old one", "New two", "New three"]
    );
    let list = app.list();
    let titled = |title: &str| {
        let found = list["notes"].as_array().unwrap().iter().find(|n| n["title"] == title);
        app.read(found.unwrap()).unwrap()
    };
    let second = titled("Three (backup)");
    assert_eq!(second["text"], "Old three");
    assert_ne!(second["id"], three["id"]);
    // The second note leads to the file as it was, and the first one still to the newer file.
    assert!(second["links"].to_string().contains("attachments/Plan (2).txt"));
    assert_eq!(
        fs::read(app.folder.join("attachments/Plan (2).txt")).unwrap(),
        b"Old seats"
    );
    assert_eq!(fs::read(app.folder.join("attachments/Plan.txt")).unwrap(), b"New seats");
    assert_eq!(titled("Loose")["text"], "Old loose");
    // The words that were replaced are in the history of the note.
    let versions = app.ask(json!({"act":"versions","id":one["id"]})).unwrap();
    let key = &versions[0]["key"];
    let old = app.ask(json!({"act":"readVersion","id":one["id"],"key":key})).unwrap();
    assert_eq!(old["text"], "New one");

    // A note that was changed since stops the whole undo.
    let mut changed = second.clone();
    changed["text"] = json!("Mine now");
    let changed = app.save(&changed).unwrap();
    let undo = json!({"act":"undoRestore","token":done["token"]});
    assert!(app.ask(undo.clone()).is_err());
    assert_eq!(words(&one), "Old one");
    app.ask(json!({"act":"delete","id":changed["id"],"revision":changed["revision"]}))
        .unwrap();
    assert!(app.ask(undo).is_err());

    let review = app.review(&zip).unwrap();
    let done = app
        .restore(
            &review,
            json!({"Two.md":"useBackup","attachments/Plan.txt":"useBackup","Three.md":"keepCurrent"}),
        )
        .unwrap();
    assert_eq!(words(&two), "Old two");
    assert_eq!(fs::read(app.folder.join("attachments/Plan.txt")).unwrap(), b"Old seats");
    app.ask(json!({"act":"undoRestore","token":done["token"]})).unwrap();
    assert_eq!(words(&two), "New two");
    assert_eq!(fs::read(app.folder.join("attachments/Plan.txt")).unwrap(), b"New seats");
}

#[test]
fn a_restore_refuses_a_zip_that_is_hostile_changed_or_from_a_newer_version() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    app.choose();
    app.save(&draft("Plans")).unwrap();
    app.backup(&app.preview_backup(), "Good.zip").unwrap();
    let before = tree(&app.folder);
    let parts = dir.path().join("parts");
    fs::create_dir(&parts).unwrap();
    let mut n = 0;
    let mut zip = |files: &[(&str, &[u8])]| {
        n += 1;
        let list: Vec<_> = files
            .iter()
            .enumerate()
            .map(|(i, (name, bytes))| {
                let path = parts.join(format!("{n}-{i}"));
                fs::write(&path, bytes).unwrap();
                (path, name.to_string())
            })
            .collect();
        let to = dir.path().join(format!("{n}.zip"));
        ff_export::pack::pack(&list, &to).unwrap();
        to
    };
    let entry = |digest: &str| {
        let entry = json!({"name":"A.md","kind":"note","bytes":5,"digest":digest});
        json!({"format":1,"entries":[entry],"unread":0,"missing":0}).to_string()
    };
    let hello = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
    let good = zip(&[("A.md", b"hello"), ("contents.json", entry(hello).as_bytes())]);
    assert_eq!(states(&app.review(&good).unwrap()), [("A.md".into(), "new".into())]);
    // Files that no notebook has are named as left out, with a list of contents and without one.
    let extra = zip(&[
        ("A.md", b"hello"),
        ("B.md", b"not on the list"),
        ("run.exe", b"MZ"),
        ("contents.json", entry(hello).as_bytes()),
    ]);
    let review = app.review(&extra).unwrap();
    assert_eq!((states(&review).len(), &review["leftOut"]), (1, &json!(2)));
    let bare = zip(&[
        ("A.md", b"hello"),
        ("assets/0123456789abcdef0123456789abcdef.png", b"no picture"),
        ("attachments/.hidden", b"x"),
        ("projects/a.api.json", b"{}"),
        ("Deleted/Old.md", b"old"),
    ]);
    let review = app.review(&bare).unwrap();
    assert_eq!((states(&review).len(), &review["leftOut"]), (1, &json!(4)));

    let wrong = entry(&"0".repeat(64));
    let newer = entry(hello).replace("\"format\":1", "\"format\":2");
    let linked = zip(&[("A.md", b"/etc/passwd")]);
    let mut bytes = fs::read(&linked).unwrap();
    let central = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    bytes[central + 5] = 3;
    bytes[central + 38..central + 42].copy_from_slice(&(0o120777u32 << 16).to_le_bytes());
    fs::write(&linked, bytes).unwrap();
    let text = dir.path().join("Notes.txt");
    fs::write(&text, "words").unwrap();
    for bad in [
        zip(&[("A.md", b"hello"), ("contents.json", wrong.as_bytes())]),
        zip(&[("B.md", b"hello"), ("contents.json", entry(hello).as_bytes())]),
        zip(&[("A.md", b"hello"), ("contents.json", newer.as_bytes())]),
        zip(&[("A.md", b"hello"), ("contents.json", b"{")]),
        zip(&[("A.md", b"hello"), ("../B.md", b"out")]),
        zip(&[("A.md", b"hello"), ("/B.md", b"out")]),
        zip(&[("run.exe", b"MZ")]),
        linked,
        text,
    ] {
        assert!(app.review(&bad).is_err(), "{bad:?}");
    }
    assert_eq!(tree(&app.folder), before);
    assert!(!dir.path().join("B.md").exists());
    // Nothing that was unpacked for a look stays behind.
    app.ask(json!({"act":"closeRestore"})).unwrap();
    let scratch = dir.path().join("cache");
    let left = walk(&scratch);
    assert!(left.iter().all(|p| !p.ends_with("A.md")), "{left:?}");
}
fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut all = vec![];
    for item in fs::read_dir(dir).into_iter().flatten().flatten() {
        if item.path().is_dir() {
            all.extend(walk(&item.path()));
        }
        all.push(item.path());
    }
    all
}

#[test]
fn a_second_file_that_a_synced_folder_leaves_is_named_until_a_person_chooses() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    app.choose();
    let saved = app.save(&draft("Plans")).unwrap();
    let raw = fs::read_to_string(app.folder.join("Plans.md")).unwrap();
    let conflict = app.folder.join("Plans.sync-conflict-20261230-101112-ABCDEFG.md");
    // The same words in a second file are no question.
    fs::write(&conflict, &raw).unwrap();
    assert!(app.list().get("doubles").is_none());
    fs::write(&conflict, raw.replace("A mug", "Two mugs")).unwrap();
    let list = app.list();
    let doubles = list["doubles"].as_object().unwrap();
    let (second, first) = doubles.iter().next().unwrap();
    assert_eq!((doubles.len(), first), (1, &saved["id"]));
    let mut other = app.read(&json!({"id":second})).unwrap();
    assert!(other["text"].as_str().unwrap().contains("Two mugs"));
    // Kept as a note of its own, it is no longer a version of the first one.
    other["title"] = json!("Plans (other version)");
    let own = app.save(&other).unwrap();
    assert_ne!(own["id"], saved["id"]);
    assert!(app.list().get("doubles").is_none());
    assert_eq!(app.read(&saved).unwrap()["text"], saved["text"]);
    assert_eq!(app.list()["notes"].as_array().unwrap().len(), 2);
}
