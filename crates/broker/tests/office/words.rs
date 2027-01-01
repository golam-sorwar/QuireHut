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

/// Three people, and a letter of one line for each.
fn letters(a: &App) -> (Value, Value) {
    std::fs::write(a.path("List.csv"), "Name,Town\nAnn,Cork\nBob,Galway\nCid,Sligo\n").unwrap();
    let list = a.pick(&[a.path("List.csv")])["handle"].clone();
    let found = tool(a, "words.list", json!([list]), json!({"sheet":null}), Value::Null).unwrap();
    let blank = tool(a, "words.read", json!([]), json!({}), Value::Null).unwrap();
    let rows: Vec<_> = found["recipients"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["sourceRow"].clone())
        .collect();
    let params = json!({"sheet":found["sheet"],"sourceRows":rows,"listRevision":found["listRevision"],
        "revision":blank["revision"],"blocks":[{"text":"Dear {{Name}} of {{Town}}","locked":false}],"comments":false,
        "layout":"separate","format":"docx","field":"Name","omit":true,"allowMissing":false});
    (json!([list]), params)
}
fn all_files(folder: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|f| f.unwrap())
        .map(|f| {
            (
                f.file_name().to_string_lossy().into_owned(),
                std::fs::read(f.path()).unwrap(),
            )
        })
        .collect();
    files.sort();
    files
}

#[test]
fn letters_in_a_folder_go_on_after_a_restart_without_a_second_copy() {
    let a = app();
    let one = |a: &App, list: &Value, params: &Value, at: usize| {
        let to = a.call(json!({"do":"pickFolder"})).unwrap()["grant"].clone();
        let names = tool(a, "words.preview", list.clone(), params.clone(), Value::Null).unwrap();
        let mut letter = params.clone();
        letter["sourceRows"] = json!([params["sourceRows"][at]]);
        draft(
            a,
            list.clone(),
            json!({"act":"letter","grant":to,"name":names[at]["name"],"letter":letter}),
        )
    };
    let (list, params) = letters(&a);
    for at in [0, 1] {
        assert_eq!(one(&a, &list, &params, at).unwrap()["state"], "saved");
    }
    let before = all_files(&a.path("out"));
    assert_eq!(before.len(), 2);
    let a = again(a);
    let (list, params) = letters(&a);
    let states: Vec<_> = (0..3)
        .map(|at| one(&a, &list, &params, at).unwrap()["state"].clone())
        .collect();
    assert_eq!(states, ["kept", "kept", "saved"]);
    let after = all_files(&a.path("out"));
    assert_eq!((after.len(), &after[..2]), (3, &before[..]));
    assert_eq!(after[2].0, "0003-Cid.docx");
    let file = json!([a.pick(&[a.path("out/0003-Cid.docx")])["handle"]]);
    let read = tool(&a, "words.read", file, json!({}), Value::Null).unwrap();
    assert_eq!(read["blocks"][0]["text"], "Dear Cid of Sligo");
    // The same row under another name would be a second letter for one person.
    let mut other = params.clone();
    other["field"] = json!("Town");
    assert!(one(&a, &list, &other, 0).is_err());
    // A name that the page made up is not written, and neither is a letter from a list that has changed.
    let to = a.call(json!({"do":"pickFolder"})).unwrap()["grant"].clone();
    let mut letter = params.clone();
    letter["sourceRows"] = json!([params["sourceRows"][0]]);
    let ask = |name: &str| json!({"act":"letter","grant":to,"name":name,"letter":letter});
    assert!(draft(&a, list.clone(), ask("0009-Eve.docx")).is_err());
    std::fs::remove_file(a.path("out/0001-Ann.docx")).unwrap();
    std::fs::write(a.path("List.csv"), "Name,Town\nEve,Cork\n").unwrap();
    assert!(draft(&a, list, ask("0001-Ann.docx")).is_err());
    assert_eq!(all_files(&a.path("out")).len(), 2);
}

