//! The tabs of an earlier day: what is kept, what never is, and what the page gets to see.
use ff_broker::*;
use ff_core::Result;
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

#[derive(Default)]
struct Files(Mutex<Vec<PathBuf>>);
impl Shell for Files {
    fn pick_files(&self, _: bool, _: &[&str]) -> Vec<PathBuf> {
        self.0.lock().unwrap().clone()
    }
    fn pick_folder(&self) -> Option<PathBuf> {
        None
    }
    fn pick_save(&self, _: &str) -> Option<PathBuf> {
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
    fn clipboard_image(&self) -> Option<(u32, u32, Vec<u8>)> {
        None
    }
    fn emit(&self, _: Event) {}
}
struct App {
    b: Arc<Broker>,
    files: Arc<Files>,
    dir: tempfile::TempDir,
}
fn app() -> App {
    app_in(tempfile::tempdir().unwrap())
}
fn app_in(dir: tempfile::TempDir) -> App {
    let files = Arc::new(Files::default());
    let places = Places {
        worker: Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/debug")
            .join(format!("quirehut-worker{}", std::env::consts::EXE_SUFFIX)),
        config: dir.path().join("config"),
        cache: dir.path().join("cache"),
        version: "test".into(),
    };
    App {
        b: Broker::new(files.clone(), places).unwrap(),
        files,
        dir,
    }
}
impl App {
    fn call(&self, v: Value) -> Result<Value> {
        match self.b.run(serde_json::from_value(v).unwrap())? {
            Reply::Json(v) => Ok(v),
            Reply::Pixels(_) => panic!(),
        }
    }
    fn pick(&self, path: &Path) -> String {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "made up").unwrap();
        *self.files.0.lock().unwrap() = vec![path.into()];
        let v = self.call(json!({"do":"pickFiles","many":true,"kinds":[]})).unwrap();
        v[0]["handle"].as_str().unwrap().into()
    }
    fn file(&self, name: &str) -> String {
        self.pick(&self.dir.path().join("files").join(name))
    }
    fn keep(&self, day: &str, tabs: Value) -> Result<Value> {
        self.call(json!({"do":"lastTabs","ask":{"act":"keep","day":day,"tabs":tabs}}))
    }
    fn list(&self, day: &str) -> Vec<Value> {
        let v = self
            .call(json!({"do":"lastTabs","ask":{"act":"list","day":day}}))
            .unwrap();
        v.as_array().unwrap().clone()
    }
    fn set(&self, on: bool) {
        let mut s = self.call(json!({"do":"settings"})).unwrap();
        s["keepRecents"] = on.into();
        let review = self.call(json!({"do":"reviewPlaces"})).unwrap();
        self.call(json!({"do":"setSettings","settings":s,"review":review}))
            .unwrap();
    }
    fn stored(&self) -> PathBuf {
        self.dir.path().join("config/last-tabs.json")
    }
}
fn doc(handle: &str) -> Value {
    json!({"kind":"document","title":"what the page calls it","handle":handle})
}
fn titles(tabs: &[Value]) -> Vec<&str> {
    tabs.iter().map(|t| t["title"].as_str().unwrap()).collect()
}

#[test]
fn the_tabs_of_the_last_day_come_back_without_their_places_and_a_missing_file_is_named() {
    let a = app();
    let (kept, gone) = (a.file("report.pdf"), a.file("moved.docx"));
    a.keep(
        "2027-01-30",
        json!([doc(&kept), {"kind":"tool","tool":"document-studio","title":"x","handle":gone}, {"kind":"tool","tool":"notes","title":"Notes & Reminders"}]),
    )
    .unwrap();
    // The day itself has no earlier tabs yet.
    assert!(a.list("2027-01-30").is_empty());
    std::fs::remove_file(a.dir.path().join("files/moved.docx")).unwrap();
    let tabs = a.list("2027-02-02");
    assert_eq!(titles(&tabs), ["report.pdf", "moved.docx", "Notes & Reminders"]);
    assert_eq!(tabs[0]["file"]["name"], "report.pdf");
    assert!(!tabs[0]["file"]["handle"].as_str().unwrap().is_empty());
    assert_eq!((&tabs[1]["file"], &tabs[1]["missing"]), (&Value::Null, &json!(true)));
    assert_eq!((&tabs[2]["file"], &tabs[2]["missing"]), (&Value::Null, &json!(false)));
    assert!(!json!(tabs).to_string().contains(&*a.dir.path().to_string_lossy()));

    // The new day replaces its own list only. A day with nothing left open offers nothing old again.
    a.keep("2027-02-02", json!([])).unwrap();
    assert_eq!(a.list("2027-02-02").len(), 3);
    assert!(a.list("2027-02-03").is_empty());
    // A clock that ran ahead does not hide the right day.
    a.keep("2099-01-01", json!([doc(&kept)])).unwrap();
    a.keep("2027-02-03", json!([doc(&kept)])).unwrap();
    assert_eq!(a.list("2099-01-02").len(), 1);
    assert_eq!(titles(&a.list("2027-02-04")), ["report.pdf"]);
}

