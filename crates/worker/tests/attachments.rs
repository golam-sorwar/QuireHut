//! Attached files through whole jobs, run as the application runs them. qpdf reads the results, so nothing here
//! depends on how they were written.
use ff_core::{
    protocol::{Input, Produced, Work},
    *,
};
use ff_pdf::{annot, doc, pages, protect, Doc};
use ff_worker::pipeline;
use lopdf::{Dictionary, Object, ObjectId, StringFormat};
use serde_json::json;
use std::{path::Path, process::Command};

/// As many files as are carried over, as the limits page says.
const MOST: usize = 10_000;

fn dict<const N: usize>(items: [(&str, Object); N]) -> Dictionary {
    Dictionary::from_iter(items)
}
/// The description of a file and its content, both with an object of their own.
fn spec(d: &mut Doc, name: &str, b: &[u8]) -> ObjectId {
    let f = d.add_stream(dict([("Type", doc::name("EmbeddedFile"))]), b.to_vec());
    d.d.add_object(dict([
        ("Type", doc::name("Filespec")),
        ("F", doc::text(name)),
        ("UF", doc::text(name)),
        ("EF", Object::Dictionary(dict([("F", f.into()), ("UF", f.into())]))),
    ]))
}
fn list(d: &mut Doc, list: Vec<(&str, ObjectId)>) {
    let mut names = vec![];
    for (k, id) in list {
        names.extend([doc::text(k), id.into()]);
    }
    let all = d.d.add_object(dict([("Names", Object::Array(names))]));
    let c = d.catalog_mut().unwrap();
    c.set("Names", dict([("EmbeddedFiles", all.into())]));
}
fn pin(d: &mut Doc, page: usize, spec: ObjectId) {
    let look = d.add_stream(
        dict([
            ("Type", doc::name("XObject")),
            ("Subtype", doc::name("Form")),
            ("BBox", doc::rect([0.0, 0.0, 20.0, 20.0])),
        ]),
        b"1 0 0 rg 0 0 20 20 re f".to_vec(),
    );
    let a = d.d.add_object(dict([
        ("Type", doc::name("Annot")),
        ("Subtype", doc::name("FileAttachment")),
        ("Rect", doc::rect([20.0, 20.0, 40.0, 40.0])),
        ("FS", spec.into()),
        ("AP", Object::Dictionary(dict([("N", look.into())]))),
    ]));
    let p = d.page(page).unwrap();
    annot::attach(d, p, a).unwrap();
}
fn blank(count: usize) -> Doc {
    let mut d = Doc::blank();
    let ids: Vec<_> = (0..count)
        .map(|_| pages::blank_page(&mut d, 300.0, 400.0, Some(50.0)).unwrap())
        .collect();
    d.set_pages(&ids).unwrap();
    d
}
/// Three pages with `list.csv` in the list of the document and `pinned.txt` on the second page.
fn sample() -> Doc {
    let mut d = blank(3);
    let a = spec(&mut d, "list.csv", b"name;age\nAda;36\n");
    list(&mut d, vec![("list.csv", a)]);
    let p = spec(&mut d, "pinned.txt", b"pinned here");
    pin(&mut d, 1, p);
    d
}
fn input(dir: &Path, name: &str, b: &[u8]) -> Input {
    let path = dir.join(name);
    std::fs::write(&path, b).unwrap();
    Input {
        path,
        name: name.into(),
        password: Secret::default(),
    }
}
fn job(dir: &Path, inputs: Vec<Input>, steps: serde_json::Value) -> Result<Vec<Produced>> {
    let out = tempfile::tempdir_in(dir).unwrap().keep();
    let steps = serde_json::from_value(steps).unwrap();
    pipeline::run(
        &Work {
            inputs,
            steps,
            out,
            threads: 0,
        },
        &|_, _, _| {},
    )
}
fn qpdf(p: &Produced, more: &[&str]) -> Vec<u8> {
    let o = Command::new("qpdf").args(more).arg(&p.file).output().expect("qpdf");
    assert!(o.status.success(), "{more:?}: {}", String::from_utf8_lossy(&o.stderr));
    o.stdout
}
/// The keys of the list as another program sees them.
fn listed(p: &Produced) -> Vec<String> {
    qpdf(p, &["--check"]);
    let s = String::from_utf8(qpdf(p, &["--list-attachments"])).unwrap();
    s.lines()
        .filter_map(|l| Some(l.split_once(" -> ")?.0.to_owned()))
        .collect()
}
fn content(p: &Produced, key: &str) -> Vec<u8> {
    qpdf(p, &[&format!("--show-attachment={key}")])
}
fn pins(p: &Produced) -> usize {
    let s = String::from_utf8(qpdf(p, &["--json"])).unwrap();
    s.matches("\"/FileAttachment\"").count()
}
fn told<'a>(p: &'a Produced, code: &str) -> Option<&'a str> {
    let w = p.facts.warnings.iter().find(|w| w.code == code)?;
    Some(&w.detail)
}
fn everything(count: usize) -> serde_json::Value {
    let items: Vec<_> = (0..count).map(|i| json!({"input": i})).collect();
    json!([{"op": "assemble", "items": items}])
}