/// The page counts what is `saved` or `kept` as a letter that this person has.
#[test]
fn a_file_in_the_folder_counts_only_as_the_letter_of_the_person_it_is_for() {
    for format in ["docx", "pdf"] {
        let a = app();
        let to = a.call(json!({"do":"pickFolder"})).unwrap()["grant"].clone();
        let run = |rows: &str| {
            std::fs::write(a.path("List.csv"), format!("Title,Name\n{rows}")).unwrap();
            let list = json!([a.pick(&[a.path("List.csv")])["handle"]]);
            let found = tool(&a, "words.list", list.clone(), json!({"sheet":null}), Value::Null).unwrap();
            let one = |at: usize| {
                let letter = json!({"sheet":null,"sourceRows":[at + 2],"listRevision":found["listRevision"],
                    "revision":"","blocks":[{"text":"Dear {{Title}} {{Name}}"}],"comments":false,
                    "layout":"separate","format":format,"field":"Title","omit":true});
                let title = rows.lines().nth(at).unwrap().split(',').next().unwrap();
                let name = format!("{:04}-{title}.{format}", at + 1);
                let made = draft(
                    &a,
                    list.clone(),
                    json!({"act":"letter","grant":to,"name":name,"letter":letter}),
                );
                made.unwrap()["state"].as_str().unwrap().to_owned()
            };
            (0..3).map(one).collect::<Vec<_>>()
        };
        // A pre-existing file is never ours to remove, even if it looks like a staged copy.
        let unrelated = a.path("out/.0123456789abcdef0123456789abcdef.tmp");
        std::fs::write(&unrelated, b"unrelated notes").unwrap();
        let first = "Mr,Adam\nMs,Berta\nMs,Carla\n";
        assert_eq!(run(first), ["saved"; 3]);
        assert_eq!(run(first), ["kept"; 3]);
        let berta = a.path("out").join(format!("0002-Ms.{format}"));
        let before = std::fs::read(&berta).unwrap();
        for other in [format!("0001-Mr.{format}"), format!("0003-Ms.{format}")] {
            std::fs::remove_file(a.path("out").join(other)).unwrap();
        }
        // The first person was taken out of the list, so the second letter now belongs to Carla.
        assert_eq!(run("Ms,Berta\nMs,Carla\nMr,Dan\n"), ["saved", "conflict", "saved"]);
        assert_eq!(std::fs::read(&berta).unwrap(), before);
        std::fs::write(&berta, b"notes of somebody").unwrap();
        assert_eq!(run("Ms,Berta\nMs,Carla\nMr,Dan\n"), ["kept", "conflict", "kept"]);
        assert_eq!(std::fs::read(&berta).unwrap(), b"notes of somebody");
        assert_eq!(std::fs::read(&unrelated).unwrap(), b"unrelated notes");
    }
}

#[test]
fn a_zip_of_letters_is_continued_after_a_restart_and_the_earlier_one_stays() {
    let a = app();
    let (list, params) = letters(&a);
    let mut some = params.clone();
    some["sourceRows"] = json!([params["sourceRows"][0], params["sourceRows"][2]]);
    let place = grant(&a, "Letters.zip");
    let first = tool(&a, "words.letters", list, some, place.clone()).unwrap();
    assert_eq!(first["count"], 2);
    // The page can take the file it has just saved, to go on with it at once.
    let saved = draft(&a, json!([]), json!({"act":"saved","grant":place})).unwrap();
    assert_eq!(saved["name"], "Letters.zip");
    let earlier = std::fs::read(a.path("Letters.zip")).unwrap();
    let a = again(a);
    let (list, mut params) = letters(&a);
    let zip = a.pick(&[a.path("Letters.zip")])["handle"].clone();
    params["resume"] = json!(true);
    let handles = json!([zip, list[0]]);
    assert!(tool(
        &a,
        "words.letters",
        handles.clone(),
        params.clone(),
        grant(&a, "Letters.zip")
    )
    .is_err());
    let next = tool(&a, "words.letters", handles, params, grant(&a, "Letters 2.zip")).unwrap();
    let states: Vec<_> = next["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["state"].clone())
        .collect();
    assert_eq!(
        (next["count"].as_u64(), states),
        (Some(1), vec![json!("kept"), json!("saved"), json!("kept")])
    );
    assert_eq!(std::fs::read(a.path("Letters.zip")).unwrap(), earlier);
    let zip = zip::ZipArchive::new(std::fs::File::open(a.path("Letters 2.zip")).unwrap()).unwrap();
    let mut names: Vec<_> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
    names.sort();
    assert_eq!(names, ["0001-Ann.docx", "0002-Bob.docx", "0003-Cid.docx"]);
}

/// The page writes the task first and the reminder second. The program can end between them.
#[test]
fn a_reminder_whose_task_was_saved_before_the_program_ended_is_finished_without_a_second_task() {
    let a = app();
    let id = "0c4f7a52-1d1e-4b7e-9a55-6f1f5f0c0a11";
    let notes = |a: &App, ask: Value| a.call(json!({"do":"notebook","ask":ask})).unwrap();
    notes(&a, json!({"act":"choose"}));
    let text = format!("- [ ] Follow up on 2 omitted recipients 2099-02-03 @id:{id}\n");
    let saved = notes(
        &a,
        json!({"act":"save","note":{"title":"Follow up","text":text,"links":[],"id":"","revision":"","tags":[],"pinned":false,"modified":0}}),
    );
    let a = again(a);
    let reminders = |ask: Value| a.call(json!({"do":"reminders","ask":ask})).unwrap();
    assert_eq!(reminders(json!({"act":"list"})), json!([]));
    notes(&a, json!({"act":"list"}));
    let found = notes(&a, json!({"act":"search","query":id}));
    assert_eq!(found["notes"].as_array().unwrap().len(), 1);
    let note = notes(&a, json!({"act":"read","id":found["notes"][0]["id"]}));
    assert_eq!((&note["id"], &note["text"]), (&saved["id"], &json!(text)));
    let reminder = json!({"id":format!("task-line-{id}"),"note":note["id"],"title":"Follow up","date":"2099-02-03",
        "time":null,"zone":"UTC","repeat":"once","state":"waiting","laterUntil":null,"shown":[]});
    reminders(json!({"act":"save","reminder":reminder}));
    let a = again(a);
    let all = a.call(json!({"do":"reminders","ask":{"act":"list"}})).unwrap();
    assert_eq!(all.as_array().unwrap().len(), 1);
    assert_eq!(all[0]["id"], format!("task-line-{id}"));
}
