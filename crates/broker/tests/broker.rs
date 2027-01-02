//! End-to-end behaviour through the same commands the interface sends, with real worker processes.
mod built;
use ff_broker::*;
use ff_core::*;
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};

#[test]
fn open_with_offers_the_same_files_as_the_general_picker() {
    let config: Value = serde_json::from_str(include_str!("../../../apps/desktop/src-tauri/tauri.conf.json")).unwrap();
    let mut offered = Vec::new();
    for association in config["bundle"]["fileAssociations"].as_array().unwrap() {
        assert_eq!(association["rank"], "Alternate");
        for ext in association["ext"].as_array().unwrap() {
            offered.push(ext.as_str().unwrap());
        }
    }
    let mut expected = vec!["pdf"];
    expected.extend(ff_export::files::IMAGES);
    expected.extend(ff_export::files::DOCUMENTS);
    expected.extend_from_slice(MEDIA_EXTENSIONS);
    offered.sort_unstable();
    expected.sort_unstable();
    assert_eq!(offered, expected);
}

#[test]
fn a_queued_download_can_only_open_the_file_that_finished() {
    use std::fs;

    let a = app();
    let folder = a.dir.path().canonicalize().unwrap().join("Downloads");
    fs::create_dir(&folder).unwrap();
    let path = folder.join("report.pdf");
    fs::write(&path, "saved").unwrap();
    let saved = Identity::of(&path).unwrap();
    let deliver = || a.b.open_download(path.clone(), saved.clone());
    let opened = || {
        a.events.try_iter().find_map(|event| match event {
            Event::Opened(files) => Some(files),
            _ => None,
        })
    };

    // The name changes while the request waits for the window or the blocking thread.
    let moved = folder.join("original.pdf");
    fs::rename(&path, &moved).unwrap();
    assert!(deliver().is_err());
    fs::create_dir(&path).unwrap();
    fs::write(path.join("not selected.pdf"), "private").unwrap();
    assert!(deliver().is_err());
    fs::remove_dir_all(&path).unwrap();
    fs::hard_link(&moved, &path).unwrap();
    assert!(deliver().is_err());
    fs::remove_file(&path).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&moved, &path).unwrap();
        assert!(deliver().is_err());
        fs::remove_file(&path).unwrap();
    }
    fs::rename(&moved, &path).unwrap();
    #[cfg(unix)]
    {
        let other = folder.with_file_name("elsewhere");
        fs::rename(&folder, &other).unwrap();
        std::os::unix::fs::symlink(&other, &folder).unwrap();
        assert!(deliver().is_err());
        fs::remove_file(&folder).unwrap();
        fs::rename(&other, &folder).unwrap();
    }
    assert!(opened().is_none());

    deliver().unwrap();
    let files = opened().unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].name, "report.pdf");
    assert_eq!(files[0].bytes, saved.len);

    // A lookalike must fail both a fresh handoff and a later use of the issued handle.
    fs::rename(&path, &moved).unwrap();
    fs::write(&path, "other").unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(saved.modified().unwrap())
        .unwrap();
    assert!(saved.looks_like(&Identity::of(&path).unwrap()));
    assert!(deliver().is_err());
    assert_eq!(
        a.call(json!({"do":"open","handle":files[0].handle})),
        Err(FfError::InputChanged)
    );
    fs::remove_file(&path).unwrap();
    fs::rename(&moved, &path).unwrap();
    fs::write(&path, "edited in place").unwrap();
    assert!(deliver().is_err());
    assert!(opened().is_none());
}

#[derive(Default)]
struct Fake {
    files: Mutex<Vec<PathBuf>>,
    folder: Mutex<Option<PathBuf>>,
    save: Mutex<Option<PathBuf>>,
    visits: Mutex<usize>,
    events: Mutex<Option<mpsc::Sender<Event>>>,
}
impl Shell for Fake {
    fn pick_files(&self, _: bool, _: &[&str]) -> Vec<PathBuf> {
        self.files.lock().unwrap().clone()
    }
    fn pick_folder(&self) -> Option<PathBuf> {
        self.folder.lock().unwrap().clone()
    }
    fn pick_save(&self, _: &str) -> Option<PathBuf> {
        self.save.lock().unwrap().clone()
    }
    fn open(&self, _: &Path) -> std::io::Result<()> {
        Ok(())
    }
    fn reveal(&self, _: &Path) -> std::io::Result<()> {
        Ok(())
    }
    fn open_website(&self) -> std::io::Result<()> {
        *self.visits.lock().unwrap() += 1;
        Ok(())
    }
    fn clipboard_image(&self) -> Option<(u32, u32, Vec<u8>)> {
        Some((2, 1, vec![255, 0, 0, 255, 0, 255, 0, 255]))
    }
    fn emit(&self, e: Event) {
        if let Some(s) = &*self.events.lock().unwrap() {
            let _ = s.send(e);
        }
    }
}
struct App {
    b: Arc<Broker>,
    shell: Arc<Fake>,
    dir: tempfile::TempDir,
    events: mpsc::Receiver<Event>,
}

fn start(shell: Arc<Fake>, dir: &Path) -> Arc<Broker> {
    let worker = built::worker();
    let places = Places {
        worker,
        config: dir.join("config"),
        cache: dir.join("cache"),
        version: "test".into(),
    };
    Broker::new(shell, places).unwrap()
}
#[test]
fn recovery_copies_that_cannot_be_cleared_do_not_stop_the_start() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("config")).unwrap();
    for folder in ["word-drafts", "sheet-drafts"] {
        std::fs::write(dir.path().join("config").join(folder), "in the way").unwrap();
    }
    let app = app_in(dir);
    assert_eq!(
        std::fs::read_to_string(app.dir.path().join("config/word-drafts")).unwrap(),
        "in the way"
    );
}

#[test]
fn a_failed_cleanup_does_not_turn_recovery_off_after_restart() {
    for blocked in [
        "config/word-drafts",
        "config/sheet-drafts",
        "config/api-draft.json",
        "cache/unsaved",
    ] {
        let a = app();
        let path = a.path(blocked);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        if blocked.ends_with(".json") {
            std::fs::create_dir(&path).unwrap();
        } else {
            std::fs::write(&path, "in the way").unwrap();
        }
        let mut settings = a.call(json!({"do":"settings"})).unwrap();
        settings["keepUnsaved"] = false.into();
        assert!(a.call(json!({"do":"setSettings","settings":settings})).is_err());
        assert!(a.b.keeps_unsaved(), "{blocked}");
        let a = a.reopen();
        assert!(a.b.keeps_unsaved(), "{blocked}");
        assert!(path.exists());
    }
}

fn app() -> App {
    app_in(tempfile::tempdir().unwrap())
}
fn app_in(dir: tempfile::TempDir) -> App {
    let (tx, events) = mpsc::channel();
    let shell = Arc::new(Fake {
        events: Mutex::new(Some(tx)),
        ..Default::default()
    });
    let out = dir.path().join("out");
    std::fs::create_dir(&out).unwrap();
    *shell.folder.lock().unwrap() = Some(out);
    let b = start(shell.clone(), dir.path());
    App { b, shell, dir, events }
}
impl App {
    // Drop the previous mailbox owner before starting the next window on the same profile.
    fn reopen(mut self) -> Self {
        drop(self.b);
        self.b = start(self.shell.clone(), self.dir.path());
        self
    }

    // The process ran its exit hook without the window confirming that work could be discarded.
    fn interrupted(self) -> Self {
        self.b.close();
        self.reopen()
    }

    fn call(&self, v: Value) -> Result<Value> {
        match self.b.run(serde_json::from_value(v).unwrap())? {
            Reply::Json(v) => Ok(v),
            Reply::Pixels(p) => Ok(json!(p.len())),
        }
    }
    fn raw(&self, v: Value) -> Vec<u8> {
        match self.b.run(serde_json::from_value(v).unwrap()).unwrap() {
            Reply::Pixels(p) => p,
            _ => panic!(),
        }
    }
    fn path(&self, n: &str) -> PathBuf {
        self.dir.path().join(n)
    }
    fn file(&self, n: &str, b: &[u8]) -> Value {
        let p = self.path(n);
        std::fs::write(&p, b).unwrap();
        self.pick(&[p])
    }
    fn pick(&self, p: &[PathBuf]) -> Value {
        *self.shell.files.lock().unwrap() = p.to_vec();
        let v = self.call(json!({"do":"pickFiles","many":true})).unwrap();
        if p.len() == 1 {
            json!({"handle": v[0]["handle"], "revision": v[0]["revision"]})
        } else {
            v
        }
    }
    fn folder(&self) -> String {
        self.call(json!({"do":"pickFolder"})).unwrap()["grant"]
            .as_str()
            .unwrap()
            .into()
    }
    fn start(&self, inputs: Value, steps: Value, extra: Value) -> Result<String> {
        let mut r = json!({"schema":1,"inputs":inputs,"steps":steps});
        for (k, v) in extra.as_object().unwrap() {
            r[k] = v.clone();
        }
        self.call(json!({"do":"start","request":r}))
            .map(|v| v.as_str().unwrap().to_owned())
    }
    fn wait(&self, job: &str) -> JobSnapshot {
        let t = Instant::now();
        loop {
            let s = match self
                .b
                .run(serde_json::from_value(json!({"do":"snapshot","job":job})).unwrap())
                .unwrap()
            {
                Reply::Json(v) => serde_json::from_value::<JobSnapshot>(v).unwrap(),
                _ => panic!(),
            };
            if s.state.finished() {
                return s;
            }
            assert!(t.elapsed() < Duration::from_secs(60), "{s:?}");
            std::thread::sleep(Duration::from_millis(15));
        }
    }
    fn job(&self, inputs: Value, steps: Value, extra: Value) -> JobSnapshot {
        let j = self.start(inputs, steps, extra).unwrap();
        self.wait(&j)
    }
    fn out(&self) -> Vec<String> {
        let mut v: Vec<_> = std::fs::read_dir(self.path("out"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        v.sort();
        v
    }
}
fn photo(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |x, y| {
        let n = (x.wrapping_mul(2654435761) ^ y.wrapping_mul(40503)) >> 3 & 31;
        image::Rgb([(x * 255 / w) as u8, (y * 255 / h) as u8 / 2 + n as u8, 128 + n as u8])
    });
    let mut c = std::io::Cursor::new(vec![]);
    img.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut c, 95))
        .unwrap();
    c.into_inner()
}
fn document(n: usize) -> Vec<u8> {
    let mut d = ff_pdf::Doc::blank();
    let ids: Vec<_> = (0..n)
        .map(|_| ff_pdf::pages::blank_page(&mut d, 595.0, 842.0, None).unwrap())
        .collect();
    d.set_pages(&ids).unwrap();
    for p in 0..n {
        ff_pdf::draw::add_text(
            &mut d,
            p,
            &Area {
                x: 60.0,
                y: 60.0,
                w: 400.0,
                h: 40.0,
            },
            &format!("Page {} text", p + 1),
            14.0,
            "#000000",
            false,
        )
        .unwrap();
    }
    d.save().unwrap()
}

/// T01 and the priority workflow: exact size, strict byte limit, original kept.
#[test]
fn id_photo_flow() {
    let a = app();
    let src = photo(2000, 1500);
    let f = a.file("photo.jpg", &src);
    let steps = json!([{"op":"orient","mode":"auto"},{"op":"resize","width":600,"height":600,"mode":"cover"},{"op":"metadata","policy":"remove-personal","colour":"srgb"},{"op":"encode","format":"jpeg","maxBytes":199999,"minQuality":60}]);
    // A draft first, then a save that never touches the original.
    let s = a.job(
        json!([f]),
        steps.clone(),
        json!({"pattern":"{stem}-{width}x{height}.{ext}"}),
    );
    let o = &s.items[0].outputs[0];
    assert_eq!(
        (o.name.as_str(), o.saved, o.facts.width, o.facts.height),
        ("photo-600x600.jpg", false, Some(600), Some(600))
    );
    assert!(o.facts.bytes <= 199_999 && a.out().is_empty());
    let r = a
        .call(json!({"do":"saveDrafts","handles":[o.handle],"grant":a.folder()}))
        .unwrap();
    assert_eq!(r[0]["file"]["name"], "photo-600x600.jpg");
    let saved = std::fs::read(a.path("out/photo-600x600.jpg")).unwrap();
    assert_eq!(saved.len() as u64, o.facts.bytes);
    assert_eq!(image::load_from_memory(&saved).unwrap().width(), 600);
    assert_eq!(std::fs::read(a.path("photo.jpg")).unwrap(), src);
    // The original cannot be chosen as the save target.
    let s = a.job(json!([f]), steps, json!({}));
    *a.shell.save.lock().unwrap() = Some(a.path("photo.jpg"));
    let g = a.call(json!({"do":"pickSave","name":"photo.jpg"})).unwrap()["grant"].clone();
    assert_eq!(
        a.call(json!({"do":"saveDrafts","handles":[s.items[0].outputs[0].handle],"grant":g}))
            .unwrap()[0]["error"]["code"],
        "invalidRequest"
    );
    assert_eq!(std::fs::read(a.path("photo.jpg")).unwrap(), src);
}

/// T02, T08: one bad file does not stop the others, and duplicates are listed once.
#[test]
fn batch_isolates_failures_and_retries() {
    let a = app();
    for i in 0..6 {
        std::fs::write(a.path(&format!("p{i}.jpg")), photo(400 + i * 10, 300)).unwrap();
    }
    std::fs::write(a.path("p6.jpg"), b"\xff\xd8\xff broken").unwrap();
    let mut paths: Vec<PathBuf> = (0..7).map(|i| a.path(&format!("p{i}.jpg"))).collect();
    paths.push(a.path("p0.jpg"));
    let v = a.pick(&paths);
    assert_eq!(v.as_array().unwrap().len(), 7);
    let inputs: Vec<Value> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|f| json!({"handle":f["handle"],"revision":f["revision"]}))
        .collect();
    let s = a.job(
        json!(inputs),
        json!([{"op":"resize","longest":100},{"op":"encode","format":"webp","quality":80}]),
        json!({"destination":{"grant":a.folder()},"resource":"fast"}),
    );
    assert_eq!(s.state, JobState::Failed);
    assert_eq!(s.items.iter().filter(|i| i.state == JobState::Completed).count(), 6);
    assert!(
        matches!(s.items[6].error, Some(FfError::Damaged { .. })),
        "{:?}",
        s.items[6].error
    );
    assert_eq!(a.out(), (0..6).map(|i| format!("p{i}.webp")).collect::<Vec<_>>());
    assert_eq!(a.call(json!({"do":"retry","job":s.job})).unwrap(), 1);
    assert_eq!(
        a.wait(&s.job)
            .items
            .iter()
            .filter(|i| i.state == JobState::Failed)
            .count(),
        1
    );
    assert_eq!(a.out().len(), 6, "finished items are not repeated");
}

/// T12: stopping is quick, leaves nothing behind and allows a retry.
#[test]
fn cancel_pause_and_conflicts() {
    let a = app();
    let f = a.file("big.jpg", &photo(5000, 4000));
    let j = a
        .start(
            json!([f]),
            json!([{"op":"encode","format":"avif","quality":80}]),
            json!({"destination":{"grant":a.folder()}}),
        )
        .unwrap();
    loop {
        if let Ok(Event::Job(e)) = a.events.recv_timeout(Duration::from_secs(20)) {
            if e.item.state == JobState::Running && !e.item.phase.is_empty() {
                break;
            }
        }
    }
    let t = Instant::now();
    a.call(json!({"do":"cancel","job":j})).unwrap();
    let s = a.wait(&j);
    assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
    assert_eq!(
        (s.state, s.items[0].error.clone()),
        (JobState::Cancelled, Some(FfError::Cancelled))
    );
    assert!(a.out().is_empty());

    let f = a.file("s.jpg", &photo(300, 200));
    let go = |c: &str| {
        a.job(
            json!([f]),
            json!([{"op":"resize","width":50}]),
            json!({"destination":{"grant":a.folder(),"conflict":c}}),
        )
    };
    go("number");
    assert_eq!(go("number").items[0].outputs[0].name, "s (2).jpg");
    assert_eq!(go("ask").items[0].error, Some(FfError::DestinationExists));
    assert_eq!(
        go("skip").items[0].outputs[0].facts.warnings[0].code,
        "skipped-existing"
    );
    go("replace");
    assert_eq!(a.out(), ["s (2).jpg", "s.jpg"]);

    // The input changing after it was opened is noticed.
    std::fs::write(a.path("s.jpg"), photo(100, 100)).unwrap();
    assert_eq!(go("number").items[0].error, Some(FfError::InputChanged));
}

#[test]
fn reading_notes_follow_only_a_successful_replacement_and_survive_restart() {
    let a = app();
    let file = a.file("letter.pdf", &document(3));
    let s = a.call(json!({"do":"open","handle":file["handle"]})).unwrap()["session"].clone();
    let places = json!([{"page":2,"note":"Closing paragraph"}]);
    let read = |handle: &Value| a.call(json!({"do":"filePlaces","handle":handle})).unwrap();
    let saved = a.call(json!({"do":"savePlaces","handle":s,"places":places})).unwrap();
    a.call(json!({"do":"setLastPlace","handle":s,"page":1})).unwrap();
    a.call(json!({"do":"edit","session":s,"op":{"op":"delete-pages","pages":"3"}}))
        .unwrap();
    assert_eq!(read(&s)["places"], places);
    a.call(json!({"do":"undo","session":s})).unwrap();
    assert_eq!(read(&s)["places"], places);
    a.call(json!({"do":"redo","session":s})).unwrap();
    let save = |path: &str, replace: bool| {
        *a.shell.save.lock().unwrap() = Some(a.path(path));
        let g = a.call(json!({"do":"pickSave","name":"letter.pdf"})).unwrap()["grant"].clone();
        a.call(json!({"do":"saveSession","session":s,"grant":g,"replaceOriginal":replace}))
    };
    save("out/letter.pdf", false).unwrap();
    let copy = a.pick(&[a.path("out/letter.pdf")]);
    let separate = read(&copy["handle"]);
    assert_eq!(separate["places"], json!([]));
    assert!(separate["lastPage"].is_null());
    assert_eq!(save("letter.pdf", false), Err(FfError::DestinationExists));
    assert_eq!(read(&s), saved_with_page(&saved, 1));
    save("letter.pdf", true).unwrap();
    assert_eq!(read(&s), saved_with_page(&saved, 1));
    a.call(json!({"do":"savePlaces","handle":s,"places":places})).unwrap();
    a.b.close();
    let a = a.reopen();
    let again = a.pick(&[a.path("letter.pdf")]);
    let got = a.call(json!({"do":"filePlaces","handle":again["handle"]})).unwrap();
    assert_eq!(got, saved_with_page(&saved, 1));
}

fn saved_with_page(saved: &Value, page: u32) -> Value {
    let mut result = saved.clone();
    result["lastPage"] = json!(page);
    result
}

#[test]
fn earlier_notes_need_an_explicit_choice_for_this_exact_file() {
    let a = app();
    let old = a.file("letter.pdf", &document(4));
    let notes = json!([{"page":1,"note":"Middle"},{"page":3,"note":"End"}]);
    let saved = a
        .call(json!({"do":"savePlaces","handle":old["handle"],"places":notes}))
        .unwrap();
    a.call(json!({"do":"setLastPlace","handle":old["handle"],"page":3}))
        .unwrap();
    let changed = a.file("letter.pdf", &document(2));
    let h = &changed["handle"];
    let read = || a.call(json!({"do":"filePlaces","handle":h})).unwrap();
    assert_eq!(read()["status"], "changed");
    assert_eq!(read()["earlier"], 2);
    assert!(!read().to_string().contains("Middle"));
    a.call(json!({"do":"setLastPlace","handle":h,"page":1})).unwrap();
    a.call(json!({"do":"savePlaces","handle":h,"places":[{"page":0,"note":"New"}]}))
        .unwrap();
    assert_eq!(read()["earlier"], 2);
    let shown = a.call(json!({"do":"earlierPlaces","handle":h})).unwrap();
    assert_eq!(shown["places"], notes);
    assert_eq!(shown["id"], saved["id"]);
    let other = a.file("out/letter.pdf", &document(2));
    assert!(a
        .call(json!({"do":"resolvePlaces","handle":other["handle"],"id":shown["id"],"keep":true}))
        .is_err());
    let keep = json!({"do":"resolvePlaces","handle":h,"id":shown["id"],"keep":true});
    a.call(keep.clone()).unwrap();
    assert!(a.call(keep).is_err());
    assert_eq!(
        read()["places"],
        json!([{"page":0,"note":"New"},{"page":1,"note":"Middle"},{"page":3,"note":"End"}])
    );
    assert_eq!(read()["lastPage"], 1);
    let next = a.file("letter.pdf", &document(1));
    let h = &next["handle"];
    let earlier = a.call(json!({"do":"earlierPlaces","handle":h})).unwrap();
    a.call(json!({"do":"resolvePlaces","handle":h,"id":earlier["id"],"keep":false}))
        .unwrap();
    let result = a.call(json!({"do":"filePlaces","handle":h})).unwrap();
    assert_eq!(result["places"], json!([]));
    assert_eq!(result["status"], "found");
}

#[test]
fn clearing_reading_notes_requires_a_current_count_for_both_actions() {
    let a = app();
    let f = a.file("a.pdf", &document(2));
    let first = json!({"do":"savePlaces","handle":f["handle"],"places":[{"page":1,"note":"Start"}]});
    a.call(first.clone()).unwrap();
    let mut settings = a.call(json!({"do":"settings"})).unwrap();
    settings["keepRecents"] = json!(false);
    assert!(a.call(json!({"do":"clearPlaces"})).is_err());
    assert!(a.call(json!({"do":"setSettings","settings":settings})).is_err());
    assert_eq!(a.call(json!({"do":"settings"})).unwrap()["keepRecents"], true);
    let review = || a.call(json!({"do":"reviewPlaces"})).unwrap();
    let previous = review();
    assert_eq!(previous["notes"], 1);
    a.call(json!({"do":"savePlaces","handle":f["handle"],"places":[{"page":0,"note":"Updated"}]}))
        .unwrap();
    assert!(a.call(json!({"do":"clearPlaces","review":previous})).is_err());
    let previous = review();
    a.call(json!({"do":"setLastPlace","handle":f["handle"],"page":1}))
        .unwrap();
    assert_eq!(review(), previous, "a pending page turn did not change the notes");
    let changed = a.file("a.pdf", &document(3));
    a.call(json!({"do":"savePlaces","handle":changed["handle"],"places":[{"page":0,"note":"New"}]}))
        .unwrap();
    let second = a.file("b.pdf", &document(1));
    a.call(json!({"do":"savePlaces","handle":second["handle"],"places":[{"page":0,"note":""}]}))
        .unwrap();
    let third = a.file("c.pdf", &document(2));
    a.call(json!({"do":"setLastPlace","handle":third["handle"],"page":1}))
        .unwrap();
    assert!(a.call(json!({"do":"clearPlaces","review":previous})).is_err());
    assert_eq!(review()["notes"], 3);
    assert_eq!(review()["files"], 2);
    a.call(json!({"do":"clearPlaces","review":review()})).unwrap();
    assert_eq!(review()["notes"], 0);
    a.call(json!({"do":"clearPlaces"})).unwrap();
    a.call(json!({"do":"savePlaces","handle":changed["handle"],"places":[{"page":1,"note":"Second"}]}))
        .unwrap();
    a.call(json!({"do":"setSettings","settings":settings,"review":review()}))
        .unwrap();
    assert_eq!(review()["notes"], 0);
    assert!(!a.path("config/places.json").exists());
}