#[test]
fn joined_documents_keep_every_attached_file() {
    let t = tempfile::tempdir().unwrap();
    let make = |n: &str, files: &[(&str, &[u8])], linked: bool| {
        let mut d = blank(1);
        let ids: Vec<_> = files.iter().map(|f| (f.0, spec(&mut d, f.0, f.1))).collect();
        if linked {
            let id = ids[0].1;
            d.dict_mut(id).unwrap().set("AFRelationship", doc::name("Alternative"));
            d.catalog_mut().unwrap().set("AF", Object::Array(vec![id.into()]));
        }
        list(&mut d, ids);
        // A link that opens the first file of its own document.
        let to = dict([("R", doc::name("C")), ("N", doc::text(files[0].0))]);
        let go = dict([("S", doc::name("GoToE")), ("T", Object::Dictionary(to))]);
        let link = d.d.add_object(dict([
            ("Subtype", doc::name("Link")),
            ("Rect", doc::rect([0.0, 0.0, 9.0, 9.0])),
            ("A", Object::Dictionary(go)),
        ]));
        let p = d.page(0).unwrap();
        annot::attach(&mut d, p, link).unwrap();
        input(t.path(), n, &d.save().unwrap())
    };
    let files = vec![
        make("a.pdf", &[("factur-x.xml", b"<a/>"), ("list.csv", b"one")], true),
        make("b.pdf", &[("factur-x.xml", b"<b/>"), ("Übersicht.txt", b"three")], true),
        make("c.pdf", &[("factur-x.xml", b"<c/>")], true),
    ];
    let made = job(t.path(), files, everything(3)).unwrap().remove(0);
    let mut names = listed(&made);
    names.sort();
    let want = [
        "factur-x (2).xml",
        "factur-x (3).xml",
        "factur-x.xml",
        "list.csv",
        "Übersicht.txt",
    ];
    assert_eq!(names, want);
    for (k, b) in want.iter().zip([&b"<b/>"[..], b"<c/>", b"<a/>", b"one", b"three"]) {
        assert_eq!(content(&made, k), b, "{k}");
    }
    assert_eq!(
        told(&made, "attachments-renamed"),
        Some("factur-x (2).xml, factur-x (3).xml")
    );
    // The links of an electronic invoice lead to the same three descriptions, with what each file is.
    let d = Doc::open(&std::fs::read(&made.file).unwrap(), None).unwrap();
    let linked = d.key(d.catalog().unwrap(), "AF").unwrap().as_array().unwrap();
    let seen: Vec<_> = linked
        .iter()
        .map(|o| {
            let f = d.get(o).as_dict().unwrap();
            assert_eq!(d.key(f, "AFRelationship"), Some(&doc::name("Alternative")));
            doc::read_text(d.key(f, "UF").unwrap()).unwrap()
        })
        .collect();
    assert_eq!(seen, ["factur-x.xml", "factur-x (2).xml", "factur-x (3).xml"]);
    for (page, name) in d.page_ids().into_iter().zip(seen) {
        let link = d.key(d.dict(page).unwrap(), "Annots").unwrap().as_array().unwrap();
        let go = d.sub(d.get(&link[0]).as_dict().unwrap(), "A").unwrap();
        assert_eq!(doc::read_text(d.key(d.sub(go, "T").unwrap(), "N").unwrap()), Some(name));
    }
}

#[test]
fn a_file_used_twice_brings_its_attachments_once() {
    let t = tempfile::tempdir().unwrap();
    let a = input(t.path(), "a.pdf", &sample().save().unwrap());
    let items = |v: &[&str]| -> Vec<_> { v.iter().map(|p| json!({"input": 0, "pages": p})).collect() };
    let run = |v: &[&str]| {
        let steps = json!([{"op": "assemble", "items": items(v)}]);
        job(t.path(), vec![a.clone()], steps).unwrap().remove(0)
    };
    let made = run(&["3", "1-2"]);
    assert_eq!((listed(&made), pins(&made)), (vec!["list.csv".into()], 1));
    assert_eq!(told(&made, "attachments-left-out"), None);
    // The pinned file goes with its page, and that is said.
    let made = run(&["3", "1"]);
    assert_eq!((listed(&made), pins(&made)), (vec!["list.csv".into()], 0));
    assert_eq!(told(&made, "attachments-left-out"), Some("pinned.txt"));
}

