use super::*;

fn letter(a: &App, name: &str) -> Value {
    let file = a.path(name);
    let script = "import sys; from docx import Document; d=Document(); d.add_paragraph('Welcome'); d.save(sys.argv[1])";
    assert!(std::process::Command::new("python3")
        .args(["-I", "-c", script])
        .arg(&file)
        .status()
        .unwrap()
        .success());
    a.pick(&[file])
}
fn tool(a: &App, kind: &str, handles: Value, params: Value, grant: Value) -> Result<Value> {
    a.call(json!({"do":"runTool","kind":kind,"handles":handles,"params":params,"saveGrant":grant}))
}
fn draft(a: &App, handles: Value, params: Value) -> Result<Value> {
    tool(a, "words.draft", handles, params, Value::Null)
}
fn grant(a: &App, name: &str) -> Value {
    *a.shell.save.lock().unwrap() = Some(a.path(name));
    a.call(json!({"do":"pickSave","name":name})).unwrap()["grant"].clone()
}
/// Starts the application again on the same settings, as after a crash.
fn again(a: App) -> App {
    let App { dir, b, shell, events } = a;
    drop(b);
    let b = start(shell.clone(), dir.path());
    App { dir, b, shell, events }
}

#[test]
fn an_unsaved_word_copy_is_offered_after_a_restart_and_only_for_the_same_file() {
    let a = app();
    let file = json!([letter(&a, "Letter.docx")["handle"]]);
    let words = json!({"revision":"r","blocks":[{"text":"Dear neighbour"}]});
    let other = json!({"revision":"","blocks":[{"text":"New page"}]});
    assert_eq!(
        draft(&a, file.clone(), json!({"act":"read","slot":0})).unwrap(),
        Value::Null
    );
    draft(&a, file, json!({"act":"save","slot":0,"snapshot":words})).unwrap();
    draft(&a, json!([]), json!({"act":"save","slot":1,"snapshot":other})).unwrap();
    let a = again(a);
    let file = json!([a.pick(&[a.path("Letter.docx")])["handle"]]);
    assert_eq!(draft(&a, file.clone(), json!({"act":"read","slot":0})).unwrap(), words);
    assert_eq!(draft(&a, json!([]), json!({"act":"read","slot":1})).unwrap(), other);
    assert_eq!(
        draft(&a, json!([]), json!({"act":"read","slot":0})).unwrap(),
        Value::Null
    );
    draft(&a, file.clone(), json!({"act":"clear","slot":0})).unwrap();
    assert_eq!(
        draft(&a, file.clone(), json!({"act":"read","slot":0})).unwrap(),
        Value::Null
    );

    draft(&a, file, json!({"act":"save","slot":0,"snapshot":words})).unwrap();
    letter(&a, "Letter.docx");
    std::fs::write(a.path("Letter.docx"), b"changed by another program").unwrap();
    let changed = json!([a.pick(&[a.path("Letter.docx")])["handle"]]);
    assert_eq!(draft(&a, changed, json!({"act":"read","slot":0})).unwrap(), Value::Null);
}

#[test]
fn turning_unfinished_work_off_removes_the_drafts_of_word_copies() {
    let a = app();
    let save = json!({"act":"save","slot":0,"snapshot":{"blocks":[]}});
    assert_eq!(draft(&a, json!([]), save.clone()).unwrap(), json!(true));
    let mut settings = a.call(json!({"do":"settings"})).unwrap();
    settings["keepUnsaved"] = json!(false);
    a.call(json!({"do":"setSettings","settings":settings})).unwrap();
    assert_eq!(std::fs::read_dir(a.path("config/word-drafts")).unwrap().count(), 0);
    assert_eq!(draft(&a, json!([]), save).unwrap(), json!(false));
    assert_eq!(
        draft(&a, json!([]), json!({"act":"read","slot":0})).unwrap(),
        Value::Null
    );
}

