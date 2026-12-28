use ff_core::protocol::{Answer, Ask, Input};
use ff_jobs::Viewer;
use serde_json::{json, Value};
use std::{path::Path, time::Duration};

#[test]
fn idle_cleanup_releases_readers_but_preserves_workbook_edits() {
    let dir = tempfile::tempdir().unwrap();
    let worker = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/debug")
        .join(format!("quirehut-worker{}", std::env::consts::EXE_SUFFIX));
    let viewer = Viewer::new(worker, dir.path().to_owned());
    let file = Input {
        path: dir.path().join("prices.csv"),
        name: "prices.csv".into(),
        ..Default::default()
    };
    std::fs::write(&file.path, "Item\nFirst\n").unwrap();
    let ask = |kind: &str, params: Value| {
        let request = Ask::RunTool {
            kind: kind.into(),
            inputs: vec![file.clone()],
            params,
            out: None,
        };
        let (Answer::Tool(result), _) = viewer.ask(None, request).unwrap() else {
            panic!("expected a workbook reply");
        };
        result
    };
    ask("table.open", json!({}));
    viewer.tend(Duration::ZERO);
    assert!(!viewer.running());
    let changed = ask(
        "table.change",
        json!({"view":true,"edits":[{"row":2,"column":1,"kind":"text","value":"Second"}]}),
    );
    assert_eq!(changed["dirty"], true);
    viewer.tend(Duration::ZERO);
    assert!(viewer.running());
    let window = ask(
        "table.window",
        json!({"revision":changed["revision"],"rows":[2],"columns":[1]}),
    );
    assert_eq!(window["data"][0]["values"][0], "Second");
    viewer.end();
    assert!(!viewer.running());
    assert_eq!(std::fs::read_to_string(file.path).unwrap(), "Item\nFirst\n");
}