/// Every operation that writes a PDF keeps both files of the sample, or names the one it drops.
#[test]
fn no_operation_drops_a_file_silently() {
    let t = tempfile::tempdir().unwrap();
    let a = input(t.path(), "a.pdf", &sample().save().unwrap());
    let b = input(t.path(), "b.pdf", &blank(2).save().unwrap());
    let mark = json!([{"page": 0, "area": {"x": 10, "y": 10, "w": 50, "h": 50}}]);
    // What is expected: files in the list, pins on pages, and the note about it.
    for (steps, files, on, code) in [
        (
            json!({"op": "assemble", "items": [{"input": 1}, {"input": 0}]}),
            1,
            1,
            "",
        ),
        (json!({"op": "interleave", "group": 1}), 1, 1, ""),
        (
            json!({"op": "insert-from", "input": 1, "pages": "all", "after": 1}),
            1,
            1,
            "",
        ),
        (json!({"op": "delete-pages", "pages": "1"}), 1, 1, ""),
        (
            json!({"op": "delete-pages", "pages": "2"}),
            1,
            0,
            "attachments-left-out",
        ),
        (json!({"op": "keep-pages", "pages": "1"}), 1, 0, "attachments-left-out"),
        (json!({"op": "duplicate-pages", "pages": "2"}), 1, 2, ""),
        (
            json!({"op": "split", "rule": {"by": "spreads", "gutter": 0, "rightToLeft": false}}),
            1,
            1,
            "",
        ),
        (
            json!({"op": "n-up", "columns": 2, "rows": 1, "width": 842, "height": 595, "gap": 0}),
            2,
            0,
            "attachments-moved",
        ),
        (
            json!({"op": "booklet", "width": 842, "height": 595}),
            2,
            0,
            "attachments-moved",
        ),
        (
            json!({"op": "poster", "columns": 2, "rows": 1, "width": 300, "height": 400, "overlap": 0, "cutMarks": false}),
            2,
            0,
            "attachments-moved",
        ),
        (json!({"op": "print-sheets"}), 2, 0, ""),
        (
            json!({"op": "print-sheets", "setup": {"pages": "1", "comments": false}}),
            2,
            0,
            "",
        ),
        (json!({"op": "compress-pdf", "preset": "smallest"}), 1, 1, ""),
        (
            json!({"op": "compress-pdf", "preset": "reconstruct"}),
            2,
            0,
            "attachments-moved",
        ),
        (json!({"op": "grayscale-pdf"}), 1, 1, ""),
        (
            json!({"op": "flatten", "annotations": true, "forms": true}),
            2,
            0,
            "attachments-moved",
        ),
        (json!({"op": "flatten", "annotations": false, "forms": true}), 1, 1, ""),
        (
            json!({"op": "delete-annotation", "page": 1}),
            1,
            0,
            "attachments-left-out",
        ),
        (
            json!({"op": "redact", "marks": mark, "dpi": 72, "colour": "#000000", "mustNotContain": []}),
            0,
            0,
            "attachments-left-out",
        ),
        (json!({"op": "repair-pdf"}), 1, 1, ""),
        (json!({"op": "unlock"}), 1, 1, ""),
        (json!({"op": "archive-pdf"}), 0, 0, "archive-removed"),
        (
            json!({"op": "compare-report", "input": 1, "format": "pdf"}),
            0,
            0,
            "attachments-left-out",
        ),
        (json!({"op": "sanitise"}), 0, 0, "sanitised"),
        (
            json!({"op": "sanitise", "parts": ["comments"]}),
            2,
            0,
            "attachments-moved",
        ),
        (
            json!({"op": "resize-pages", "pages": "all", "width": 595, "height": 842, "fit": "fit"}),
            1,
            1,
            "",
        ),
    ] {
        let made = job(t.path(), vec![a.clone(), b.clone()], json!([steps]))
            .unwrap()
            .remove(0);
        let notes: Vec<_> = made
            .facts
            .warnings
            .iter()
            .map(|w| format!("{}: {}", w.code, w.detail))
            .collect();
        assert_eq!((listed(&made).len(), pins(&made)), (files, on), "{steps} {notes:?}");
        if files == 2 {
            assert_eq!(content(&made, "pinned.txt"), b"pinned here", "{steps}");
        }
        if files > 0 {
            assert_eq!(content(&made, "list.csv"), b"name;age\nAda;36\n", "{steps}");
        }
        let own = notes.iter().find(|n| n.starts_with("attachments-"));
        if code.is_empty() || !code.starts_with("attachments-") {
            assert_eq!(own, None, "{steps}");
        }
        assert!(code.is_empty() || told(&made, code).is_some(), "{steps} {notes:?}");
    }
}

#[test]
fn files_lost_in_several_steps_are_named_together() {
    let t = tempfile::tempdir().unwrap();
    let a = input(t.path(), "a.pdf", &sample().save().unwrap());
    let mark = json!([{"page": 0, "area": {"x": 10, "y": 10, "w": 50, "h": 50}}]);
    let steps = json!([
        {"op": "delete-pages", "pages": "2"},
        {"op": "redact", "marks": mark, "dpi": 72, "colour": "#000000", "mustNotContain": []},
    ]);
    let made = job(t.path(), vec![a], steps).unwrap().remove(0);
    let w = made
        .facts
        .warnings
        .iter()
        .filter(|w| w.code.starts_with("attachments-"));
    assert_eq!(
        w.map(|w| w.detail.as_str()).collect::<Vec<_>>(),
        ["pinned.txt, list.csv"]
    );
}

#[test]
fn every_part_of_a_divided_document_keeps_the_files_and_that_is_said() {
    let t = tempfile::tempdir().unwrap();
    let a = input(t.path(), "a.pdf", &sample().save().unwrap());
    let run = |rule: serde_json::Value| job(t.path(), vec![a.clone()], json!([{"op": "split", "rule": rule}])).unwrap();
    let made = run(json!({"by": "every", "pages": 1}));
    assert_eq!(made.iter().map(pins).collect::<Vec<_>>(), [0, 1, 0]);
    for m in &made {
        assert_eq!(listed(m), ["list.csv"]);
        assert_eq!(told(m, "attachments-in-every-part"), Some("list.csv"));
        assert_eq!(told(m, "attachments-left-out"), None);
    }
    let made = run(json!({"by": "ranges", "ranges": ["1", "3"]}));
    assert_eq!(told(&made[0], "attachments-left-out"), Some("pinned.txt"));
}