#[test]
fn views_of_a_spreadsheet_go_with_the_history_and_not_with_private_notes() {
    let a = app();
    let sheet = a.file("orders.csv", b"id,amount\n1,5\n2,7\n");
    let kept = |params: Value| {
        a.call(json!({"do":"runTool","kind":"sheet.kept","handles":[sheet["handle"]],"params":params}))
            .unwrap()
    };
    let views = json!({"views":{"":[{"name":"Large orders"}]}});
    let save = || assert_eq!(kept(json!({"act":"save","data":views})), true);
    let read = || kept(json!({"act":"read"}))["data"].clone();
    save();
    // The question before this one speaks only of notes and reading positions in PDFs.
    let review = a.call(json!({"do":"reviewPlaces"})).unwrap();
    a.call(json!({"do":"clearPlaces","review":review})).unwrap();
    assert_eq!(read(), views);
    // The privacy page promises both of these, because a view holds the values it filters by.
    a.call(json!({"do":"clearHistory"})).unwrap();
    assert_eq!(read(), Value::Null);
    save();
    a.call(json!({"do":"setSettings","settings":history_off(&a)})).unwrap();
    assert!(!a.path("config/spreadsheets.json").exists());
}

// Text a person wrote, so that a reply or an error that repeats it is noticed.
const DAMAGED_NOTES: &str = r#"[{"id":"a","path":"/private/secret.pdf","places":[{"page":1,"note":"Dismissal"#;

fn history_off(a: &App) -> Value {
    let mut settings = a.call(json!({"do":"settings"})).unwrap();
    settings["keepRecents"] = json!(false);
    settings
}

/// Whatever the page is told about these notes, it never learns their text or place.
fn says_nothing_private(reply: &str) {
    for private in ["Dismissal", "secret", "places.json", "config"] {
        assert!(!reply.contains(private), "{reply}");
    }
}

#[test]
fn damaged_notes_are_cleared_only_after_a_review_that_says_so() {
    let too_large = vec![b' '; (4 << 20) + 1];
    let kinds: [&[u8]; 5] = [
        DAMAGED_NOTES.as_bytes(),
        b"",
        b"\0\0\0\0",
        br#"[{"id":"wrong shape"}]"#,
        &too_large,
    ];
    for damaged in kinds {
        let a = app();
        let f = a.file("a.pdf", &document(2));
        let notes = a.path("config/places.json");
        std::fs::write(&notes, damaged).unwrap();
        let mark = json!({"do":"savePlaces","handle":f["handle"],"places":[{"page":1,"note":"New"}]});
        let refused = a.call(mark.clone()).unwrap_err();
        says_nothing_private(&serde_json::to_string(&refused).unwrap());
        assert!(a
            .call(json!({"do":"setLastPlace","handle":f["handle"],"page":1}))
            .is_err());
        assert!(a.call(json!({"do":"clearPlaces"})).is_err());
        let counted = json!({"notes":0,"files":0,"revision":0});
        assert!(a.call(json!({"do":"clearPlaces","review":counted})).is_err());
        assert_eq!(std::fs::read(&notes).unwrap(), damaged);

        let review = a.call(json!({"do":"reviewPlaces"})).unwrap();
        assert_eq!(review["damaged"], true);
        assert_eq!((&review["notes"], &review["files"]), (&json!(0), &json!(0)));
        says_nothing_private(&review.to_string());
        a.call(json!({"do":"clearPlaces","review":review})).unwrap();
        assert!(!notes.exists());
        assert_eq!(a.call(json!({"do":"reviewPlaces"})).unwrap()["damaged"], false);
        assert_eq!(a.call(mark).unwrap()["places"][0]["note"], "New");
    }
}

#[test]
fn history_turns_off_with_damaged_notes_only_after_a_review_that_says_so() {
    let a = app();
    let notes = a.path("config/places.json");
    std::fs::write(&notes, DAMAGED_NOTES).unwrap();
    let off = history_off(&a);
    assert!(a.call(json!({"do":"setSettings","settings":off})).is_err());
    assert_eq!(a.call(json!({"do":"settings"})).unwrap()["keepRecents"], true);
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), DAMAGED_NOTES);
    let review = a.call(json!({"do":"reviewPlaces"})).unwrap();
    a.call(json!({"do":"setSettings","settings":off,"review":review}))
        .unwrap();
    assert_eq!(a.call(json!({"do":"settings"})).unwrap()["keepRecents"], false);
    assert!(!notes.exists());
}

#[test]
fn damaged_notes_stay_as_they_are_when_the_review_is_cancelled() {
    let a = app();
    let f = a.file("a.pdf", &document(2));
    let notes = a.path("config/places.json");
    std::fs::write(&notes, DAMAGED_NOTES).unwrap();
    // A cancelled question sends nothing more. The program goes on being used.
    let review = a.call(json!({"do":"reviewPlaces"})).unwrap();
    assert_eq!(a.call(json!({"do":"reviewPlaces"})).unwrap(), review);
    let h = &f["handle"];
    let mark = json!({"do":"savePlaces","handle":h,"places":[{"page":0,"note":"New"}]});
    assert!(a.call(mark.clone()).is_err());
    assert!(a.call(json!({"do":"filePlaces","handle":h})).is_err());
    let mut other = a.call(json!({"do":"settings"})).unwrap();
    other["author"] = json!("Someone");
    a.call(json!({"do":"setSettings","settings":other})).unwrap();
    let a = a.reopen();
    assert_eq!(a.call(json!({"do":"settings"})).unwrap()["keepRecents"], true);
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), DAMAGED_NOTES);
}

#[test]
fn a_confirmation_for_damaged_notes_never_deletes_other_content() {
    let a = app();
    let f = a.file("a.pdf", &document(2));
    let notes = a.path("config/places.json");
    let h = &f["handle"];
    a.call(json!({"do":"setLastPlace","handle":h,"page":1})).unwrap();
    let only_position = std::fs::read(&notes).unwrap();
    a.call(json!({"do":"savePlaces","handle":h,"places":[{"page":1,"note":"Kept"}]}))
        .unwrap();
    let readable = std::fs::read(&notes).unwrap();
    let off = history_off(&a);
    for later in [&readable[..], &only_position, b"[{ damaged in another way"] {
        std::fs::write(&notes, DAMAGED_NOTES).unwrap();
        let review = a.call(json!({"do":"reviewPlaces"})).unwrap();
        assert_eq!(review["damaged"], true);
        std::fs::write(&notes, later).unwrap();
        for request in [
            json!({"do":"clearPlaces","review":review}),
            json!({"do":"setSettings","settings":off,"review":review}),
        ] {
            assert_eq!(a.call(request).unwrap_err(), FfError::InputChanged);
            assert_eq!(std::fs::read(&notes).unwrap(), later);
        }
        assert_eq!(a.call(json!({"do":"settings"})).unwrap()["keepRecents"], true);
    }
    // The other way round, a count of readable notes does not cover damaged ones.
    std::fs::write(&notes, &readable).unwrap();
    let review = a.call(json!({"do":"reviewPlaces"})).unwrap();
    assert_eq!((&review["notes"], &review["damaged"]), (&json!(1), &json!(false)));
    std::fs::write(&notes, DAMAGED_NOTES).unwrap();
    assert!(a.call(json!({"do":"clearPlaces","review":review})).is_err());
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), DAMAGED_NOTES);
}

/// Holds a file so that nobody else can read it, the way each system does that.
#[cfg(windows)]
fn locked(path: &Path, during: impl FnOnce()) {
    use std::os::windows::fs::OpenOptionsExt;
    let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(path).unwrap();
    during();
    drop(held);
}
#[cfg(unix)]
fn locked(path: &Path, during: impl FnOnce()) {
    use std::os::unix::fs::PermissionsExt;
    let allow = |mode| std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    allow(0o000);
    // The administrator account can read everything, so there is nothing to test with it.
    if std::fs::read(path).is_err() {
        during();
    }
    allow(0o600);
}

#[test]
fn locked_notes_are_never_called_damaged_or_deleted() {
    let a = app();
    let f = a.file("a.pdf", &document(2));
    let notes = a.path("config/places.json");
    a.call(json!({"do":"savePlaces","handle":f["handle"],"places":[{"page":1,"note":"Kept"}]}))
        .unwrap();
    let readable = std::fs::read(&notes).unwrap();
    std::fs::write(&notes, DAMAGED_NOTES).unwrap();
    let damaged = a.call(json!({"do":"reviewPlaces"})).unwrap();
    let off = history_off(&a);
    for content in [&readable[..], DAMAGED_NOTES.as_bytes()] {
        std::fs::write(&notes, content).unwrap();
        locked(&notes, || {
            for request in [
                json!({"do":"reviewPlaces"}),
                json!({"do":"clearPlaces"}),
                json!({"do":"clearPlaces","review":damaged}),
                json!({"do":"setSettings","settings":off,"review":damaged}),
                json!({"do":"savePlaces","handle":f["handle"],"places":[]}),
            ] {
                let refused = a.call(request).unwrap_err();
                assert_eq!(refused.code(), "io");
                let text = serde_json::to_string(&refused).unwrap();
                assert!(text.contains("saved notes are not available"), "{text}");
                says_nothing_private(&text);
            }
        });
        assert_eq!(a.call(json!({"do":"settings"})).unwrap()["keepRecents"], true);
        assert_eq!(std::fs::read(&notes).unwrap(), content);
    }
    // Trying again works as soon as the file is free.
    std::fs::write(&notes, &readable).unwrap();
    let review = a.call(json!({"do":"reviewPlaces"})).unwrap();
    assert_eq!(review["notes"], 1);
    a.call(json!({"do":"clearPlaces","review":review})).unwrap();
    assert!(!notes.exists());
}

#[test]
fn scan_tiles_match_direct_rendering_across_zoom_edits_and_undo() {
    let a = app();
    let mut doc = ff_pdf::Doc::blank();
    let page = ff_pdf::images::image_page(&mut doc, &photo(900, 1200), Some([600., 800.]), 0.).unwrap();
    doc.set_pages(&[page]).unwrap();
    let f = a.file("scan.pdf", &doc.save().unwrap());
    let id = a.call(json!({"do":"open","handle":f["handle"]})).unwrap()["session"].clone();
    let tile = |scale: f32, x, y, before: bool, draft: bool| {
        a.raw(
            json!({"do":"tile","session":id,"page":0,"scale":scale,"before":before,"draft":draft,
            "x":x,"y":y,"w":300,"h":256}),
        )
    };
    for scale in [1_f32, 1.25, 2., 4., 1.] {
        let w = (600. * scale) as usize;
        let h = (800. * scale) as usize;
        // PDFium can interpolate differently at a clip boundary. The reference
        // for cached pages is the same rectangle in an uncached full render.
        let full = (scale < 4.).then(|| {
            a.raw(json!({"do":"tile","session":id,"page":0,"scale":scale,"before":true,
                "x":0,"y":0,"w":w,"h":h}))
        });
        for (x, y) in [(25, 65), (w - 300, h - 256), (300, 544)] {
            let actual = tile(scale, x, y, false, false);
            if let Some(full) = &full {
                let pixels = &full[full.len() - w * h * 4..];
                let cropped = &actual[actual.len() - 300 * 256 * 4..];
                let (rows, remainder) = cropped.as_chunks::<{ 300 * 4 }>();
                assert!(remainder.is_empty());
                for (i, row) in rows.iter().enumerate() {
                    let start = ((y + i) * w + x) * 4;
                    assert!(
                        row == &pixels[start..start + row.len()],
                        "scale {scale} at {x},{y} row {i}"
                    );
                }
            } else {
                assert!(actual == tile(scale, x, y, true, false));
            }
        }
    }
    let current = || tile(1., 25, 65, false, false);
    let original = current();
    a.call(json!({"do":"edit","session":id,"op":{"op":"rotate-pages","pages":"1","degrees":90}}))
        .unwrap();
    let turned = current();
    assert!(turned != original);
    assert!(tile(1., 25, 65, true, false) == original);
    assert!(tile(1., 25, 65, false, true) == turned);
    a.call(json!({"do":"undo","session":id})).unwrap();
    assert!(current() == original);
    a.call(json!({"do":"redo","session":id})).unwrap();
    assert!(current() == turned);
    a.call(
        json!({"do":"edit","session":id,"op":{"op":"annotate","page":0,"kind":"highlight",
        "areas":[{"x":60,"y":120,"w":70,"h":24}],"colour":"#ffee00","contents":"review"}}),
    )
    .unwrap();
    let marked = current();
    assert!(marked != turned);
    assert!(tile(1., 25, 65, false, true) == marked);
}

/// Sessions: edits, undo, redo, saving and surviving a lost worker.
#[test]
fn document_sessions() {
    let a = app();
    let src = document(3);
    let f = a.file("report.pdf", &src);
    let s = a.call(json!({"do":"open","handle":f["handle"]})).unwrap();
    let id = s["session"].clone();
    let pages = |v: &Value| v["info"]["pages"].as_array().unwrap().len();
    assert_eq!((pages(&s), s["dirty"].as_bool()), (3, Some(false)));
    let c = a.call(json!({"do":"page","session":id,"page":1})).unwrap();
    assert_eq!(c["runs"][0]["text"], "Page 2 text");
    let px = a.raw(json!({"do":"tile","session":id,"page":0,"scale":1.0,"x":0,"y":0,"w":256,"h":128}));
    assert_eq!(px.len(), 20 + 2 + 256 * 128 * 4);
    let e = |op: Value| a.call(json!({"do":"edit","session":id,"op":op}));
    let r = e(
        json!({"op":"replace-text","page":1,"run":0,"old":"Page 2 text","text":"Changed text","allowSubstitute":true}),
    )
    .unwrap();
    assert_eq!(
        (r["dirty"].as_bool(), r["undo"].as_str()),
        (Some(true), Some("replace-text"))
    );
    assert_eq!(pages(&e(json!({"op":"delete-pages","pages":"1"})).unwrap()), 2);
    assert!(e(json!({"op":"delete-pages","pages":"9"})).is_err());
    let hits = |t: &str| {
        a.call(json!({"do":"search","session":id,"text":t}))
            .unwrap()
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!((hits("changed text"), hits("page 1")), (1, 0));
    // Losing the worker loses nothing.
    a.call(json!({"do":"releaseMemory"})).unwrap();
    assert_eq!(hits("changed text"), 1);
    let u = a.call(json!({"do":"undo","session":id})).unwrap();
    assert_eq!((pages(&u), u["redo"].as_str()), (3, Some("delete-pages")));
    a.call(json!({"do":"undo","session":id})).unwrap();
    assert_eq!(hits("changed text"), 0);
    assert!(a.call(json!({"do":"undo","session":id})).is_err());
    a.call(json!({"do":"redo","session":id})).unwrap();

    // The current state, not the file, feeds tools started from the editor.
    let j = a.job(
        json!([{"handle":id,"revision":""}]),
        json!([{"op":"pdf-to-text"}]),
        json!({"destination":{"grant":a.folder()}}),
    );
    assert_eq!(j.items[0].outputs[0].name, "report.txt");
    let t = std::fs::read_to_string(a.path("out/report.txt")).unwrap();
    assert!(t.contains("Changed text"), "{t}");

    let save = |p: &str, r: bool| {
        *a.shell.save.lock().unwrap() = Some(a.path(p));
        let g = a.call(json!({"do":"pickSave","name":"x"})).unwrap()["grant"].clone();
        a.call(json!({"do":"saveSession","session":id,"grant":g,"replaceOriginal":r}))
    };
    assert_eq!(save("out/copy.pdf", false).unwrap()["dirty"], false);
    assert_eq!(std::fs::read(a.path("report.pdf")).unwrap(), src);
    assert_eq!(save("report.pdf", false), Err(FfError::DestinationExists));
    let r = save("report.pdf", true).unwrap();
    assert_eq!((r["undo"].clone(), hits("changed text")), (Value::Null, 1));
    let saved = std::fs::read(a.path("report.pdf")).unwrap();
    let low = String::from_utf8_lossy(&saved).to_lowercase();
    for w in ["quirehut", "golam", "sorwar", "lopdf"] {
        assert!(!low.contains(w), "{w}");
    }
}

/// Tools that show a document get the open one as it is now, and working in one view leaves the other alone.
#[test]
fn an_open_document_opens_again_as_it_is_now() {
    let a = app();
    let f = a.file("source.pdf", &document(3));
    let first = a.call(json!({"do":"open","handle":f["handle"]})).unwrap()["session"].clone();
    let pages = |v: &Value| v["info"]["pages"].as_array().unwrap().len();
    let cut = |s: &Value| {
        let op = json!({"op":"delete-pages","pages":"1"});
        a.call(json!({"do":"edit","session":s,"op":op,"extras":[]})).unwrap()
    };
    assert_eq!(pages(&cut(&first)), 2);
    let again = a.call(json!({"do":"open","handle":first})).unwrap();
    assert_ne!(again["session"], first);
    assert_eq!((pages(&again), again["dirty"].as_bool()), (2, Some(false)));
    assert_eq!(pages(&cut(&again["session"])), 1);
    a.call(json!({"do":"close","session":again["session"]})).unwrap();
    // What was undone is not carried along.
    let back = a.call(json!({"do":"undo","session":first})).unwrap();
    assert_eq!((pages(&back), back["dirty"].as_bool()), (3, Some(false)));
    let third = a.call(json!({"do":"open","handle":first})).unwrap();
    assert_eq!((pages(&third), third["redo"].is_null()), (3, true));
    assert!(a.call(json!({"do":"open","handle":"0".repeat(32)})).is_err());
}

/// A source changed by another program is noticed before saving, and kept as a working copy instead.
#[test]
fn a_changed_source_is_reported_and_kept_as_a_working_copy() {
    let a = app();
    let f = a.file("source.pdf", &document(2));
    let s = a.call(json!({"do":"open","handle":f["handle"]})).unwrap();
    let id = s["session"].clone();
    let state = || a.call(json!({"do":"sourceState","session":id})).unwrap();
    assert_eq!(state()["changed"], false);
    a.call(json!({"do":"edit","session":id,"op":{"op":"rotate-pages","pages":"all","degrees":90},"extras":[]}))
        .unwrap();
    let changed = document(3);
    std::fs::write(a.path("source.pdf"), &changed).unwrap();
    assert_eq!(state()["changed"], true);
    assert_eq!(
        a.call(json!({
            "do":"start",
            "request":{
                "schema":1,
                "inputs":[{"handle":id,"revision":""}],
                "steps":[{"op":"pdf-to-text"}],
                "pattern":"working.{ext}",
                "destination":{"grant":a.folder()}
            }
        })),
        Err(FfError::InputChanged)
    );
    let save = |p: &str, r: bool| {
        *a.shell.save.lock().unwrap() = Some(a.path(p));
        let g = a.call(json!({"do":"pickSave","name":"x"})).unwrap()["grant"].clone();
        a.call(json!({"do":"saveSession","session":id,"grant":g,"replaceOriginal":r}))
    };
    assert_eq!(save("source.pdf", true), Err(FfError::InputChanged));
    assert_eq!(std::fs::read(a.path("source.pdf")).unwrap(), changed);
    assert_eq!(save("out/working.pdf", false).unwrap()["dirty"], false);
    assert_eq!(std::fs::read(a.path("source.pdf")).unwrap(), changed);
    assert!(a.path("out/working.pdf").is_file());
}

/// T03, T04 through the job path.
#[test]
fn merge_protect_unlock_split() {
    let a = app();
    let (x, y) = (a.file("a.pdf", &document(2)), a.file("b.pdf", &document(3)));
    let p = a.file("pic.jpg", &photo(300, 200));
    let g = a.folder();
    let d = json!({"grant": g});
    let m = a.job(
        json!([x, y, p]),
        json!([{"op":"assemble","items":[{"input":1,"pages":"3,1"},{"input":0},{"input":2}],"outlinePerSource":true}]),
        json!({"combine":true,"pattern":"joined.{ext}","destination":d}),
    );
    assert_eq!(
        (m.items[0].outputs[0].name.as_str(), m.items[0].outputs[0].facts.pages),
        ("joined.pdf", Some(5)),
        "{m:?}"
    );
    let j = a.pick(&[a.path("out/joined.pdf")]);
    let s = a.job(
        json!([j]),
        json!([{"op":"split","rule":{"by":"every","pages":2}}]),
        json!({"destination":d,"pattern":"{stem}-{part}.{ext}"}),
    );
    assert_eq!(
        s.items[0].outputs.iter().map(|o| o.name.as_str()).collect::<Vec<_>>(),
        [
            "joined-pages-001-002.pdf",
            "joined-pages-003-004.pdf",
            "joined-page-005.pdf"
        ]
    );
    a.job(
        json!([x]),
        json!([{"op":"protect","user":"open me","owner":"owner"}]),
        json!({"destination":d,"pattern":"locked.{ext}"}),
    );
    let l = a.pick(&[a.path("out/locked.pdf")]);
    assert_eq!(
        a.job(json!([l]), json!([{"op":"unlock"}]), json!({"destination":d}))
            .items[0]
            .error,
        Some(FfError::PasswordRequired)
    );
    assert_eq!(
        a.call(json!({"do":"inspect","handle":l["handle"],"password":"nope"}))
            .unwrap()["error"]["code"],
        "wrongPassword"
    );
    assert!(a
        .call(json!({"do":"inspect","handle":l["handle"],"password":"owner"}))
        .unwrap()["error"]
        .is_null());
    let u = a.job(
        json!([l]),
        json!([{"op":"unlock"}]),
        json!({"destination":{"grant":g,"conflict":"replace"}}),
    );
    assert_eq!(
        u.items[0].outputs[0].name, "locked (2).pdf",
        "never replaces the protected file"
    );
    // Nothing secret reaches the settings or scratch folders.
    let mut todo = vec![a.path("config"), a.path("cache")];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                todo.push(p)
            } else if ["lock", "email-sandbox.lock"].iter().any(|name| p.ends_with(name)) {
                // Windows denies reads of the exclusive locks. They must contain no bytes.
                assert_eq!(std::fs::metadata(&p).unwrap().len(), 0);
            } else {
                let b = std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
                assert!(!b.windows(7).any(|w| w == b"open me"));
            }
        }
    }
}

/// A file that opens without a password but restricts editing can be saved without restrictions.
#[test]
fn unlock_removes_restrictions_from_a_file_that_opens_freely() {
    let a = app();
    let f = a.file("statement.pdf", &document(2));
    let g = a.folder();
    let p = a.job(
        json!([f]),
        json!([{"op":"protect","user":"","owner":"owner","allow":{"print":true,"copy":true,"edit":false}}]),
        json!({"destination":{"grant":g},"pattern":"restricted.pdf"}),
    );
    assert_eq!(p.state, JobState::Completed, "{p:?}");
    let before = std::fs::read(a.path("out/restricted.pdf")).unwrap();
    let opened = ff_pdf::Doc::open(&before, None).unwrap();
    assert!(opened.was_encrypted && !opened.may_edit);
    let locked = a.pick(&[a.path("out/restricted.pdf")]);
    let info = a.call(json!({"do":"inspect","handle":locked["handle"]})).unwrap();
    assert_eq!(info["info"]["mayEdit"], false, "{info}");
    let u = a.job(
        json!([locked]),
        json!([{"op":"unlock"}]),
        json!({"destination":{"grant":g},"pattern":"{stem}-unlocked.pdf"}),
    );
    assert_eq!(u.state, JobState::Completed, "{u:?}");
    let after = std::fs::read(a.path("out/restricted-unlocked.pdf")).unwrap();
    let plain = ff_pdf::Doc::open(&after, None).unwrap();
    assert!(!plain.was_encrypted && plain.may_edit && plain.page_ids().len() == 2);
    assert_eq!(ff_pdf::Pdfium::get().unwrap().open(after, None).unwrap().pages, 2);
}