#[test]
fn a_word_copy_never_replaces_its_source_or_takes_a_wrong_ending() {
    let a = app();
    let file = letter(&a, "Letter.docx");
    let before = std::fs::read(a.path("Letter.docx")).unwrap();
    let handles = json!([file["handle"]]);
    let read = tool(&a, "words.read", handles.clone(), json!({}), Value::Null).unwrap();
    assert_eq!(a.call(json!({"do":"history"})).unwrap()[0]["name"], "Letter.docx");
    let mut copy =
        json!({"revision":read["revision"],"blocks":read["blocks"],"comments":read["comments"],"format":"docx"});
    let save = |params: &Value, name: &str| tool(&a, "words.save", handles.clone(), params.clone(), grant(&a, name));
    assert!(save(&copy, "Letter.docx").is_err());
    assert!(save(&copy, "Copy.pdf").is_err());
    save(&copy, "Copy.docx").unwrap();
    assert!(std::fs::read(a.path("Copy.docx")).unwrap().starts_with(b"PK"));
    copy["format"] = json!("exe");
    assert!(save(&copy, "Copy.exe").is_err());
    assert!(!a.path("Copy.pdf").exists() && !a.path("Copy.exe").exists());
    assert_eq!(std::fs::read(a.path("Letter.docx")).unwrap(), before);
    assert!(tool(&a, "notes.preview", handles, json!({}), Value::Null).is_err());
    let text = json!({"text":"BEGIN:VCALENDAR\r\nEND:VCALENDAR"});
    assert!(tool(&a, "calendar.write", json!([]), text.clone(), grant(&a, "Tasks.txt")).is_err());
    tool(&a, "calendar.write", json!([]), text, grant(&a, "Tasks.ics")).unwrap();
}

#[test]
fn a_word_save_cannot_replace_a_newer_destination() {
    let a = app();
    let copy = json!({"revision":"","blocks":[{"text":"Reviewed"}],"comments":true,"format":"docx"});
    let save = |grant| tool(&a, "words.save", json!([]), copy.clone(), grant);
    let path = a.path("Report.docx");
    let missing = grant(&a, "Report.docx");
    std::fs::write(&path, b"another file").unwrap();
    assert!(matches!(save(missing), Err(FfError::DestinationExists)));
    assert_eq!(std::fs::read(&path).unwrap(), b"another file");

    let earlier = grant(&a, "Report.docx");
    save(grant(&a, "Report.docx")).unwrap();
    let approved = std::fs::read(&path).unwrap();
    assert!(approved.starts_with(b"PK"));
    assert!(matches!(save(earlier), Err(FfError::InputChanged)));
    assert_eq!(std::fs::read(path).unwrap(), approved);
}

#[test]
fn a_word_file_that_changed_since_it_was_opened_is_neither_read_nor_copied() {
    let a = app();
    let file = letter(&a, "Letter.docx");
    let handles = json!([file["handle"]]);
    let read = tool(&a, "words.read", handles.clone(), json!({}), Value::Null).unwrap();
    // Another program saves a valid document in its place.
    let other = letter(&a, "Other.docx");
    let mut bytes = std::fs::read(a.path("Other.docx")).unwrap();
    bytes.extend(b"\0");
    std::fs::write(a.path("Letter.docx"), &bytes).unwrap();
    assert!(tool(&a, "words.read", json!([other["handle"]]), json!({}), Value::Null).is_ok());
    let refused = tool(&a, "words.read", handles.clone(), json!({}), Value::Null);
    assert!(matches!(refused, Err(FfError::InputChanged)), "{refused:?}");
    let copy = json!({"revision":read["revision"],"blocks":read["blocks"],"comments":read["comments"],"format":"docx"});
    let refused = tool(&a, "words.save", handles, copy, grant(&a, "Copy.docx"));
    assert!(matches!(refused, Err(FfError::InputChanged)), "{refused:?}");
    assert!(!a.path("Copy.docx").exists());
}