#[test]
fn protected_and_signed_documents_bring_their_files() {
    let t = tempfile::tempdir().unwrap();
    let mut a = sample();
    let b = protect::protect(&mut a, "open", "change", Permissions::default()).unwrap();
    let mut locked = input(t.path(), "a.pdf", &b);
    locked.password = Secret("open".into());
    let mut s = sample();
    let v = s.d.add_object(dict([
        ("Type", doc::name("Sig")),
        ("ByteRange", Object::Array(vec![0.into(), 1.into(), 2.into(), 3.into()])),
        ("Contents", Object::String(vec![0; 8], StringFormat::Hexadecimal)),
    ]));
    let field =
        s.d.add_object(dict([("FT", doc::name("Sig")), ("T", doc::text("s")), ("V", v.into())]));
    let form = dict([("Fields", Object::Array(vec![field.into()])), ("SigFlags", 3.into())]);
    s.catalog_mut().unwrap().set("AcroForm", form);
    let signed = input(t.path(), "b.pdf", &s.save().unwrap());
    let made = job(t.path(), vec![locked.clone(), signed], everything(2))
        .unwrap()
        .remove(0);
    assert_eq!(listed(&made), ["list (2).csv", "list.csv"]);
    assert_eq!(pins(&made), 2);
    assert_eq!(content(&made, "list (2).csv"), b"name;age\nAda;36\n");
    assert!(told(&made, "signature-removed").is_some());
    // And back again: a protected copy still opens its files with the password.
    let step = json!([{"op": "protect", "user": "new", "owner": "boss"}]);
    let made = job(t.path(), vec![locked], step).unwrap().remove(0);
    let b = qpdf(&made, &["--password=new", "--show-attachment=list.csv"]);
    assert_eq!(b, b"name;age\nAda;36\n");
}

#[test]
fn hostile_lists_are_bounded_and_nothing_disappears_unsaid() {
    let t = tempfile::tempdir().unwrap();
    let plain = input(t.path(), "plain.pdf", &blank(1).save().unwrap());
    let run = |mut d: Doc| {
        let a = input(t.path(), "a.pdf", &d.save().unwrap());
        job(t.path(), vec![plain.clone(), a], everything(2)).map(|mut m| m.remove(0))
    };
    // As many as are allowed, all with the same name and key, then one more.
    let crowd = |n: usize| {
        let mut d = blank(1);
        let f = spec(&mut d, "x", b"same");
        let mut all = vec![("x", f)];
        for i in 1..n {
            let s = d.dict(f).unwrap().clone();
            let c = if i < 5 {
                d.add_stream(Dictionary::new(), vec![i as u8])
            } else {
                continue;
            };
            let mut s = s;
            s.set("EF", dict([("F", c.into())]));
            all.push(("x", d.d.add_object(s)));
        }
        all.resize(n, ("x", f));
        list(&mut d, all);
        d
    };
    let made = run(crowd(MOST)).unwrap();
    let names = listed(&made);
    assert_eq!(names.len(), MOST);
    assert!(names.contains(&"x (5)".to_owned()));
    // One more is too many. The pages are joined all the same, and the files are said to be missing.
    let made = run(crowd(MOST + 1)).unwrap();
    assert_eq!((made.facts.pages, listed(&made).len()), (Some(2), 0));
    assert_eq!(told(&made, "attachments-left-out"), Some("x"));
    // A document that holds too many already keeps them, and nothing is added to them.
    let a = input(t.path(), "a.pdf", &crowd(MOST + 1).save().unwrap());
    let b = input(t.path(), "b.pdf", &sample().save().unwrap());
    let step = json!([{"op": "insert-from", "input": 1, "pages": "all", "after": 1}]);
    let made = job(t.path(), vec![a.clone(), b], step).unwrap().remove(0);
    // The list of this document repeats one name and stays as it came. Newer versions of qpdf warn about its order, in the
    // original too. Nothing else may be wrong.
    let objects = |file: &Path| {
        let o = Command::new("qpdf")
            .args(["--warning-exit-0", "--json"])
            .arg(file)
            .output()
            .expect("qpdf");
        let said = String::from_utf8_lossy(&o.stderr).into_owned();
        let order = |l: &str| l.contains("keys are not sorted") || l.contains("operation succeeded with warnings");
        assert!(o.status.success() && said.lines().all(order), "{said}");
        (String::from_utf8(o.stdout).unwrap(), !said.is_empty())
    };
    let ((before, warned), (after, warns)) = (objects(&a.path), objects(&made.file));
    assert_eq!(warns, warned);
    assert_eq!(
        [before, after].map(|s| s.matches("\"/FileAttachment\"").count()),
        [0, 1]
    );
    assert_eq!(told(&made, "attachments-left-out"), Some("list.csv"));
    let d = Doc::open(&std::fs::read(&made.file).unwrap(), None).unwrap();
    let all = d
        .sub(d.sub(d.catalog().unwrap(), "Names").unwrap(), "EmbeddedFiles")
        .unwrap();
    assert_eq!(d.key(all, "Names").unwrap().as_array().unwrap().len(), 2 * (MOST + 1));
    let step = json!([{"op": "compress-pdf", "preset": "reconstruct"}]);
    let made = job(t.path(), vec![a], step).unwrap().remove(0);
    assert_eq!(told(&made, "attachments-left-out"), Some("x"));

    // A list that leads back to itself, one that is very deep, and one that says the same part again and again.
    let mut d = blank(1);
    let f = spec(&mut d, "deep.txt", b"deep");
    let mut kid =
        d.d.add_object(dict([("Names", Object::Array(vec![doc::text("deep.txt"), f.into()]))]));
    let first = kid;
    for _ in 0..5000 {
        kid = d.d.add_object(dict([("Kids", Object::Array(vec![kid.into()]))]));
    }
    d.dict_mut(first)
        .unwrap()
        .set("Kids", Object::Array(vec![kid.into(), first.into()]));
    d.catalog_mut()
        .unwrap()
        .set("Names", dict([("EmbeddedFiles", kid.into())]));
    assert_eq!(listed(&run(d).unwrap()), ["deep.txt"]);
    let mut d = blank(1);
    let many = d.d.add_object(Object::Array(vec![]));
    let parts: Vec<Object> = (0..300)
        .map(|_| d.d.add_object(dict([("Kids", many.into())])).into())
        .collect();
    d.d.objects.insert(many, Object::Array(vec![parts; 60].concat()));
    d.catalog_mut().unwrap().set(
        "Names",
        dict([("EmbeddedFiles", Object::Dictionary(dict([("Kids", many.into())])))]),
    );
    let made = run(d).unwrap();
    assert_eq!((listed(&made), told(&made, "attachments-left-out")), (vec![], None));

    // Names that are too long, empty or lead elsewhere, and a file whose content is gone.
    let mut d = blank(1);
    let long = format!("{}.txt", "n".repeat(5000));
    let a = spec(&mut d, &long, b"long");
    let b = spec(&mut d, "../../etc/up.txt", b"up");
    let c = spec(&mut d, "gone.txt", b"gone");
    d.dict_mut(c).unwrap().set("EF", dict([("F", Object::Null)]));
    let e = spec(&mut d, "", b"nameless");
    list(
        &mut d,
        vec![(&long, a), ("../../etc/up.txt", b), ("gone.txt", c), ("", e)],
    );
    let made = run(d).unwrap();
    let names = listed(&made);
    assert_eq!(names.len(), 3);
    assert!(names.iter().all(|n| n.len() < 256), "{names:?}");
    assert_eq!(content(&made, "attachment"), b"nameless");
    assert!(told(&made, "attachments-renamed").unwrap().starts_with("nnn"));
    assert_eq!(told(&made, "attachments-left-out"), Some("gone.txt"));
}