#[test]
fn private_and_unsaved_work_unknown_handles_and_too_many_tabs_stay_out() {
    let a = app();
    let key = a.file("server.pem");
    let draft = a.pick(&a.dir.path().join("config/drafts/Untitled.docx"));
    let made = a.pick(&a.dir.path().join("cache/work/scan.png"));
    let sheet = a.file("orders.xlsx");
    let tool = |tool: &str, title: &str| json!({"kind":"tool","tool":tool,"title":title});
    a.keep(
        "2027-01-30",
        json!([
            doc(&key), doc(&draft), doc(&made), doc("unknown"), {"kind":"document","title":"No file"},
            {"kind":"batch","title":"Batch"}, tool("../etc", "x"), tool("NOTES", "x"), doc(&sheet),
        ]),
    )
    .unwrap();
    assert_eq!(titles(&a.list("2027-01-31")), ["orders.xlsx"]);
    a.keep("2027-01-30", json!(vec![tool("merge", &"m".repeat(4000)); 400]))
        .unwrap();
    let many = a.list("2027-01-31");
    assert_eq!((many.len(), many[0]["title"].as_str().unwrap().len()), (50, 255));
    assert!(a.keep("tomorrow", json!([])).is_err());
}

#[test]
fn a_file_taken_out_of_the_history_leaves_the_list_and_one_stuck_file_keeps_no_other() {
    let a = app();
    let (gone, stays) = (a.file("private.md"), a.file("report.pdf"));
    a.call(json!({"do":"markdown","ask":{"act":"open","handle":gone}}))
        .unwrap();
    a.keep("2027-01-30", json!([doc(&gone), doc(&stays)])).unwrap();
    let history = a.call(json!({"do":"history"})).unwrap();
    let entry = history
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["name"] == "private.md")
        .unwrap();
    a.call(json!({"do":"forgetHistory","id":entry["id"]})).unwrap();
    assert!(!std::fs::read_to_string(a.stored()).unwrap().contains("private.md"));
    assert_eq!(titles(&a.list("2027-01-31")), ["report.pdf"]);
    // It is still open in a tab, and stays out until it is opened again.
    a.keep("2027-01-30", json!([doc(&gone), doc(&stays)])).unwrap();
    assert_eq!(titles(&a.list("2027-01-31")), ["report.pdf"]);
    a.call(json!({"do":"markdown","ask":{"act":"open","handle":gone}}))
        .unwrap();
    a.keep("2027-01-30", json!([doc(&gone), doc(&stays)])).unwrap();
    assert_eq!(titles(&a.list("2027-01-31")), ["private.md", "report.pdf"]);

    // A folder cannot be removed like a file. The error is told, and the rest goes all the same.
    let stuck = a.dir.path().join("config/linked-data.json");
    std::fs::create_dir(&stuck).unwrap();
    assert!(a.call(json!({"do":"clearHistory"})).is_err());
    assert!(!a.stored().exists());
    std::fs::remove_dir(&stuck).unwrap();

    // What stayed behind when the history was turned off goes at the next start.
    a.set(false);
    std::fs::write(a.stored(), "[]").unwrap();
    let App { b, dir, .. } = a;
    b.close();
    drop(b);
    let a = app_in(dir);
    assert!(!a.stored().exists());
}

#[test]
fn the_list_follows_the_history_setting_and_clear_history_deletes_it() {
    let a = app();
    let file = a.file("report.pdf");
    let keep = || a.keep("2027-01-30", json!([doc(&file)])).unwrap();
    keep();
    a.call(json!({"do":"clearHistory"})).unwrap();
    assert!(!a.stored().exists());
    keep();
    a.call(json!({"do":"lastTabs","ask":{"act":"forget"}})).unwrap();
    assert!(!a.stored().exists());
    keep();
    a.set(false);
    assert!(!a.stored().exists());
    keep();
    assert!(!a.stored().exists());
    assert!(a.list("2027-01-31").is_empty());
    a.set(true);
    assert!(a.list("2027-01-31").is_empty());
    // A damaged list offers nothing and does not stop the next one.
    std::fs::write(a.stored(), "{ half a").unwrap();
    assert!(a.list("2027-01-31").is_empty());
    keep();
    assert_eq!(a.list("2027-01-31").len(), 1);
}