/// Restricted files can be edited and merged without the permissions password.
#[test]
fn editing_and_merging_work_on_a_file_with_author_restrictions() {
    let a = app();
    let f = a.file("statement.pdf", &document(2));
    let g = a.folder();
    let p = a.job(
        json!([f]),
        json!([{"op":"protect","user":"","owner":"owner","allow":{"print":true,"copy":true,"edit":false}}]),
        json!({"destination":{"grant":g},"pattern":"restricted.pdf"}),
    );
    assert_eq!(p.state, JobState::Completed, "{p:?}");
    let locked = a.pick(&[a.path("out/restricted.pdf")]);
    let info = a.call(json!({"do":"inspect","handle":locked["handle"]})).unwrap();
    assert_eq!(info["info"]["mayEdit"], false, "{info}");

    let rotated = a.job(
        json!([locked]),
        json!([{"op":"rotate-pages","pages":"all","degrees":90}]),
        json!({"destination":{"grant":g},"pattern":"{stem}-turned.pdf"}),
    );
    assert_eq!(rotated.state, JobState::Completed, "{rotated:?}");
    let turned = std::fs::read(a.path("out/restricted-turned.pdf")).unwrap();
    let d = ff_pdf::Doc::open(&turned, None).unwrap();
    assert!(!d.was_encrypted && d.page_ids().len() == 2);

    let merged = a.job(
        json!([locked]),
        json!([{"op":"assemble","items":[{"input":0,"pages":"all","rotate":0}]}]),
        json!({"destination":{"grant":g},"pattern":"{stem}-merged.pdf"}),
    );
    assert_eq!(merged.state, JobState::Completed, "{merged:?}");

    let s = a.call(json!({"do":"open","handle":locked["handle"]})).unwrap();
    let id = s["session"].clone();
    let draft = a.call(json!({
        "do":"draft","session":id,
        "op":{"op":"edit-text","page":0,"block":0,"old":"Page 1 text","text":"Page A text"}
    }));
    assert!(draft.is_ok(), "{draft:?}");
    let e = a
        .call(json!({"do":"edit","session":id,"op":{"op":"rotate-pages","pages":"1","degrees":90},"extras":[]}))
        .unwrap();
    assert_eq!(e["dirty"], true, "{e:?}");
    *a.shell.save.lock().unwrap() = Some(a.path("out/edited.pdf"));
    let grant = a.call(json!({"do":"pickSave","name":"edited.pdf"})).unwrap()["grant"].clone();
    let saved = a
        .call(json!({"do":"saveSession","session":id,"grant":grant,"replaceOriginal":false}))
        .unwrap();
    assert_eq!(saved["dirty"], false, "{saved:?}");
    let edited = std::fs::read(a.path("out/edited.pdf")).unwrap();
    let d = ff_pdf::Doc::open(&edited, None).unwrap();
    assert!(!d.was_encrypted && d.page_ids().len() == 2);
}

/// The Email Sandbox commands start a loopback listener, capture real SMTP mail and expose it to the interface.
#[test]
fn email_sandbox_commands_capture_messages_and_never_deliver() {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    let a = app();
    // Both stay open until both ports are known, so they are two different ones.
    let free = [(); 2].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let [smtp_port, api_port] = free.each_ref().map(|l| l.local_addr().unwrap().port());
    drop(free);
    let ws = a.call(json!({"do":"mailWorkspace"})).unwrap();
    let mut project = ws["projects"][0]["project"].clone();
    project["smtpPort"] = json!(smtp_port);
    project["apiPort"] = json!(api_port);
    let view = a.call(json!({"do":"mailUpdateProject","project":project})).unwrap();
    assert_eq!(view["project"]["smtpPort"], smtp_port);
    let status = a.call(json!({"do":"mailStartProject","project":"default"})).unwrap();
    assert_eq!(
        (status["smtpRunning"].as_bool(), status["apiRunning"].as_bool()),
        (Some(true), Some(true))
    );
    let test = a.call(json!({"do":"mailTestConnection","project":"default"})).unwrap();
    assert_eq!(test["ok"], true, "{test}");
    let mut s = std::net::TcpStream::connect(("127.0.0.1", smtp_port)).unwrap();
    let mut r = BufReader::new(s.try_clone().unwrap());
    let mut line = String::new();
    r.read_line(&mut line).unwrap();
    assert!(line.starts_with("220"));
    let send = |s: &mut std::net::TcpStream, l: &str| {
        s.write_all(l.as_bytes()).unwrap();
        s.write_all(b"\r\n").unwrap();
        s.flush().unwrap();
    };
    for cmd in [
        "EHLO broker.test",
        "MAIL FROM:<app@example.test>",
        "RCPT TO:<user@example.test>",
        "DATA",
    ] {
        send(&mut s, cmd);
        loop {
            line.clear();
            r.read_line(&mut line).unwrap();
            if line.len() < 4 || &line[3..4] != "-" {
                break;
            }
        }
    }
    send(&mut s, "From: App <app@example.test>\r\nTo: user@example.test\r\nSubject: Broker SMTP 778899\r\nContent-Type: text/html\r\n\r\n<p>Hello from broker test</p><a href=\"http://localhost:3000/verify?a=1&amp;b=2\">Verify</a><a href=\"file:///etc/passwd\">File</a>");
    send(&mut s, ".");
    loop {
        line.clear();
        r.read_line(&mut line).unwrap();
        if line.starts_with("250") {
            break;
        }
    }
    send(&mut s, "QUIT");
    let inbox = a
        .call(json!({"do":"mailInbox","project":"default","query":{"search":"778899"}}))
        .unwrap();
    assert_eq!(inbox["total"], 1, "{inbox}");
    let id = inbox["messages"][0]["id"].as_i64().unwrap();
    assert_eq!(inbox["messages"][0]["subject"], "Broker SMTP 778899");
    let detail = a
        .call(json!({"do":"mailMessage","project":"default","id":id,"markRead":true}))
        .unwrap();
    assert_eq!(detail["message"]["read"], true);
    assert!(detail["text"].as_str().unwrap().contains("Hello from broker test"));
    // Mail stays completely offline: removed online/browser commands cannot be deserialized or invoked.
    assert!(
        serde_json::from_value::<Command>(json!({"do":"mailOpenLink","project":"default","id":id,"index":0})).is_err()
    );
    assert!(serde_json::from_value::<Command>(json!({"do":"mailBlacklists","project":"default","id":id})).is_err());
    assert_eq!(*a.shell.visits.lock().unwrap(), 0);
    let sample = a
        .call(json!({"do":"mailSendSample","project":"default","to":"dev@example.test"}))
        .unwrap();
    assert_eq!(sample["accepted"], true, "{sample}");
    let stopped = a.call(json!({"do":"mailStopProject","project":"default"})).unwrap();
    assert_eq!(stopped["smtpRunning"], false);
    a.b.close();
}

/// `quirehut-cli mail serve` may hold the mailbox. PDFs and everything else still open, and the mailbox comes back.
#[test]
fn a_mailbox_in_use_stops_only_the_email_sandbox() {
    let dir = tempfile::tempdir().unwrap();
    let other = ff_mail::Store::open(&dir.path().join("config/mail")).unwrap();
    let b = start(Arc::new(Fake::default()), dir.path());
    let run = |v: Value| b.run(serde_json::from_value(v).unwrap());
    assert!(run(json!({"do":"history"})).is_ok());
    let refused = run(json!({"do":"mailWorkspace"})).err().unwrap();
    assert!(refused.to_string().contains("already owns this mailbox"), "{refused}");
    drop(other);
    assert!(run(json!({"do":"mailWorkspace"})).is_ok());
    b.close();
}

/// Every PDF tool produces an openable result from the same document.
#[test]
fn every_pdf_tool_runs() {
    let a = app();
    let f = a.file("in.pdf", &document(4));
    let pic = a.file("pic.jpg", &photo(300, 200));
    let g = a.folder();
    let area = json!({"x":50,"y":50,"w":200,"h":60});
    let cases = json!([
        {"op":"delete-pages","pages":"1"},{"op":"keep-pages","pages":"4-2"},{"op":"reorder-pages","order":[3,2,1,0]},{"op":"duplicate-pages","pages":"odd"},{"op":"rotate-pages","pages":"all","degrees":90},
        {"op":"insert-blank","after":2,"count":1},{"op":"insert-from","input":1,"pages":"all","after":0},{"op":"crop-pages","pages":"all","left":10,"top":10,"right":10,"bottom":10},{"op":"auto-trim","pages":"all","margin":10},
        {"op":"resize-pages","pages":"all","width":420,"height":595,"fit":"fit"},{"op":"n-up","columns":2,"rows":2,"width":842,"height":595,"gap":6},{"op":"booklet","width":842,"height":595},{"op":"poster","columns":2,"rows":2,"width":595,"height":842,"overlap":10,"cutMarks":true},
        {"op":"stamp","text":"Page {page} of {total}","position":"bottom","size":10,"margin":24,"colour":"#333333","start":1},{"op":"set-outline","items":[{"title":"Start","page":0}]},{"op":"set-page-labels","from":0,"style":"roman-lower","prefix":"","start":1},
        {"op":"add-link","page":0,"area":area,"toPage":2},{"op":"pdf-info","title":"T"},{"op":"compress-pdf","preset":"screen"},{"op":"grayscale-pdf"},{"op":"repair-pdf"},
        {"op":"find-replace","find":"text","replace":"word","allowSubstitute":true},{"op":"add-text","page":0,"area":area,"text":"Hi","size":12,"colour":"#112233"},{"op":"add-image","page":0,"area":area,"input":1},
        {"op":"add-shape","page":0,"kind":"arrow","points":[{"x":10,"y":10},{"x":90,"y":90}],"stroke":"#ff0000","width":2},{"op":"annotate","page":0,"kind":"highlight","areas":[area],"colour":"#ffee00","contents":"n"},
        {"op":"add-field","page":0,"area":area,"kind":"text","name":"full name"},{"op":"flatten","annotations":true,"forms":true},{"op":"redact","marks":[{"page":0,"area":area}],"dpi":100,"colour":"#000000"},{"op":"sanitise"},
        {"op":"render-pages","dpi":72,"format":"png"},{"op":"pdf-to-text"},{"op":"pdf-to-markdown"},{"op":"pdf-to-html"},{"op":"pdf-to-docx"},{"op":"pdf-to-xlsx"},{"op":"pdf-to-csv"},{"op":"pdf-to-pptx"},{"op":"ocr","languages":["eng"],"mode":"missing"}
    ]);
    let jobs: Vec<_> = cases.as_array().unwrap().iter().map(|c| (c["op"].as_str().unwrap().to_owned(), a.start(json!([f]), json!([c]), json!({"extras":[pic],"destination":{"grant":g},"resource":"fast","pattern":format!("{}{{part}}.{{ext}}", c["op"].as_str().unwrap())})).unwrap())).collect();
    for (n, j) in jobs {
        let s = a.wait(&j);
        assert_eq!(s.state, JobState::Completed, "{n}: {:?}", s.items[0].error);
        for o in &s.items[0].outputs {
            let b = std::fs::read(a.path("out").join(&o.name)).unwrap();
            assert_eq!(b.len() as u64, o.facts.bytes);
            let l = String::from_utf8_lossy(&b).to_lowercase();
            assert!(
                !l.contains("quirehut") && !l.contains("lopdf") && !l.contains("sorwar"),
                "{n}"
            );
        }
    }
}