#[test]
fn a_document_that_was_cut_off_gives_back_its_files() {
    let t = tempfile::tempdir().unwrap();
    // The catalogue is written last and gets lost with the end of the file.
    let mut d = sample();
    let old = d.root_id().unwrap();
    let c = d.d.objects.remove(&old).unwrap();
    let new = d.d.add_object(c);
    d.d.trailer.set("Root", new);
    let mut b = vec![];
    d.d.save_to(&mut b).unwrap();
    let end = b.windows(8).position(|w| w == b"/Catalog").unwrap();
    let cut = b[..end].to_vec();
    let made = job(
        t.path(),
        vec![input(t.path(), "a.pdf", &cut)],
        json!([{"op": "repair-pdf"}]),
    )
    .unwrap();
    assert_eq!(listed(&made[0]), ["list.csv"]);
    assert_eq!(content(&made[0], "list.csv"), b"name;age\nAda;36\n");
    assert_eq!(pins(&made[0]), 1);
    // Nothing led to the file any more, so it could also be one that was removed on purpose.
    assert_eq!(told(&made[0], "attachments-found"), Some("list.csv"));
}

/// A file can be described in many ways. What another program can still open must be gone from the bytes.
#[test]
fn no_way_to_describe_a_file_survives_cleaning() {
    let t = tempfile::tempdir().unwrap();
    let secret = b"a secret that must not stay";
    type Way = fn(&mut Doc, ObjectId) -> Object;
    let ways: [(&str, Way); 10] = [
        ("another key beside the content", |_, f| {
            let ef = dict([("F", f.into()), ("X", 1.into())]);
            dict([
                ("Type", doc::name("Filespec")),
                ("F", doc::text("a.txt")),
                ("EF", ef.into()),
            ])
            .into()
        }),
        ("the same in an object of its own", |d, f| {
            let ef = d.d.add_object(dict([("F", f.into()), ("X", 1.into())]));
            dict([("F", doc::text("a.txt")), ("EF", ef.into())]).into()
        }),
        ("only the oldest name", |_, f| {
            let ef = dict([("Unix", f.into())]);
            dict([("Unix", doc::text("a.txt")), ("EF", ef.into())]).into()
        }),
        ("no name at all", |_, f| {
            dict([("EF", dict([("F", f.into())]).into())]).into()
        }),
        ("only an unknown key", |_, f| {
            dict([("F", doc::text("a.txt")), ("EF", dict([("X", f.into())]).into())]).into()
        }),
        ("a description with a content of its own", |d, f| {
            let own = dict([("F", doc::text("a.txt")), ("EF", dict([("F", f.into())]).into())]);
            d.d.add_object(lopdf::Stream::new(own, b"own".to_vec())).into()
        }),
        ("only related files", |_, f| {
            let rf = dict([("F", Object::Array(vec![doc::text("a.txt"), f.into()]))]);
            dict([
                ("Type", doc::name("Filespec")),
                ("F", doc::text("a.txt")),
                ("RF", rf.into()),
            ])
            .into()
        }),
        ("a second way to the content", |_, f| {
            let ef = dict([("F", f.into())]);
            dict([("F", doc::text("a.txt")), ("EF", ef.into()), ("X", f.into())]).into()
        }),
        ("a description inside another object", |_, f| {
            let own = dict([("F", doc::text("a.txt")), ("EF", dict([("F", f.into())]).into())]);
            dict([("Type", doc::name("Group")), ("X", Object::Array(vec![own.into()]))]).into()
        }),
        ("the content without a description", |_, f| f.into()),
    ];
    for (what, way) in ways {
        for typed in [true, false] {
            let mut d = blank(1);
            let mut own = Dictionary::new();
            if typed {
                own.set("Type", doc::name("EmbeddedFile"));
            } else if what.ends_with("without a description") {
                continue;
            }
            let f = d.d.add_object(lopdf::Stream::new(own, secret.to_vec()));
            let file = way(&mut d, f);
            let p = d.page(0).unwrap();
            d.dict_mut(p).unwrap().set("AF", Object::Array(vec![file]));
            let a = input(t.path(), "a.pdf", &d.save().unwrap());
            for steps in [
                json!([{"op": "sanitise"}, {"op": "grayscale-pdf"}]),
                json!([{"op": "sanitise", "parts": ["attachments"]}, {"op": "grayscale-pdf"}]),
                json!([{"op": "sanitise", "parts": ["attachments"]}]),
                json!([{"op": "archive-pdf"}]),
            ] {
                let made = job(t.path(), vec![a.clone()], steps.clone()).unwrap().remove(0);
                let plain = made.file.with_extension("plain");
                let o = Command::new("qpdf").arg("--qdf").arg(&made.file).arg(&plain).status();
                assert!(o.unwrap().success(), "{what}: {steps}");
                let plain = std::fs::read(plain).unwrap();
                let there = plain.windows(secret.len()).any(|w| w == secret);
                assert!(!there, "{what}, typed {typed}: {steps}");
            }
        }
    }
}

