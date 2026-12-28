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
    let id = note["id"].clone();
    for i in 0..60 {
        note["text"] = json!(format!("---\ntitle: Rain\n---\n\nOn day {i}"));
        note = app.save(&note).unwrap();
        assert_eq!(note["id"], id);
    }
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
        assert_eq!((&saved["id"], &saved["text"]), (&note["id"], &note["text"]));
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