/// Recognised text leaves in every format, an empty page does not stop the others, and the settings
/// of an older version still open.
#[test]
fn recognition_through_the_whole_application() {
    let a = app();
    let s: Settings = serde_json::from_str(r#"{"theme":"dark","ocrLanguages":["por","eng"]}"#).unwrap();
    assert_eq!(s.ocr_languages, ["por", "eng"], "languages chosen before stay chosen");
    assert!(s.ocr_favourites.is_empty() && s.ocr_profile == OcrProfile::Any);

    let mut d = ff_pdf::Doc::open(&document(3), None).unwrap();
    let empty = ff_pdf::pages::blank_page(&mut d, 595.0, 842.0, None).unwrap();
    let ids = d.page_ids();
    d.set_pages(&[ids[0], empty, ids[2]]).unwrap();
    // Keep the text at its original size. Each format would otherwise recognise
    // three full sheets at print resolution for just two lines of text.
    ff_pdf::pages::crop(&mut d, &[0, 1, 2], 0.0, 0.0, 355.0, 682.0).unwrap();
    let f = a.file("three.pdf", &d.save().unwrap());
    let g = a.folder();
    for format in ["text", "hocr", "tsv", "json", "markdown", "html", "docx"] {
        let s = a.job(
            json!([f]),
            json!([{"op":"ocr-data","languages":["eng"],"format":format}]),
            json!({"destination":{"grant":g},"pattern":format!("{format}-{{part}}.{{ext}}")}),
        );
        assert_eq!(s.state, JobState::Completed, "{format}: {:?}", s.items[0].error);
        let n = if ["text", "hocr", "tsv"].contains(&format) {
            3
        } else {
            1
        };
        assert_eq!(s.items[0].outputs.len(), n, "{format}");
        for (i, o) in s.items[0].outputs.iter().enumerate() {
            let b = std::fs::read(a.path("out").join(&o.name)).unwrap();
            let t = String::from_utf8_lossy(&b);
            if format != "docx" && i == 0 {
                assert!(t.contains("Page") && t.contains("text"), "{format}: {t}");
            }
            assert!(
                !t.to_lowercase().contains("quirehut") && !t.contains("/tmp"),
                "{format}"
            );
        }
    }
    let mut none = ff_pdf::Doc::blank();
    let p = ff_pdf::pages::blank_page(&mut none, 300.0, 300.0, None).unwrap();
    none.set_pages(&[p]).unwrap();
    let f = a.file("none.pdf", &none.save().unwrap());
    let s = a.job(
        json!([f]),
        json!([{"op":"ocr-data","languages":["eng"],"format":"text"}]),
        json!({}),
    );
    assert!(
        format!("{:?}", s.items[0].error).contains("no text was found"),
        "{:?}",
        s.items[0].error
    );
}

/// Languages are added from this computer only, and a missing one is named instead of replaced.
#[test]
fn languages_are_added_used_and_removed() {
    let a = app();
    let l = a.call(json!({"do":"languages"})).unwrap();
    assert!(l["models"].as_array().unwrap().len() > 160);
    let f = a.file("a.pdf", &document(1));
    let read = |id: &str, profile: &str| {
        a.call(json!({"do":"recognise","handle":f["handle"],"page":0,"languages":[id],"profile":profile}))
    };
    // Some computers have every language, and then none can be missing.
    let here = |id: &str| l["installed"].as_array().unwrap().iter().any(|m| m["id"] == id);
    match read("cym", "any") {
        Err(FfError::PackMissing { pack }) => assert!(pack == "ocr-cym" && !here("cym")),
        Ok(_) => assert!(here("cym")),
        o => panic!("{o:?}"),
    }
    let Some(model) = ["/usr/share/tesseract-ocr/5", "/opt/homebrew/share", "/usr/local/share"]
        .iter()
        .map(|dir| PathBuf::from(dir).join("tessdata/eng.traineddata"))
        .find(|file| file.is_file())
    else {
        eprintln!("SKIP OCR import: eng.traineddata unavailable");
        return;
    };
    // The copy gets its place from its content, whatever the file is called.
    let mine = a.path("somebody.traineddata");
    std::fs::copy(&model, &mine).unwrap();
    *a.shell.files.lock().unwrap() = vec![mine];
    let added = a.call(json!({"do":"addLanguages"})).unwrap();
    assert_eq!(
        (&added[0]["id"], &added[0]["error"]),
        (&json!("eng"), &Value::Null),
        "{added}"
    );
    let tier = added[0]["tier"].as_str().unwrap().to_owned();
    assert!(a.path("config/languages").is_dir());
    let page = read("eng", &tier).unwrap();
    let words: Vec<_> = page["words"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["text"].clone())
        .collect();
    assert_eq!(words, ["Page", "1", "text"]);
    let g = a
        .call(json!({"do":"guessLanguage","handle":f["handle"],"page":0,"prefer":["eng"]}))
        .unwrap();
    assert!(!g["ranked"].as_array().unwrap().is_empty());
    a.call(json!({"do":"removeLanguage","id":"eng","tier":tier})).unwrap();
    let l = a.call(json!({"do":"languages"})).unwrap();
    assert!(l["installed"].as_array().unwrap().iter().all(|i| i["ours"] == false));
    assert!(model.is_file());
    assert!(a
        .call(json!({"do":"removeLanguage","id":"../eng","tier":"fast"}))
        .is_err());
}

/// Missing models are named before any work, added from a folder, and used only by the operations that ask for them.
#[test]
fn local_models_are_added_used_and_removed() {
    let a = app();
    let known = a.call(json!({"do":"components"})).unwrap();
    assert!(known["known"].as_array().unwrap().len() > 100);
    let text = a.file("note.md", b"# Notice\n\nThe contract ends on 31 March 2027.\n");
    let pdf = a.file("a.pdf", &document(1));
    let picture = a.file("p.png", &photo(40, 30));
    let run = |f: &Value, op: Value| {
        let to = json!({"destination":{"grant":a.folder()},"pattern":"{stem}-new.{ext}"});
        let s = a.job(json!([f]), json!([op]), to);
        s.items[0].error.clone()
    };
    let german = json!({"op":"translate","from":"en","to":"de","format":"markdown"});
    let larger = json!({"op":"restore","scale":2});
    for (f, op, pack) in [
        (&text, &german, "translate-en-de"),
        (&pdf, &german, "translate-en-de"),
        (&picture, &larger, "restore"),
    ] {
        assert_eq!(run(f, op.clone()), Some(FfError::PackMissing { pack: pack.into() }));
    }
    assert!(a.out().is_empty());
    assert_eq!(
        run(&pdf, json!({"op":"find-passages","question":"What does page 1 say?"})),
        None
    );
    assert!(run(&pdf, json!({"op":"find-passages","question":"zebra"})).is_some());
    assert!(a.call(json!({"do":"removeComponent","id":"../a"})).is_err());

    let Some(models) = std::env::var_os("FF_COMPONENT_TESTS").map(PathBuf::from) else {
        return;
    };
    let stick = a.path("stick");
    std::fs::create_dir(&stick).unwrap();
    for (from, to) in [
        ("en-de/model.bin", "m"),
        ("en-de/vocab.spm", "v"),
        ("restore/realesr-general-x4v3.onnx", "p"),
    ] {
        std::fs::copy(models.join(from), stick.join(to)).unwrap();
    }
    std::fs::write(stick.join("other.bin"), b"no model").unwrap();
    *a.shell.folder.lock().unwrap() = Some(stick);
    let added = a.call(json!({"do":"addComponents","folder":true})).unwrap();
    *a.shell.folder.lock().unwrap() = Some(a.path("out"));
    let bad: Vec<_> = added
        .as_array()
        .unwrap()
        .iter()
        .filter(|x| !x["error"].is_null())
        .collect();
    assert_eq!((bad.len(), &bad[0]["file"]), (1, &json!("other.bin")));
    let ready = a.call(json!({"do":"capabilities"})).unwrap()["components"].clone();
    for id in ["translate-en-de", "restore"] {
        let id = id.trim_start_matches("translate-");
        assert!(ready.as_array().unwrap().contains(&json!(id)), "{ready}");
    }
    for (f, op) in [(&text, &german), (&pdf, &german), (&picture, &larger)] {
        assert_eq!(run(f, op.clone()), None);
    }
    let out = a.path("out");
    let s = std::fs::read_to_string(out.join("note-new.md")).unwrap();
    assert!(s.contains("Der Vertrag endet am 31. März 2027."), "{s}");
    assert_eq!(image::image_dimensions(out.join("p-new.jpg")).unwrap(), (80, 60));
    a.call(json!({"do":"removeComponent","id":"en-de"})).unwrap();
    assert!(run(&text, german).is_some());
}

/// Preview geometry equals the real export.
#[test]
fn preview_matches_export() {
    let a = app();
    let f = a.file("p.jpg", &photo(3000, 2000));
    let s = a.call(json!({"do":"open","handle":f["handle"]})).unwrap()["session"].clone();
    for steps in [
        json!([{"op":"crop","x":500,"y":300,"width":1001,"height":777}]),
        json!([{"op":"rotate","degrees":90},{"op":"resize","width":640,"height":300,"mode":"pad","background":"#ffffff"}]),
        json!([{"op":"rotate","degrees":12.5}]),
        json!([{"op":"resize","longest":500},{"op":"canvas","width":700,"height":600}]),
    ] {
        let p = a.raw(json!({"do":"preview","session":s,"steps":steps,"max":900}));
        let n = |i: usize| u32::from_le_bytes(p[i * 4..i * 4 + 4].try_into().unwrap());
        let o = a.job(json!([f]), steps.clone(), json!({}));
        let x = &o.items[0].outputs[0].facts;
        let near = |a: u32, b: Option<u32>| {
            (a as i64 - b.unwrap() as i64).abs() <= if steps[0]["degrees"] == 12.5 { 6 } else { 0 }
        };
        assert!(
            near(n(2), x.width) && near(n(3), x.height),
            "{steps}: {} x {} vs {x:?}",
            n(2),
            n(3)
        );
        assert!(((n(0) as f64 / n(1) as f64) / (n(2) as f64 / n(3) as f64) - 1.0).abs() < 0.01);
    }
    // Text and hidden areas land in the same place at preview size as in the file.
    let steps = json!([{"op":"crop","x":100,"y":100,"width":2000,"height":1500},{"op":"obscure","areas":[{"x":200,"y":200,"w":600,"h":400}],"mode":"opaque"},{"op":"text-overlay","text":"Label","x":0.7,"y":0.8,"size":0.15,"colour":"#ffffff"}]);
    let p = a.raw(json!({"do":"preview","session":s,"steps":steps,"max":900}));
    let n = |i: usize| u32::from_le_bytes(p[i * 4..i * 4 + 4].try_into().unwrap());
    let mut png = steps.as_array().unwrap().clone();
    png.push(json!({"op":"encode","format":"png"}));
    a.job(
        json!([f]),
        json!(png),
        json!({"destination":{"grant":a.folder()},"pattern":"text.png"}),
    );
    let full = image::open(a.path("out/text.png"))
        .unwrap()
        .resize_exact(n(0), n(1), image::imageops::FilterType::Triangle)
        .into_rgba8();
    let shown = &p[20 + n(4) as usize..];
    let off = full
        .as_raw()
        .iter()
        .zip(shown)
        .filter(|(x, y)| x.abs_diff(**y) > 60)
        .count();
    assert!(off < shown.len() / 200, "{off} of {} values differ", shown.len());
}

#[test]
fn settings_recipes_folders_and_paste() {
    let a = app();
    let mut s = a.call(json!({"do":"settings"})).unwrap();
    assert_eq!(
        (s["keepRecents"].as_bool(), s["author"].as_str()),
        (Some(true), Some("Reviewer"))
    );
    s["theme"] = json!("dark");
    a.call(json!({"do":"setSettings","settings":s})).unwrap();
    assert_eq!(a.call(json!({"do":"settings"})).unwrap()["theme"], "dark");
    let recipe = json!({"version":1,"input":"image","steps":[{"op":"resize","longest":64},{"op":"encode","format":"png"}],"output":{"name":"{stem}-small.{ext}"}});
    a.call(json!({"do":"saveRecipe","name":"Tiny","recipe":recipe}))
        .unwrap();
    for n in ["../x", "a/b", "", "CON", "a.b"] {
        assert!(
            a.call(json!({"do":"saveRecipe","name":n,"recipe":recipe})).is_err(),
            "{n}"
        );
    }
    assert_eq!(a.call(json!({"do":"recipes"})).unwrap()["recipes"][0]["name"], "Tiny");

    std::fs::create_dir(a.path("in")).unwrap();
    std::fs::write(a.path("in/old.jpg"), photo(200, 100)).unwrap();
    let grant = |p: &str| {
        *a.shell.folder.lock().unwrap() = Some(a.path(p));
        a.folder()
    };
    let (i, o) = (grant("in"), grant("out"));
    let rule = |s: &str, t: &str| json!({"do":"saveWatch","rule":{"id":"","name":"r","recipe":"Tiny","enabled":true,"source":s,"target":t}});
    assert!(a.call(rule(&i, &i)).is_err(), "results may not feed the same rule");
    a.call(rule(&i, &o)).unwrap();
    // The first look only remembers what is there already. The application takes the later ones by itself.
    a.b.poll_watches_once();
    std::fs::write(a.path("in/new.jpg"), photo(200, 100)).unwrap();
    let t = Instant::now();
    while a.out().is_empty() && t.elapsed() < Duration::from_secs(25) {
        std::thread::sleep(Duration::from_millis(100));
    }
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(a.out(), ["new-small.png"], "only arrivals are processed, once");

    let p = a.call(json!({"do":"pasteImage"})).unwrap();
    assert_eq!(p[0]["name"], "Pasted image.png");
    // Unknown commands, extra fields and foreign handles are refused.
    assert!(serde_json::from_value::<Command>(json!({"do":"readFile","path":"/etc/passwd"})).is_err());
    assert!(serde_json::from_value::<Command>(json!({"do":"open","handle":"x","path":"/etc/passwd"})).is_err());
    assert!(a.call(json!({"do":"open","handle":"/etc/passwd"})).is_err());
}

#[test]
fn the_history_can_be_seen_opened_and_cleared() {
    let a = app();
    let list = |a: &App| a.call(json!({"do":"history"})).unwrap().as_array().unwrap().clone();
    assert!(list(&a).is_empty());
    let f = a.file("p.jpg", &photo(200, 100));
    a.call(json!({"do":"open","handle":f["handle"]})).unwrap();
    a.job(
        json!([f]),
        json!([{"op":"encode","format":"png"}]),
        json!({"destination":{"grant":a.folder()},"pattern":"made.png"}),
    );
    let l = list(&a);
    let names: Vec<_> = l
        .iter()
        .map(|h| (h["name"].as_str().unwrap(), h["what"].as_str().unwrap()))
        .collect();
    assert_eq!(names, [("made.png", "saved"), ("p.jpg", "opened")]);
    assert_eq!(l[0]["folder"], "out");
    assert!(l[0]["at"].as_u64().unwrap() > 1_700_000_000);
    // The interface learns names, never whole places.
    assert!(!json!(l).to_string().contains(a.dir.path().to_str().unwrap()));
    let made = l[0]["file"]["handle"].clone();
    for what in ["open", "openFile", "revealFile"] {
        a.call(json!({"do":what,"handle":made})).unwrap();
    }
    let script = a.file("run.sh", b"#!/bin/sh");
    assert!(a.call(json!({"do":"openFile","handle":script["handle"]})).is_err());

    // It lasts until the next start, and a file that has gone is still named.
    std::fs::remove_file(a.path("p.jpg")).unwrap();
    a.b.close();
    let a = a.reopen();
    let v = list(&a);
    let made = v[0]["file"]["handle"].clone();
    assert_eq!((v[1]["name"].as_str(), v[1]["file"].is_null()), (Some("p.jpg"), true));

    a.call(json!({"do":"forgetHistory","id":l[1]["id"]})).unwrap();
    assert_eq!(list(&a).len(), 1);
    a.call(json!({"do":"clearHistory"})).unwrap();
    assert!(list(&a).is_empty() && a.path("out/made.png").is_file());
    let mut s = a.call(json!({"do":"settings"})).unwrap();
    s["keepRecents"] = json!(false);
    a.call(json!({"do":"setSettings","settings":s})).unwrap();
    a.call(json!({"do":"open","handle":made})).unwrap();
    assert!(list(&a).is_empty() && !a.path("config/history.json").exists());
}

#[test]
fn opened_spreadsheets_and_documents_are_listed_in_the_history() {
    let a = app();
    let names = |a: &App| -> Vec<(String, String)> {
        let l = a.call(json!({"do":"history"})).unwrap();
        l.as_array()
            .unwrap()
            .iter()
            .map(|h| (h["name"].as_str().unwrap().into(), h["what"].as_str().unwrap().into()))
            .collect()
    };
    let tool = |kind: &str, f: &Value, params: Value| {
        a.call(json!({"do":"runTool","kind":kind,"handles":[f["handle"]],"params":params}))
            .unwrap()
    };
    // A look at the first rows is not a visit yet.
    let sheet = a.file("orders.csv", b"id,amount\n1,5\n2,7\n");
    let view = json!({"sheet":"","query":{"filters":[],"sort":[]},"version":1,"preview":true});
    tool("table.preview", &sheet, view.clone());
    assert!(names(&a).is_empty());
    let mut full = view;
    full["preview"] = json!(false);
    tool("table.open", &sheet, full.clone());
    assert_eq!(names(&a), [("orders.csv".to_owned(), "opened".to_owned())]);

    let pdf = a.file("in.pdf", &document(1));
    a.job(
        json!([pdf]),
        json!([{"op":"pdf-to-docx"}]),
        json!({"destination":{"grant":a.folder()},"pattern":"letter.docx"}),
    );
    a.call(json!({"do":"clearHistory"})).unwrap();
    let letter = a.pick(&[a.path("out/letter.docx")]);
    tool("words.read", &letter, json!({}));
    let json_file = a.file("answer.json", b"{\"a\":1}");
    tool("devtools.open", &json_file, json!({}));
    for private in ["keys.env", "server.pem", "contract.p7s", "site.har"] {
        let f = a.file(private, b"TOKEN=example\n");
        tool("devtools.open", &f, json!({}));
    }
    let table = a.file("figures.TSV", b"id\tamount\n1\t5\n");
    tool("devtools.open", &table, json!({}));
    // Opening a sheet again moves it to the top instead of listing it twice.
    tool("table.open", &sheet, full.clone());
    tool("table.open", &sheet, full);
    let opened = |n: &str| (n.to_owned(), "opened".to_owned());
    assert_eq!(
        names(&a),
        [
            opened("orders.csv"),
            opened("figures.TSV"),
            opened("answer.json"),
            opened("letter.docx")
        ]
    );
}

#[test]
fn an_opened_recording_is_listed_in_the_history_and_a_look_at_its_sound_is_not() {
    let tools = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/ffmpeg");
    if !tools.join("quirehut-ffmpeg").is_file() || !tools.join("quirehut-ffprobe").is_file() {
        assert!(
            std::env::var_os("FF_NEEDS_MEDIA").is_none(),
            "media tools are required but missing"
        );
        eprintln!("opened recording test skipped: media tools are not in vendor/ffmpeg");
        return;
    }
    let a = app();
    let samples = 8000u32;
    let mut wave = b"RIFF".to_vec();
    wave.extend((36 + samples * 2).to_le_bytes());
    wave.extend(b"WAVEfmt ");
    wave.extend(16u32.to_le_bytes());
    wave.extend([1, 0, 1, 0]);
    wave.extend(8000u32.to_le_bytes());
    wave.extend(16000u32.to_le_bytes());
    wave.extend([2, 0, 16, 0]);
    wave.extend(b"data");
    wave.extend((samples * 2).to_le_bytes());
    wave.resize(wave.len() + samples as usize * 2, 0);
    let song = a.file("song.wav", &wave);
    let look = |ask: Value| {
        a.call(json!({"do":"lookAtMedia","handle":song["handle"],"ask":ask}))
            .unwrap()
    };
    look(json!({"look":"wave","points":10}));
    assert_eq!(a.call(json!({"do":"history"})).unwrap(), json!([]));
    look(json!({"look":"plan","format":"mp3","settings":{}}));
    let list = a.call(json!({"do":"history"})).unwrap();
    assert_eq!(
        (&list[0]["name"], &list[0]["what"]),
        (&json!("song.wav"), &json!("opened"))
    );
}

/// The files are as version 0.2.0 wrote them, when the application still had another name.
#[test]
fn an_update_keeps_settings_recipes_and_the_list_of_files() {
    let dir = tempfile::tempdir().unwrap();
    let c = dir.path().join("config");
    std::fs::create_dir_all(c.join("recipes")).unwrap();
    let f = dir.path().join("old.pdf");
    std::fs::write(&f, b"%PDF-1.4").unwrap();
    std::fs::write(
        c.join("settings.json"),
        r#"{"theme":"dark","motion":"system","units":"in","keepRecents":true,"favourites":["merge"],"author":"Reviewer"}"#,
    )
    .unwrap();
    std::fs::write(
        c.join("recents.json"),
        json!([f, dir.path().join("gone.pdf")]).to_string(),
    )
    .unwrap();
    for _ in 0..2 {
        let b = start(Arc::default(), dir.path());
        let ask = |v: Value| match b.run(serde_json::from_value(v).unwrap()).unwrap() {
            Reply::Json(v) => v,
            Reply::Pixels(_) => panic!(),
        };
        let s = ask(json!({"do":"settings"}));
        assert_eq!((s["theme"].as_str(), s["units"].as_str()), (Some("dark"), Some("in")));
        assert_eq!(
            (&s["favourites"], &s["author"]),
            (&json!(["merge"]), &json!("Reviewer"))
        );
        let h = ask(json!({"do":"history"}));
        assert_eq!(
            (h[0]["name"].as_str(), h[1]["name"].as_str()),
            (Some("old.pdf"), Some("gone.pdf"))
        );
        assert!(h[0]["file"].is_object() && h[1]["file"].is_null());
    }
}

/// A certificate made for this test, with the password `synthetic`.
fn identity(dir: &Path) {
    for args in [
        "req -x509 -newkey rsa:2048 -nodes -keyout k.pem -out c.pem -days 9 -subj",
        "pkcs12 -export -inkey k.pem -in c.pem -out id.p12 -passout pass:synthetic",
    ] {
        let mut c = std::process::Command::new("openssl");
        c.args(args.split(' ')).current_dir(dir);
        if args.ends_with("-subj") {
            c.arg("/CN=Ada Example");
        }
        let o = c.output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    }
}

/// Stopping in the middle of signing is no failure: nothing is written, and the document stays as it was.
#[test]
fn a_stopped_signature_leaves_the_document_and_the_folder_alone() {
    let a = app();
    identity(a.dir.path());
    // Many pages and a very large picture, so that the work is met while it goes on.
    let mut d = ff_pdf::Doc::open(&document(300), None).unwrap();
    let mut picture = photo(400, 320);
    picture.resize(64 << 20, 0);
    let whole = Area {
        x: 0.0,
        y: 100.0,
        w: 595.0,
        h: 476.0,
    };
    ff_pdf::draw::add_image(&mut d, 0, &whole, &picture, 1.0).unwrap();
    let before = d.save().unwrap();
    let pdf = a.file("deed.pdf", &before);
    let id = a.pick(&[a.path("id.p12")]);
    let steps = json!([{"op":"sign-pdf","certificate":1,"password":"synthetic","reason":"Agreed","page":1,"area":{"x":50.0,"y":500.0,"w":200.0,"h":60.0}}]);
    let extra = json!({"combine":true,"destination":{"grant":a.folder()}});
    let j = a.start(json!([pdf, id]), steps, extra).unwrap();
    loop {
        if let Event::Job(e) = a.events.recv_timeout(Duration::from_secs(20)).unwrap() {
            assert!(!e.item.state.finished(), "signing ended before it was stopped: {e:?}");
            if e.item.state == JobState::Running && e.item.phase == "sign-pdf" {
                break;
            }
        }
    }
    a.call(json!({"do":"cancel","job":j})).unwrap();
    let s = a.wait(&j);
    assert_eq!(
        (s.state, s.items[0].error.clone()),
        (JobState::Cancelled, Some(FfError::Cancelled))
    );
    assert!(s.items[0].outputs.is_empty(), "{s:?}");
    assert_eq!(a.out(), Vec::<String>::new());
    assert!(std::fs::read(a.path("deed.pdf")).unwrap() == before);

    // The same request can be made again, and then it is signed.
    let t = Instant::now();
    assert_eq!(a.call(json!({"do":"retry","job":j})).unwrap(), 1);
    assert_eq!(a.wait(&j).state, JobState::Completed);
    println!("signing takes {:?}", t.elapsed());
    assert_eq!(a.out().len(), 1);
    assert!(std::fs::read(a.path("deed.pdf")).unwrap() == before);
}

/// T04 signatures and T11 archive copies through the whole application.
#[test]
fn sign_check_and_archive() {
    let a = app();
    let pdf = a.file("deed.pdf", &document(2));
    identity(a.dir.path());
    let id = a.pick(&[a.path("id.p12")]);
    let step = |p: &str| json!([{"op":"sign-pdf","certificate":1,"password":p,"reason":"Agreed","page":1,"area":{"x":50.0,"y":500.0,"w":200.0,"h":60.0}}]);
    let bad = a.job(json!([pdf, id]), step("wrong"), json!({"combine":true}));
    assert!(matches!(bad.items[0].error, Some(FfError::WrongPassword)), "{bad:?}");
    let s = a.job(
        json!([pdf, id]),
        step("synthetic"),
        json!({"combine":true,"pattern":"{stem}-signed.pdf","destination":{"grant":a.folder()}}),
    );
    assert_eq!(s.state, JobState::Completed, "{s:?}");
    let signed = a.pick(&[a.path("out/deed-signed.pdf")]);
    let c = a.call(json!({"do":"check","handle":signed["handle"]})).unwrap();
    assert_eq!(
        (&c["signatures"][0]["signer"], &c["signatures"][0]["integrity"]),
        (&json!("Ada Example"), &json!("intact"))
    );
    // A signed file that already meets a limit is returned with its signature intact.
    let n = std::fs::metadata(a.path("out/deed-signed.pdf")).unwrap().len();
    let fit = |max: u64| json!([{"op":"compress-pdf","preset":"screen","maxBytes":max}]);
    let s = a.job(
        json!([signed]),
        fit(n),
        json!({"pattern":"kept.pdf","destination":{"grant":a.folder()}}),
    );
    assert_eq!(s.state, JobState::Completed, "{s:?}");
    assert_eq!(
        std::fs::read(a.path("out/kept.pdf")).unwrap(),
        std::fs::read(a.path("out/deed-signed.pdf")).unwrap()
    );
    let s = a.job(json!([signed]), fit(n * 2 / 3), json!({}));
    assert!(s.items[0].outputs[0]
        .facts
        .warnings
        .iter()
        .any(|w| w.code == "signature-removed"));
    // Neither the password nor the key reaches a recipe or the private folder.
    assert!(a.call(json!({"do":"saveRecipe","name":"x","recipe":{"version":1,"input":"pdf","steps":step("synthetic"),"output":{"name":"{stem}.pdf","conflict":"number"}}})).is_err());

    let s = a.job(json!([pdf]), json!([{"op":"archive-pdf"}]), json!({}));
    assert_eq!(s.state, JobState::Completed, "{s:?}");
    assert!(s.items[0].outputs[0]
        .facts
        .warnings
        .iter()
        .any(|w| w.code.starts_with("archive-")));
}

/// A logo is a second file of the job, and an exact page can be chosen before anything else.
#[test]
fn a_picture_watermark_and_a_backdrop_reach_the_file_and_the_preview() {
    let a = app();
    let png = |f: &dyn Fn(u32, u32) -> image::Rgba<u8>, w, h| {
        let mut c = std::io::Cursor::new(vec![]);
        image::RgbaImage::from_fn(w, h, f)
            .write_to(&mut c, image::ImageFormat::Png)
            .unwrap();
        c.into_inner()
    };
    let photo = a.file("photo.png", &png(&|_, _| image::Rgba([240, 240, 240, 255]), 600, 400));
    let logo = a.file("logo.png", &png(&|_, _| image::Rgba([200, 0, 0, 255]), 60, 60));
    let steps = json!([
        {"op":"orient","mode":"auto"},
        {"op":"picture-overlay","input":1,"x":0.9,"y":0.9,"width":0.1},
        {"op":"encode","format":"png"}
    ]);
    let request = json!({
        "schema": 1, "inputs": [photo], "extras": [logo], "steps": steps,
        "pattern": "marked.png", "destination": {"grant": a.folder()}
    });
    let id = a.call(json!({"do":"start","request":request})).unwrap();
    let s = a.wait(id.as_str().unwrap());
    assert_eq!(s.state, JobState::Completed, "{s:?}");
    let i = image::open(a.path("out/marked.png")).unwrap().to_rgba8();
    assert_eq!(
        (i.get_pixel(540, 360).0, i.get_pixel(500, 360).0),
        ([200, 0, 0, 255], [240, 240, 240, 255])
    );
    assert_eq!(i.get_pixel(540, 325).0[1], 240);

    let o = a.call(json!({"do":"open","handle":photo["handle"]})).unwrap();
    let ask = |extras: serde_json::Value| json!({"do":"preview","session":o["session"],"max":300,"steps":steps,"extras":extras});
    let raw = a.raw(ask(json!([logo["handle"]])));
    let px = &raw[raw.len() - 300 * 200 * 4..];
    let at = |x: usize, y: usize| &px[(y * 300 + x) * 4..][..3];
    assert_eq!((at(270, 180), at(250, 180)), (&[200, 0, 0][..], &[240, 240, 240][..]));
    assert!(
        a.call(ask(json!([]))).is_err(),
        "a missing file is an error, not a silent gap"
    );
}

#[test]
fn names_by_date_are_shown_with_their_conflicts_first() {
    let a = app();
    let shot = |name: &str, date: Option<&str>, shade: u8| {
        let mut c = std::io::Cursor::new(vec![]);
        image::RgbImage::from_pixel(40, 30, image::Rgb([shade; 3]))
            .write_to(&mut c, image::ImageFormat::Jpeg)
            .unwrap();
        let mut b = c.into_inner();
        if let Some(d) = date {
            // A minimal block of camera details holding one text: when it was taken.
            let mut t = b"II*\0\x08\0\0\0\x01\0\x32\x01\x02\0\x14\0\0\0\x1a\0\0\0\0\0\0\0".to_vec();
            t.extend(d.as_bytes());
            t.push(0);
            let mut s = vec![0xFF, 0xE1];
            s.extend(((t.len() + 8) as u16).to_be_bytes());
            s.extend(b"Exif\0\0");
            s.extend(t);
            b.splice(2..2, s);
        }
        a.file(name, &b)
    };
    let files = [
        shot("IMG_1.jpg", Some("2024:05:31 18:04:59"), 10),
        shot("IMG_2.jpg", Some("2024:05:31 18:04:59"), 90),
        shot("IMG_3.jpg", None, 170),
    ];
    let folder = a.folder();
    std::fs::write(a.path("out/undated.jpg"), b"older").unwrap();
    let request = json!({
        "schema": 1, "inputs": files,
        "steps": [{"op":"metadata","policy":"remove-personal"},{"op":"encode","format":"jpeg","quality":80}],
        "pattern": "{date}.{ext}", "destination": {"grant": folder, "conflict": "number"}
    });
    let n = a.call(json!({"do":"forecast","request":request})).unwrap();
    let seen = |i: usize| {
        (
            n[i]["name"].as_str().unwrap(),
            n[i]["taken"] == true,
            n[i]["repeated"] == true,
        )
    };
    assert_eq!(seen(0), ("2024-05-31.jpg", false, false));
    assert_eq!(seen(1), ("2024-05-31.jpg", false, true));
    assert_eq!(seen(2), ("undated.jpg", true, false));

    // The batch does what was shown, although personal details are removed from the pictures.
    let id = a.call(json!({"do":"start","request":request})).unwrap();
    let s = a.wait(id.as_str().unwrap());
    assert_eq!(s.state, JobState::Completed, "{s:?}");
    let mut made: Vec<_> = s.items.iter().map(|i| i.outputs[0].name.clone()).collect();
    made.sort();
    assert_eq!(made, ["2024-05-31 (2).jpg", "2024-05-31.jpg", "undated (2).jpg"]);
    assert_eq!(std::fs::read(a.path("out/undated.jpg")).unwrap(), b"older");
}

/// The limit holds for the finished file, including what a password adds to it.
#[test]
fn a_protected_copy_meets_the_limit_too() {
    let a = app();
    let mut d = ff_pdf::Doc::open(&document(3), None).unwrap();
    let area = ff_core::Area {
        x: 40.0,
        y: 200.0,
        w: 400.0,
        h: 300.0,
    };
    let mut c = std::io::Cursor::new(vec![]);
    image::RgbImage::from_fn(1200, 900, |x, y| {
        let g = (x.wrapping_mul(7919) ^ y.wrapping_mul(104_729)).wrapping_mul(2_654_435_761) >> 27;
        image::Rgb([(x / 6) as u8 + g as u8, (y / 5) as u8 + g as u8, g as u8])
    })
    .write_to(&mut c, image::ImageFormat::Png)
    .unwrap();
    ff_pdf::draw::add_image(&mut d, 1, &area, c.get_ref(), 1.0).unwrap();
    let f = a.file("album.pdf", &d.save().unwrap());
    let protect =
        json!({"op":"protect","user":"open sesame","owner":"","allow":{"print":true,"copy":true,"edit":true}});
    let max = 60_000;
    let s = a.job(
        json!([f]),
        json!([{"op":"compress-pdf","preset":"screen","maxBytes":max}, protect]),
        json!({"pattern":"locked.pdf","destination":{"grant":a.folder()}}),
    );
    assert_eq!(s.state, JobState::Completed, "{s:?}");
    let b = std::fs::read(a.path("out/locked.pdf")).unwrap();
    assert!(b.len() as u64 <= max && b.len() as u64 > max * 9 / 10, "{}", b.len());
    assert!(matches!(ff_pdf::Doc::open(&b, None), Err(FfError::PasswordRequired)));
    assert_eq!(ff_pdf::Doc::open(&b, Some("open sesame")).unwrap().page_ids().len(), 3);
}

#[test]
fn several_results_in_one_archive() {
    let a = app();
    let f = a.file("Lease.pdf", &document(3));
    let s = a.job(
        json!([f]),
        json!([{"op":"split","rule":{"by":"every","pages":1}}]),
        json!({}),
    );
    let handles: Vec<_> = s.items[0].outputs.iter().map(|o| o.handle.clone()).collect();
    *a.shell.save.lock().unwrap() = Some(a.path("out/Lease.zip"));
    let g = a.call(json!({"do":"pickSave","name":"Lease.zip"})).unwrap();
    a.call(json!({"do":"zipDrafts","handles":handles,"grant":g["grant"]}))
        .unwrap();
    let mut z = zip::ZipArchive::new(std::fs::File::open(a.path("out/Lease.zip")).unwrap()).unwrap();
    assert_eq!(z.len(), 3);
    for i in 0..3 {
        let mut e = z.by_index(i).unwrap();
        assert!(e.name().unwrap().starts_with("Lease"));
        let mut b = vec![];
        std::io::Read::read_to_end(&mut e, &mut b).unwrap();
        assert_eq!(ff_pdf::Doc::open(&b, None).unwrap().page_ids().len(), 1);
    }
    assert_eq!(a.out(), ["Lease.zip"]);
}

/// T08: the subject stays solid and the backdrop becomes clear.
#[test]
fn background_removal_is_local() {
    let a = app();
    let img = image::RgbImage::from_fn(640, 480, |x, y| {
        let (dx, dy) = (x as f32 - 320.0, y as f32 - 250.0);
        if (dx / 130.0).powi(2) + (dy / 160.0).powi(2) < 1.0 {
            image::Rgb([200, 60 + (y / 8) as u8, 40])
        } else {
            image::Rgb([205 + (y / 24) as u8, 225, 235])
        }
    });
    let mut c = std::io::Cursor::new(vec![]);
    img.write_to(&mut c, image::ImageFormat::Png).unwrap();
    let f = a.file("vase.png", c.get_ref());
    let s = a.job(
        json!([f]),
        json!([{"op":"remove-background"},{"op":"encode","format":"png"}]),
        json!({"pattern":"{stem}.{ext}","destination":{"grant":a.folder()}}),
    );
    assert_eq!(s.state, JobState::Completed, "{s:?}");
    let r = image::open(a.path("out/vase.png")).unwrap().to_rgba8();
    assert!(r.get_pixel(320, 250)[3] > 240 && r.get_pixel(15, 15)[3] < 15 && r.get_pixel(620, 460)[3] < 15);
}

/// Replacing older results never reaches the files being worked on, their siblings or signed evidence.
#[test]
fn replace_spares_inputs_and_new_results() {
    let a = app();
    let dir = a.path("out");
    let solid = |n: &str, f, c: [u8; 3]| {
        image::RgbImage::from_pixel(40, 30, image::Rgb(c))
            .save_with_format(dir.join(n), f)
            .unwrap()
    };
    solid("p.png", image::ImageFormat::Png, [200, 0, 0]);
    solid("p.webp", image::ImageFormat::WebP, [0, 0, 200]);
    solid("p.jpg", image::ImageFormat::Jpeg, [0, 200, 0]);
    let blue = std::fs::read(dir.join("p.webp")).unwrap();
    let v = a.pick(&["p.png", "p.webp", "p.jpg"].map(|n| dir.join(n)));
    let inputs: Vec<Value> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|f| json!({"handle":f["handle"],"revision":f["revision"]}))
        .collect();
    let webp = json!([{"op":"encode","format":"webp","quality":80}]);
    let s = a.job(
        json!([inputs[0], inputs[2], inputs[1]]),
        webp,
        json!({"destination":{"grant":a.folder(),"conflict":"replace"}}),
    );
    // Only an item's own file may be replaced by its own result.
    assert_eq!(
        s.items.iter().filter(|i| i.state == JobState::Completed).count(),
        3,
        "{s:?}"
    );
    let names: std::collections::HashSet<_> = s.items.iter().map(|i| i.outputs[0].name.clone()).collect();
    assert_eq!(names.len(), 3, "three results, three files: {names:?}");
    let red = image::open(dir.join(&s.items[0].outputs[0].name)).unwrap().to_rgb8();
    assert!(red.get_pixel(5, 5)[0] > 150);
    let own = image::open(dir.join(&s.items[2].outputs[0].name)).unwrap().to_rgb8();
    assert!(own.get_pixel(5, 5)[2] > 150, "the blue picture still exists");
    let _ = blue;

    // One exact file name cannot take several results.
    *a.shell.save.lock().unwrap() = Some(a.path("one.webp"));
    let g = a.call(json!({"do":"pickSave","name":"one.webp"})).unwrap()["grant"].clone();
    assert!(a
        .start(
            json!([inputs[0], inputs[2]]),
            json!([{"op":"encode","format":"png"}]),
            json!({"destination":{"grant":g}})
        )
        .is_err());
}