/// The names of files and folders can say as much as the files.
#[test]
fn no_name_of_a_removed_file_stays() {
    let t = tempfile::tempdir().unwrap();
    let mut d = sample();
    let c = d.catalog_mut().unwrap();
    let folder = dict([("Type", doc::name("Folder")), ("Name", doc::text("Dismissals"))]);
    c.set(
        "Collection",
        dict([("D", doc::text("list.csv")), ("Folders", folder.into())]),
    );
    let p = d.page(1).unwrap();
    let pin = d.dict(p).unwrap().get(b"Annots").unwrap().as_array().unwrap()[0].clone();
    d.dict_mut(pin.as_reference().unwrap())
        .unwrap()
        .set("Contents", doc::text("the pinned one"));
    let square = doc::rect([50.0, 50.0, 90.0, 90.0]);
    let window = dict([
        ("Type", doc::name("Annot")),
        ("Subtype", doc::name("Popup")),
        ("Rect", square.clone()),
        ("Parent", pin.clone()),
    ]);
    let window = d.d.add_object(window);
    annot::attach(&mut d, p, window).unwrap();
    let look = d.add_stream(dict([("Subtype", doc::name("Form")), ("BBox", square.clone())]), vec![]);
    let answer = dict([
        ("Type", doc::name("Annot")),
        ("Subtype", doc::name("Square")),
        ("Rect", square),
        ("Contents", doc::text("an answer")),
        ("AP", dict([("N", look.into())]).into()),
        ("IRT", pin),
    ]);
    let answer = d.d.add_object(answer);
    annot::attach(&mut d, p, answer).unwrap();
    let a = input(t.path(), "a.pdf", &d.save().unwrap());
    for steps in [
        json!([{"op": "archive-pdf"}]),
        json!([{"op": "sanitise", "parts": ["attachments"]}]),
    ] {
        let made = job(t.path(), vec![a.clone()], steps.clone()).unwrap().remove(0);
        let plain = String::from_utf8_lossy(&qpdf(&made, &["--json"])).into_owned();
        for word in ["list.csv", "pinned", "Dismissals"] {
            assert!(!plain.contains(word), "{steps}: {word}");
        }
        assert!(plain.contains("an answer"), "{steps}: other comments stay");
    }
}

/// Media are files inside the document too. An empty player would be a riddle.
#[test]
fn players_go_together_with_their_media_and_that_is_said() {
    let t = tempfile::tempdir().unwrap();
    let mut d = blank(1);
    let clip = spec(&mut d, "clip.mp4", b"moving pictures");
    let names = dict([("Names", Object::Array(vec![doc::text("clip.mp4"), clip.into()]))]);
    let player = dict([
        ("Type", doc::name("Annot")),
        ("Subtype", doc::name("RichMedia")),
        ("Rect", doc::rect([20.0, 20.0, 90.0, 90.0])),
        ("RichMediaContent", dict([("Assets", names.into())]).into()),
    ]);
    let player = d.d.add_object(player);
    let p = d.page(0).unwrap();
    annot::attach(&mut d, p, player).unwrap();
    let from_the_web = dict([
        ("Type", doc::name("Annot")),
        ("Subtype", doc::name("Screen")),
        ("Rect", doc::rect([120.0, 20.0, 190.0, 90.0])),
        ("P", p.into()),
    ]);
    let other = d.d.add_object(from_the_web);
    annot::attach(&mut d, p, other).unwrap();
    let a = input(t.path(), "a.pdf", &d.save().unwrap());
    let step = json!([{"op": "sanitise", "parts": ["attachments"]}]);
    let made = job(t.path(), vec![a], step).unwrap().remove(0);
    assert!(told(&made, "sanitised").unwrap().contains("video and sound"));
    let plain = String::from_utf8_lossy(&qpdf(&made, &["--json"])).into_owned();
    assert!(!plain.contains("RichMedia") && !plain.contains("clip.mp4"));
    assert!(plain.contains("/Screen"), "a player without a file inside stays");
}

