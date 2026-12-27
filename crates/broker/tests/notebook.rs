//! Exercise the notebook through the same requests sent by the page.
use ff_broker::{Broker, Command, Event, Places, Reply, Shell};
use ff_core::{FfError, Result};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

struct Folder(PathBuf);
impl Shell for Folder {
    fn pick_folder(&self) -> Option<PathBuf> {
        Some(self.0.clone())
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
        unreachable!()
    }
    fn reveal(&self, _: &Path) -> std::io::Result<()> {
        unreachable!()
    }
    fn open_website(&self) -> std::io::Result<()> {
        unreachable!()
    }
    fn emit(&self, _: Event) {}
}

struct Book {
    broker: Arc<Broker>,
    folder: PathBuf,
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
        let broker = Broker::new(Arc::new(Folder(folder.clone())), places).unwrap();
        Self { broker, folder }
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
}

fn draft(title: &str) -> Value {
    json!({"title":title,"id":"","revision":"","text":"## Packing\n\n- [ ] A mug\n- [x] Tea\n","modified":0,
        "tags":["tea", "home"],"pinned":true,"links":["sheet-reference"]})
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
    for input in [
        "assets/../Cart.md",
        "../secret",
        "https://example.invalid",
        "assets/other.png",
    ] {
        assert!(app.ask(json!({"act":"image","reference":input})).is_err());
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
fn editing_imported_markdown_preserves_the_original_and_marks_the_copy_with_an_open_header() {
    let dir = tempfile::tempdir().unwrap();
    let app = Book::new(dir.path());
    let original = "---\ntitle: Rain\n---\n\n**Very wet**";
    let path = app.folder.join("Weather.md");
    fs::write(&path, original).unwrap();
    let mut note = app.read(&app.choose()["notes"][0]).unwrap();
    assert_eq!(note["text"], original);
    note["text"] = json!("On Monday");
    let changed = app.save(&note).unwrap();
    assert_ne!(changed["id"], note["id"]);
    assert_eq!(app.read(&note).unwrap()["text"], original);
    assert_eq!(fs::read_to_string(path).unwrap(), original);
    let source = fs::read_to_string(app.folder.join("Weather (2).md")).unwrap();
    assert!(!source.to_ascii_lowercase().contains("quirehut"));
    assert!(source.starts_with("---\nnote: {"));
    assert!(source.contains(changed["id"].as_str().unwrap()));
    assert_eq!(app.read(&changed).unwrap()["text"], "On Monday");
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