/// Private copies of edited documents go away with the request that needed them, and unsaved results stay.
#[test]
fn private_copies_are_released() {
    let a = app();
    let f = a.file("r.pdf", &document(3));
    let s = a.call(json!({"do":"open","handle":f["handle"]})).unwrap()["session"].clone();
    a.call(json!({"do":"edit","session":s,"op":{"op":"rotate-pages","pages":"1","degrees":90},"extras":[]}))
        .unwrap();
    let held = || a.call(json!({"do":"cacheBytes"})).unwrap().as_u64().unwrap();
    let before = held();
    for _ in 0..3 {
        a.raw(json!({"do":"thumb","handle":s,"max":100}));
        a.call(json!({"do":"check","handle":s})).unwrap();
        a.call(json!({"do":"compare","left":s,"right":f["handle"]})).unwrap();
    }
    assert_eq!(held(), before);
    let j = a.job(
        json!([{"handle":s,"revision":""}]),
        json!([{"op":"pdf-to-text"}]),
        json!({}),
    );
    a.call(json!({"do":"forgetJob","job":j.job})).unwrap();
    assert_eq!(held(), before);

    let j = a.job(json!([f]), json!([{"op":"delete-pages","pages":"1"}]), json!({}));
    let o = json!(j.items[0].outputs[0].handle);
    a.call(json!({"do":"clearCache"})).unwrap();
    // A result opened as a document outlives the job that made it.
    let kept = a.call(json!({"do":"useOutput","handle":o,"keep":true})).unwrap();
    let d = a.call(json!({"do":"open","handle":kept["handle"]})).unwrap()["session"].clone();
    a.call(json!({"do":"forgetJob","job":j.job})).unwrap();
    a.call(json!({"do":"releaseMemory"})).unwrap();
    let e = a
        .call(json!({"do":"edit","session":d,"op":{"op":"rotate-pages","pages":"1","degrees":90},"extras":[]}))
        .unwrap();
    assert_eq!(e["info"]["pages"].as_array().unwrap().len(), 2);
}

/// Changes wait while a document is being written, so none is lost or wrongly called saved.
#[test]
fn edits_during_a_save_are_never_lost() {
    let a = app();
    let f = a.file("r.pdf", &document(60));
    let s = a.call(json!({"do":"open","handle":f["handle"]})).unwrap()["session"].clone();
    let turn = json!({"do":"edit","session":s,"op":{"op":"rotate-pages","pages":"all","degrees":90},"extras":[]});
    a.call(turn.clone()).unwrap();
    *a.shell.save.lock().unwrap() = Some(a.path("copy.pdf"));
    let g = a.call(json!({"do":"pickSave","name":"copy.pdf"})).unwrap()["grant"].clone();
    let save = json!({"do":"saveSession","session":s,"grant":g,"replaceOriginal":false});
    let mut made = 1;
    let b = a.b.clone();
    let t = std::thread::spawn(move || b.run(serde_json::from_value(save).unwrap()).map(|_| ()));
    while !t.is_finished() {
        made += a.call(turn.clone()).is_ok() as usize;
    }
    t.join().unwrap().unwrap();
    // Whatever was accepted can be undone, and only unsaved work is called unsaved.
    let mut undone = 0;
    while a.call(json!({"do":"undo","session":s})).is_ok() {
        undone += 1;
    }
    assert_eq!(undone, made);
}

/// Form answers leave as data, and one finished copy comes back per row, named after it.
#[test]
fn form_data_and_copies() {
    let a = app();
    let area = |y: f32| json!({"x":60,"y":y,"w":200,"h":22});
    let field =
        |kind: &str, name: &str, y: f32| json!({"op":"add-field","page":0,"area":area(y),"kind":kind,"name":name});
    let blank = a.file("blank.pdf", &document(1));
    let s = a.job(
        json!([blank]),
        json!([field("text", "name", 200.0), field("checkbox", "agree", 240.0)]),
        json!({"destination":{"grant":a.folder()},"pattern":"form.pdf"}),
    );
    assert_eq!(s.state, JobState::Completed, "{s:?}");
    let form = a.pick(&[a.path("out/form.pdf")]);
    let copies = |data: &str, step: Value| {
        std::fs::write(a.path("data.csv"), data).unwrap();
        let d = a.pick(&[a.path("data.csv")]);
        a.job(
            json!([form, d]),
            json!([step]),
            json!({"destination":{"grant":a.folder()},"pattern":"copy.pdf","combine":true}),
        )
    };
    let fill = json!({"op":"fill-from-data","input":1,"nameBy":"name"});
    let s = copies(
        "name,agree,shoe\nAna/..\\Ñandú,true,41\nBo,false,42\nBo,true,43\n",
        fill.clone(),
    );
    let o = &s.items[0].outputs;
    assert_eq!(o.len(), 3, "{s:?}");
    assert!(o[0]
        .facts
        .warnings
        .iter()
        .any(|w| w.code == "columns-unused" && w.detail == "shoe"));
    assert_ne!(o[1].name, o[2].name);
    let read = |n: &str| {
        let d = ff_pdf::Doc::open(&std::fs::read(a.path("out").join(n)).unwrap(), None).unwrap();
        ff_pdf::forms::fields(&d)
            .into_iter()
            .map(|f| f.value)
            .collect::<Vec<_>>()
    };
    assert_eq!(read(&o[0].name)[0], "Ana/..\\Ñandú");
    assert_eq!(
        (read(&o[1].name)[0].as_str(), read(&o[2].name)[1].as_str()),
        ("Bo", "Yes")
    );
    for bad in ["shoe\n41\n", "agree\ntrue\n", "name\n"] {
        assert_eq!(copies(bad, fill.clone()).state, JobState::Failed, "{bad}");
    }
    let done = a.pick(&[a.path("out").join(&o[0].name)]);
    for f in ["json", "xfdf", "csv"] {
        let s = a.job(
            json!([done]),
            json!([{"op":"form-data","format":f}]),
            json!({"destination":{"grant":a.folder()},"pattern":"answers.{ext}"}),
        );
        let t = std::fs::read_to_string(a.path("out").join(&s.items[0].outputs[0].name)).unwrap();
        assert!(t.contains("Ñandú") && !t.to_lowercase().contains("quirehut"), "{t}");
    }
}

/// Edits outlive a run that ended without closing, and nothing is left behind otherwise.
#[test]
fn unsaved_changes_survive_a_crash() {
    let mut a = app();
    let f = a.file("report.pdf", &document(3));
    let id = a.call(json!({"do":"open","handle":f["handle"]})).unwrap()["session"].clone();
    let kept = a.path("cache/unsaved");
    a.call(json!({"do":"edit","session":id,"op":{"op":"rotate-pages","pages":"1","degrees":90}}))
        .unwrap();
    assert!(kept.exists());
    let u = a.call(json!({"do":"undo","session":id})).unwrap();
    assert!(
        !kept.exists() && u["samePages"] == true,
        "nothing unsaved, nothing kept"
    );
    assert_eq!(a.call(json!({"do":"redo","session":id})).unwrap()["samePages"], false);
    // A pasted picture has no file of its own.
    let pic = a.call(json!({"do":"pasteImage"})).unwrap()[0]["handle"].clone();
    let add = json!({"op":"add-image","page":1,"area":{"x":20,"y":20,"w":60,"h":60},"input":1});
    a.call(json!({"do":"edit","session":id,"op":add,"extras":[pic]}))
        .unwrap();
    assert_eq!(
        a.call(json!({"do":"unsaved"})).unwrap(),
        json!([]),
        "this run is still at work"
    );
    let tile = |a: &App, id: &Value, before: bool| {
        a.raw(json!({"do":"tile","session":id,"page":1,"scale":1.0,"x":0,"y":0,"w":200,"h":200,"before":before}))
    };
    let looks = tile(&a, &id, false);
    assert!(looks != tile(&a, &id, true), "the page as it was opened");

    a = a.interrupted();
    let l = a.call(json!({"do":"unsaved"})).unwrap();
    assert_eq!(
        (l[0]["name"].as_str(), l[0]["changes"].as_u64()),
        (Some("report.pdf"), Some(2))
    );
    let r = a.call(json!({"do":"recover","id":l[0]["id"]})).unwrap();
    let s = &r["session"];
    assert_eq!(
        (s["dirty"].as_bool(), s["undo"].as_str()),
        (Some(true), Some("add-image"))
    );
    assert!(tile(&a, &s["session"], false) == looks);
    assert_eq!(a.call(json!({"do":"unsaved"})).unwrap(), json!([]));

    // A file that changed meanwhile cannot take the old edits; the note stays until it is dismissed.
    a = a.interrupted();
    std::fs::write(a.path("report.pdf"), document(2)).unwrap();
    let l = a.call(json!({"do":"unsaved"})).unwrap();
    assert_eq!(
        a.call(json!({"do":"recover","id":l[0]["id"]})),
        Err(FfError::InputChanged)
    );
    a.call(json!({"do":"forgetUnsaved","id":l[0]["id"]})).unwrap();
    assert_eq!(a.call(json!({"do":"unsaved"})).unwrap(), json!([]));
    a.b.close();
    assert!(!kept.exists());
}

/// The edits of a picture and the fields of a form are no file yet. They come back for the same file only.
#[test]
fn settings_of_a_page_survive_a_crash_for_their_own_file_only() {
    let mut a = app();
    let unsaved = |a: &App| a.call(json!({"do":"unsaved"})).unwrap();
    let open = |a: &App, f: &Value| a.call(json!({"do":"open","handle":f["handle"]})).unwrap()["session"].clone();
    let keep = |a: &App, s: &Value, kind: &str, data: &str, extras: Value, from: Value| {
        let work = json!({"kind":kind,"data":data,"extras":extras});
        a.call(json!({"do":"keepWork","session":s,"work":work,"from":from}))
    };
    let kept = a.path("cache/unsaved");
    let hills = a.file("hills.jpg", &photo(60, 40));
    let coast = a.file("coast.jpg", &photo(50, 40));
    let logo = a.file("logo.jpg", &photo(20, 20));
    let paper = a.file("paper.pdf", &document(1));
    let (one, two, form) = (open(&a, &hills), open(&a, &coast), open(&a, &paper));
    let exact = r#"{"x":0.30000000000000004,"text":"Ñandú"}"#;
    assert_eq!(
        keep(&a, &one, "picture", exact, json!([logo["handle"]]), Value::Null).unwrap(),
        "kept"
    );
    keep(&a, &two, "picture", "{\"b\":1}", json!([]), Value::Null).unwrap();
    keep(&a, &form, "form", "{\"c\":1}", json!([]), Value::Null).unwrap();
    assert_eq!(unsaved(&a), json!([]), "this run is still at work");
    // Saved or undone to the original: the others stay.
    a.call(json!({"do":"keepWork","session":two})).unwrap();

    a = a.interrupted();
    let list = unsaved(&a);
    let find = |list: &Value, n: &str| list.as_array().unwrap().iter().find(|u| u["name"] == n).cloned();
    assert_eq!(list.as_array().unwrap().len(), 2, "{list}");
    let (photo_entry, form_entry) = (find(&list, "hills.jpg").unwrap(), find(&list, "paper.pdf").unwrap());
    assert_eq!(
        (&photo_entry["kind"], &form_entry["kind"]),
        (&json!("picture"), &json!("form"))
    );
    let r = a.call(json!({"do":"recover","id":photo_entry["id"]})).unwrap()["work"].clone();
    assert_eq!(
        (r["data"].as_str(), r["extras"][0]["name"].as_str()),
        (Some(exact), Some("logo.jpg"))
    );
    assert_eq!(r["session"]["info"]["width"], 60);
    assert!(!r.to_string().contains(a.dir.path().to_str().unwrap()), "no path: {r}");
    let f = a.call(json!({"do":"recover","id":form_entry["id"]})).unwrap()["work"].clone();
    assert!(f["session"].is_null() && f["file"]["name"] == "paper.pdf", "{f}");
    // The old entry stays until the page has kept what it opened.
    assert_eq!(unsaved(&a).as_array().unwrap().len(), 2);
    let again = &r["session"]["session"];
    let extras = json!([r["extras"][0]["handle"]]);
    assert_eq!(
        keep(&a, again, "picture", exact, extras, r["id"].clone()).unwrap(),
        "kept"
    );
    assert_eq!(unsaved(&a).as_array().unwrap().len(), 1);

    // A changed or missing original, or picture laid over it, never takes the settings.
    a = a.interrupted();
    let list = unsaved(&a);
    let (photo_entry, form_entry) = (find(&list, "hills.jpg").unwrap(), find(&list, "paper.pdf").unwrap());
    std::fs::write(a.path("logo.jpg"), photo(21, 20)).unwrap();
    std::fs::remove_file(a.path("paper.pdf")).unwrap();
    for (entry, says) in [
        (&photo_entry, "an original has changed: logo.jpg"),
        (&form_entry, "an original is missing: paper.pdf"),
    ] {
        assert_eq!(
            a.call(json!({"do":"recover","id":entry["id"]})),
            Err(FfError::invalid(says))
        );
    }
    assert_eq!(unsaved(&a).as_array().unwrap().len(), 2);
    for entry in [&photo_entry, &form_entry] {
        a.call(json!({"do":"forgetUnsaved","id":entry["id"]})).unwrap();
    }
    assert!(!kept.exists());

    // Closing the picture discards its edits.
    let s = open(&a, &a.pick(&[a.path("hills.jpg")]));
    keep(&a, &s, "picture", "{}", json!([]), Value::Null).unwrap();
    assert!(kept.exists());
    a.call(json!({"do":"close","session":s})).unwrap();
    assert!(!kept.exists());
    assert!(keep(&a, &s, "picture", "{}", json!([]), Value::Null).is_err());
    assert!(a.call(json!({"do":"keepWork","session":"../x"})).is_err());
}

#[test]
fn settings_that_cannot_come_back_are_refused_and_opting_out_removes_them() {
    let a = app();
    let open = |f: &Value| a.call(json!({"do":"open","handle":f["handle"]})).unwrap()["session"].clone();
    let keep = |s: &Value, data: &str, extras: Value| {
        a.call(json!({"do":"keepWork","session":s,"work":{"kind":"picture","data":data,"extras":extras}}))
            .unwrap()
    };
    let kept = a.path("cache/unsaved");
    let s = open(&a.file("hills.jpg", &photo(60, 40)));
    let pasted = a.call(json!({"do":"pasteImage"})).unwrap()[0].clone();
    assert_eq!(keep(&s, "{}", json!([pasted["handle"]])), "no-file");
    assert_eq!(keep(&open(&pasted), "{}", json!([])), "no-file");
    // Asking for a password, or only limiting what may be done with it.
    let plain = a.file("plain.pdf", &document(1));
    for (name, user) in [("locked.pdf", "open sesame"), ("limited.pdf", "")] {
        let protect =
            json!({"op":"protect","user":user,"owner":"owner","allow":{"print":true,"copy":true,"edit":true}});
        a.job(
            json!([plain]),
            json!([protect]),
            json!({"destination":{"grant":a.folder()},"pattern":name}),
        );
        let f = a.pick(&[a.path("out").join(name)]);
        a.call(json!({"do":"inspect","handle":f["handle"],"password":user}))
            .unwrap();
        assert_eq!(keep(&open(&f), "{}", json!([])), "protected", "{name}");
    }
    // A tool that began from a document with edits that were not saved.
    let edited = open(&plain);
    a.call(json!({"do":"edit","session":edited,"op":{"op":"rotate-pages","pages":"1","degrees":90}}))
        .unwrap();
    let tool = open(&json!({"handle":edited}));
    assert_eq!(keep(&tool, "{}", json!([])), "no-file");
    a.call(json!({"do":"close","session":edited})).unwrap();
    assert_eq!(keep(&s, &"x".repeat((2 << 20) + 1), json!([])), "too-large");
    assert!(!kept.exists(), "nothing was written");
    assert_eq!(keep(&s, "{}", json!([])), "kept");

    let mut settings = a.call(json!({"do":"settings"})).unwrap();
    settings["keepUnsaved"] = false.into();
    a.call(json!({"do":"setSettings","settings":settings})).unwrap();
    assert!(!kept.exists());
    assert_eq!(keep(&s, "{}", json!([])), "off");
    assert!(!kept.exists());
    settings["keepUnsaved"] = true.into();
    a.call(json!({"do":"setSettings","settings":settings})).unwrap();
    assert_eq!(keep(&s, "{}", json!([])), "kept");
    std::fs::write(a.path("hills.jpg"), photo(61, 40)).unwrap();
    assert_eq!(keep(&s, "{}", json!([])), "changed");
}

#[test]
fn a_scan_can_be_retried_after_inspection_or_opening_fails_and_the_app_quits_cleanly() {
    let mut a = app();
    let older = a.path("cache/unsaved/older");
    std::fs::create_dir_all(&older).unwrap();
    let original = older.join("one-Scanned page 001.png");
    image::RgbImage::new(24, 16).save(&original).unwrap();
    let bytes = std::fs::read(&original).unwrap();
    let recover = json!({"do":"recover","id":"older/one"});
    for step in ["inspect", "open"] {
        let r = a.call(recover.clone()).unwrap();
        let handle = &r["media"]["handle"];
        let inspect = json!({"do":"inspect","handle":handle});
        if step == "open" {
            assert_eq!(a.call(inspect.clone()).unwrap()["info"]["width"], 24);
        }
        // Lose only the temporary link, not the retained scan.
        let link = std::fs::read_dir(a.b.capture_staging())
            .unwrap()
            .flatten()
            .map(|e| e.path().join("Scanned page 001.png"))
            .find(|p| p.is_file())
            .unwrap();
        std::fs::remove_file(link).unwrap();
        if step == "inspect" {
            assert!(!a.call(inspect).unwrap()["error"].is_null());
        } else {
            assert!(a.call(json!({"do":"open","handle":handle})).is_err());
        }
        a.call(json!({"do":"forget","handles":[handle]})).unwrap();
        assert_eq!(a.call(json!({"do":"unsaved"})).unwrap()[0]["id"], "older/one");
        a.b.close_cleanly();
        a = a.reopen();
        assert_eq!(std::fs::read(&original).unwrap(), bytes);
        assert_eq!(a.call(json!({"do":"unsaved"})).unwrap()[0]["id"], "older/one");
    }
    let r = a.call(recover).unwrap();
    let handle = &r["media"]["handle"];
    let read = a.call(json!({"do":"inspect","handle":handle})).unwrap();
    assert_eq!(read["info"]["width"], 24);
    assert_eq!(
        a.call(json!({"do":"open","handle":handle})).unwrap()["info"],
        read["info"]
    );
    assert_eq!(a.call(json!({"do":"unsaved"})).unwrap(), json!([]));
}

fn app_with_two_unsaved_scans() -> App {
    let a = app();
    let older = a.path("cache/unsaved/older");
    std::fs::create_dir_all(&older).unwrap();
    for name in ["one-Scanned page 001.png", "two-Scanned page 002.png"] {
        image::RgbImage::new(24, 16).save(older.join(name)).unwrap();
    }
    a
}

#[test]
fn a_scan_survives_an_unconfirmed_exit_and_a_clean_exit_only_clears_this_run() {
    let a = app_with_two_unsaved_scans();
    let first = a.call(json!({"do":"recover","id":"older/one"})).unwrap();
    a.call(json!({"do":"open","handle":first["media"]["handle"]})).unwrap();
    assert_eq!(a.call(json!({"do":"unsaved"})).unwrap().as_array().unwrap().len(), 1);
    let a = a.interrupted();
    let list = a.call(json!({"do":"unsaved"})).unwrap();
    let page = list
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "Scanned page 001.png")
        .unwrap();
    let opened = a.call(json!({"do":"recover","id":page["id"]})).unwrap();
    let read = a
        .call(json!({"do":"inspect","handle":opened["media"]["handle"]}))
        .unwrap();
    assert_eq!(read["info"]["width"], 24);
    a.call(json!({"do":"open","handle":opened["media"]["handle"]})).unwrap();

    a.b.close_cleanly();
    let a = a.reopen();
    let left = a.call(json!({"do":"unsaved"})).unwrap();
    assert_eq!(left.as_array().unwrap().len(), 1);
    assert_eq!(left[0]["id"], "older/two");
}

#[test]
fn discarding_a_recovered_scan_before_an_interruption_keeps_only_the_other_page() {
    let a = app_with_two_unsaved_scans();
    let open = |id: &str| {
        let r = a.call(json!({"do":"recover","id":id})).unwrap();
        a.call(json!({"do":"open","handle":r["media"]["handle"]})).unwrap()
    };
    let first = open("older/one");
    open("older/two");
    assert_eq!(a.call(json!({"do":"unsaved"})).unwrap(), json!([]));
    a.call(json!({"do":"close","session":first["session"]})).unwrap();

    let a = a.interrupted();
    let left = a.call(json!({"do":"unsaved"})).unwrap();
    assert_eq!(left.as_array().unwrap().len(), 1);
    assert_eq!(left[0]["name"], "Scanned page 002.png");
}