#[test]
fn a_file_that_goes_in_a_later_step_is_not_said_to_have_moved() {
    let t = tempfile::tempdir().unwrap();
    let a = input(t.path(), "a.pdf", &sample().save().unwrap());
    let steps =
        json!([{"op": "flatten", "annotations": true, "forms": true}, {"op": "sanitise", "parts": ["attachments"]}]);
    let made = job(t.path(), vec![a], steps).unwrap().remove(0);
    assert!(told(&made, "sanitised").unwrap().contains("attachments"));
    assert_eq!(told(&made, "attachments-moved"), None);
}

/// The pages would have to be blurred for nothing, and the advice about their quality would not help.
#[test]
fn a_size_that_the_attached_files_exceed_alone_is_refused_with_the_reason() {
    let mut d = blank(1);
    // Numbers without a pattern, so that packing doesn't make them smaller.
    let mut n = 1u32;
    let noise: Vec<u8> = (0..60_000)
        .map(|_| {
            n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (n >> 24) as u8
        })
        .collect();
    let a = spec(&mut d, "big.bin", &noise);
    list(&mut d, vec![("big.bin", a)]);
    let source = d.save().unwrap();
    let t = tempfile::tempdir().unwrap();
    let step = json!([{"op": "compress-pdf", "preset": "reconstruct", "maxBytes": 20_000}]);
    let e = job(t.path(), vec![input(t.path(), "a.pdf", &source)], step).unwrap_err();
    assert!(e.to_string().contains("attached files alone"), "{e}");
}

/// Many descriptions can share one list with a long array in it, which is read once.
#[test]
fn a_long_list_shared_by_many_descriptions_is_read_once() {
    let mut d = blank(1);
    let long = Object::Array(vec![Object::Null; 200_000]);
    let shared = d.d.add_object(dict([("F", long)]));
    let all: Vec<Object> = (0..20_000)
        .map(|_| dict([("F", doc::text("a.txt")), ("EF", shared.into())]).into())
        .collect();
    let all = d.d.add_object(Object::Array(all));
    d.catalog_mut().unwrap().set("AF", all);
    let from = std::time::Instant::now();
    assert!(ff_pdf::attachments::held(&d).is_empty());
    ff_pdf::attachments::remove(&mut d).unwrap();
    assert!(from.elapsed().as_secs() < 15, "{:?}", from.elapsed());
}

/// Fonts and pictures can have the name that descriptions use for their content.
#[test]
fn cleaning_leaves_fonts_and_pictures_with_odd_names_alone() {
    let t = tempfile::tempdir().unwrap();
    let mut d = blank(1);
    let letters = d.add_stream(Dictionary::new(), b"/CIDInit /ProcSet findresource".to_vec());
    let font = d.d.add_object(dict([
        ("Type", doc::name("Font")),
        ("Subtype", doc::name("Type1")),
        ("BaseFont", doc::name("Helvetica")),
        ("ToUnicode", letters.into()),
    ]));
    let look = d.add_stream(
        dict([
            ("Subtype", doc::name("Form")),
            ("BBox", doc::rect([0.0, 0.0, 20.0, 20.0])),
        ]),
        b"1 0 0 rg 0 0 20 20 re f".to_vec(),
    );
    let p = d.page(0).unwrap();
    let parts = dict([
        (
            "Font",
            Object::Dictionary(dict([("EF", font.into()), ("F", font.into())])),
        ),
        (
            "XObject",
            Object::Dictionary(dict([("EF", look.into()), ("RF", look.into())])),
        ),
    ]);
    d.dict_mut(p).unwrap().set("Resources", parts);
    d.set_page_content(p, b"BT /EF 12 Tf 20 200 Td (Hello) Tj ET /EF Do".to_vec())
        .unwrap();
    let a = input(t.path(), "a.pdf", &d.save().unwrap());
    let step = json!([{"op": "sanitise", "parts": ["attachments"]}]);
    let made = job(t.path(), vec![a], step).unwrap().remove(0);
    let d = Doc::open(&std::fs::read(&made.file).unwrap(), None).unwrap();
    let parts = d.resources(d.page(0).unwrap());
    let font = d.sub(d.sub(&parts, "Font").unwrap(), "EF").unwrap();
    assert!(d.key(font, "ToUnicode").unwrap().as_stream().is_ok());
    let look = d.key(d.sub(&parts, "XObject").unwrap(), "EF").unwrap();
    assert!(!look.as_stream().unwrap().content.is_empty());
}

