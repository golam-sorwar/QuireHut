use super::*;

fn make(a: &App, count: usize) -> Value {
    let file = a.path("Welcome.docx");
    let script = r#"
from docx import Document
from docx.oxml import parse_xml
from docx.oxml.ns import nsdecls
import sys
doc=Document()
p=doc.add_paragraph()
p.add_run('Welcome').font.name='Missing Test Font 271'
p._p.append(parse_xml('<w:ins %s w:id="1" w:author="Reviewer"><w:r><w:t>addition</w:t></w:r></w:ins>' % nsdecls('w')))
for number in range(1,int(sys.argv[2])):
    doc.add_page_break()
    doc.add_paragraph('Lantern' if number==1 else 'Reading')
doc.save(sys.argv[1])
"#;
    assert!(std::process::Command::new("python3")
        .args(["-I", "-c", script])
        .arg(&file)
        .arg(count.to_string())
        .status()
        .unwrap()
        .success());
    a.pick(&[file])
}
fn open(a: &App, file: &Value) -> Result<Value> {
    a.call(json!({"do":"officePreview","ask":{"act":"open","handle":file["handle"]}}))
}
fn drafts(a: &App) -> Vec<PathBuf> {
    std::fs::read_dir(a.path("cache/work"))
        .unwrap()
        .flatten()
        .flat_map(|x| std::fs::read_dir(x.path()).into_iter().flatten().flatten())
        .map(|x| x.path())
        .filter(|p| p.extension().is_some_and(|e| e == "pdf"))
        .collect()
}
#[test]
fn places_marked_in_the_preview_stay_with_the_original_document() {
    let a = app();
    let file = make(&a, 2);
    let session = open(&a, &file).unwrap()["session"]["session"].clone();
    let places = json!([{"page":1,"note":"Reply on Friday"}]);
    let saved = a
        .call(json!({"do":"savePlaces","handle":session,"places":places}))
        .unwrap();
    assert!(!saved["id"].as_str().unwrap().is_empty());
    a.call(json!({"do":"setLastPlace","handle":session,"page":1})).unwrap();
    a.call(json!({"do":"close","session":session})).unwrap();
    let kept = a.call(json!({"do":"filePlaces","handle":file["handle"]})).unwrap();
    assert_eq!((&kept["places"], &kept["lastPage"]), (&places, &json!(1)));
    let again = open(&a, &file).unwrap()["session"]["session"].clone();
    let got = a.call(json!({"do":"filePlaces","handle":again})).unwrap();
    assert_eq!(got["id"], saved["id"]);
}
#[test]
fn the_preview_has_its_own_search_and_can_never_replace_the_original() {
    let a = app();
    let file = make(&a, 2);
    let source = a.path("Welcome.docx");
    let bytes = std::fs::read(&source).unwrap();
    let p = open(&a, &file).unwrap();
    assert_eq!(p["name"], "Welcome.docx");
    assert_eq!(p["kind"], "docx");
    assert_eq!(p["session"]["dirty"], false);
    assert_eq!(p["session"]["info"]["pages"].as_array().unwrap().len(), 2);
    assert!(!p.to_string().contains(a.dir.path().to_str().unwrap()));
    assert!(!p["warnings"].as_array().unwrap().is_empty());
    let session = &p["session"]["session"];
    assert_eq!(drafts(&a).len(), 1);
    a.call(json!({"do":"releaseMemory"})).unwrap();
    let hits = a
        .call(json!({"do":"search","session":session,"text":"Lantern"}))
        .unwrap();
    assert_eq!(hits[0]["page"], 1);
    assert!(a
        .call(json!({"do":"edit","session":session,"op":{"op":"delete-pages","pages":"1"}}))
        .is_err());
    *a.shell.save.lock().unwrap() = Some(source.clone());
    let grant = a.call(json!({"do":"pickSave","name":"Welcome.pdf"})).unwrap();
    assert!(a
        .call(json!({"do":"saveSession","session":session,"grant":grant["grant"],"replaceOriginal":true}))
        .is_err());
    // Export uses a separate command, and a PDF name can still refer to the Word input.
    let alias = a.path("Alias.pdf");
    std::fs::hard_link(&source, &alias).unwrap();
    for name in ["Welcome.docx", "Alias.pdf", "Wrong.docx"] {
        let grant = destination(&a, name);
        assert!(a
            .call(json!({"do":"officePreview","ask":{"act":"copy","session":session,"grant":grant}}))
            .is_err());
    }
    assert_eq!(std::fs::read(&alias).unwrap(), bytes);
    assert_eq!(std::fs::read(&source).unwrap(), bytes);
    assert!(!a.path("Wrong.docx").exists());
    let saved = a.path("New document.pdf");
    *a.shell.save.lock().unwrap() = Some(saved.clone());
    let grant = a.call(json!({"do":"pickSave","name":"Welcome.pdf"})).unwrap();
    let copy = a
        .call(json!({"do":"officePreview","ask":{"act":"copy","session":session,"grant":grant["grant"]}}))
        .unwrap();
    assert_eq!(copy["name"], "New document.pdf");
    let edit = a.call(json!({"do":"open","handle":copy["handle"]})).unwrap();
    assert_ne!(edit["session"], *session);
    a.call(json!({"do":"edit","session":edit["session"],"op":{"op":"delete-pages","pages":"1"}}))
        .unwrap();
    a.call(json!({"do":"close","session":edit["session"]})).unwrap();
    a.call(json!({"do":"close","session":session})).unwrap();
    assert!(std::fs::read(saved).unwrap().starts_with(b"%PDF-"));
    assert!(drafts(&a).is_empty());
    assert_eq!(std::fs::read(source).unwrap(), bytes);
}
#[test]
fn a_damaged_or_locked_document_leaves_no_preview() {
    let a = app();
    for (name, bytes) in [
        ("broken.docx", b"PK\x03\x04broken".as_slice()),
        ("locked.docx", b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1EncryptedPackage"),
    ] {
        let f = a.file(name, bytes);
        assert!(open(&a, &f).is_err());
        assert_eq!(std::fs::read(a.path(name)).unwrap(), bytes);
        assert!(drafts(&a).is_empty());
    }
}
#[test]
fn stopping_a_long_preview_releases_the_file_for_another_attempt() {
    let a = app();
    let file = make(&a, 100);
    let broker = a.b.clone();
    let h = file["handle"].clone();
    let run = std::thread::spawn(move || {
        broker.run(serde_json::from_value(json!({"do":"officePreview","ask":{"act":"open","handle":h}})).unwrap())
    });
    let end = Instant::now() + Duration::from_secs(8);
    while !run.is_finished() && Instant::now() < end {
        if a.call(json!({"do":"officePreview","ask":{"act":"cancel","handle":file["handle"]}}))
            .unwrap()
            == true
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(matches!(run.join().unwrap(), Err(FfError::Cancelled)));
    assert!(drafts(&a).is_empty());
    let p = open(&a, &file).unwrap();
    assert_eq!(p["session"]["info"]["pages"].as_array().unwrap().len(), 100);
    let files = drafts(&a);
    assert_eq!(files.len(), 1);
    let dir = a.dir;
    drop(a.b);
    let _next = start(Arc::new(Fake::default()), dir.path());
    assert!(!files[0].exists());
}

fn destination(a: &App, name: &str) -> Value {
    *a.shell.save.lock().unwrap() = Some(a.path(name));
    a.call(json!({"do":"pickSave","name":name})).unwrap()["grant"].clone()
}

#[test]
fn renaming_a_recent_document_updates_all_its_handles_without_returning_paths() {
    let a = app();
    let file = make(&a, 2);
    let original = std::fs::read(a.path("Welcome.docx")).unwrap();
    let p = open(&a, &file).unwrap();
    let recent = a.call(json!({"do":"history"})).unwrap()[0].clone();
    let handle = &recent["file"]["handle"];
    let rename = |name: &str| a.call(json!({"do":"officePreview","ask":{"act":"rename","handle":handle,"name":name}}));
    std::fs::write(a.path("Taken.docx"), b"occupied").unwrap();
    for name in ["Taken.docx", "../Other.docx", "Other.pdf", "Welcome.docx"] {
        assert!(rename(name).is_err());
    }
    assert_eq!(std::fs::read(a.path("Taken.docx")).unwrap(), b"occupied");
    let out = rename("Welcome again.docx").unwrap();
    assert_eq!(out["name"], "Welcome again.docx");
    assert!(!out.to_string().contains(a.dir.path().to_str().unwrap()));
    assert!(!a.path("Welcome.docx").exists());
    let history = a.call(json!({"do":"history"})).unwrap();
    assert_eq!(history[0]["id"], recent["id"]);
    assert_eq!(history[0]["name"], out["name"]);
    assert!(!history[0]["file"].is_null());
    let grant = destination(&a, "Welcome again.docx");
    assert!(a
        .call(json!({"do":"officePreview","ask":{"act":"copy","session":p["session"]["session"],"grant":grant}}))
        .is_err());
    let copied=a.call(json!({"do":"officePreview","ask":{"act":"duplicate","handle":file["handle"],"grant":destination(&a,"Another.docx")}})).unwrap();
    assert_eq!(copied["name"], "Another.docx");
    assert_eq!(std::fs::read(a.path("Another.docx")).unwrap(), original);
    assert_eq!(std::fs::read(a.path("Welcome again.docx")).unwrap(), original);
}

#[test]
fn copies_cannot_replace_the_source_or_its_alias_and_changed_inputs_are_refused() {
    let a = app();
    let file = a.file("Original.txt", b"Example");
    std::fs::hard_link(a.path("Original.txt"), a.path("Alias.txt")).unwrap();
    let duplicate = |name: &str| {
        a.call(json!({"do":"officePreview","ask":{"act":"duplicate","handle":file["handle"],"grant":destination(&a,name)}}))
    };
    for name in ["Original.txt", "Alias.txt", "Other.docx"] {
        assert!(duplicate(name).is_err());
    }
    std::fs::write(a.path("Original.txt"), b"Edited example").unwrap();
    assert!(matches!(duplicate("Another.txt"), Err(FfError::InputChanged)));
    assert!(matches!(
        a.call(json!({"do":"officePreview","ask":{"act":"rename","handle":file["handle"],"name":"New.txt"}})),
        Err(FfError::InputChanged)
    ));
    assert!(!a.path("Another.txt").exists());
    assert_eq!(std::fs::read(a.path("Original.txt")).unwrap(), b"Edited example");
}

#[test]
fn text_and_markdown_use_the_open_preview_and_keep_the_document_protected() {
    let a = app();
    let file = make(&a, 2);
    let original = std::fs::read(a.path("Welcome.docx")).unwrap();
    let p = open(&a, &file).unwrap();
    let export = |session: &Value, name: &str, markdown: bool| {
        a.call(json!({"do":"officePreview","ask":{
            "act":"text","session":session,"grant":destination(&a,name),"markdown":markdown
        }}))
    };
    let session = &p["session"]["session"];
    assert!(export(session, "Welcome.docx", false).is_err());
    let plain = export(session, "Page.txt", false).unwrap();
    let markdown = export(session, "Page.md", true).unwrap();
    a.call(json!({"do":"close","session":session})).unwrap();
    for (name, id) in [("Page.txt", plain), ("Page.md", markdown)] {
        let job = a.wait(id.as_str().unwrap());
        assert_eq!(job.state, JobState::Completed, "{job:?}");
        let text = std::fs::read_to_string(a.path(name)).unwrap();
        assert!(text.contains("Lantern"), "{text}");
        a.call(json!({"do":"forgetJob","job":id})).unwrap();
    }
    assert!(drafts(&a).is_empty());
    assert_eq!(std::fs::read(a.path("Welcome.docx")).unwrap(), original);
}