#[test]
fn a_scan_kept_in_the_old_run_follows_the_open_tab_when_handover_fails() {
    for action in ["discard", "save", "interrupt"] {
        let a = app_with_two_unsaved_scans();
        let kept = a.path("cache/unsaved");
        // A file stands where the current run would keep its replacement link.
        std::fs::write(kept.join(a.b.capture_staging().file_name().unwrap()), b"").unwrap();
        let original = kept.join("older/one-Scanned page 001.png");
        let r = a.call(json!({"do":"recover","id":"older/one"})).unwrap();
        let retry = a.call(json!({"do":"recover","id":"older/one"})).unwrap();
        let handle = &r["media"]["handle"];
        a.call(json!({"do":"inspect","handle":handle})).unwrap();
        let tab = a.call(json!({"do":"open","handle":handle})).unwrap();
        // Neither a second view nor a retry already in flight may take the first tab's copy.
        for second in [handle, &retry["media"]["handle"]] {
            let view = a.call(json!({"do":"open","handle":second})).unwrap();
            a.call(json!({"do":"close","session":view["session"]})).unwrap();
            assert!(original.is_file());
        }
        if action == "discard" {
            a.call(json!({"do":"close","session":tab["session"]})).unwrap();
        }
        let offered = a.call(json!({"do":"unsaved"})).unwrap();
        assert_eq!(offered.as_array().unwrap().len(), 1, "{action}: {offered}");
        assert_eq!(offered[0]["id"], "older/two");
        let a = if action == "save" {
            let job = a.job(
                json!([{"handle":handle,"revision":r["media"]["revision"]}]),
                json!([{"op":"encode","format":"png"}]),
                json!({"pattern":"saved.{ext}"}),
            );
            let output = &job.items[0].outputs[0].handle;
            a.call(json!({"do":"saveDrafts","handles":[output],"grant":a.folder()}))
                .unwrap();
            a.b.close_cleanly();
            let a = a.reopen();
            assert_eq!(image::image_dimensions(a.path("out/saved.png")).unwrap(), (24, 16));
            a
        } else {
            a.interrupted()
        };
        let left = a.call(json!({"do":"unsaved"})).unwrap();
        assert_eq!(original.is_file(), action == "interrupt", "{action}: {left}");
        let left = left.as_array().unwrap();
        assert_eq!(left.len(), if action == "interrupt" { 2 } else { 1 });
        assert!(left.iter().any(|u| u["id"] == "older/two"));
    }
}

#[test]
fn only_captures_started_with_recovery_on_survive_an_interruption() {
    let a = app();
    let shot = a.path("picture.png");
    image::RgbImage::new(24, 16).save(&shot).unwrap();
    let first = a.b.import_capture(&shot, "png", None).unwrap();
    let mut settings = a.call(json!({"do":"settings"})).unwrap();
    settings["keepUnsaved"] = false.into();
    a.call(json!({"do":"setSettings","settings":settings})).unwrap();
    let temporary = a.b.capture_staging().join("captures");
    a.b.import_capture(&shot, "png", None).unwrap();
    assert!(temporary.is_dir());
    let a = a.interrupted();
    assert!(!temporary.exists());
    let list = a.b.take(r#"{"step":"list"}"#, &[]).unwrap();
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["take"], first["take"]);
}

/// The note of recovered work is replaced, never just thrown away.
#[test]
fn recovered_work_stays_offered_until_its_new_note_is_written() {
    let mut a = app();
    let f = a.file("report.pdf", &document(3));
    let id = a.call(json!({"do":"open","handle":f["handle"]})).unwrap()["session"].clone();
    let kept = a.path("cache/unsaved");
    a.call(json!({"do":"edit","session":id,"op":{"op":"rotate-pages","pages":"1","degrees":90}}))
        .unwrap();
    a = a.interrupted();

    // A file stands where this run would keep its notes, so none can be written.
    let run = std::fs::read_dir(a.path("cache/work"))
        .unwrap()
        .flatten()
        .find(|e| e.path().is_dir() && !kept.join(e.file_name()).exists())
        .unwrap();
    std::fs::write(kept.join(run.file_name()), b"").unwrap();
    let l = a.call(json!({"do":"unsaved"})).unwrap();
    let r = a.call(json!({"do":"recover","id":l[0]["id"]})).unwrap();
    assert_eq!(r["session"]["dirty"], true, "the work is open all the same");
    assert_eq!(a.call(json!({"do":"unsaved"})).unwrap()[0]["id"], l[0]["id"]);

    // After another crash it is still there, and this time the new note takes its place.
    a = a.interrupted();
    let l = a.call(json!({"do":"unsaved"})).unwrap();
    assert_eq!(l[0]["name"], "report.pdf");
    a.call(json!({"do":"recover","id":l[0]["id"]})).unwrap();
    assert_eq!(a.call(json!({"do":"unsaved"})).unwrap(), json!([]));
    a = a.interrupted();
    assert_eq!(a.call(json!({"do":"unsaved"})).unwrap().as_array().unwrap().len(), 1);
}

/// The page can ask for the website, but never say which one, and nothing else asks for it.
#[test]
fn only_a_direct_request_opens_the_website() {
    let a = app();
    let f = a.file("a.md", b"# Title\n\nWords");
    let id = a
        .call(json!({"do":"start","request":{"schema":1,"inputs":[f],"steps":[{"op":"markup-to-pdf","width":300,"height":300,"margin":20}]}}))
        .unwrap();
    let s = a.wait(id.as_str().unwrap());
    let h = &s.items[0].outputs[0].handle;
    a.call(json!({"do":"saveDrafts","handles":[h],"grant":a.folder()}))
        .unwrap();
    assert_eq!(*a.shell.visits.lock().unwrap(), 0);
    a.call(json!({"do":"openWebsite"})).unwrap();
    assert_eq!(*a.shell.visits.lock().unwrap(), 1);
    assert_eq!(WEBSITE, "https://golamsorwar.com/");
    let other = json!({"do":"openUrl","url":"https://example.com/"});
    assert!(serde_json::from_value::<ff_broker::Command>(other).is_err());
    let saved = std::fs::read(a.path("out/a.pdf")).unwrap();
    let text = String::from_utf8_lossy(&saved).to_lowercase();
    assert!(!text.contains("sorwar") && !text.contains("golam"));
}

/// Camera data as a phone writes it: maker, how it was held, when and where.
fn camera_data(taken: Option<&str>) -> Vec<u8> {
    fn entry(tag: u16, kind: u16, count: u32, value: u32) -> Vec<u8> {
        let v = if kind == 3 { value << 16 } else { value };
        [
            &tag.to_be_bytes()[..],
            &kind.to_be_bytes(),
            &count.to_be_bytes(),
            &v.to_be_bytes(),
        ]
        .concat()
    }
    fn directory(entries: Vec<Vec<u8>>) -> Vec<u8> {
        [&(entries.len() as u16).to_be_bytes()[..], &entries.concat(), &[0; 4]].concat()
    }
    // Header 8, main directory 2 + 4 × 12 + 4, date directory 2 + 12 + 4, place directory 2 + 2 × 12 + 4.
    let (dates, places, data) = (8 + 54, 8 + 54 + 18, 8 + 54 + 18 + 30);
    let taken_at = taken.unwrap_or("2024:05:06 07:08:09");
    let tag = if taken.is_some() { 0x9003 } else { 0x9000 };
    let mut t = b"MM\0*\0\0\0\x08".to_vec();
    t.extend(directory(vec![
        entry(0x010F, 2, 6, data + 20),
        entry(0x0112, 3, 1, 6),
        entry(0x8769, 4, 1, dates),
        entry(0x8825, 4, 1, places),
    ]));
    t.extend(directory(vec![entry(tag, 2, 20, data)]));
    t.extend(directory(vec![
        entry(0x0001, 2, 2, u32::from_be_bytes(*b"N\0\0\0")),
        entry(0x0002, 5, 3, data + 26),
    ]));
    t.extend(format!("{taken_at}\0Maker\0").bytes());
    for n in [23u32, 1, 48, 1, 0, 1] {
        t.extend(n.to_be_bytes());
    }
    t
}
fn with_camera_data(jpeg: &[u8], taken: Option<&str>) -> Vec<u8> {
    let body = [b"Exif\0\0".to_vec(), camera_data(taken)].concat();
    let mut v = vec![0xFF, 0xD8, 0xFF, 0xE1];
    v.extend((body.len() as u16 + 2).to_be_bytes());
    v.extend(body);
    v.extend(&jpeg[2..]);
    v
}
impl App {
    fn plan(&self, needs: &Value, sources: Value) -> Value {
        self.call(json!({"do":"planNeeds","needs":needs,"sources":sources}))
            .unwrap()
    }
    fn prepare(&self, inputs: Value, needs: &Value, sources: Value, pattern: &str) -> JobSnapshot {
        let p = self.plan(needs, sources);
        assert!(!p["clashes"].to_string().contains("\"blocks\":true"), "{p}");
        self.job(
            inputs,
            p["steps"].clone(),
            json!({"pattern":pattern,"combine":p["combine"],"exceptions":p["exceptions"]}),
        )
    }
    /// Results as "check state", for a result or a saved file.
    fn verdicts(&self, handle: &str, needs: &Value) -> Vec<String> {
        self.call(json!({"do":"verify","handle":handle,"needs":needs}))
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|v| format!("{} {}", v["check"].as_str().unwrap(), v["state"].as_str().unwrap()))
            .collect()
    }
}
fn installed(program: &str) -> bool {
    std::process::Command::new(program).arg("--version").output().is_ok()
}

#[test]
fn a_phone_photo_becomes_a_picture_that_meets_every_requirement() {
    let a = app();
    // Held upright: stored sideways, 1600 × 1200, shown as 1200 × 1600.
    let shot = image::RgbImage::from_fn(1600, 1200, |x, y| {
        // A head and shoulders in front of a plain wall, lying on their side.
        let (u, v) = (x as f32 / 1600.0, y as f32 / 1200.0);
        let head = ((u - 0.38) / 0.17).powi(2) + ((v - 0.5) / 0.16).powi(2) < 1.0;
        let body = u > 0.56 && (v - 0.5).abs() < 0.32;
        let n = ((x * 7) ^ (y * 13)) as u8 & 7;
        image::Rgb(match (head, body) {
            (true, _) => [214 + n, 170 + n, 140 + n],
            (_, true) => [30 + n, 40 + n, 90 + n],
            _ => [120 + n, 170 + n, 190 + n],
        })
    });
    let mut c = std::io::Cursor::new(vec![]);
    shot.write_to(&mut c, image::ImageFormat::Jpeg).unwrap();
    let jpg = with_camera_data(&c.into_inner(), Some("2024:05:06 07:08:09"));
    let mut f = a.file("IMG_0001.jpg", &jpg);
    if installed("heif-enc") {
        let heic = a.path("IMG_0001.heic");
        let ok = std::process::Command::new("heif-enc")
            .args(["-q", "80", "-o"])
            .args([&heic, &a.path("IMG_0001.jpg")])
            .output();
        assert!(ok.unwrap().status.success());
        let h = a.pick(&[heic]);
        let i = a.call(json!({"do":"inspect","handle":h["handle"]})).unwrap();
        // Builds without the decoder say so, and the rest is tried with the JPG.
        if i["error"].is_null() {
            assert_eq!(i["info"]["format"], "heic");
            f = h;
        }
    }
    let i = a.call(json!({"do":"inspect","handle":f["handle"]})).unwrap();
    assert_eq!(
        (&i["info"]["width"], &i["info"]["height"], &i["info"]["hasGps"]),
        (&json!(1200), &json!(1600), &json!(true))
    );

    let replace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../vendor/models/u2netp.onnx")
        .is_file();
    let needs = json!({"format":"jpeg","width":600,"height":600,"background":"#ffffff","replaceBackground":replace,
        "maxBytes":199_999,"minQuality":60,"colour":"srgb","ppi":300,"review":["The face is centred"]});
    let sources = json!([{"width":1200,"height":1600,"crop":[100, 200, 1000, 1000]}]);
    let s = a.prepare(json!([f]), &needs, sources, "photo.{ext}");
    assert_eq!(s.items[0].error, None);
    let o = &s.items[0].outputs[0];
    let expected = |v: Vec<String>| {
        let failed: Vec<_> = v.iter().filter(|x| x.ends_with("failed")).collect();
        assert!(failed.is_empty(), "{failed:?}");
        for c in [
            "format", "opens", "pixels", "bytes", "density", "opaque", "colour", "metadata", "quality",
        ] {
            assert!(v.contains(&format!("{c} passed")), "{c}: {v:?}");
        }
        assert!(v.contains(&"person review".into()), "{v:?}");
        assert_eq!(v.contains(&"background review".into()), replace);
    };
    expected(a.verdicts(&o.handle, &needs));
    a.call(json!({"do":"saveDrafts","handles":[o.handle],"grant":a.folder()}))
        .unwrap();
    // The same handle now stands for the saved file.
    expected(a.verdicts(&o.handle, &needs));
    let b = std::fs::read(a.path("out/photo.jpg")).unwrap();
    assert!(b.starts_with(&[0xFF, 0xD8, 0xFF]) && b.len() < 200_000);
    let px = image::load_from_memory(&b).unwrap().to_rgb8();
    assert_eq!(px.dimensions(), (600, 600));
    let has = |n: &[u8]| b.windows(n.len()).any(|w| w == n);
    assert!(!has(b"Exif") && !has(b"Maker") && !has(b"2024:05"));

    // A file changed behind our back is noticed, and every broken rule is named.
    std::fs::write(a.path("out/photo.jpg"), with_camera_data(&photo(1600, 1200), None)).unwrap();
    let v = a.verdicts(&o.handle, &needs);
    for c in ["pixels", "bytes", "metadata", "density"] {
        assert!(v.contains(&format!("{c} failed")), "{c}: {v:?}");
    }
    // A PNG with the ending of a JPG fails too.
    let mut png = std::io::Cursor::new(vec![]);
    px.write_to(&mut png, image::ImageFormat::Png).unwrap();
    std::fs::write(a.path("out/photo.jpg"), png.into_inner()).unwrap();
    assert!(a.verdicts(&o.handle, &needs).contains(&"format failed".into()));

    // A limit nobody can meet ends in an error, not in a result that looks finished.
    let hard = json!({"format":"jpeg","width":600,"height":600,"maxBytes":2000,"minQuality":80});
    let s = a.prepare(json!([f]), &hard, json!([]), "");
    assert!(matches!(
        s.items[0].error,
        Some(FfError::SizeUnreachable { max_bytes: 2000, .. })
    ));
}

#[test]
fn many_photos_keep_their_capture_date_and_only_failures_run_again() {
    let a = app();
    let plain = photo(900, 600);
    let mut paths = vec![];
    for n in 0..24 {
        let p = a.path(&format!("Holiday {n:02}.jpg"));
        let b = match n {
            5 => b"not a picture".to_vec(),
            7 => with_camera_data(&plain, None),
            _ => with_camera_data(&plain, Some(&format!("2024:05:06 07:08:{n:02}"))),
        };
        std::fs::write(&p, b).unwrap();
        paths.push(p);
    }
    let list = a.pick(&paths);
    let inputs: Vec<_> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|f| json!({"handle":f["handle"]  ,"revision":""}))
        .collect();
    let needs = json!({"format":"jpeg","longest":320,"metadata":"keep-date"});
    let p = a.plan(&needs, json!([]));
    // One file is left out, one gets steps of its own.
    let own = json!([{"input":3},{"input":4,"steps":[{"op":"resize","longest":100},{"op":"metadata","policy":"strip"},{"op":"encode","format":"png"}]}]);
    let job = a
        .start(
            json!(inputs),
            p["steps"].clone(),
            json!({"pattern":"photo-{n}.{ext}","exceptions":own}),
        )
        .unwrap();
    let s = a.wait(&job);
    assert_eq!(s.items.len(), 23);
    let failed: Vec<_> = s
        .items
        .iter()
        .filter(|i| i.error.is_some())
        .map(|i| i.name.clone())
        .collect();
    assert_eq!(failed, ["Holiday 05.jpg"]);
    let own = s.items.iter().find(|i| i.name == "Holiday 04.jpg").unwrap();
    assert_eq!(own.outputs[0].facts.width.max(own.outputs[0].facts.height), Some(100));

    std::fs::write(&paths[5], with_camera_data(&plain, Some("2024:05:06 07:08:05"))).unwrap();
    // A changed file is refused rather than quietly used, so it is chosen again.
    assert_eq!(a.call(json!({"do":"retry","job":job})).unwrap(), 1);
    let s = a.wait(&job);
    let one = |n: &str| s.items.iter().find(|i| i.name == n).unwrap();
    assert_eq!(one("Holiday 05.jpg").error, Some(FfError::InputChanged));

    let v = |n: &str| a.verdicts(&one(n).outputs[0].handle, &needs);
    let dated = v("Holiday 09.jpg");
    assert!(
        dated.iter().all(|x| x.ends_with("passed")) && dated.contains(&"date passed".into()),
        "{dated:?}"
    );
    assert!(v("Holiday 07.jpg").contains(&"date review".into()));

    let good: Vec<_> = s
        .items
        .iter()
        .flat_map(|i| &i.outputs)
        .map(|o| o.handle.clone())
        .collect();
    *a.shell.save.lock().unwrap() = Some(a.path("photos.zip"));
    let g = a.call(json!({"do":"pickSave","name":"photos.zip"})).unwrap()["grant"].clone();
    a.call(json!({"do":"zipDrafts","handles":good,"grant":g})).unwrap();
    let mut z = zip::ZipArchive::new(std::fs::File::open(a.path("photos.zip")).unwrap()).unwrap();
    assert_eq!(z.len(), 22);
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        let name = f.name().unwrap().into_owned();
        assert!(name.starts_with("photo-") && !name.contains("Holiday"));
        let mut b = vec![];
        std::io::Read::read_to_end(&mut f, &mut b).unwrap();
        assert!(!b.windows(5).any(|w| w == b"Maker"));
        let i = image::load_from_memory(&b).unwrap();
        assert!(i.width().max(i.height()) <= 320);
    }
}

#[test]
fn phone_scans_become_a_searchable_document_below_a_size() {
    let a = app();
    let text = "Invoice for Example Company\n\nপরীক্ষার জন্য লেখা বাংলা বাক্য\n\nThe total amount is due within thirty days";
    let can = a.call(json!({"do":"capabilities"})).unwrap();
    let have = |l: &str| can["ocrLanguages"].as_array().is_some_and(|v| v.iter().any(|x| x == l));
    let languages: Vec<&str> = ["eng", "ben"].into_iter().filter(|l| have(l)).collect();
    let mut files = vec![];
    for n in 1..=3 {
        let f = a.file(
            &format!("page{n}.txt"),
            format!("Sheet number {n}\n\n{text}").as_bytes(),
        );
        // A sheet photographed at a slight angle on a dark table.
        let s = a.job(json!([f]), json!([{"op":"markup-to-pdf","width":595,"height":842,"margin":50},{"op":"render-pages","pages":"all","dpi":170,"format":"png"}]), json!({}));
        let sheet = a
            .call(json!({"do":"useOutput","handle":s.items[0].outputs[0].handle}))
            .unwrap();
        let s = a.job(
            json!([{"handle":sheet["handle"],"revision":""}]),
            json!([{"op":"canvas","width":1650,"height":2250,"background":"#2b2b2b"},{"op":"rotate","degrees":2.0,"background":"#2b2b2b"},{"op":"encode","format":"jpeg","quality":88}]),
            json!({"pattern":format!("scan{n}.{{ext}}")}),
        );
        assert_eq!(s.state, JobState::Completed, "{s:?}");
        let shot = a
            .call(json!({"do":"useOutput","handle":s.items[0].outputs[0].handle}))
            .unwrap();
        files.push(json!({"handle":shot["handle"],"revision":""}));
    }
    // Chosen in the order 3, 1, 2 and put right by hand.
    let order = json!([files[0], files[1], files[2]]);
    let mut needs = json!({"kind":"pdf","paper":[595.28,841.89],"straighten":true,"languages":languages,"minDpi":130,
        "maxBytes":700_000,"minPages":3,"maxPages":3,"turn":"portrait"});
    let sources = json!([{"width":1650,"height":2250},{"width":1650,"height":2250},{"width":1650,"height":2250}]);
    let s = a.prepare(order.clone(), &needs, sources.clone(), "scans.{ext}");
    assert_eq!(s.items.len(), 1);
    assert!(s.items[0].error.is_none(), "{s:?}");
    let o = &s.items[0].outputs[0];
    let v = a.verdicts(&o.handle, &needs);
    assert!(!v.iter().any(|x| x.ends_with("failed")), "{v:?}");
    for c in ["format", "opens", "pages", "paper", "turn", "dpi", "bytes", "metadata"] {
        assert!(v.contains(&format!("{c} passed")), "{c}: {v:?}");
    }
    a.call(json!({"do":"saveDrafts","handles":[o.handle],"grant":a.folder()}))
        .unwrap();
    let b = std::fs::read(a.path("out/scans.pdf")).unwrap();
    assert!(b.len() <= 700_000);
    if languages.contains(&"eng") {
        assert!(v.contains(&"text passed".into()), "{v:?}");
        let d = ff_pdf::Pdfium::get().unwrap().open(b, None).unwrap();
        for p in 0..3 {
            let t = d.text(p).unwrap().plain();
            assert!(
                t.contains(&format!("number {}", p + 1)) && t.contains("Invoice"),
                "{p}: {t}"
            );
            let bengali = t.chars().filter(|c| ('\u{0980}'..='\u{09FF}').contains(c)).count();
            assert!(!have("ben") || bengali > 15, "{t}");
        }
    }
    // A limit that would need fewer pixels than allowed is refused; several files are the way out.
    needs["maxBytes"] = json!(25_000);
    needs["languages"] = json!([]);
    let s = a.prepare(order.clone(), &needs, sources.clone(), "");
    assert!(
        matches!(s.items[0].error, Some(FfError::SizeUnreachable { .. })),
        "{s:?}"
    );
    needs["split"] = json!(true);
    needs["minPages"] = json!(1);
    let s = a.prepare(order, &needs, sources, "part.{ext}");
    let parts = &s.items[0].outputs;
    assert!(parts.len() > 1, "{s:?}");
    for o in parts {
        let v = a.verdicts(&o.handle, &needs);
        assert!(!v.iter().any(|x| x.ends_with("failed")), "{v:?}");
    }
}

#[test]
fn names_and_collisions_are_known_before_anything_runs() {
    let a = app();
    std::fs::create_dir_all(a.path("in/out")).unwrap();
    for n in ["in/a.png", "in/b.png", "in/out/a.jpg"] {
        std::fs::write(a.path(n), photo(60, 40)).unwrap();
    }
    *a.shell.folder.lock().unwrap() = Some(a.path("in"));
    // Other endings are only taken when a screen asks for them.
    std::fs::write(a.path("in/Keep.JSON"), "{}").unwrap();
    std::fs::write(a.path("in/film.xyz"), "x").unwrap();
    let some = a
        .call(json!({"do":"pickInputFolder","recursive":true,"only":["json"]}))
        .unwrap();
    assert_eq!(
        (some.as_array().unwrap().len(), &some[0]["name"]),
        (1, &json!("Keep.JSON"))
    );
    for bad in [json!([]), json!(["*"]), json!(["enex"])] {
        assert!(a.call(json!({"do":"pickInputFolder","only":bad})).is_err());
    }
    let list = a.call(json!({"do":"pickInputFolder","recursive":true})).unwrap();
    let inputs: Vec<_> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|f| json!({"handle":f["handle"],"revision":f["revision"]}))
        .collect();
    *a.shell.folder.lock().unwrap() = Some(a.path("in/out"));
    let request = json!({"schema":1,"inputs":inputs,"pattern":"{stem}.{ext}","steps":[{"op":"encode","format":"jpeg"}],
        "destination":{"grant":a.folder()},"exceptions":[{"input":1}]});
    let f = a.call(json!({"do":"forecast","request":request})).unwrap();
    let row = |i: usize| {
        (
            f[i]["name"].as_str().unwrap(),
            f[i]["taken"] == true,
            f[i]["inside"] == true,
        )
    };
    assert_eq!(
        [row(0), row(1), row(2)],
        [("a.jpg", true, false), ("b.png", false, false), ("a.jpg", true, true)]
    );
    assert_eq!(f[2]["repeated"], true);
    // The file that is left out takes no number.
    let mut numbered = request.clone();
    numbered["pattern"] = json!("photo-{n}.{ext}");
    let f = a.call(json!({"do":"forecast","request":numbered})).unwrap();
    assert_eq!(
        [&f[0]["name"], &f[1]["name"], &f[2]["name"]],
        ["photo-1.jpg", "b.png", "photo-2.jpg"]
    );

    let s = a.job(json!([inputs[0]]), json!([{"op":"encode","format":"jpeg"}]), json!({}));
    let h = &s.items[0].outputs[0].handle;
    let taken = a.call(json!({"do":"taken","handles":[h],"grant":a.folder()})).unwrap();
    assert_eq!(taken, json!(["a.jpg"]));
}