/// Rebuilding the pages as the only step has a way of its own, which said nothing about files in other places.
#[test]
fn files_in_other_places_are_named_when_pages_become_pictures() {
    let t = tempfile::tempdir().unwrap();
    let mut d = sample();
    // The second one has the same name as a file that stays.
    let mut assets = vec![];
    for n in ["clip.txt", "list.csv"] {
        let f = spec(&mut d, n, n.as_bytes());
        assets.extend([doc::text(n), f.into()]);
    }
    let assets = dict([("Assets", dict([("Names", Object::Array(assets))]).into())]);
    let clip = d.d.add_object(dict([
        ("Type", doc::name("Annot")),
        ("Subtype", doc::name("RichMedia")),
        ("Rect", doc::rect([50.0, 50.0, 90.0, 90.0])),
        ("RichMediaContent", assets.into()),
    ]));
    let p = d.page(0).unwrap();
    annot::attach(&mut d, p, clip).unwrap();
    let a = input(t.path(), "a.pdf", &d.save().unwrap());
    let step = json!({"op": "compress-pdf", "preset": "reconstruct"});
    for steps in [
        json!([step]),
        json!([{"op": "rotate-pages", "pages": "1", "degrees": 90}, step]),
    ] {
        let made = job(t.path(), vec![a.clone()], steps.clone()).unwrap().remove(0);
        let mut names = listed(&made);
        names.sort();
        assert_eq!(names, ["list.csv", "pinned.txt"], "{steps}");
        let gone: Vec<_> = told(&made, "attachments-left-out")
            .unwrap_or_default()
            .split(", ")
            .collect();
        assert!(
            gone.contains(&"clip.txt") && gone.contains(&"list.csv"),
            "{steps} {gone:?}"
        );
    }
}

#[test]
fn a_description_with_a_content_of_its_own_moves_along() {
    let t = tempfile::tempdir().unwrap();
    let mut d = blank(1);
    let a = spec(&mut d, "odd.txt", b"odd");
    let own = d.d.objects.remove(&a).unwrap();
    let own = lopdf::Stream::new(own.as_dict().unwrap().clone(), b"own".to_vec());
    d.d.objects.insert(a, Object::Stream(own));
    list(&mut d, vec![("odd.txt", a)]);
    let a = input(t.path(), "a.pdf", &d.save().unwrap());
    let made = job(t.path(), vec![a], everything(1)).unwrap().remove(0);
    let made = (listed(&made), content(&made, "odd.txt"));
    assert_eq!(made, (vec!["odd.txt".into()], b"odd".to_vec()));
}

/// Every name had to be tried from the first number on, which took longer with each file.
#[test]
fn many_long_names_that_begin_alike_take_little_time() {
    let t = tempfile::tempdir().unwrap();
    let mut d = blank(1);
    let mut names = vec![];
    for i in 0..MOST - 1 {
        let n = format!("{}{i:05}.txt", "n".repeat(300));
        let f = spec(&mut d, &n, b"x");
        names.extend([doc::text(&n), f.into()]);
    }
    let all = d.d.add_object(dict([("Names", Object::Array(names))]));
    let c = d.catalog_mut().unwrap();
    c.set("Names", dict([("EmbeddedFiles", all.into())]));
    let a = input(t.path(), "a.pdf", &d.save().unwrap());
    let start = std::time::Instant::now();
    let made = job(t.path(), vec![a], everything(1)).unwrap().remove(0);
    let took = start.elapsed();
    assert_eq!(listed(&made).len(), MOST - 1);
    assert!(took.as_secs() < 15, "{took:?}");
}

/// Thousands of files can share one name of many megabytes, which was copied for each of them.
#[test]
#[cfg(target_os = "linux")]
fn a_name_shared_by_thousands_of_files_takes_little_memory() {
    const ASK: &str = "FF_TEST_SHARED_NAME";
    let Some(dir) = std::env::var_os(ASK) else {
        // In a program of its own with a limit, so that a mistake can't take all the memory of the computer.
        let t = tempfile::tempdir().unwrap();
        let o = Command::new("sh")
            .args([
                "-c",
                "ulimit -v 4000000; exec \"$0\" --exact a_name_shared_by_thousands_of_files_takes_little_memory",
            ])
            .arg(std::env::current_exe().unwrap())
            .env(ASK, t.path())
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
        assert!(o.status.success() && said.contains("1 passed"), "{said}");
        return;
    };
    let dir = Path::new(&dir);
    let mut d = blank(2);
    let long = d.d.add_object(doc::text(&"n".repeat(8 << 20)));
    let mut names = vec![];
    for i in 0..MOST {
        if i < 3000 {
            let f = spec(&mut d, "x", b"x");
            let s = d.dict_mut(f).unwrap();
            s.set("F", long);
            s.set("UF", long);
        }
        names.extend([long.into(), Object::Reference((long.0 + 2 * (i as u32 % 3000) + 2, 0))]);
    }
    let all = d.d.add_object(dict([("Names", Object::Array(names))]));
    let c = d.catalog_mut().unwrap();
    c.set("Names", dict([("EmbeddedFiles", all.into())]));
    let a = input(dir, "a.pdf", &d.save().unwrap());
    let run = |steps| job(dir, vec![a.clone()], steps).unwrap().remove(0);
    run(json!([{"op": "rotate-pages", "pages": "1", "degrees": 90}]));
    run(json!([{"op": "repair-pdf"}]));
    let made = run(everything(1));
    assert!(told(&made, "attachments-renamed").unwrap().starts_with("nnn"));
}
