//! A file dropped on a note goes through the real worker and comes back as text with pictures of the notebook.
use ff_broker::{Broker, Event, Places, Reply, Shell};
use ff_core::{FfError, Result};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

struct Desk(PathBuf);
impl Shell for Desk {
    fn pick_folder(&self) -> Option<PathBuf> {
        Some(self.0.join("Notes"))
    }
    fn pick_files(&self, _: bool, _: &[&str]) -> Vec<PathBuf> {
        vec![self.0.join("Tea.html"), self.0.join("Empty.txt")]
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
fn call(broker: &Arc<Broker>, command: Value) -> Result<Value> {
    match broker.run(serde_json::from_value(command).unwrap())? {
        Reply::Json(v) => Ok(v),
        Reply::Pixels(_) => unreachable!(),
    }
}

#[test]
fn a_dropped_file_becomes_text_for_the_open_note_and_makes_no_note() {
    let worker = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/debug")
        .join(format!("quirehut-worker{}", std::env::consts::EXE_SUFFIX));
    assert!(worker.is_file(), "build ff-worker first");
    let t = tempfile::tempdir().unwrap();
    let dir = t.path().canonicalize().unwrap();
    fs::create_dir(dir.join("Notes")).unwrap();
    let page = "<h2>Tea</h2><p>[x](http://a.example) <img alt=Cup src='data:image/png;base64,iVBORw0KGgo='></p><script>x</script><p hidden>No</p>";
    fs::write(dir.join("Tea.html"), page).unwrap();
    fs::write(dir.join("Empty.txt"), " ").unwrap();
    let places = Places {
        worker,
        config: dir.join("config"),
        cache: dir.join("cache"),
        version: "test".into(),
    };
    let broker = Broker::new(Arc::new(Desk(dir.clone())), places).unwrap();
    let notebook = |ask: Value| call(&broker, json!({"do":"notebook","ask":ask}));
    notebook(json!({"act":"choose"})).unwrap();
    let files = call(&broker, json!({"do":"pickFiles","many":true,"any":true})).unwrap();
    let contents = |i: usize| notebook(json!({"act":"contents","handle":files[i]["handle"]}));

    let got = contents(0).unwrap();
    let text = got["text"].as_str().unwrap();
    let rest = text
        .strip_prefix("## Tea\n\n\\[x\\](http\\://a.example) ![Cup](")
        .unwrap();
    let reference = rest.strip_suffix(')').unwrap();
    assert!(dir.join("Notes").join(reference).is_file());
    assert_eq!(got["leftOut"], json!(["Tea.html: Left out hidden parts."]));
    assert!(notebook(json!({"act":"list"})).unwrap()["notes"]
        .as_array()
        .unwrap()
        .is_empty());

    let nothing = contents(1).unwrap_err();
    assert!(matches!(nothing, FfError::InvalidRequest { detail } if detail.starts_with("Empty.txt: ")));
    fs::write(dir.join("Tea.html"), "<p>Changed after it was picked</p>").unwrap();
    assert!(contents(0).is_err());
}