#[test]
fn a_long_check_can_be_given_up_and_started_again() {
    let a = app();
    let s = a.job(
        json!([]),
        json!([{"op":"blank-document","width":200,"height":200,"pages":3000}]),
        json!({"destination":{"grant":a.folder()},"pattern":"many.pdf"}),
    );
    assert_eq!(s.state, JobState::Completed, "{s:?}");
    let h = a.pick(&[a.path("out/many.pdf")])["handle"].clone();
    let (b, c) = (
        a.b.clone(),
        serde_json::from_value(json!({"do":"check","handle":h})).unwrap(),
    );
    let check = std::thread::spawn(move || b.run(c).err());
    while !check.is_finished() {
        a.call(json!({"do":"cancelCheck","handle":h})).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let r = check.join().unwrap();
    assert!(matches!(r, Some(FfError::Cancelled)), "{r:?}");
    let c = a.call(json!({"do":"check","handle":h})).unwrap();
    assert_eq!(c["pages"].as_array().unwrap().len(), 3000);
}

/// Comments, reports, printing and numbers that carry on, each through the whole application.
#[test]
fn pages_comments_and_printing_through_the_whole_application() {
    let a = app();
    let f = a.file("in.pdf", &document(4));
    let g = a.folder();
    let run = |inputs: Value, extras: Value, steps: Value| {
        let s = a.job(
            inputs,
            steps.clone(),
            json!({"extras":extras,"destination":{"grant":g},"pattern":"{stem}-{part}-{n}.{ext}"}),
        );
        assert_eq!(s.state, JobState::Completed, "{steps}: {:?}", s.items[0].error);
        s
    };
    let used = |s: &JobSnapshot| {
        a.call(json!({"do":"useOutput","handle":s.items[0].outputs[0].handle}))
            .unwrap()["handle"]
            .clone()
    };
    let note = json!({"op":"annotate","page":0,"kind":"note","areas":[{"x":50,"y":50,"w":20,"h":20}],"colour":"#ffee00","contents":"Look here","author":"Ada"});
    let s = run(
        json!([f]),
        json!([]),
        json!([note, {"op":"reply-annotation","page":0,"index":0,"contents":"Done","author":"Ben"}, {"op":"set-annotation-status","page":0,"index":0,"status":"accepted","author":"Ben"}]),
    );
    let noted = json!({"handle": used(&s), "revision": ""});
    for format in ["csv", "markdown", "pdf", "xfdf"] {
        let s = run(
            json!([noted]),
            json!([]),
            json!([{"op":"export-comments","format":format}]),
        );
        let b = std::fs::read(a.path("out").join(&s.items[0].outputs[0].name)).unwrap();
        if format != "pdf" {
            let t = String::from_utf8(b).unwrap();
            assert!(
                t.contains("Look here") && t.contains("Done") && t.contains("Ben"),
                "{t}"
            );
            assert!(
                t.to_lowercase().contains("accepted") && !t.to_lowercase().contains("quirehut"),
                "{t}"
            );
        }
        if format == "xfdf" {
            let x = json!({"handle": used(&s), "revision": ""});
            let s = run(json!([f]), json!([x]), json!([{"op":"import-comments","input":1}]));
            let h = a.call(json!({"do":"open","handle":used(&s)}));
            let id = h.unwrap()["session"].as_str().unwrap().to_owned();
            let d = a.call(json!({"do":"details","session":id,"what":"comments"})).unwrap();
            assert_eq!(d["comments"][0]["status"], "accepted");
            assert_eq!(d["comments"][1]["contents"], "Done");
        }
    }
    let other = a.file("other.pdf", &document(5));
    for format in ["pdf", "csv"] {
        run(
            json!([f]),
            json!([other]),
            json!([{"op":"compare-report","input":1,"format":format}]),
        );
    }
    let pic = a.file("pic.png", &photo(80, 40));
    for step in [
        json!({"op":"stamp-image","input":1,"position":"centre","width":0.4,"margin":20,"opacity":0.3}),
        json!({"op":"flip-pages","pages":"1","axis":"horizontal"}),
        json!({"op":"scale-pages","pages":"all","percent":50}),
        json!({"op":"add-margins","pages":"all","left":36,"top":0,"right":0,"bottom":0,"alternate":true}),
        json!({"op":"set-page-box","pages":"all","kind":"trim","left":5,"top":5,"right":5,"bottom":5}),
        json!({"op":"reset-page-boxes","pages":"all"}),
        json!({"op":"set-destination","name":"start","page":0}),
        json!({"op":"add-tags"}),
        json!({"op":"access-report"}),
        json!({"op":"print-sheets","setup":{"columns":2}}),
    ] {
        run(json!([f]), json!([pic]), json!([step]));
    }
    let s = run(json!([f]), json!([]), json!([{"op":"repair-pdf","report":true}]));
    assert_eq!(s.items[0].outputs.len(), 2);

    // Four pages, then five: the second file begins with 5.
    let s = run(
        json!([f, other]),
        json!([]),
        json!([{"op":"stamp","text":"No. {page}","position":"bottom","size":10,"margin":24,"colour":"#333333","start":1,"across":true}]),
    );
    let read = |n: usize, page: usize| {
        let b = std::fs::read(a.path("out").join(&s.items[n].outputs[0].name)).unwrap();
        let v = ff_pdf::Pdfium::get().unwrap().open(b, None).unwrap();
        v.text(page).unwrap().plain()
    };
    assert!(read(0, 3).contains("No. 4") && read(1, 0).contains("No. 5") && read(1, 4).contains("No. 9"));

    let plan = a
        .call(json!({"do":"splitPlan","handle":f["handle"],"rule":{"by":"every","pages":3}}))
        .unwrap();
    assert_eq!(plan.as_array().unwrap().len(), 2, "{plan}");
}

#[test]
fn cancelling_a_comparison_before_its_rows_arrive_leaves_other_tabs_alone() {
    let a = app();
    let table = json!({"sourceName":"Rows","sourceKind":"clipboard","availableSheets":[],
        "encoding":"utf-8","dateConvention":"ymd","headers":["id"],"columns":[],
        "rows":[{"sourceRow":2,"cells":["A1"]}],"warnings":[]});
    let compare = |id: &str| {
        a.call(json!({"do":"runTool","kind":"data.reconcile","handles":[],
            "params":{"comparison":id,"leftTable":table,"rightTable":table,
            "options":{"version":1,"trim":false,"ignoreCase":false,"normalizePhone":false,
            "requireMatchingCurrency":false,"mappings":[{"left":"id","right":"id","isKey":true,
                "isAmount":false,"isDate":false,"isCurrency":false,"isPhone":false}]}}}))
    };
    a.call(json!({"do":"runTool","kind":"data.closeComparison","handles":[],"params":{"comparison":"first"}}))
        .unwrap();
    assert_eq!(compare("second").unwrap()["summary"]["leftTotalRows"], 1);
    assert!(matches!(compare("first"), Err(FfError::Cancelled)));
}

#[test]
fn a_long_comparison_does_not_hold_up_other_clicks() {
    let a = app();
    let table = |changed: usize| {
        let rows: String = (0..30_000)
            .map(|i| {
                format!(
                    "K{i:06},{},row {i} of the list\n",
                    if i % 97 == 0 { i + changed } else { i }
                )
            })
            .collect();
        format!("id,amount,note\n{rows}")
    };
    let l = a.file("left.csv", table(0).as_bytes())["handle"].clone();
    let r = a.file("right.csv", table(1).as_bytes())["handle"].clone();
    let pic = a.file("photo.jpg", &photo(400, 300))["handle"].clone();
    let map = |c: &str| {
        json!({"left":c,"right":c,"isKey":c == "id","isAmount":false,"isDate":false,
            "isCurrency":false,"isPhone":false})
    };
    let options = json!({"version":1,"trim":false,"ignoreCase":false,"normalizePhone":false,
        "requireMatchingCurrency":false,"mappings":[map("id"), map("amount"), map("note")]});
    let ask = json!({"do":"runTool","kind":"data.reconcile","handles":[l, r],"params":{"options":options}});
    let b = a.b.clone();
    let long = std::thread::spawn(move || {
        let began = Instant::now();
        b.run(serde_json::from_value(ask).unwrap()).map(|_| began.elapsed())
    });
    std::thread::sleep(Duration::from_millis(500));
    let asked = Instant::now();
    a.call(json!({"do":"capabilities"})).unwrap();
    a.raw(json!({"do":"thumb","handle":pic,"max":64}));
    let waited = asked.elapsed();
    let took = long.join().unwrap().unwrap();
    // Waiting behind the comparison would take almost as long as the comparison itself.
    assert!(waited * 2 < took, "waited {waited:?} beside a comparison of {took:?}");
}

/// Review decisions on a comparison outlive a run that ended without closing, and are kept no
/// longer than they are unsaved.
#[test]
fn review_decisions_survive_a_crash() {
    let mut a = app();
    let kept = a.path("cache/unsaved");
    let parts = |a: &App| {
        let mut n: Vec<String> = std::fs::read_dir(a.path("cache/unsaved"))
            .into_iter()
            .flatten()
            .flatten()
            .flat_map(|run| std::fs::read_dir(run.path()).into_iter().flatten().flatten())
            .map(|e| e.file_name().into_string().unwrap())
            .collect();
        n.sort();
        n
    };
    let left = a.file("left.csv", b"id,amount\nA1,10\n")["handle"].clone();
    let table = |name: &str| {
        json!({"sourceName":name,"sourceKind":"clipboard","sheetName":null,"availableSheets":[],
            "delimiter":null,"encoding":"utf-8","dateConvention":"ymd","headers":["id","amount"],
            "columns":[],"rows":[{"sourceRow":2,"cells":["A1","11"]}],"warnings":[]})
    };
    let import = json!({"sheet":null,"delimiter":",","encoding":null,"headerRow":null,"hasHeader":true,
        "recordPath":null,"dateConvention":null});
    let options = json!({"version":1,"mappings":[{"left":"id","right":"id","isKey":true,"isAmount":false,
        "isDate":false,"isCurrency":false,"isPhone":false}],"trim":true,"ignoreCase":false,"normalizePhone":false,
        "defaultCountryCode":null,"dateWindowDays":null,"amountTolerance":null,"defaultCurrency":null,
        "requireMatchingCurrency":false});
    let from = |origins: Value| {
        json!({"left":{"handle":left,"import":import,"table":null},
            "right":{"handle":null,"import":import,"table":table("Pasted cells")},
            "options":options,"check":"7:abc","origins":origins})
    };
    let decided = |n: usize| {
        (1..=n)
            .map(|i| json!({"entryId":format!("entry-{i:06}"),"action":"accept-left","note":"seen"}))
            .collect::<Vec<_>>()
    };
    let keep = |a: &App, decisions: Vec<Value>, from: Option<Value>| {
        let mut ask = json!({"do":"keepReview","review":"r1","decisions":decisions});
        if let Some(from) = from {
            ask["from"] = from;
        }
        a.call(ask).unwrap()
    };

    assert_eq!(keep(&a, decided(1), None), false, "what was compared comes first");
    assert_eq!(keep(&a, decided(1), Some(from(json!([])))), true);
    // A later decision only replaces the notes, and the table is not written again.
    let first = parts(&a);
    assert_eq!(keep(&a, decided(2), None), true);
    assert_eq!(parts(&a), first);
    assert_eq!(first.len(), 2, "the notes and the pasted table: {first:?}");
    // Another comparison takes the place of the table that was kept.
    keep(&a, decided(2), Some(from(json!([]))));
    let second = parts(&a);
    assert!(second.len() == 2 && second != first, "{second:?}");
    // A file that changed after it was compared can't stand for its rows, so they are asked for.
    let other = a.file("other.csv", b"id,amount\nB1,1\n")["handle"].clone();
    std::fs::write(a.path("other.csv"), b"id,amount\nB1,2000\n").unwrap();
    let mut changed = from(json!([]));
    changed["right"] = json!({"handle":other,"import":import,"table":null});
    let ask = |from: &Value| json!({"do":"keepReview","review":"r2","decisions":decided(1),"from":from});
    assert_eq!(a.call(ask(&changed)).unwrap(), false);
    changed["right"]["table"] = table("other.csv");
    assert_eq!(a.call(ask(&changed)).unwrap(), true);
    assert_eq!(parts(&a).len(), 4, "its rows are kept instead: {:?}", parts(&a));
    a.call(json!({"do":"keepReview","review":"r2","decisions":[]})).unwrap();
    assert_eq!(parts(&a), second);
    assert_eq!(
        a.call(json!({"do":"unsaved"})).unwrap(),
        json!([]),
        "this run is still at work"
    );

    a = a.interrupted();
    let l = a.call(json!({"do":"unsaved"})).unwrap();
    assert_eq!(
        (l[0]["name"].as_str(), l[0]["changes"].as_u64()),
        (Some("Comparison of left.csv and Pasted cells"), Some(2))
    );
    let r = a.call(json!({"do":"recover","id":l[0]["id"]})).unwrap()["review"].clone();
    assert_eq!(r["decisions"], json!(decided(2)));
    assert_eq!(r["options"], options);
    assert_eq!(r["check"], "7:abc");
    assert_eq!(r["right"]["table"]["rows"][0]["cells"], json!(["A1", "11"]));
    assert_eq!(r["left"]["options"]["delimiter"], ",");
    // The file is read again from the handle that came back.
    let read = a
        .call(json!({"do":"runTool","kind":"data.import","handles":[r["left"]["file"]["handle"]],"params":{}}))
        .unwrap();
    assert_eq!(read["rows"][0]["cells"], json!(["A1", "10"]));
    // Opening them again does not throw the notes away; the page does once it has made its own.
    assert_eq!(a.call(json!({"do":"unsaved"})).unwrap()[0]["id"], l[0]["id"]);

    std::fs::write(a.path("left.csv"), b"id,amount\nA1,12\n").unwrap();
    assert_eq!(
        a.call(json!({"do":"recover","id":l[0]["id"]})),
        Err(FfError::invalid(
            "a compared file has changed since these decisions were made"
        ))
    );
    a.call(json!({"do":"forgetUnsaved","id":l[0]["id"]})).unwrap();
    assert!(!kept.exists(), "{:?}", parts(&a));

    // Undoing a saved decision returns to zero decisions, but the review is still unsaved.
    let mut reversed = from(json!([]));
    reversed["left"]["handle"] = a.file("again.csv", b"id,amount\nA1,10\n")["handle"].clone();
    assert_eq!(keep(&a, vec![], Some(reversed)), true);
    a = a.interrupted();
    let list = a.call(json!({"do":"unsaved"})).unwrap();
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["changes"], 0);
    assert_eq!(
        list[0]["name"],
        "Comparison of again.csv and Pasted cells (no decisions)"
    );
    let recovered = a.call(json!({"do":"recover","id":list[0]["id"]})).unwrap();
    assert_eq!(recovered["review"]["decisions"], json!([]));
    assert_eq!(recovered["review"]["check"], "7:abc");
    assert_eq!(
        recovered["review"]["right"]["table"]["rows"][0]["cells"],
        json!(["A1", "11"])
    );
    a.call(json!({"do":"forgetUnsaved","id":list[0]["id"]})).unwrap();
    assert!(!kept.exists());

    // A single table can have applied steps followed by edits that are still queued.
    let sort = json!({"op":"sort","column":"id","numeric":false,"descending":true});
    let transforms = json!({
        "left":{"steps":[],"applied":[],"saved":true},
        "right":{"steps":[sort,{"op":"remove-duplicates","columns":["id"],"keepLast":false}],
                 "applied":[sort],"saved":false}
    });
    let mut recipe = from(json!([]));
    recipe["left"]["handle"] = Value::Null;
    recipe["transforms"] = transforms.clone();
    recipe["check"] = json!("");
    assert_eq!(keep(&a, vec![], Some(recipe.clone())), true);
    // Both temporary tables are already on disk when an unnamed draft is refused.
    let previous = parts(&a);
    recipe["left"]["table"] = table("");
    recipe["right"]["table"] = table("");
    assert!(a
        .call(json!({"do":"keepReview","review":"r1","decisions":[],"from":recipe}))
        .is_err());
    assert_eq!(parts(&a), previous);
    a = a.interrupted();
    let list = a.call(json!({"do":"unsaved"})).unwrap();
    assert_eq!(list[0]["changes"], 2);
    assert_eq!(list[0]["name"], "Table steps for Pasted cells");
    let r = a.call(json!({"do":"recover","id":list[0]["id"]})).unwrap();
    assert_eq!(r["review"]["transforms"], transforms);
    assert_eq!(r["review"]["left"], json!({"empty":true}));
    assert_eq!(r["review"]["right"]["table"]["rows"][0]["cells"], json!(["A1", "11"]));
    a.call(json!({"do":"forgetUnsaved","id":list[0]["id"]})).unwrap();
    assert!(!kept.exists());
}

#[test]
fn review_decisions_are_not_written_down_when_they_may_not_be() {
    let a = app();
    let kept = a.path("cache/unsaved");
    let import = json!({"sheet":null,"delimiter":null,"encoding":null,"headerRow":null,"hasHeader":true,
        "recordPath":null,"dateConvention":null});
    let left = a.file("left.csv", b"id\nA1\n")["handle"].clone();
    let side = json!({"handle":left,"import":import,"table":null});
    let decisions = json!([{"entryId":"entry-000001","action":"ignore","note":""}]);
    let ask = |origins: Value| {
        json!({"do":"keepReview","review":"r1","decisions":decisions,
            "from":{"left":side,"right":side,"options":{},"check":"","origins":origins}})
    };
    a.call(ask(json!([]))).unwrap();
    assert!(kept.exists());
    // Saved, or undone to nothing.
    a.call(json!({"do":"keepReview","review":"r1","decisions":[]})).unwrap();
    assert!(!kept.exists());

    // Cells that came out of a protected document.
    let plain = a.file("plain.pdf", &document(1));
    let s = a.job(
        json!([plain]),
        json!([{"op":"protect","user":"open sesame","owner":""}]),
        json!({"destination":{"grant":a.folder()},"pattern":"locked.pdf"}),
    );
    assert_eq!(s.state, JobState::Completed, "{s:?}");
    let locked = a.pick(&[a.path("out/locked.pdf")])["handle"].clone();
    let r = a
        .call(json!({"do":"inspect","handle":locked,"password":"open sesame"}))
        .unwrap();
    assert!(r["error"].is_null(), "{r}");
    assert_eq!(a.call(ask(json!([locked]))).unwrap(), true);
    assert!(!kept.exists());

    let mut recipe = ask(json!([locked]));
    recipe["from"]["transforms"] = json!({
        "left":{"steps":[{"op":"append"}],"applied":[],"saved":false},
        "right":{"steps":[],"applied":[],"saved":true}
    });
    assert!(a.call(recipe.clone()).is_err());
    recipe["from"]["origins"] = json!(["no-longer-open"]);
    assert!(a.call(recipe.clone()).is_err());
    assert!(!kept.exists());
    recipe["from"]["origins"] = json!([]);

    // The setting is off: what was kept goes, and nothing new is written.
    a.call(ask(json!([]))).unwrap();
    let mut settings = a.call(json!({"do":"settings"})).unwrap();
    settings["keepUnsaved"] = false.into();
    a.call(json!({"do":"setSettings","settings":settings})).unwrap();
    assert!(!kept.exists());
    a.call(ask(json!([]))).unwrap();
    assert_eq!(a.call(recipe).unwrap(), true);
    assert!(!kept.exists());
    assert!(a
        .call(json!({"do":"keepReview","review":"../x","decisions":decisions}))
        .is_err());
}

#[test]
fn updates_are_not_looked_for_until_asked_and_the_choice_survives_a_restart() {
    let mut a = app();
    let mut settings = a.call(json!({"do":"settings"})).unwrap();
    assert_eq!(
        (&settings["checkUpdates"], &settings["downloadUpdates"]),
        (&json!(false), &json!(false))
    );
    settings["checkUpdates"] = true.into();
    a.call(json!({"do":"setSettings","settings":settings})).unwrap();
    a.b.close();
    a = a.reopen();
    let after = a.call(json!({"do":"settings"})).unwrap();
    assert_eq!(
        (&after["checkUpdates"], &after["downloadUpdates"]),
        (&json!(true), &json!(false))
    );
}

#[test]
fn system_care_reviews_only_the_selected_scope_and_cannot_reuse_a_save_grant() {
    let a = app();
    let folder = a.path("out");
    let file = folder.join("item.txt");
    std::fs::write(&file, b"local").unwrap();
    let sub = folder.join("sub");
    std::fs::create_dir(&sub).unwrap();
    std::fs::write(sub.join("private.txt"), b"extra").unwrap();
    let regular = a.call(json!({"do":"pickFolder"})).unwrap();
    let picked = a.call(json!({"do":"pickCareFolder"})).unwrap();
    let review = |grant: &Value, recursive: bool| {
        a.call(json!({"do":"systemCare", "id":"a", "grant":grant, "recursive":recursive}))
    };
    assert!(review(&regular["grant"], true).is_err());
    let grant = &picked["grant"];
    let result = review(grant, false).unwrap();
    assert_eq!(result["folder"]["logical"], 5);
    assert_eq!(result["folder"]["directories"], 1);
    assert!(result["mailAutoStart"].is_number());
    assert!(result.get("freeMemoryMiB").is_some());
    let full = review(grant, true).unwrap();
    assert_eq!(full["folder"]["logical"], 10);
    assert!(!full.to_string().contains("private.txt"));
    assert!(!full.to_string().contains(&folder.to_string_lossy()[..]));
    let moved = a.path("away");
    std::fs::rename(&folder, &moved).unwrap();
    let partial = review(grant, true).unwrap();
    assert!(partial["folder"].is_null());
    assert_eq!(partial["platform"], result["platform"]);
    assert_eq!(partial["mailAutoStart"], result["mailAutoStart"]);
    std::fs::rename(&moved, &folder).unwrap();
    a.call(json!({"do":"forgetCareFolder","grant":grant})).unwrap();
    assert!(review(grant, true).is_err());
    assert_eq!(std::fs::read(file).unwrap(), b"local");
    assert!(review(&Value::Null, false).unwrap()["folder"].is_null());
}

#[test]
fn a_review_leaves_an_unavailable_mailbox_closed_and_keeps_other_readings() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("config/mail");
    let other = ff_mail::Store::open(&root).unwrap();
    let b = start(Arc::new(Fake::default()), dir.path());
    let Reply::Json(review) = b
        .run(Command::SystemCare {
            id: "local".into(),
            grant: None,
            recursive: false,
        })
        .unwrap()
    else {
        panic!()
    };
    assert!(review["mailAutoStart"].is_null());
    assert!(review["unsavedCount"].is_number());
    b.close();
    drop(other);
}

fn system_care_preview(a: &App) -> (Value, Value) {
    let (one, two) = (a.path("keep.txt"), a.path("extra.txt"));
    std::fs::write(&one, b"synthetic duplicate").unwrap();
    std::fs::write(&two, b"synthetic duplicate").unwrap();
    *a.shell.files.lock().unwrap() = vec![one, two.clone()];
    let p = a.call(json!({"do":"careCopies","id":"compare"})).unwrap();
    assert_eq!(p["items"].as_array().unwrap().len(), 1, "{p}");
    assert!(p["items"][0]["keeper"].as_str().unwrap().ends_with("keep.txt"));
    assert!(p["items"][0]["name"].as_str().unwrap().ends_with("extra.txt"));
    assert!(!p.to_string().contains(a.dir.path().to_str().unwrap()));
    assert_eq!(std::fs::read(two).unwrap(), b"synthetic duplicate");
    let apply = json!({"do":"careApply","plan":p["plan"],"items":[p["items"][0]["id"]]});
    (p, apply)
}

#[test]
fn system_care_recovery_survives_restart_and_never_replaces_a_new_file() {
    let a = app_in(tempfile::Builder::new().prefix("sample-").tempdir().unwrap());
    let (preview, apply) = system_care_preview(&a);
    let r = a.call(apply.clone()).unwrap();
    assert_eq!(r["outcomes"][0]["status"], "moved", "{r}");
    assert!(a.call(apply).is_err());
    assert_eq!(std::fs::read(a.path("keep.txt")).unwrap(), b"synthetic duplicate");
    assert!(!a.path("extra.txt").exists());
    let a = a.reopen();
    let list = a.call(json!({"do":"careRecovery"})).unwrap();
    assert_eq!(list["batches"][0]["batch"], r["batch"]);
    assert_eq!(list["batches"][0]["cache"], false);
    assert!(a
        .call(json!({"do":"careDiscardCache","batch":r["batch"],"items":[preview["items"][0]["id"]],"confirmation":"DELETE"}))
        .is_err());
    assert!(a
        .call(json!({"do":"careRestore","batch":r["batch"],"items":["not-reviewed"]}))
        .is_err());
    let undo = json!({"do":"careRestore","batch":r["batch"],"items":[preview["items"][0]["id"]]});
    std::fs::write(a.path("extra.txt"), b"new").unwrap();
    assert_eq!(a.call(undo.clone()).unwrap()["outcomes"][0]["status"], "conflict");
    assert_eq!(std::fs::read(a.path("extra.txt")).unwrap(), b"new");
    std::fs::rename(a.path("extra.txt"), a.path("new.txt")).unwrap();
    assert_eq!(a.call(undo.clone()).unwrap()["outcomes"][0]["status"], "restored");
    assert_eq!(std::fs::read(a.path("extra.txt")).unwrap(), b"synthetic duplicate");
    assert!(a.call(undo).is_err());
    assert_eq!(a.call(json!({"do":"careRecovery"})).unwrap()["batches"], json!([]));
}

#[test]
fn system_care_rechecks_both_files_and_rejects_replayed_or_forged_selections() {
    let a = app_in(tempfile::Builder::new().prefix("sample-").tempdir().unwrap());
    for name in ["extra.txt", "keep.txt"] {
        let (_, apply) = system_care_preview(&a);
        std::fs::write(a.path(name), b"edited").unwrap();
        assert_eq!(a.call(apply).unwrap()["outcomes"][0]["status"], "skipped");
        assert_eq!(std::fs::read(a.path(name)).unwrap(), b"edited");
        assert!(a.path("extra.txt").exists());
    }
    let (p, apply) = system_care_preview(&a);
    assert!(a
        .call(json!({"do":"careApply","plan":p["plan"],"items":["not-selected"]}))
        .is_err());
    assert!(a.call(apply).is_err());
    let (p, apply) = system_care_preview(&a);
    a.call(json!({"do":"careDismiss","plan":p["plan"]})).unwrap();
    assert!(a.call(apply).is_err());
    let (_, apply) = system_care_preview(&a);
    std::fs::hard_link(a.path("extra.txt"), a.path("alias.txt")).unwrap();
    assert_eq!(a.call(apply).unwrap()["outcomes"][0]["status"], "skipped");
    assert!(a.path("extra.txt").exists());
    assert!(a.call(json!({"do":"careRestore","batch":"..","items":[]})).is_err());
    let v = a.call(json!({"do":"careVitals"})).unwrap();
    assert!(v["cores"].as_u64().unwrap() > 0);
    assert!(v.get("folder").is_none());
}

#[cfg(unix)]
#[test]
fn system_care_refuses_a_redirected_parent_and_a_replaced_selection() {
    let a = app_in(tempfile::Builder::new().prefix("sample-").tempdir().unwrap());
    let (_, apply) = system_care_preview(&a);
    std::fs::rename(a.path("extra.txt"), a.path("actual.txt")).unwrap();
    std::os::unix::fs::symlink(a.path("actual.txt"), a.path("extra.txt")).unwrap();
    assert_eq!(a.call(apply).unwrap()["outcomes"][0]["status"], "skipped");
    std::os::unix::fs::symlink(a.dir.path(), a.path("alias")).unwrap();
    *a.shell.files.lock().unwrap() = vec![a.path("keep.txt"), a.path("alias/actual.txt")];
    let p = a.call(json!({"do":"careCopies","id":"linked"})).unwrap();
    assert_eq!(p["items"], json!([]));
    assert_eq!(std::fs::read(a.path("actual.txt")).unwrap(), b"synthetic duplicate");
}

#[test]
fn system_care_applies_only_the_previewed_cache_and_can_restore_before_discard() {
    // Use a separate process so this fixture never redirects another test's home folder.
    const FIXTURE: &str = "QH_SYNTHETIC_CACHE_HOME";
    let Some(path) = std::env::var_os(FIXTURE) else {
        let home = tempfile::Builder::new().prefix("sample-").tempdir().unwrap();
        let root = home.path().canonicalize().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "system_care_applies_only_the_previewed_cache_and_can_restore_before_discard",
            ])
            .env("HOME", &root)
            .env("USERPROFILE", &root)
            .env(FIXTURE, &root)
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let home = PathBuf::from(path);
    assert_eq!(std::env::home_dir().as_deref(), Some(home.as_path()));
    assert_eq!(
        home.parent(),
        Some(std::env::temp_dir().canonicalize().unwrap().as_path())
    );
    assert!(std::fs::read_dir(&home).unwrap().next().is_none());
    let dir = home
        .join(if cfg!(windows) {
            "AppData/Local/npm-cache"
        } else {
            ".npm"
        })
        .join("_cacache/content-v2/sha512/aa/bb");
    std::fs::create_dir_all(&dir).unwrap();
    let original = dir.join("a".repeat(124));
    let recent = dir.join("b".repeat(124));
    std::fs::write(&recent, b"still in use").unwrap();
    let mut f = std::fs::File::create_new(&original).unwrap();
    std::io::Write::write_all(&mut f, b"old cache").unwrap();
    f.set_modified(std::time::SystemTime::now() - Duration::from_secs(31 * 86400))
        .unwrap();
    drop(f);
    let a = app();
    // Node can work for npm or for anything else. Only the person knows, and only for now.
    pretend_programs(&["node"]);
    let p = a
        .call(json!({"do":"careCaches","id":"synthetic","browser":false}))
        .unwrap();
    assert_eq!(p["items"][0]["open"], serde_json::json!(["Node"]));
    let apply = json!({"do":"careApply","plan":p["plan"],"items":[p["items"][0]["id"]]});
    let answer = json!({"do":"careNothingInstalling","programs":["Node"]});
    let asked = || {
        let result = a.call(apply.clone()).unwrap();
        assert_eq!(result["batch"], "");
        assert_eq!(result["outcomes"][0]["status"], "ask");
        assert_eq!(std::fs::read(&original).unwrap(), b"old cache");
    };
    asked();
    a.call(answer.clone()).unwrap();
    pretend_programs(&["node", "node"]);
    asked();
    a.call(answer).unwrap();
    let moved = a.call(apply.clone()).unwrap();
    assert_eq!(moved["outcomes"][0]["status"], "moved");
    // Going back needs no answer.
    pretend_programs(&["npm"]);
    let back = json!({"do":"careRestore","batch":moved["batch"],"items":apply["items"]});
    assert_eq!(a.call(back).unwrap()["outcomes"][0]["status"], "restored");
    pretend_programs(&[]);
    let hold = || {
        let p = a
            .call(json!({"do":"careCaches","id":"synthetic","browser":false}))
            .unwrap();
        assert_eq!(p["items"].as_array().unwrap().len(), 1, "{p}");
        assert_eq!(std::fs::read(&original).unwrap(), b"old cache");
        let ids = json!([p["items"][0]["id"]]);
        let result = a.call(json!({"do":"careApply","plan":p["plan"],"items":ids})).unwrap();
        assert_eq!(result["outcomes"][0]["status"], "moved");
        assert!(!original.exists());
        (result["batch"].clone(), ids)
    };
    let (batch, items) = hold();
    let restored = a.call(json!({"do":"careRestore","batch":batch,"items":items})).unwrap();
    assert_eq!(restored["outcomes"][0]["status"], "restored");
    let (batch, items) = hold();
    assert!(a
        .call(json!({"do":"careDiscardCache","batch":batch,"items":items,"confirmation":"delete"}))
        .is_err());
    assert!(a
        .call(json!({"do":"careDiscardCache","batch":batch,"items":["wrong"],"confirmation":"DELETE"}))
        .is_err());
    assert_eq!(
        a.call(json!({"do":"careRecovery"})).unwrap()["batches"][0]["items"][0]["id"],
        items[0]
    );
    let discarded = a
        .call(json!({"do":"careDiscardCache","batch":batch,"items":items,"confirmation":"DELETE"}))
        .unwrap();
    assert_eq!(discarded["outcomes"][0]["status"], "discarded");
    assert_eq!(a.call(json!({"do":"careRecovery"})).unwrap()["batches"], json!([]));
    assert!(!original.exists());
    assert_eq!(std::fs::read(&recent).unwrap(), b"still in use");
}

#[test]
fn a_first_quick_reading_never_replaces_the_complete_saved_map() {
    // Use a separate process so that only a made-up home folder is read.
    const FIXTURE: &str = "QH_SYNTHETIC_MAP_HOME";
    if std::env::var_os(FIXTURE).is_none() {
        let home = tempfile::Builder::new().prefix("sample-").tempdir().unwrap();
        let root = home.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("Documents")).unwrap();
        std::fs::write(root.join("Documents/a.txt"), b"made up").unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "a_first_quick_reading_never_replaces_the_complete_saved_map"])
            .env("HOME", &root)
            .env("USERPROFILE", &root)
            .env(FIXTURE, "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let a = app();
    let mut settings = a.call(json!({"do":"settings"})).unwrap();
    settings["careFolderChoice"] = json!(true);
    settings["careSaveMap"] = json!(true);
    a.call(json!({"do":"setSettings","settings":settings})).unwrap();
    let saved = a.dir.path().join("config/care-space-cache.json");
    let quick = a.call(json!({"do":"careSpace","id":"quick","personal":true})).unwrap();
    assert_eq!(quick["space"]["continuing"], true);
    assert!(!saved.exists(), "a quick reading stops early and is not kept");
}

#[test]
fn computer_care_cannot_measure_or_open_private_places_without_a_folder_choice() {
    let a = app();
    for protected in [true, false] {
        let reading = a.call(json!({"do":"careAccess","protected":protected})).unwrap();
        assert!(reading.as_array().unwrap().iter().all(|v| v["status"] == "unknown"));
    }
    for req in [
        json!({"do":"careSpace", "id":"a", "personal":true}),
        json!({"do":"careSpaceDeep", "id":"b", "personal":false, "libraries":true}),
        json!({"do":"careHiddenFolder","kind":"backups"}),
        json!({"do":"careSelectedFiles","tokens":["example"]}),
        json!({"do":"careAccessSettings"}),
        #[cfg(target_os = "macos")]
        json!({"do":"careTrash","id":"trash"}),
    ] {
        assert!(a.call(req).is_err());
    }
}

#[test]
fn system_care_management_never_accepts_a_program_or_destination() {
    assert!(serde_json::from_value::<Command>(json!({"do":"careStorageSettings"})).is_ok());
    for field in ["url", "path", "command", "uninstall"] {
        let mut storage = json!({"do":"careStorageSettings"});
        storage[field] = json!("example");
        assert!(serde_json::from_value::<Command>(storage).is_err());
        let mut request = json!({"do":"careManage","startup":true});
        request[field] = json!("example");
        assert!(serde_json::from_value::<Command>(request).is_err());
    }
    for startup in [true, false] {
        assert!(serde_json::from_value::<Command>(json!({"do":"careManage","startup":startup})).is_ok());
    }
}

#[test]
fn system_care_monitoring_requires_consent_and_keeps_only_the_settings_after_restart() {
    let a = app();
    let initial = a.call(json!({"do":"careMonitor"})).unwrap();
    assert_eq!(initial["running"], false);
    assert_eq!(initial["history"], json!([]));
    let mut settings = initial["settings"].clone();
    settings["enabled"] = json!(true);
    settings["intervalMinutes"] = json!(2);
    assert!(a.call(json!({"do":"careSetMonitor","settings":settings})).is_err());
    settings["intervalMinutes"] = json!(1);
    let status = a.call(json!({"do":"careSetMonitor","settings":settings})).unwrap();
    assert_eq!(status["running"], true);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let event = a
            .events
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        if let Event::CareMonitor(s) = event {
            if !s.history.is_empty() {
                assert_eq!(s.history.len(), 1);
                assert_eq!(s.history[0].reason, "checked");
                break;
            }
        }
    }
    let file = a.path("config/system-care-monitor.json");
    let stored: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    assert_eq!(stored, settings);
    let a = a.reopen();
    assert_eq!(a.b.care_monitor().settings.interval_minutes, 1);
    assert!(a.b.care_monitor().running);
    settings["enabled"] = json!(false);
    let stopped = a.call(json!({"do":"careSetMonitor","settings":settings})).unwrap();
    assert_eq!(stopped["running"], false);
    assert_eq!(stopped["history"], json!([]));
    assert!(!a.reopen().b.care_monitor().running);
}

#[test]
fn turning_background_checks_off_deletes_what_the_weekly_check_saved() {
    let a = app();
    let file = a.path("config/system-care-checks.json");
    let saved = br#"{"lastWeeklyAt":1000,"lastMessageAt":1000,"lowTold":false,"space":[]}"#;
    let mut settings = a.call(json!({"do":"careMonitor"})).unwrap()["settings"].clone();
    settings["weekly"] = json!(true);
    settings["enabled"] = json!(true);
    std::fs::write(&file, saved).unwrap();
    a.call(json!({"do":"careSetMonitor","settings":settings})).unwrap();
    assert!(file.exists());
    settings["enabled"] = json!(false);
    let off = a.call(json!({"do":"careSetMonitor","settings":settings})).unwrap();
    assert!(!file.exists());
    assert!(off.get("lastWeeklyAt").is_none() && off.get("forecast").is_none());
    let before = a.b.care_monitor().revision;
    a.b.care_check_now();
    let deadline = Instant::now() + Duration::from_secs(10);
    while a.b.care_monitor().revision == before && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    let asked = a.b.care_monitor();
    assert!(asked.revision > before && asked.history[0].home_free.is_some());
    assert!(!file.exists());
    // A file that could not be deleted earlier goes at the next start.
    std::fs::write(&file, saved).unwrap();
    let _again = a.reopen();
    assert!(!file.exists());
}

#[test]
fn system_care_rejects_unreviewed_app_changes_and_cannot_take_a_path_or_command() {
    let a = app();
    for mut request in [
        json!({"do":"careAppReview","token":"../example"}),
        json!({"do":"careAppRemove","plan":"forged","confirmation":"Example"}),
        json!({"do":"careAppVerify","plan":"forged"}),
        json!({"do":"careLeftovers","plan":"forged","id":"example"}),
    ] {
        assert!(a.call(request.clone()).is_err());
        request["command"] = json!("example");
        assert!(serde_json::from_value::<Command>(request).is_err());
    }
    let details = a.call(json!({"do":"careDevice"})).unwrap();
    assert_eq!(details["platform"], std::env::consts::OS);
    assert_eq!(details["architecture"], std::env::consts::ARCH);
    assert!(details.get("totalMemoryMiB").is_some());
    assert!(details.get("osVersion").is_some());
}

#[test]
fn opened_csv_and_document_files_reach_recent_history() {
    let a = app();
    let csv = a.file("ledger.csv", b"name,amount\nAda,42\n");
    let inspected = a.call(json!({"do":"inspect","handle":csv["handle"]})).unwrap();
    assert_eq!(inspected["info"]["type"], "document");
    let history = a.call(json!({"do":"history"})).unwrap();
    let names: Vec<&str> = history
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["name"].as_str())
        .collect();
    assert!(names.contains(&"ledger.csv"), "expected ledger.csv in {names:?}");
}

/// Asks the way the spreadsheet screen does.
fn sheet(a: &App, file: &Value, kind: &str, more: Value) -> Result<Value> {
    let mut params = json!({"sheet":"","query":{"filters":[],"sort":[]},"version":1,"preview":false});
    for (k, v) in more.as_object().unwrap() {
        params[k] = v.clone();
    }
    a.call(json!({"do":"runTool","kind":kind,"handles":[file["handle"]],"params":params}))
}

#[test]
fn a_changed_list_cannot_supply_different_rows_to_a_reviewed_request() {
    let a = app();
    let file = a.file("items.csv", b"ID,Amount\n00123,12.50\n");
    let read = || a.call(json!({"do":"runTool","kind":"data.import","handles":[file["handle"]],"params":{}}));
    assert_eq!(read().unwrap()["rows"][0]["cells"][0], "00123");
    std::fs::write(a.path("items.csv"), b"ID,Amount\n00999,2\n").unwrap();
    assert!(matches!(read(), Err(FfError::InputChanged)));
}

#[test]
fn an_idle_workbook_keeps_its_unsaved_edits_and_an_unchanged_one_gives_its_memory_back() {
    let a = app();
    let files = ["edited.csv", "read.csv"].map(|n| a.file(n, b"Item,Amount\nPaper,4\nInk,6\n"));
    for f in &files {
        sheet(&a, f, "table.open", json!({})).unwrap();
    }
    let edits = json!([{"row":2,"column":2,"kind":"number","value":"41"}]);
    let state = sheet(&a, &files[0], "table.change", json!({"revision":0,"edits":edits})).unwrap();
    // The same call stops a worker that had nothing to do for some minutes.
    a.call(json!({"do":"releaseMemory"})).unwrap();
    let amount = |f: &Value, revision: &Value| {
        let cell = sheet(&a, f, "table.cell", json!({"revision":revision,"row":2,"column":2}));
        cell.unwrap()["cell"]["text"].clone()
    };
    assert_eq!(amount(&files[0], &state["revision"]), "41");
    assert_eq!(amount(&files[1], &json!(0)), "4");
    let undone = json!({"revision":state["revision"],"act":"undo"});
    let state = sheet(&a, &files[0], "table.history", undone).unwrap();
    a.call(json!({"do":"releaseMemory"})).unwrap();
    assert_eq!(
        amount(&files[0], &state["revision"]),
        "4",
        "undone steps can still be done again"
    );
    assert_eq!(state["canRedo"], true);
}

#[test]
fn clearing_the_cache_leaves_the_new_sheet_of_an_open_workbook() {
    let a = app();
    let made = a
        .call(json!({"do":"runTool","kind":"sheet.new","handles":[],"params":{}}))
        .unwrap();
    let opened = sheet(&a, &made, "table.open", json!({})).unwrap();
    let edits = json!([{"row":1,"column":1,"kind":"text","value":"kept"}]);
    let first = json!({"sheet":opened["name"],"revision":0,"edits":edits});
    let state = sheet(&a, &made, "table.change", first).unwrap();
    let step = json!({"op":"addSheet","name":"Second"});
    let added = json!({"sheet":opened["name"],"revision":state["revision"],"operation":"layout","step":step});
    let state = sheet(&a, &made, "table.change", added).unwrap();
    a.call(json!({"do":"clearCache"})).unwrap();
    let to = a.path("copy.xlsx");
    *a.shell.save.lock().unwrap() = Some(to.clone());
    let grant = a.call(json!({"do":"pickSave","name":"copy.xlsx"})).unwrap()["grant"].clone();
    let params = json!({"sheet":"Second","revision":state["revision"]});
    a.call(json!({"do":"runTool","kind":"table.save","handles":[made["handle"]],"params":params,"saveGrant":grant}))
        .unwrap();
    let saved = a.pick(&[to]);
    let copy = sheet(&a, &saved, "table.open", json!({})).unwrap();
    let names = copy["book"]["sheets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].clone());
    assert_eq!(names.collect::<Vec<_>>(), [opened["name"].clone(), json!("Second")]);
    assert_eq!(
        sheet(&a, &saved, "table.cell", json!({"row":1,"column":1})).unwrap()["cell"]["text"],
        "kept"
    );
}
#[path = "office/preview.rs"]
mod office_preview;
#[path = "office/words.rs"]
mod office_words;

#[test]
fn a_film_saved_again_smaller_is_found_by_its_pictures_and_another_film_is_not() {
    let ffmpeg = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/ffmpeg/quirehut-ffmpeg");
    if !ffmpeg.is_file() {
        assert!(
            std::env::var_os("FF_NEEDS_MEDIA").is_none(),
            "media tools are required but missing"
        );
        eprintln!("similar video test skipped: media tools are not in vendor/ffmpeg");
        return;
    }
    let a = app();
    let folder = a.path("films");
    std::fs::create_dir(&folder).unwrap();
    let make = |name: &str, size: &str, picture: &dyn Fn(usize, usize, usize) -> u8| {
        let (w, h) = (160, 120);
        let raw = a.path("frames.raw");
        let mut frames = Vec::with_capacity(w * h * 3 * 50);
        for t in 0..50 {
            for i in 0..w * h {
                frames.extend([picture(i % w, i / w, t / 10); 3]);
            }
        }
        std::fs::write(&raw, frames).unwrap();
        let made = std::process::Command::new(&ffmpeg)
            .args([
                "-v",
                "error",
                "-f",
                "rawvideo",
                "-pixel_format",
                "rgb24",
                "-video_size",
                "160x120",
                "-framerate",
                "10",
                "-i",
            ])
            .arg(&raw)
            .args(["-vf", &format!("scale={size}"), "-c:v", "mpeg4", "-q:v", "4", "-y"])
            .arg(folder.join(name))
            .output()
            .unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
    };
    let film = |x: usize, y: usize, scene: usize| ((x * (scene + 2) + y * 3) % 256) as u8;
    make("film.mp4", "160:120", &film);
    make("film small.mov", "80:60", &film);
    make("other.mp4", "160:120", &|x, y, scene| {
        (((x / 20 + y / 20 + scene) % 2) * 255) as u8
    });
    make("dark.mp4", "160:120", &|_, _, _| 0);
    *a.shell.folder.lock().unwrap() = Some(folder);
    let grant = a.call(json!({"do":"pickCareFolder"})).unwrap()["grant"].clone();
    let found = a
        .call(json!({"do":"careDuplicates","id":"films","grant":grant,"recursive":true,"photos":true}))
        .unwrap();
    assert_eq!(
        (&found["videos"], &found["videoSkipped"]),
        (&json!(3), &json!(1)),
        "{found}"
    );
    let groups = found["similarVideos"].as_array().unwrap();
    assert_eq!(groups.len(), 1, "{found}");
    let mut names: Vec<_> = groups[0]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["file"]["name"].as_str().unwrap())
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["film small.mov", "film.mp4"]);
    assert!(groups[0][0]["dataUrl"]
        .as_str()
        .unwrap()
        .starts_with("data:image/jpeg;base64,"));
    assert!(
        groups[0][0]["file"].get("token").is_none(),
        "nothing is offered for removal"
    );
}
