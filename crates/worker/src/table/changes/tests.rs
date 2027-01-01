use super::*;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
mod documents;
mod growth;
mod results;
#[test]
fn sorted_edits_remain_on_their_source_rows_and_save_all_data_even_when_filtered() {
    let dir = tempfile::tempdir().unwrap();
    let file = Input {
        path: dir.path().join("sale.csv"),
        name: "sale.csv".into(),
        ..Default::default()
    };
    let source = "Id,Count\n0001,2\n0002,8\n0003,5\n";
    std::fs::write(&file.path, source).unwrap();
    let mut session = Window::default();
    let p = json!({"view":true,"edits":[{"row":2,"column":2,"kind":"number","value":"1","style":{"bold":true,"format":"number"}}],
            "query":{"sort":[{"col":2,"desc":true,"number":true}]}});
    let state = session.run("table.change", &file, &p, None).unwrap();
    assert_eq!(state["dirty"], true);
    let draft = session.run("table.draft", &file, &json!({}), None).unwrap();
    assert_eq!(draft["edits"][0]["row"], 3);
    let cell = |s: &mut Window| s.run("table.cell", &file, &json!({"row":3,"column":2}), None).unwrap()["cell"].clone();
    assert_eq!(cell(&mut session)["raw"], "1");
    let bad_batch =
        json!({"edits":[{"row":2,"column":2,"kind":"text","value":"wrong"},{"row":0,"column":0,"kind":"clear"}]});
    assert!(session.run("table.change", &file, &bad_batch, None).is_err());
    assert_eq!(cell(&mut session)["raw"], "1");
    let state = session
        .run("table.history", &file, &json!({"act":"undo"}), None)
        .unwrap();
    assert_eq!(state["dirty"], false);
    assert_eq!(cell(&mut session)["raw"], "8");
    session
        .run("table.history", &file, &json!({"act":"redo"}), None)
        .unwrap();
    let out = dir.path().join("edited.xlsx");
    session
        .run(
            "table.save",
            &file,
            &json!({"query":{"filters":[{"col":2,"op":"equals","value":"5"}]}}),
            Some(&out),
        )
        .unwrap();
    let saved = Store::open(File::open(out).unwrap(), "copy.xlsx", "", &Default::default()).unwrap();
    assert_eq!(saved.rows(), 4);
    assert_eq!(saved.raw(2, 1), "1");
    assert!(saved.looks()[saved.details(2, 1).look].bold);
    assert_eq!(saved.raw(2, 0), "0002");
    assert_eq!(std::fs::read_to_string(file.path).unwrap(), source);
}
#[test]
fn converted_formulas_keep_physical_rows_and_their_array_ranges() {
    let dir = tempfile::tempdir().unwrap();
    let file = Input {
        path: dir.path().join("notes.csv"),
        name: "notes.csv".into(),
        ..Default::default()
    };
    let src = "Label,Qty,Double,Series\n\"two\nlines\",4,,\nOther,8,,\nLast,3,,\n";
    std::fs::write(&file.path, src).unwrap();
    let mut session = Window::default();
    let edits = json!({"edits":[
        {"row":4,"column":3,"kind":"formula","value":"=B4*2"},
        {"row":4,"column":4,"kind":"formula","value":"=SEQUENCE(2)"}
    ]});
    session.run("table.change", &file, &edits, None).unwrap();
    let out = dir.path().join("copy.xlsx");
    session.run("table.save", &file, &json!({}), Some(&out)).unwrap();
    let copy = Store::open(File::open(&out).unwrap(), "copy.xlsx", "", &Default::default()).unwrap();
    assert_eq!(copy.rows(), 5);
    assert_eq!(copy.raw(3, 1), "8");
    assert_eq!(copy.details(3, 2).formula.as_deref(), Some("B4*2"));
    assert_eq!(copy.raw(3, 2), "16");
    assert_eq!(copy.raw(4, 3), "2");
    // The entire array, including its non-formula cells, must remain protected.
    assert!(edit::run(
        &out,
        "copy.xlsx",
        &json!({"sheet":"Data","edits":[
            {"row":5,"column":4,"kind":"number","value":"99"}]}),
        None
    )
    .is_err());
    assert_eq!(std::fs::read_to_string(&file.path).unwrap(), src);
}
#[test]
fn a_range_formula_is_one_recoverable_step_and_cancel_discards_every_partial_value() {
    let dir = tempfile::tempdir().unwrap();
    let file = Input {
        path: dir.path().join("fill.csv"),
        name: "fill.csv".into(),
        ..Default::default()
    };
    std::fs::write(&file.path, format!("Price,Tax,Total\n{}", "4,3,\n".repeat(20000))).unwrap();
    let mut s = Window::default();
    s.run(
        "table.change",
        &file,
        &json!({"edits":[{"row":2,"column":3,"kind":"formula","value":"=A2*B2"}]}),
        None,
    )
    .unwrap();
    let range = json!({"operation":"fill","range":{"firstRow":2,"lastRow":20001,"firstColumn":3,"lastColumn":3}});
    let partial = s.run("table.change", &file, &range, None).unwrap();
    assert!(partial["progress"].as_u64().unwrap() > 0);
    s.run("table.change", &file, &json!({"operation":"cancelFill"}), None)
        .unwrap();
    let cell = |s: &mut Window| {
        s.run("table.cell", &file, &json!({"row":20001,"column":3}), None)
            .unwrap()["cell"]
            .clone()
    };
    assert_eq!(cell(&mut s)["raw"], "");
    let mut result = s.run("table.change", &file, &range, None).unwrap();
    while result.get("progress").is_some() {
        result = s
            .run("table.change", &file, &json!({"operation":"continueFill"}), None)
            .unwrap();
    }
    assert_eq!(cell(&mut s)["raw"], "12");
    assert_eq!(cell(&mut s)["formula"], "A20001*B20001");
    let draft = s.run("table.draft", &file, &json!({}), None).unwrap();
    assert_eq!(draft["edits"].as_array().unwrap().len(), 1);
    assert_eq!(draft["steps"].as_array().unwrap().len(), 1);
    let mut restored = Window::default();
    let mut p = draft;
    p["act"] = json!("restore");
    restored.run("table.history", &file, &p, None).unwrap();
    let out = dir.path().join("filled.xlsx");
    restored.run("table.save", &file, &json!({}), Some(&out)).unwrap();
    let copy = Store::open(File::open(out).unwrap(), "filled.xlsx", "", &Default::default()).unwrap();
    assert_eq!(copy.raw(20000, 2), "12");
    assert_eq!(copy.details(20000, 2).formula.as_deref(), Some("A20001*B20001"));
    s.run("table.history", &file, &json!({"act":"undo"}), None).unwrap();
    assert_eq!(cell(&mut s)["raw"], "");
}
#[test]
fn preview_and_replace_never_change_filtered_out_rows_or_execute_pasted_text() {
    let dir = tempfile::tempdir().unwrap();
    let file = Input {
        path: dir.path().join("text.csv"),
        name: "text.csv".into(),
        ..Default::default()
    };
    std::fs::write(&file.path, "Name,Id\nAlex   Bell,1\nAlex   Bell,2\n").unwrap();
    let mut s = Window::default();
    let mut params = json!({"operation":"previewClean","action":"spaces","column":1,"query":{"filters":[{"col":2,"op":"equals","value":"1"}]}});
    assert_eq!(s.run("table.change", &file, &params, None).unwrap()["count"], 1);
    assert!(s.run("table.draft", &file, &json!({}), None).unwrap()["edits"]
        .as_array()
        .unwrap()
        .is_empty());
    params["operation"] = json!("clean");
    s.run("table.change", &file, &params, None).unwrap();
    let response = s
        .run("table.window", &file, &json!({"rows":[2,3],"columns":[1]}), None)
        .unwrap();
    assert_eq!(response["data"][0]["values"][0], "Alex Bell");
    assert_eq!(response["data"][1]["values"][0], "Alex   Bell");
    s.run(
        "table.change",
        &file,
        &json!({"operation":"replace","needle":"Alex Bell","replace":"=A1"}),
        None,
    )
    .unwrap();
    let answer = s.run("table.cell", &file, &json!({"row":2,"column":1}), None).unwrap();
    assert_eq!(answer["cell"]["text"], "=A1");
    assert_eq!(answer["cell"]["formula"], Value::Null);
}
#[test]
fn sheet_steps_share_the_same_history_and_save_as_cell_changes() {
    let dir = tempfile::tempdir().unwrap();
    let file = Input {
        path: dir.path().join("blank.xlsx"),
        name: "blank.xlsx".into(),
        ..Default::default()
    };
    save::blank(File::create(&file.path).unwrap()).unwrap();
    let mut s = Window::default();
    let first = json!({"edits":[{"row":2,"column":3,"kind":"text","value":"Sell"}]});
    s.run("table.change", &file, &first, None).unwrap();
    let p = json!({"operation":"layout","step":{"op":"freeze","rows":1,"columns":2}});
    let state = s.run("table.change", &file, &p, None).unwrap();
    assert_eq!(state["steps"][0]["columns"], 2);
    s.run("table.history", &file, &json!({"act":"undo"}), None).unwrap();
    let draft = s.run("table.draft", &file, &json!({}), None).unwrap();
    assert_eq!(draft["steps"], json!([]));
    assert_eq!(draft["edits"], first["edits"]);
    s.run("table.history", &file, &json!({"act":"redo"}), None).unwrap();
    let out = dir.path().join("layout.xlsx");
    s.run("table.save", &file, &json!({}), Some(&out)).unwrap();
    let copy = Store::open(File::open(out).unwrap(), "layout.xlsx", "", &Default::default()).unwrap();
    assert_eq!(copy.raw(1, 2), "Sell");
    assert_eq!(copy.frozen_columns(), 2);
}
#[test]
fn links_and_comments_are_seen_moved_undone_and_saved() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base.xlsx");
    save::blank(File::create(&base).unwrap()).unwrap();
    let file = Input {
        path: base,
        name: "base.xlsx".into(),
        ..Default::default()
    };
    let mut s = Window::default();
    s.run("table.open", &file, &json!({}), None).unwrap();
    let step = |op: &str, row: usize, key: &str, text: &str| json!({"operation":"layout","step":{"op":op,"firstRow":row,"lastRow":row,"firstColumn":2,"lastColumn":2,key:text}});
    let mut link = step("link", 3, "address", "#Data!B9");
    link["edits"] =
        json!([{"row":3,"column":2,"kind":"text","value":"Go","style":{"underline":true,"colour":"#0563c1"}}]);
    s.run("table.change", &file, &link, None).unwrap();
    s.run("table.change", &file, &step("note", 3, "text", "Ask Kim"), None)
        .unwrap();
    let bad_link = step("link", 4, "address", "javascript:alert(1)");
    assert!(s.run("table.change", &file, &bad_link, None).is_err());
    let insert = json!({"operation":"layout","step":{"op":"insertRow","at":2}});
    s.run("table.change", &file, &insert, None).unwrap();
    let cell = |s: &mut Window, row: usize| {
        s.run("table.cell", &file, &json!({"row":row,"column":2}), None)
            .unwrap()
    };
    let seen = cell(&mut s, 4);
    assert_eq!(
        (&seen["link"], &seen["comment"]),
        (&json!("#Data!B10"), &json!("Ask Kim"))
    );
    assert_eq!(seen["style"]["underline"], true);
    let window = json!({"rows":[3,4],"columns":[1,2]});
    let data = s.run("table.window", &file, &window, None).unwrap();
    assert_eq!(
        (&data["data"][0]["notes"], &data["data"][1]["notes"]),
        (&json!([]), &json!([2]))
    );
    let window = json!({"rows":[4],"columns":[1,2],"remarks":true});
    let data = s.run("table.window", &file, &window, None).unwrap();
    assert_eq!(data["data"][0]["remarks"], json!({"2":"Ask Kim"}));
    let out = dir.path().join("out.xlsx");
    s.run("table.save", &file, &json!({}), Some(&out)).unwrap();
    let copy = Store::open(File::open(&out).unwrap(), "out.xlsx", "", &Default::default()).unwrap();
    assert_eq!(
        (copy.link(3, 1), copy.comment(3, 1)),
        (Some("#Data!B10"), Some("Ask Kim"))
    );
    assert_eq!(copy.raw(3, 1), "Go");
    // The link and the look of its words go in one step.
    for _ in 0..3 {
        s.run("table.history", &file, &json!({"act":"undo"}), None).unwrap();
    }
    let clear = cell(&mut s, 3);
    assert!(clear["link"].is_null() && clear["comment"].is_null() && clear["style"].is_null());
    assert_eq!(clear["cell"]["text"], "");
}
#[test]
fn rules_checks_and_protection_count_at_once_and_go_back_with_undo() {
    let dir = tempfile::tempdir().unwrap();
    let file = Input {
        path: dir.path().join("plan.xlsx"),
        name: "plan.xlsx".into(),
        ..Default::default()
    };
    save::blank(File::create(&file.path).unwrap()).unwrap();
    let mut s = Window::default();
    s.run("table.open", &file, &json!({}), None).unwrap();
    let change = |s: &mut Window, p: Value| s.run("table.change", &file, &p, None);
    let typed = |row: usize, column: usize, value: &str| json!({"edits":[{"row":row,"column":column,"kind":"number","value":value}]});
    let step = |op: &str, more: Value| {
        let mut step = json!({"op":op,"firstRow":1,"lastRow":4,"firstColumn":1,"lastColumn":1});
        for (k, v) in more.as_object().unwrap() {
            step[k] = v.clone();
        }
        json!({"operation":"layout","step":step})
    };
    for row in 1..=4 {
        change(&mut s, typed(row, 1, &(row * 10).to_string())).unwrap();
    }
    change(
        &mut s,
        step("colourRule", json!({"kind":"top","value":"1","fill":"#ff0000"})),
    )
    .unwrap();
    let tones = |s: &mut Window| {
        let window = json!({"rows":[1,2,3,4],"columns":[1]});
        let data = s.run("table.window", &file, &window, None).unwrap()["data"].clone();
        let list = data.as_array().unwrap().iter().map(|r| r["tones"]["1"]["fill"].clone());
        list.collect::<Vec<_>>()
    };
    assert_eq!(tones(&mut s), [json!(null), json!(null), json!(null), json!("#ff0000")]);
    // The colours follow the values at once.
    change(&mut s, typed(2, 1, "99")).unwrap();
    assert_eq!(tones(&mut s)[1], "#ff0000");
    assert_eq!(tones(&mut s)[3], json!(null));

    let check = json!({"kind":"whole","how":"between","from":"1","to":"100","message":"Up to 100"});
    change(&mut s, step("dataCheck", check)).unwrap();
    let said = change(&mut s, typed(1, 1, "500")).unwrap_err().to_string();
    assert!(said.contains("Up to 100"), "{said}");
    change(&mut s, typed(1, 1, "50")).unwrap();
    change(&mut s, typed(1, 2, "500")).unwrap();

    let open = json!({"edits":[{"row":1,"column":2,"style":{"locked":false}}]});
    change(&mut s, open).unwrap();
    let on = json!({"operation":"layout","step":{"op":"protect","on":true}});
    change(&mut s, on).unwrap();
    let guarded = |s: &mut Window| s.run("table.open", &file, &json!({}), None).unwrap()["aside"]["protected"] == true;
    assert!(guarded(&mut s));
    assert!(change(&mut s, typed(2, 1, "5"))
        .unwrap_err()
        .to_string()
        .contains("protected"));
    for refused in [
        json!({"operation":"layout","step":{"op":"insertRow","at":1}}),
        json!({"operation":"paste","row":1,"column":2,"text":"1\t2","formulas":false}),
        json!({"operation":"clean","action":"spaces","column":1}),
        json!({"operation":"replace","needle":"50","replace":"60"}),
    ] {
        assert!(change(&mut s, refused.clone()).is_err(), "{refused}");
    }
    change(&mut s, typed(1, 2, "7")).unwrap();
    let cell = |s: &mut Window, row: usize, column: usize| {
        s.run("table.cell", &file, &json!({"row":row,"column":column}), None)
            .unwrap()
    };
    assert_eq!(
        (&cell(&mut s, 1, 2)["open"], &cell(&mut s, 1, 1)["open"]),
        (&json!(true), &json!(false))
    );

    let draft = s.run("table.draft", &file, &json!({}), None).unwrap();
    let out = dir.path().join("out.xlsx");
    s.run("table.save", &file, &json!({}), Some(&out)).unwrap();
    let copy = Store::open(File::open(&out).unwrap(), "out.xlsx", "", &Default::default()).unwrap();
    assert!(copy.protected() && copy.unlocked(0, 1) && !copy.unlocked(0, 0));
    assert_eq!((copy.raw(1, 0), copy.raw(0, 1)), ("99", "7"));
    assert_eq!(copy.tones().len(), 1);
    assert!(copy.check_typed(0, 0, "number", "101").is_err());

    // A recovered workbook has the same rules again.
    let mut back = Window::default();
    let mut p = draft;
    p["act"] = json!("restore");
    back.run("table.history", &file, &p, None).unwrap();
    assert!(change(&mut back, typed(2, 1, "5")).is_err());
    assert_eq!(cell(&mut back, 1, 2)["cell"]["raw"], "7");

    let undo = |s: &mut Window| s.run("table.history", &file, &json!({"act":"undo"}), None).unwrap();
    undo(&mut s);
    undo(&mut s);
    assert!(!guarded(&mut s));
    change(&mut s, typed(2, 1, "5")).unwrap();
    while guarded(&mut s) || s.run("table.open", &file, &json!({}), None).unwrap()["state"]["canUndo"] == true {
        undo(&mut s);
    }
    assert_eq!(cell(&mut s, 4, 1)["cell"]["raw"], "");
    assert!(tones(&mut s).iter().all(Value::is_null));
    change(&mut s, typed(1, 1, "500")).unwrap();
}
/// A workbook on the disk and a window that shows it.
fn shown_book(dir: &Path, bytes: Option<Vec<u8>>) -> (Input, Window) {
    let file = Input {
        path: dir.join("plan.xlsx"),
        name: "plan.xlsx".into(),
        ..Default::default()
    };
    match bytes {
        Some(bytes) => std::fs::write(&file.path, bytes).unwrap(),
        None => save::blank(File::create(&file.path).unwrap()).unwrap(),
    }
    let mut s = Window::default();
    s.run("table.open", &file, &json!({}), None).unwrap();
    (file, s)
}
#[test]
fn everything_after_a_working_copy_can_be_done_again() {
    let dir = tempfile::tempdir().unwrap();
    let (file, mut s) = shown_book(dir.path(), None);
    let typed = |row: usize, value: &str| json!({"edits":[{"row":row,"column":1,"kind":"number","value":value}]});
    let name = |name: &str| json!({"operation":"layout","step":{"op":"name","name":name,"area":[1,1,2,1]}});
    let changes = [
        typed(1, "1"),
        name("One"),
        typed(2, "2"),
        typed(3, "3"),
        name("Two"),
        typed(4, "4"),
    ];
    for p in &changes {
        s.run("table.change", &file, p, None).unwrap();
    }
    let act = |s: &mut Window, act: &str| s.run("table.history", &file, &json!({"act":act}), None).unwrap();
    let state = |s: &mut Window| {
        let open = s.run("table.open", &file, &json!({}), None).unwrap();
        let cell = |row: usize| json!({"row":row,"column":1});
        let raw = |row: usize| s.run("table.cell", &file, &cell(row), None).unwrap()["cell"]["raw"].clone();
        let cells: Vec<_> = (1..=4).map(raw).collect();
        (
            cells,
            open["aside"]["names"].as_array().unwrap().len(),
            open["state"]["canRedo"] == true,
        )
    };
    let full = (vec![json!("1"), json!("2"), json!("3"), json!("4")], 2, false);
    assert_eq!(state(&mut s), full);
    for _ in 0..2 {
        for _ in &changes {
            act(&mut s, "undo");
        }
        assert_eq!(state(&mut s), (vec![json!(""); 4], 0, true));
        for _ in &changes {
            act(&mut s, "redo");
        }
        assert_eq!(state(&mut s), full);
    }
    // A new change takes the place of what could be done again.
    for _ in 0..5 {
        act(&mut s, "undo");
    }
    s.run("table.change", &file, &typed(1, "9"), None).unwrap();
    assert!(!state(&mut s).2);
}
#[test]
fn an_edit_that_is_too_old_to_be_undone_is_not_lost_with_a_working_copy() {
    let dir = tempfile::tempdir().unwrap();
    let (file, mut s) = shown_book(dir.path(), None);
    let name = json!({"operation":"layout","step":{"op":"name","name":"One","area":[1,1,2,1]}});
    s.run("table.change", &file, &name, None).unwrap();
    for row in 1..=201 {
        let p = json!({"edits":[{"row":row,"column":1,"kind":"number","value":"7"}]});
        s.run("table.change", &file, &p, None).unwrap();
    }
    let mut left = json!({"canUndo":true});
    while left["canUndo"] == true {
        left = s.run("table.history", &file, &json!({"act":"undo"}), None).unwrap();
    }
    let cell = s.run("table.cell", &file, &json!({"row":1,"column":1}), None).unwrap();
    assert_eq!((&left["stages"], &cell["cell"]["raw"]), (&json!(1), &json!("7")));
}
#[test]
fn the_last_working_copy_that_fits_can_still_be_restored() {
    let dir = tempfile::tempdir().unwrap();
    let (file, mut s) = shown_book(dir.path(), None);
    let name =
        |n: usize| json!({"operation":"layout","step":{"op":"name","name":format!("Name_{n}"),"area":[1,1,2,1]}});
    let mut made = 0;
    let said = loop {
        match s.run("table.change", &file, &name(made), None) {
            Ok(_) => made += 1,
            Err(e) => break e.to_string(),
        }
        assert!(made <= STAGES);
    };
    assert!(said.contains("Save a copy"), "{said}");
    assert!(made >= STAGES - 1);
    // Other changes go on.
    let p = json!({"edits":[{"row":1,"column":1,"kind":"number","value":"7"}]});
    s.run("table.change", &file, &p, None).unwrap();
    let mut draft = s.run("table.draft", &file, &json!({}), None).unwrap();
    draft["act"] = json!("restore");
    let mut back = Window::default();
    back.run("table.history", &file, &draft, None).unwrap();
    let open = back.run("table.open", &file, &json!({}), None).unwrap();
    assert_eq!(open["aside"]["names"].as_array().unwrap().len(), made);
}
const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
/// Two sheets and a drawing with a picture on the first.
fn drawn_book(second: &str) -> Vec<u8> {
    made_book(
        r#"<drawing r:id="d"/>"#,
        &format!("<sheetData>{second}</sheetData>"),
        "",
    )
}
/// Two sheets, with what comes after the cells of the first one, the second one, and the names of the workbook.
fn made_book(first: &str, second: &str, names: &str) -> Vec<u8> {
    let cells = r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><v>2</v></c></row><row r="2"><c r="A2"><v>3</v></c><c r="B2"><v>4</v></c></row></sheetData>"#;
    made_sheets(cells.to_owned() + first, second, names)
}
fn made_sheets(first: String, second: &str, names: &str) -> Vec<u8> {
    let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let rels = |list: &[(&str, &str, &str)]| {
        let one = |(id, kind, to): &(&str, &str, &str)| {
            format!(r#"<Relationship Id="{id}" Type="{rel}/{kind}" Target="{to}"/>"#)
        };
        format!(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{}</Relationships>"#,
            list.iter().map(one).collect::<String>()
        )
    };
    let drawing = r#"<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing"><xdr:oneCellAnchor><xdr:pic><xdr:nvPicPr><xdr:cNvPr id="90" name="Logo"/></xdr:nvPicPr></xdr:pic></xdr:oneCellAnchor></xdr:wsDr>"#;
    let styles = r#"<fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="1"><fill><patternFill patternType="none"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/></cellXfs>"#;
    let kind = "application/vnd.openxmlformats-officedocument";
    let types = format!(
        r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="{kind}.spreadsheetml.sheet.main+xml"/></Types>"#
    );
    let part = |name: &str, text: String| (name.to_owned(), text.into_bytes());
    ff_convert::ooxml::package(&[
            part("[Content_Types].xml", types),
            part("_rels/.rels", rels(&[("a", "officeDocument", "xl/workbook.xml")])),
            part(
                "xl/workbook.xml",
                format!(r#"<workbook xmlns="{MAIN}" xmlns:r="{rel}"><sheets><sheet name="Data" sheetId="1" r:id="a"/><sheet name="More" sheetId="2" r:id="b"/></sheets>{names}</workbook>"#),
            ),
            part(
                "xl/_rels/workbook.xml.rels",
                rels(&[
                    ("a", "worksheet", "worksheets/sheet1.xml"),
                    ("b", "worksheet", "worksheets/sheet2.xml"),
                    ("c", "styles", "styles.xml"),
                ]),
            ),
            part("xl/styles.xml", format!(r#"<styleSheet xmlns="{MAIN}">{styles}</styleSheet>"#)),
            part(
                "xl/worksheets/sheet1.xml",
                format!(r#"<worksheet xmlns="{MAIN}" xmlns:r="{rel}">{first}</worksheet>"#),
            ),
            part("xl/worksheets/_rels/sheet1.xml.rels", rels(&[("d", "drawing", "../drawings/drawing1.xml")])),
            part("xl/drawings/drawing1.xml", drawing.to_owned()),
            part("xl/drawings/_rels/drawing1.xml.rels", rels(&[])),
            part(
                "xl/worksheets/sheet2.xml",
                format!(r#"<worksheet xmlns="{MAIN}">{second}</worksheet>"#),
            ),
        ])
        .unwrap()
}
#[test]
fn a_new_chart_gets_a_number_after_the_pictures_of_the_sheet() {
    let dir = tempfile::tempdir().unwrap();
    let (file, mut s) = shown_book(dir.path(), Some(drawn_book("")));
    let range = json!({"firstRow":1,"firstColumn":1,"lastRow":2,"lastColumn":2});
    let p = json!({"rows":[],"columns":[],"suggest":range});
    let made = s.run("table.window", &file, &p, None).unwrap();
    assert_eq!(made["suggested"]["id"], 91);
}
#[test]
fn a_workbook_that_is_written_while_it_is_read_refuses_what_it_cannot_save() {
    let dir = tempfile::tempdir().unwrap();
    let (file, mut s) = shown_book(dir.path(), Some(drawn_book(&" ".repeat(33 << 20))));
    let one = |op: &str, more: Value| {
        let mut step = json!({"op":op,"firstRow":1,"lastRow":1,"firstColumn":1,"lastColumn":1});
        for (k, v) in more.as_object().unwrap() {
            step[k] = v.clone();
        }
        json!({"operation":"layout","step":step})
    };
    let look = json!({"kind":"Column","title":"","firstRow":1,"lastRow":2,"firstColumn":1,"lastColumn":2,"names":false,"labels":false});
    let place = json!({"row":4,"column":1,"width":300,"height":200});
    for refused in [
        one("link", json!({"address":"https://example.com"})),
        one("note", json!({"text":"Hello"})),
        json!({"operation":"layout","step":{"op":"chart","id":91,"place":place,"look":look}}),
        json!({"operation":"layout","step":{"op":"insertColumn","at":1}}),
        json!({"operation":"layout","step":{"op":"renameSheet","name":"New"}}),
        one("dataCheck", json!({"kind":"whole","how":"equal","from":"1"})),
    ] {
        let said = s.run("table.change", &file, &refused, None).unwrap_err().to_string();
        assert!(said.contains("ordinary size"), "{said}");
    }
    let p = json!({"edits":[{"row":1,"column":1,"kind":"number","value":"7"}]});
    assert_eq!(s.run("table.change", &file, &p, None).unwrap()["large"], true);
    // The picture on this sheet would stay where it is while the rows below it move.
    let row = json!({"operation":"layout","step":{"op":"insertRow","at":2}});
    let said = s.run("table.change", &file, &row, None).unwrap_err().to_string();
    assert!(said.contains("other parts of it"), "{said}");
    let row = json!({"operation":"layout","step":{"op":"hideRow","at":2}});
    s.run("table.change", &file, &row, None).unwrap();
    let out = dir.path().join("out.xlsx");
    s.run("table.save", &file, &json!({}), Some(&out)).unwrap();
    let copy = Store::open(File::open(&out).unwrap(), "out.xlsx", "Data", &Default::default()).unwrap();
    assert_eq!((copy.raw(0, 0), copy.raw(1, 1)), ("7", "4"));
    assert_eq!(copy.hidden_rows(), [2]);
}
#[test]
fn a_suggested_chart_fits_the_cells_it_is_for() {
    let look = |text: &str, area: [usize; 4]| {
        let dir = tempfile::tempdir().unwrap();
        let file = Input {
            path: dir.path().join("a.xlsx"),
            name: "a.xlsx".into(),
            ..Default::default()
        };
        save::blank(File::create(&file.path).unwrap()).unwrap();
        let mut s = Window::default();
        s.run("table.open", &file, &json!({}), None).unwrap();
        let paste = json!({"operation":"paste","row":1,"column":1,"text":text,"formulas":false});
        s.run("table.change", &file, &paste, None).unwrap();
        let [a, b, c, d] = area;
        let range = json!({"firstRow":a,"firstColumn":b,"lastRow":c,"lastColumn":d});
        let p = json!({"rows":[],"columns":[],"suggest":range});
        s.run("table.window", &file, &p, None)
            .map(|r| r["suggested"]["look"].clone())
    };
    let text = "City\tVisits\nCork\t10\nGalway\t20\nTotal\t30";
    // One cell stands for the table around it, and the sum stays out.
    let one = look(text, [2, 1, 2, 1]).unwrap();
    assert_eq!(one["kind"], "Column");
    assert_eq!(one["title"], "Visits");
    assert_eq!((&one["firstRow"], &one["lastRow"]), (&json!(1), &json!(3)));
    assert_eq!((&one["firstColumn"], &one["lastColumn"]), (&json!(1), &json!(2)));
    let years = "Year\tVisits\n2021\t10\n2022\t20\n2023\t30";
    assert_eq!(look(years, [1, 1, 4, 2]).unwrap()["kind"], "Line");
    let points = "x\ty\n1\t2\n2\t4\n3\t5\n4\t9\n5\t11";
    assert_eq!(look(points, [1, 1, 6, 2]).unwrap()["kind"], "Scatter");
    let long = "Name\tn\nA rather long name here\t1\nShort\t2";
    assert_eq!(look(long, [1, 1, 3, 2]).unwrap()["kind"], "Bar");
    assert!(look("a\tb\nc\td", [1, 1, 2, 2]).is_err());
}
#[test]
fn unsaved_changes_feed_formulas_on_a_second_sheet() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base.xlsx");
    save::blank(File::create(&base).unwrap()).unwrap();
    let file = Input {
        path: dir.path().join("two.xlsx"),
        name: "two.xlsx".into(),
        ..Default::default()
    };
    edit::run(
        &base,
        "base.xlsx",
        &json!({"sheet":"Data","edits":[],"steps":[{"op":"copySheet","name":"Other"}]}),
        Some(&file.path),
    )
    .unwrap();
    let mut s = Window::default();
    s.run(
        "table.change",
        &file,
        &json!({"sheet":"Data","edits":[{"row":2,"column":1,"kind":"number","value":"7"}]}),
        None,
    )
    .unwrap();
    s.run(
        "table.change",
        &file,
        &json!({"sheet":"Other","edits":[{"row":2,"column":2,"kind":"formula","value":"=Data!A2*3"}]}),
        None,
    )
    .unwrap();
    let cell = |s: &mut Window| {
        s.run("table.cell", &file, &json!({"sheet":"Other","row":2,"column":2}), None)
            .unwrap()["cell"]["text"]
            .clone()
    };
    assert_eq!(cell(&mut s), "21");
    s.run(
        "table.change",
        &file,
        &json!({"sheet":"Data","edits":[{"row":2,"column":1,"kind":"number","value":"4"}]}),
        None,
    )
    .unwrap();
    assert_eq!(cell(&mut s), "12");
}
#[test]
fn two_hundred_steps_and_closed_worker_never_silently_save_an_unedited_copy() {
    let dir = tempfile::tempdir().unwrap();
    let file = Input {
        path: dir.path().join("ids.csv"),
        name: "ids.csv".into(),
        ..Default::default()
    };
    std::fs::write(&file.path, "Code\n001\n").unwrap();
    let mut s = Window::default();
    for n in 1..=201 {
        let p = json!({"edits":[{"row":2,"column":1,"kind":"text","value":format!("n{n}")}]});
        s.run("table.change", &file, &p, None).unwrap();
    }
    for _ in 0..200 {
        s.run("table.history", &file, &json!({"act":"undo"}), None).unwrap();
    }
    assert_eq!(
        s.run("table.cell", &file, &json!({"row":2,"column":1}), None).unwrap()["cell"]["text"],
        "n1"
    );
    assert!(s.run("table.history", &file, &json!({"act":"undo"}), None).is_err());
    assert!(Window::default()
        .run(
            "table.save",
            &file,
            &json!({"revision":1}),
            Some(&dir.path().join("copy.xlsx"))
        )
        .is_err());
}

#[test]
fn p1_insert_row_then_type_newrow_matches_screen_and_saved_file() {
    let dir = tempfile::tempdir().unwrap();
    let file = Input {
        path: dir.path().join("customers.xlsx"),
        name: "customers.xlsx".into(),
        ..Default::default()
    };
    save::blank(File::create(&file.path).unwrap()).unwrap();
    // Seed customers via edit::run into the original file.
    let seeded = dir.path().join("seeded.xlsx");
    edit::run(
        &file.path,
        "customers.xlsx",
        &json!({"sheet":"Data","edits":[
            {"row":1,"column":1,"kind":"text","value":"Id"},
            {"row":1,"column":2,"kind":"text","value":"Customer"},
            {"row":2,"column":1,"kind":"text","value":"1"},
            {"row":2,"column":2,"kind":"text","value":"Alice"},
            {"row":3,"column":1,"kind":"text","value":"2"},
            {"row":3,"column":2,"kind":"text","value":"Bob"},
            {"row":4,"column":1,"kind":"text","value":"3"},
            {"row":4,"column":2,"kind":"text","value":"Carol"},
            {"row":5,"column":1,"kind":"text","value":"4"},
            {"row":5,"column":2,"kind":"text","value":"Dave"},
        ]}),
        Some(&seeded),
    )
    .unwrap();
    let input = Input {
        path: seeded,
        name: "customers.xlsx".into(),
        ..Default::default()
    };
    let mut s = Window::default();
    s.run(
        "table.change",
        &input,
        &json!({"operation":"layout","step":{"op":"insertRow","at":3}}),
        None,
    )
    .unwrap();
    s.run(
        "table.change",
        &input,
        &json!({"edits":[{"row":3,"column":2,"kind":"text","value":"NEWROW"}]}),
        None,
    )
    .unwrap();
    let cell = |s: &mut Window, r, c| {
        s.run("table.cell", &input, &json!({"row":r,"column":c}), None).unwrap()["cell"]["raw"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert_eq!(cell(&mut s, 2, 2), "Alice");
    assert_eq!(cell(&mut s, 3, 2), "NEWROW");
    assert_eq!(cell(&mut s, 4, 2), "Bob");
    assert_eq!(cell(&mut s, 5, 2), "Carol");
    assert_eq!(cell(&mut s, 6, 2), "Dave");

    let out = dir.path().join("copy1.xlsx");
    s.run("table.save", &input, &json!({}), Some(&out)).unwrap();
    let saved = Store::open(File::open(&out).unwrap(), "copy1.xlsx", "", &Default::default()).unwrap();
    assert_eq!(saved.raw(1, 1), "Alice");
    assert_eq!(saved.raw(2, 1), "NEWROW");
    assert_eq!(saved.raw(3, 1), "Bob");
    assert_eq!(saved.raw(4, 1), "Carol");
    assert_eq!(saved.raw(5, 1), "Dave");
}

#[test]
fn p1_edit_b5_then_insert_row_above_3_moves_edit_to_b6_on_screen_and_file() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base.xlsx");
    save::blank(File::create(&base).unwrap()).unwrap();
    let seeded = dir.path().join("seeded.xlsx");
    edit::run(
        &base,
        "customers.xlsx",
        &json!({"sheet":"Data","edits":[
            {"row":1,"column":1,"kind":"text","value":"Id"},
            {"row":1,"column":2,"kind":"text","value":"Customer"},
            {"row":2,"column":2,"kind":"text","value":"Alice"},
            {"row":3,"column":2,"kind":"text","value":"Bob"},
            {"row":4,"column":2,"kind":"text","value":"Carol"},
            {"row":5,"column":2,"kind":"text","value":"Dave"},
        ]}),
        Some(&seeded),
    )
    .unwrap();
    let input = Input {
        path: seeded,
        name: "customers.xlsx".into(),
        ..Default::default()
    };
    let mut s = Window::default();
    s.run(
        "table.change",
        &input,
        &json!({"edits":[{"row":5,"column":2,"kind":"text","value":"EDITED"}]}),
        None,
    )
    .unwrap();
    s.run(
        "table.change",
        &input,
        &json!({"operation":"layout","step":{"op":"insertRow","at":3}}),
        None,
    )
    .unwrap();
    let cell = |s: &mut Window, r, c| {
        s.run("table.cell", &input, &json!({"row":r,"column":c}), None).unwrap()["cell"]["raw"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert_eq!(cell(&mut s, 2, 2), "Alice");
    assert_eq!(cell(&mut s, 3, 2), "");
    assert_eq!(cell(&mut s, 4, 2), "Bob");
    assert_eq!(cell(&mut s, 5, 2), "Carol");
    assert_eq!(cell(&mut s, 6, 2), "EDITED");

    let out = dir.path().join("copy2.xlsx");
    s.run("table.save", &input, &json!({}), Some(&out)).unwrap();
    let saved = Store::open(File::open(&out).unwrap(), "copy2.xlsx", "", &Default::default()).unwrap();
    assert_eq!(saved.raw(1, 1), "Alice");
    assert_eq!(saved.raw(2, 1), "");
    assert_eq!(saved.raw(3, 1), "Bob");
    assert_eq!(saved.raw(4, 1), "Carol");
    assert_eq!(saved.raw(5, 1), "EDITED");

    // Undo insertRow: EDITED returns to row 5.
    s.run("table.history", &input, &json!({"act":"undo"}), None).unwrap();
    assert_eq!(cell(&mut s, 5, 2), "EDITED");
    assert_eq!(cell(&mut s, 4, 2), "Carol");
    // Redo insertRow: EDITED moves back to row 6.
    s.run("table.history", &input, &json!({"act":"redo"}), None).unwrap();
    assert_eq!(cell(&mut s, 6, 2), "EDITED");
    assert_eq!(cell(&mut s, 5, 2), "Carol");
}

#[test]
fn p1_new_spreadsheet_type_table_then_insert_delete_row_and_column() {
    let dir = tempfile::tempdir().unwrap();
    let file = Input {
        path: dir.path().join("Untitled.xlsx"),
        name: "Untitled.xlsx".into(),
        ..Default::default()
    };
    save::blank(File::create(&file.path).unwrap()).unwrap();
    let mut s = Window::default();
    s.run(
        "table.change",
        &file,
        &json!({"edits":[
            {"row":1,"column":1,"kind":"text","value":"Item"},
            {"row":1,"column":2,"kind":"text","value":"Price"},
            {"row":2,"column":1,"kind":"text","value":"Pen"},
            {"row":2,"column":2,"kind":"number","value":"10"},
            {"row":3,"column":1,"kind":"text","value":"Book"},
            {"row":3,"column":2,"kind":"number","value":"25"},
        ]}),
        None,
    )
    .unwrap();
    s.run(
        "table.change",
        &file,
        &json!({"operation":"layout","step":{"op":"insertRow","at":2}}),
        None,
    )
    .unwrap();
    let cell = |s: &mut Window, r, c| {
        s.run("table.cell", &file, &json!({"row":r,"column":c}), None).unwrap()["cell"]["raw"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert_eq!(cell(&mut s, 1, 1), "Item");
    assert_eq!(cell(&mut s, 2, 1), "");
    assert_eq!(cell(&mut s, 3, 1), "Pen");
    assert_eq!(cell(&mut s, 4, 1), "Book");
    assert_eq!(cell(&mut s, 4, 2), "25");

    s.run(
        "table.change",
        &file,
        &json!({"operation":"layout","step":{"op":"insertColumn","at":2}}),
        None,
    )
    .unwrap();
    assert_eq!(cell(&mut s, 1, 1), "Item");
    assert_eq!(cell(&mut s, 1, 2), "");
    assert_eq!(cell(&mut s, 1, 3), "Price");
    assert_eq!(cell(&mut s, 3, 1), "Pen");
    assert_eq!(cell(&mut s, 3, 3), "10");

    let out = dir.path().join("new-saved.xlsx");
    s.run("table.save", &file, &json!({}), Some(&out)).unwrap();
    let saved = Store::open(File::open(&out).unwrap(), "new-saved.xlsx", "", &Default::default()).unwrap();
    assert_eq!(saved.raw(0, 0), "Item");
    assert_eq!(saved.raw(0, 1), "");
    assert_eq!(saved.raw(0, 2), "Price");
    assert_eq!(saved.raw(2, 0), "Pen");
    assert_eq!(saved.raw(2, 2), "10");
    assert_eq!(saved.raw(3, 0), "Book");
    assert_eq!(saved.raw(3, 2), "25");
}

#[derive(Clone)]
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn pick(&mut self, n: usize) -> usize {
        (self.next() as usize) % n
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Model {
    rows: Vec<Vec<String>>,
    hidden_rows: Vec<bool>,
    hidden_cols: Vec<bool>,
}
impl Model {
    fn from_rows(rows: Vec<Vec<String>>) -> Self {
        let h = rows.len();
        let w = rows.first().map_or(0, Vec::len);
        Self {
            rows,
            hidden_rows: vec![false; h],
            hidden_cols: vec![false; w],
        }
    }
    fn visible_rows(&self) -> Vec<usize> {
        self.hidden_rows
            .iter()
            .enumerate()
            .filter_map(|(i, &h)| (!h).then_some(i))
            .collect()
    }
    fn visible_cols(&self) -> Vec<usize> {
        self.hidden_cols
            .iter()
            .enumerate()
            .filter_map(|(i, &h)| (!h).then_some(i))
            .collect()
    }
    fn set(&mut self, r1: usize, c1: usize, val: String) {
        if let Some(row) = self.rows.get_mut(r1 - 1) {
            if let Some(cell) = row.get_mut(c1 - 1) {
                *cell = val;
            }
        }
    }
    fn insert_row(&mut self, at1: usize) {
        let w = self.rows.first().map_or(0, Vec::len);
        self.rows.insert(at1 - 1, vec![String::new(); w]);
        self.hidden_rows.insert(at1 - 1, false);
    }
    fn delete_row(&mut self, at1: usize) {
        self.rows.remove(at1 - 1);
        self.hidden_rows.remove(at1 - 1);
    }
    fn move_row(&mut self, at1: usize, to1: usize) {
        let r = self.rows.remove(at1 - 1);
        let h = self.hidden_rows.remove(at1 - 1);
        self.rows.insert(to1 - 1, r);
        self.hidden_rows.insert(to1 - 1, h);
    }
    fn insert_col(&mut self, at1: usize) {
        for row in &mut self.rows {
            row.insert(at1 - 1, String::new());
        }
        self.hidden_cols.insert(at1 - 1, false);
    }
    fn delete_col(&mut self, at1: usize) {
        for row in &mut self.rows {
            row.remove(at1 - 1);
        }
        self.hidden_cols.remove(at1 - 1);
    }
    fn move_col(&mut self, at1: usize, to1: usize) {
        for row in &mut self.rows {
            let v = row.remove(at1 - 1);
            row.insert(to1 - 1, v);
        }
        let h = self.hidden_cols.remove(at1 - 1);
        self.hidden_cols.insert(to1 - 1, h);
    }
}

fn seed_xlsx(path: &Path, sheets: &[(&str, &[Vec<String>])]) {
    let base = path.with_extension("base.xlsx");
    save::blank(File::create(&base).unwrap()).unwrap();
    let mut cur = base.clone();
    if sheets.len() > 1 {
        let mut steps = Vec::new();
        for (name, _) in &sheets[1..] {
            steps.push(json!({"op":"addSheet","name":name}));
        }
        let next = path.with_extension("sheets.xlsx");
        edit::run(
            &cur,
            "seed.xlsx",
            &json!({"sheet":"Data","edits":[],"steps":steps}),
            Some(&next),
        )
        .unwrap();
        cur = next;
    }
    let mut batch = Vec::new();
    for (name, rows) in sheets {
        let mut edits = Vec::new();
        for (r, row) in rows.iter().enumerate() {
            for (c, val) in row.iter().enumerate() {
                if !val.is_empty() {
                    edits.push(json!({"row":r+1,"column":c+1,"kind":"text","value":val}));
                }
            }
        }
        batch.push(json!({"sheet":name,"edits":edits}));
    }
    let params = if batch.len() == 1 {
        batch.remove(0)
    } else {
        json!({"sheets":batch})
    };
    edit::run(&cur, "seed.xlsx", &params, Some(path)).unwrap();
}

fn check_matches(what: &str, session: &mut Window, input: &Input, sheet: &str, model: &Model, save_to: Option<&Path>) {
    let vr = model.visible_rows();
    let vc = model.visible_cols();
    // Ask for the same rectangle the page would, in view coordinates. Even after all
    // the insertions in a sequence this fits in a single window.
    let rows: Vec<_> = (1..=vr.len()).collect();
    let columns: Vec<_> = (1..=vc.len()).collect();
    let got = session
        .run(
            "table.window",
            input,
            &json!({"sheet":sheet,"rows":rows,"columns":columns}),
            None,
        )
        .unwrap_or_else(|e| panic!("{what} window fail: {e}"));
    let data = got["data"].as_array().unwrap();
    assert_eq!(data.len(), vr.len(), "{what} row count");
    for (vi, &mr) in vr.iter().enumerate() {
        let values = data[vi]["values"].as_array().unwrap();
        assert_eq!(values.len(), vc.len(), "{what} column count");
        for (vj, &mc) in vc.iter().enumerate() {
            let cell = values[vj].as_str().unwrap();
            let want = &model.rows[mr][mc];
            assert_eq!(
                cell,
                want,
                "{what} GRID mismatch at sheet={sheet} view=({},{}) src=({},{})",
                vi + 1,
                vj + 1,
                mr + 1,
                mc + 1
            );
        }
    }
    // A window scrolled to the last cell must use the same view coordinates after edits.
    if let (Some(&mr), Some(&mc)) = (vr.last(), vc.last()) {
        let corner = session
            .run(
                "table.window",
                input,
                &json!({"sheet":sheet,"rows":[vr.len()],"columns":[vc.len()]}),
                None,
            )
            .unwrap_or_else(|e| panic!("{what} scrolled window fail: {e}"));
        assert_eq!(
            corner["data"][0]["values"][0], model.rows[mr][mc],
            "{what} scrolled cell"
        );
    }
    if let Some(out) = save_to {
        match session.run("table.save", input, &json!({}), Some(out)) {
            Ok(_) => {}
            Err(e) if e.to_string().contains("Make an edit before saving a workbook.") => {
                // All earlier steps were undone, leaving no unsaved edits or layout steps.
                return;
            }
            Err(e) => panic!("{what} save unexpectedly refused: {e}"),
        }
        let saved = Store::open(File::open(out).unwrap(), "save.xlsx", sheet, &Default::default())
            .unwrap_or_else(|e| panic!("{what} reopen fail: {e}"));
        for (mr, row) in model.rows.iter().enumerate() {
            for (mc, want) in row.iter().enumerate() {
                let got = saved.raw(mr, mc);
                assert_eq!(
                    got,
                    want,
                    "{what} SAVED mismatch at sheet={sheet} cell=({},{})",
                    mr + 1,
                    mc + 1
                );
            }
        }
        let mut want_hr: Vec<usize> = model
            .hidden_rows
            .iter()
            .enumerate()
            .filter_map(|(i, &h)| h.then_some(i + 1))
            .collect();
        let mut got_hr = saved.hidden_rows().to_vec();
        want_hr.sort_unstable();
        got_hr.sort_unstable();
        assert_eq!(got_hr, want_hr, "{what} hidden_rows mismatch");
        let mut want_hc: Vec<usize> = model
            .hidden_cols
            .iter()
            .enumerate()
            .filter_map(|(i, &h)| h.then_some(i + 1))
            .collect();
        let mut got_hc = saved.hidden_columns().to_vec();
        want_hc.sort_unstable();
        got_hc.sort_unstable();
        assert_eq!(got_hc, want_hc, "{what} hidden_cols mismatch");
        let _ = std::fs::remove_file(out);
    }
}

#[test]
fn p1_five_hundred_random_sequences_match_model_grid_and_saved_file() {
    let dir = tempfile::tempdir().unwrap();
    let small_path = dir.path().join("small.xlsx");
    let small_rows = vec![
        vec!["Id".into(), "Name".into(), "City".into(), "Note".into()],
        vec!["1".into(), "Alice".into(), "Cork".into(), "a".into()],
        vec!["2".into(), "Bob".into(), "Dublin".into(), "b".into()],
        vec!["3".into(), "Carol".into(), "Galway".into(), "c".into()],
        vec!["4".into(), "Dave".into(), "Athens".into(), "d".into()],
        vec!["5".into(), "Eve".into(), "Limerick".into(), "e".into()],
    ];
    seed_xlsx(&small_path, &[("Data", &small_rows)]);

    let two_path = dir.path().join("two.xlsx");
    let second_rows = vec![
        vec!["Key".into(), "Val".into()],
        vec!["X".into(), "10".into()],
        vec!["Y".into(), "20".into()],
        vec!["Z".into(), "30".into()],
    ];
    seed_xlsx(&two_path, &[("Data", &small_rows), ("Other", &second_rows)]);

    let blank_path = dir.path().join("Untitled.xlsx");
    save::blank(File::create(&blank_path).unwrap()).unwrap();

    let master_seed: u64 = std::env::var("P1_SEED")
        .ok()
        .and_then(|s| {
            let t = s.trim();
            t.strip_prefix("0x")
                .map_or_else(|| t.parse().ok(), |hex| u64::from_str_radix(hex, 16).ok())
        })
        .unwrap_or(0x5EED_0001_u64);
    let total_seqs: usize = std::env::var("P1_SEQS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(500);
    let mut master = Rng(master_seed);
    // The seeds are drawn in one order, so a sequence stays the same however many run side by side.
    let seeds: Vec<u64> = (0..total_seqs).map(|_| master.next()).collect();
    let next = AtomicUsize::new(0);
    let ok_sequences = AtomicUsize::new(0);
    let saved_checks = AtomicUsize::new(0);
    let refused_expected = AtomicUsize::new(0);

    let work = || loop {
        let seq = next.fetch_add(1, Relaxed);
        let Some(&seq_seed) = seeds.get(seq) else { break };
        let mut rng = Rng(seq_seed);
        let mode = seq % 3;
        let (label, input, sheets_init): (&str, Input, Vec<(&str, Model)>) = match mode {
            0 => (
                "small",
                Input {
                    path: small_path.clone(),
                    name: "small.xlsx".into(),
                    ..Default::default()
                },
                vec![("Data", Model::from_rows(small_rows.clone()))],
            ),
            1 => {
                let blank_rows = vec![vec![String::new(); 6]; 1000];
                (
                    "new",
                    Input {
                        path: blank_path.clone(),
                        name: "Untitled.xlsx".into(),
                        ..Default::default()
                    },
                    vec![("Data", Model::from_rows(blank_rows))],
                )
            }
            _ => (
                "two",
                Input {
                    path: two_path.clone(),
                    name: "two.xlsx".into(),
                    ..Default::default()
                },
                vec![
                    ("Data", Model::from_rows(small_rows.clone())),
                    ("Other", Model::from_rows(second_rows.clone())),
                ],
            ),
        };
        let mut models: BTreeMap<String, Model> = sheets_init.into_iter().map(|(n, m)| (n.to_owned(), m)).collect();
        let mut history: BTreeMap<String, Vec<Model>> = BTreeMap::new();
        let mut future: BTreeMap<String, Vec<Model>> = BTreeMap::new();
        for name in models.keys() {
            history.insert(name.clone(), Vec::new());
            future.insert(name.clone(), Vec::new());
        }
        let mut session = Window::default();
        let sheet_names: Vec<String> = models.keys().cloned().collect();
        let mut changed = false;

        let steps = 8 + rng.pick(7);
        for step in 0..steps {
            let sname = sheet_names[rng.pick(sheet_names.len())].clone();
            let model = models.get_mut(&sname).unwrap();
            let vr = model.visible_rows();
            let vc = model.visible_cols();
            let active_h = if mode == 1 { 8.min(vr.len()) } else { vr.len() };
            let active_w = if mode == 1 { 5.min(vc.len()) } else { vc.len() };
            if active_h == 0 || active_w == 0 {
                continue;
            }
            let op = rng.pick(13);
            match op {
                0 | 1 => {
                    // Type text, number, date, or formatted value at a visible cell.
                    let vr_i = rng.pick(active_h);
                    let vc_j = rng.pick(active_w);
                    let (kind, val, want, style) = match rng.pick(4) {
                        0 => {
                            let v = format!("v{seq}_{step}");
                            ("text", v.clone(), v, json!(null))
                        }
                        1 => {
                            let v = format!("{}", 10 + (rng.next() % 900));
                            ("number", v.clone(), v, json!({"bold":true}))
                        }
                        2 => {
                            let v = format!("2024-0{}-{:02}", 1 + (rng.next() % 9), 1 + (rng.next() % 28));
                            ("date", v.clone(), v, json!(null))
                        }
                        _ => {
                            let v = format!("fmt{seq}_{step}");
                            ("text", v.clone(), v, json!({"fill":"#ffeebb","italic":true}))
                        }
                    };
                    let mut edit = json!({"row":vr_i+1,"column":vc_j+1,"kind":kind,"value":val});
                    if !style.is_null() {
                        edit["style"] = style;
                    }
                    let req = json!({"sheet":sname,"view":true,"edits":[edit]});
                    match session.run("table.change", &input, &req, None) {
                        Ok(_) => {
                            history.get_mut(&sname).unwrap().push(model.clone());
                            future.get_mut(&sname).unwrap().clear();
                            model.set(vr[vr_i] + 1, vc[vc_j] + 1, want);
                            changed = true;
                        }
                        Err(e) => {
                            let msg = e.to_string();
                            if msg.contains("list") || msg.contains("merged") || msg.contains("protected") {
                                refused_expected.fetch_add(1, Relaxed);
                            } else {
                                panic!("seed={seq_seed} step={step} {label} type unexpectedly refused: {msg}");
                            }
                        }
                    }
                }
                2 => {
                    // Paste a small 2x2 block of visible cells.
                    if active_h >= 2 && active_w >= 2 {
                        let r0 = rng.pick(active_h - 1);
                        let c0 = rng.pick(active_w - 1);
                        let mut edits = Vec::new();
                        let mut updates = Vec::new();
                        for dr in 0..2 {
                            for dc in 0..2 {
                                let val = format!("p{seq}_{step}_{dr}{dc}");
                                edits.push(json!({"row":r0+dr+1,"column":c0+dc+1,"kind":"text","value":val}));
                                updates.push((vr[r0 + dr] + 1, vc[c0 + dc] + 1, val));
                            }
                        }
                        if session
                            .run(
                                "table.change",
                                &input,
                                &json!({"sheet":sname,"view":true,"edits":edits}),
                                None,
                            )
                            .is_ok()
                        {
                            history.get_mut(&sname).unwrap().push(model.clone());
                            future.get_mut(&sname).unwrap().clear();
                            for (r1, c1, val) in updates {
                                model.set(r1, c1, val);
                            }
                            changed = true;
                        }
                    }
                }
                3 => {
                    // Insert row.
                    let at = 1 + rng.pick(active_h);
                    let src_at = vr[at - 1] + 1;
                    let req = json!({"sheet":sname,"operation":"layout","step":{"op":"insertRow","at":src_at}});
                    if session.run("table.change", &input, &req, None).is_ok() {
                        history.get_mut(&sname).unwrap().push(model.clone());
                        future.get_mut(&sname).unwrap().clear();
                        model.insert_row(src_at);
                        changed = true;
                    }
                }
                4 => {
                    // Delete row (keep >= 2 rows).
                    if model.rows.len() > 2 && active_h >= 2 {
                        let at = 2 + rng.pick(active_h - 1);
                        let src_at = vr[at - 1] + 1;
                        let req = json!({"sheet":sname,"operation":"layout","step":{"op":"deleteRow","at":src_at}});
                        if session.run("table.change", &input, &req, None).is_ok() {
                            history.get_mut(&sname).unwrap().push(model.clone());
                            future.get_mut(&sname).unwrap().clear();
                            model.delete_row(src_at);
                            changed = true;
                        }
                    }
                }
                5 => {
                    // Move row.
                    if model.rows.len() > 2 && active_h >= 2 {
                        let a = 1 + rng.pick(active_h);
                        let b = 1 + rng.pick(active_h);
                        if a != b {
                            let src_a = vr[a - 1] + 1;
                            let src_b = vr[b - 1] + 1;
                            let req = json!({"sheet":sname,"operation":"layout","step":{"op":"moveRow","at":src_a,"to":src_b}});
                            if session.run("table.change", &input, &req, None).is_ok() {
                                history.get_mut(&sname).unwrap().push(model.clone());
                                future.get_mut(&sname).unwrap().clear();
                                model.move_row(src_a, src_b);
                                changed = true;
                            }
                        }
                    }
                }
                6 => {
                    // Insert or delete column (keep >= 2 cols).
                    if mode != 1 && rng.pick(2) == 0 && model.rows[0].len() < 8 {
                        let at = 1 + rng.pick(active_w);
                        let src_at = vc[at - 1] + 1;
                        let req = json!({"sheet":sname,"operation":"layout","step":{"op":"insertColumn","at":src_at}});
                        if session.run("table.change", &input, &req, None).is_ok() {
                            history.get_mut(&sname).unwrap().push(model.clone());
                            future.get_mut(&sname).unwrap().clear();
                            model.insert_col(src_at);
                            changed = true;
                        }
                    } else if mode != 1 && rng.pick(2) == 0 && model.rows[0].len() >= 2 && active_w >= 2 {
                        let a = 1 + rng.pick(active_w);
                        let b = 1 + rng.pick(active_w);
                        if a != b {
                            let src_a = vc[a - 1] + 1;
                            let src_b = vc[b - 1] + 1;
                            let req = json!({"sheet":sname,"operation":"layout","step":{"op":"moveColumn","at":src_a,"to":src_b}});
                            if session.run("table.change", &input, &req, None).is_ok() {
                                history.get_mut(&sname).unwrap().push(model.clone());
                                future.get_mut(&sname).unwrap().clear();
                                model.move_col(src_a, src_b);
                                changed = true;
                            }
                        }
                    } else if mode != 1 && model.rows[0].len() > 2 && active_w >= 2 {
                        let at = 1 + rng.pick(active_w);
                        let src_at = vc[at - 1] + 1;
                        let req = json!({"sheet":sname,"operation":"layout","step":{"op":"deleteColumn","at":src_at}});
                        if session.run("table.change", &input, &req, None).is_ok() {
                            history.get_mut(&sname).unwrap().push(model.clone());
                            future.get_mut(&sname).unwrap().clear();
                            model.delete_col(src_at);
                            changed = true;
                        }
                    }
                }
                7 => {
                    // Hide / unhide row.
                    if rng.pick(2) == 0 && active_h >= 2 {
                        let at = 2 + rng.pick(active_h - 1);
                        let src_at = vr[at - 1] + 1;
                        let req = json!({"sheet":sname,"operation":"layout","step":{"op":"hideRow","at":src_at}});
                        if session.run("table.change", &input, &req, None).is_ok() {
                            history.get_mut(&sname).unwrap().push(model.clone());
                            future.get_mut(&sname).unwrap().clear();
                            model.hidden_rows[src_at - 1] = true;
                            changed = true;
                        }
                    } else if model.hidden_rows.iter().any(|&h| h) {
                        let req = json!({"sheet":sname,"operation":"layout","step":{"op":"unhideRow"}});
                        if session.run("table.change", &input, &req, None).is_ok() {
                            history.get_mut(&sname).unwrap().push(model.clone());
                            future.get_mut(&sname).unwrap().clear();
                            model.hidden_rows.fill(false);
                            changed = true;
                        }
                    }
                }
                8 => {
                    // Undo.
                    if let Some(prev) = history.get_mut(&sname).unwrap().pop() {
                        session
                            .run("table.history", &input, &json!({"sheet":sname,"act":"undo"}), None)
                            .unwrap_or_else(|e| panic!("seed={seq_seed} step={step} {label} undo fail: {e}"));
                        future.get_mut(&sname).unwrap().push(model.clone());
                        *model = prev;
                    }
                }
                9 => {
                    // Redo.
                    if let Some(next) = future.get_mut(&sname).unwrap().pop() {
                        session
                            .run("table.history", &input, &json!({"sheet":sname,"act":"redo"}), None)
                            .unwrap_or_else(|e| panic!("seed={seq_seed} step={step} {label} redo fail: {e}"));
                        history.get_mut(&sname).unwrap().push(model.clone());
                        *model = next;
                    }
                }
                10 => {
                    // Colour rule on a visible 2-row range (must always succeed and not alter cell text).
                    if active_h >= 2 {
                        let r0 = rng.pick(active_h - 1);
                        let c0 = rng.pick(active_w);
                        let sr1 = vr[r0] + 1;
                        let sr2 = vr[r0 + 1] + 1;
                        let sc = vc[c0] + 1;
                        if sr2 >= sr1 {
                            let req = json!({
                                "sheet": sname,
                                "operation": "layout",
                                "step": {
                                    "op": "colourRule",
                                    "firstRow": sr1,
                                    "lastRow": sr2,
                                    "firstColumn": sc,
                                    "lastColumn": sc,
                                    "kind": "greater",
                                    "value": "5",
                                    "fill": "#ffeebb"
                                }
                            });
                            match session.run("table.change", &input, &req, None) {
                                Ok(_) => {
                                    history.get_mut(&sname).unwrap().push(model.clone());
                                    future.get_mut(&sname).unwrap().clear();
                                    changed = true;
                                }
                                Err(e) => {
                                    panic!("seed={seq_seed} step={step} {label} colourRule refused: {e}");
                                }
                            }
                        }
                    }
                }
                11 => {
                    // Dropdown list on a single visible cell (does not alter existing cell text).
                    let r0 = rng.pick(active_h);
                    let c0 = rng.pick(active_w);
                    let sr = vr[r0] + 1;
                    let sc = vc[c0] + 1;
                    let req = json!({
                        "sheet": sname,
                        "operation": "layout",
                        "step": {
                            "op": "choiceList",
                            "firstRow": sr,
                            "lastRow": sr,
                            "firstColumn": sc,
                            "lastColumn": sc,
                            "values": ["Yes", "No"]
                        }
                    });
                    match session.run("table.change", &input, &req, None) {
                        Ok(_) => {
                            history.get_mut(&sname).unwrap().push(model.clone());
                            future.get_mut(&sname).unwrap().clear();
                            changed = true;
                        }
                        Err(e) => {
                            let msg = e.to_string();
                            if msg.contains("already has a validation rule") {
                                refused_expected.fetch_add(1, Relaxed);
                            } else {
                                panic!("seed={seq_seed} step={step} {label} choiceList refused: {msg}");
                            }
                        }
                    }
                }
                _ => {
                    // Freeze pane at a safe row/column (does not alter cell text).
                    let fr = rng.pick(2);
                    let fc = rng.pick(2);
                    let req = json!({"sheet":sname,"operation":"layout","step":{"op":"freeze","rows":fr,"columns":fc}});
                    match session.run("table.change", &input, &req, None) {
                        Ok(_) => {
                            history.get_mut(&sname).unwrap().push(model.clone());
                            future.get_mut(&sname).unwrap().clear();
                            changed = true;
                        }
                        Err(e) => {
                            panic!("seed={seq_seed} step={step} {label} freeze refused: {e}");
                        }
                    }
                }
            }
            if mode != 1 {
                let check_save = changed && step == steps - 1;
                check_matches(
                    &format!("seed={seq_seed} step={step} {label}"),
                    &mut session,
                    &input,
                    &sname,
                    model,
                    check_save
                        .then(|| dir.path().join(format!("save-{seq_seed}-{step}.xlsx")))
                        .as_deref(),
                );
                if check_save {
                    saved_checks.fetch_add(1, Relaxed);
                }
            }
        }
        if mode == 1 && changed {
            let model = models.get("Data").unwrap();
            let mut trimmed = model.clone();
            trimmed.rows.truncate(12);
            trimmed.hidden_rows.truncate(12);
            for r in &mut trimmed.rows {
                r.truncate(6);
            }
            trimmed.hidden_cols.truncate(6);
            check_matches(
                &format!("seed={seq_seed} step={steps} {label}"),
                &mut session,
                &input,
                "Data",
                &trimmed,
                Some(&dir.path().join(format!("save-{seq_seed}-{steps}.xlsx"))),
            );
            saved_checks.fetch_add(1, Relaxed);
        }
        ok_sequences.fetch_add(1, Relaxed);
    };
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(1, |n| n.get().min(4)) {
            s.spawn(work);
        }
    });
    let (ok_sequences, saved_checks, refused_expected) = (
        ok_sequences.into_inner(),
        saved_checks.into_inner(),
        refused_expected.into_inner(),
    );
    assert_eq!(ok_sequences, total_seqs);
    println!(
            "P1 random sequences passed: {ok_sequences}/{total_seqs} (master_seed={master_seed:#x}, saved_checks={saved_checks}, expected_refusals={refused_expected})"
        );
}

#[test]
fn groups_on_the_screen_are_the_groups_of_the_saved_file() {
    let dir = tempfile::tempdir().unwrap();
    let text = (1..13).fold(String::new(), |all, i| all + &format!("a{i},{i},c{i},d{i},e{i},f{i}\n"));
    let input = |name: &str| Input {
        path: dir.path().join(name),
        name: name.into(),
        ..Default::default()
    };
    let (csv, file, out) = (input("a.csv"), input("a.xlsx"), input("b.xlsx"));
    std::fs::write(&csv.path, text).unwrap();
    let mut first = Window::default();
    let p = json!({"edits":[{"row":1,"column":1,"kind":"text","value":"a"}]});
    first.run("table.change", &csv, &p, None).unwrap();
    first.run("table.save", &csv, &json!({}), Some(&file.path)).unwrap();
    // What a person sees: the groups, and which rows and columns are there.
    let seen = |of: &Input, s: &mut Window| {
        let open = s.run("table.open", of, &json!({}), None).unwrap();
        let text = |r: usize, s: &mut Window| {
            let p = json!({"rows":[r],"columns":[1],"full":true});
            s.run("table.window", of, &p, None).unwrap()["data"][0]["source"].clone()
        };
        let rows: Vec<_> = (1..=open["rows"].as_u64().unwrap() as usize)
            .map(|r| text(r, s))
            .collect();
        (open["aside"]["groups"].clone(), rows, open["sourceColumns"].clone())
    };
    let mut n = 7u64;
    let mut pick = |most: usize| {
        n = n
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (n >> 33) as usize % most
    };
    let (mut done, mut folded) = (0, 0);
    for _ in 0..60 {
        let mut s = Window::default();
        let mut before = vec![];
        for _ in 0..12 {
            let (groups, ..) = seen(&file, &mut s);
            let rows = pick(2) == 0;
            let list = groups[if rows { "rows" } else { "columns" }]
                .as_array()
                .unwrap()
                .clone();
            let (a, b) = (pick(6) + 1, pick(6) + 1);
            let name = |op: &str| format!("{op}{}", if rows { "Row" } else { "Column" });
            let step = match pick(8) {
                0 => json!({"op":name("insert"),"at":a}),
                1 => json!({"op":name("delete"),"at":a}),
                2 => json!({"op":name("move"),"at":a,"to":b}),
                3 => json!({"op":"group","rows":rows,"first":a.min(b),"last":a.max(b),"off":true}),
                4 | 5 => json!({"op":"group","rows":rows,"first":a.min(b),"last":a.max(b)}),
                _ if list.is_empty() => continue,
                _ => {
                    let g = &list[pick(list.len())];
                    folded += 1;
                    json!({"op":"fold","rows":rows,"first":g["first"],"last":g["last"],"closed":g["folded"] != true})
                }
            };
            let state = seen(&file, &mut s);
            // Some are refused, such as a row that is moved out of a folded group. Then nothing changes.
            match s.run("table.change", &file, &json!({"operation":"layout","step":step}), None) {
                Ok(_) => {
                    before.push(state);
                    done += 1;
                }
                Err(_) => {
                    assert_eq!(seen(&file, &mut s), state, "{step}");
                    continue;
                }
            }
            s.run("table.save", &file, &json!({}), Some(&out.path)).unwrap();
            // An empty last row or column is not counted any more in the copy.
            let (copy, here) = (seen(&out, &mut Window::default()), seen(&file, &mut s));
            assert_eq!(copy.0, here.0, "{step}");
            let both = |a: &[Value], b: &[Value]| {
                let most = a.last().and_then(Value::as_u64).min(b.last().and_then(Value::as_u64));
                let upto = |l: &[Value]| l.iter().filter(|n| n.as_u64() <= most).cloned().collect::<Vec<_>>();
                assert_eq!(upto(a), upto(b), "{step}");
            };
            both(&copy.1, &here.1);
            both(copy.2.as_array().unwrap(), here.2.as_array().unwrap());
        }
        for state in before.iter().rev() {
            s.run("table.history", &file, &json!({"act":"undo"}), None).unwrap();
            assert_eq!(&seen(&file, &mut s), state);
        }
    }
    assert!(done > 300 && folded > 50, "{done} {folded}");
}
#[test]
fn tables_on_the_screen_are_the_tables_of_the_saved_file() {
    let dir = tempfile::tempdir().unwrap();
    let input = |name: &str| Input {
        path: dir.path().join(name),
        name: name.into(),
        ..Default::default()
    };
    let (csv, file, out) = (input("a.csv"), input("a.xlsx"), input("b.xlsx"));
    std::fs::write(
        &csv.path,
        "Title,,,,\nMore,,,,\nName,Day,2026,,Sum\nAnn,2,3,4,5\nBen,2,3,4,5\nCara,2,3,4,5\n",
    )
    .unwrap();
    let mut first = Window::default();
    let p = json!({"edits":[{"row":1,"column":1,"kind":"text","value":"Title"}]});
    first.run("table.change", &csv, &p, None).unwrap();
    first.run("table.save", &csv, &json!({}), Some(&file.path)).unwrap();
    // The tables with the words that the cells of their headings show.
    let seen = |of: &Input, s: &mut Window| {
        let open = s.run("table.open", of, &json!({}), None).unwrap();
        let list = open["aside"]["tables"]["list"].clone();
        let mut heads = vec![];
        for t in list.as_array().unwrap() {
            let n = |i: usize| t["area"][i].as_u64().unwrap();
            let columns: Vec<u64> = (n(1)..=n(3)).collect();
            let p = json!({"rows":[n(0)],"columns":columns});
            let row = s.run("table.window", of, &p, None).unwrap()["data"][0].clone();
            assert_eq!(row["values"], t["columns"]);
            heads.push(row["values"].clone());
        }
        (list, heads)
    };
    let layout =
        |s: &mut Window, step: Value| s.run("table.change", &file, &json!({"operation":"layout","step":step}), None);
    let kind = |s: &mut Window, kind: &str, value: &str, column: usize| {
        let p = json!({"edits":[{"row":3,"column":column,"kind":kind,"value":value}]});
        s.run("table.change", &file, &p, None)
    };
    let mut s = Window::default();
    s.run("table.open", &file, &json!({}), None).unwrap();
    // One cell stands for all filled cells around it.
    let one = json!({"op":"table","firstRow":5,"firstColumn":3,"lastRow":5,"lastColumn":3});
    layout(&mut s, one).unwrap();
    let (list, heads) = seen(&file, &mut s);
    assert_eq!(list[0]["area"], json!([3, 1, 6, 5]));
    assert_eq!(heads[0], json!(["Name", "Day", "2026", "Column4", "Sum"]));
    let p = json!({"rows":[3, 4, 1],"columns":[1]});
    let under = s.run("table.window", &file, &p, None).unwrap()["data"].clone();
    assert_eq!(under[0]["under"]["1"]["bold"], true);
    assert!(under[1]["under"]["1"]["fill"].is_string() && under[2]["under"]["1"].is_null());
    // A heading is a word, there is one for each column, and no two are the same.
    kind(&mut s, "number", "2027", 3).unwrap();
    for (k, v) in [("text", "NAME"), ("text", ""), ("clear", ""), ("formula", "=1+1")] {
        assert!(kind(&mut s, k, v, 2).is_err(), "{k} {v}");
    }
    let merge = json!({"op":"merge","firstRow":4,"firstColumn":1,"lastRow":4,"lastColumn":2});
    assert!(layout(&mut s, merge).is_err());
    s.run("table.save", &file, &json!({}), Some(&out.path)).unwrap();
    assert_eq!(seen(&out, &mut Window::default()).1[0][2], "2027");
    // Whatever is changed after that, the copy has the tables that are on the screen.
    let mut n = 11u64;
    let mut pick = |most: usize| {
        n = n
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (n >> 33) as usize % most
    };
    let mut done = 0;
    for _ in 0..12 {
        let mut s = Window::default();
        let mut before = vec![];
        for _ in 0..12 {
            let (list, _) = seen(&file, &mut s);
            let (a, b, c, d) = (pick(8) + 1, pick(6) + 1, pick(8) + 1, pick(6) + 1);
            let area = json!([a.min(c), b.min(d), a.max(c), b.max(d)]);
            let name = list[pick(2)]["name"].clone();
            let step = match pick(10) {
                0 => json!({"op":"insertRow","at":a}),
                1 => json!({"op":"deleteRow","at":a}),
                2 => json!({"op":"insertColumn","at":b}),
                3 => json!({"op":"deleteColumn","at":b}),
                4 => json!({"op":"moveColumn","at":b,"to":d}),
                5 => json!({"op":"moveRow","at":a,"to":c}),
                6 if name.is_string() => json!({"op":"changeTable","table":name,"area":area}),
                7 if name.is_string() => json!({"op":"dropTable","table":name}),
                _ => json!({"op":"table","firstRow":area[0],"firstColumn":area[1],"lastRow":area[2],
                        "lastColumn":area[3]}),
            };
            let state = seen(&file, &mut s);
            if layout(&mut s, step.clone()).is_err() {
                assert_eq!(seen(&file, &mut s), state, "{step}");
                continue;
            }
            before.push(state);
            done += 1;
            s.run("table.save", &file, &json!({}), Some(&out.path)).unwrap();
            assert_eq!(seen(&out, &mut Window::default()), seen(&file, &mut s), "{step}");
        }
        for state in before.iter().rev() {
            s.run("table.history", &file, &json!({"act":"undo"}), None).unwrap();
            assert_eq!(&seen(&file, &mut s), state);
        }
    }
    assert!(done > 50, "{done}");
}
#[test]
fn a_new_row_in_a_group_of_a_very_large_sheet_belongs_to_it() {
    let dir = tempfile::tempdir().unwrap();
    let row = |n: usize| {
        let level = if (5..=8).contains(&n) {
            r#" outlineLevel="1""#
        } else {
            ""
        };
        format!(r#"<row r="{n}"{level}><c r="A{n}"><v>{n}</v></c></row>"#)
    };
    let data: String = (1..12).map(row).collect();
    let input = Input {
        path: dir.path().join("big.xlsx"),
        name: "big.xlsx".into(),
        ..Default::default()
    };
    // The other sheet makes the file so large that it is written while it is read.
    let much = format!("<sheetData>{}</sheetData>", " ".repeat(33 << 20));
    let book = made_sheets(format!("<sheetData>{data}</sheetData>"), &much, "");
    std::fs::write(&input.path, book).unwrap();
    let out = dir.path().join("out.xlsx");
    let mut s = Window::default();
    s.run("table.open", &input, &json!({}), None).unwrap();
    let step = json!({"operation":"layout","step":{"op":"insertRow","at":6}});
    s.run("table.change", &input, &step, None).unwrap();
    s.run("table.save", &input, &json!({}), Some(&out)).unwrap();
    let copy = Store::open(File::open(&out).unwrap(), "out.xlsx", "", &Default::default()).unwrap();
    let groups: Vec<_> = copy.groups(true).iter().map(|g| (g.first, g.last)).collect();
    assert_eq!(groups, [(5, 9)]);
    let fold = json!({"operation":"layout","step":{"op":"fold","rows":true,"first":5,"last":9,"closed":true}});
    let said = s.run("table.change", &input, &fold, None).unwrap_err().to_string();
    assert!(said.contains("ordinary size"), "{said}");
}
#[test]
fn tick_boxes_are_kept_by_every_way_to_save() {
    let dir = tempfile::tempdir().unwrap();
    let input = |name: &str| Input {
        path: dir.path().join(name),
        name: name.into(),
        ..Default::default()
    };
    let change = |from: &Input, to: &Input, edits: Value| {
        let mut s = Window::default();
        s.run("table.change", from, &json!({"edits":edits}), None).unwrap();
        let drawn = s.run("table.window", from, &json!({"rows":[2],"columns":[2]}), None);
        s.run("table.save", from, &json!({}), Some(&to.path)).unwrap();
        drawn.unwrap()["data"][0].clone()
    };
    let boxes = |of: &Input| {
        let store = Store::open(File::open(&of.path).unwrap(), &of.name, "", &Default::default()).unwrap();
        let looks = store.looks();
        let cells = (1..4).map(|r| store.details(r, 1));
        cells
            .map(|c| (c.kind == ff_core::SheetKind::Boolean && looks[c.look].tick).then_some(c.text))
            .collect::<Vec<_>>()
    };
    let [on, off] = ["TRUE", "FALSE"].map(|s| Some(s.to_owned()));
    let tick =
        |row: usize, value: &str| json!({"row":row,"column":2,"kind":"boolean","value":value,"style":{"tick":true}});
    // A sheet of more than 50,000 rows is written while it is read.
    for rows in [4, 50_005] {
        let (csv, plain, first, second) = (
            input("list.csv"),
            input("plain.xlsx"),
            input("first.xlsx"),
            input("second.xlsx"),
        );
        let text = (1..rows).fold("Task,Done\n".to_owned(), |all, i| all + &format!("{i},\n"));
        std::fs::write(&csv.path, text).unwrap();
        let drawn = change(&csv, &first, json!([tick(2, "TRUE")]));
        assert_eq!(drawn["extra"]["2"]["tick"], true);
        assert_eq!(boxes(&first), [on.clone(), None, None]);
        // The second file says already what a tick box is, and this one does not.
        change(
            &first,
            &second,
            json!([tick(3, "FALSE"), {"row":4,"column":2,"kind":"boolean","value":"TRUE"}]),
        );
        assert_eq!(boxes(&second), [on.clone(), off.clone(), None]);
        change(
            &csv,
            &plain,
            json!([{"row":3,"column":2,"kind":"boolean","value":"TRUE","style":{"bold":true}}]),
        );
        change(
            &plain,
            &first,
            json!([tick(2, "FALSE"), {"row":3,"column":2,"style":{"tick":true}}]),
        );
        assert_eq!(boxes(&first), [off.clone(), on.clone(), None]);
        // Without its box a cell shows its value again.
        change(&first, &second, json!([{"row":2,"column":2,"style":{"tick":false}}]));
        assert_eq!(boxes(&second), [None, on.clone(), None]);
        change(&first, &second, json!([{"row":3,"column":2,"style":{"reset":true}}]));
        assert_eq!(boxes(&second), [off.clone(), None, None]);
    }
}
#[test]
fn p1b_large_streaming_workbook_edits_layout_undo_redo_save_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("huge.csv");
    let mut csv = String::from("Id,Name,Amount\n");
    for i in 1..=50_005 {
        csv.push_str(&format!("{i},User{i},{}\n", i % 100));
    }
    std::fs::write(&src, csv).unwrap();
    let base_xlsx = dir.path().join("huge.xlsx");
    let mut converter = Window::default();
    let src_in = Input {
        path: src,
        name: "huge.csv".into(),
        ..Default::default()
    };
    converter
        .run(
            "table.change",
            &src_in,
            &json!({"edits":[{"row":2,"column":3,"kind":"number","value":"1"}]}),
            None,
        )
        .unwrap();
    converter
        .run("table.save", &src_in, &json!({}), Some(&base_xlsx))
        .unwrap();

    let huge_in = Input {
        path: base_xlsx,
        name: "huge.xlsx".into(),
        ..Default::default()
    };
    let mut s = Window::default();
    // Edit row 5 before inserting row 3 -> must shift to row 6 on screen and in saved file.
    s.run(
        "table.change",
        &huge_in,
        &json!({"edits":[{"row":5,"column":2,"kind":"text","value":"SHIFTED"}]}),
        None,
    )
    .unwrap();
    // Insert row above row 3.
    s.run(
        "table.change",
        &huge_in,
        &json!({"operation":"layout","step":{"op":"insertRow","at":3}}),
        None,
    )
    .unwrap();
    // Type NEWROW into the newly inserted row 3.
    s.run(
        "table.change",
        &huge_in,
        &json!({"edits":[{"row":3,"column":2,"kind":"text","value":"NEWROW"}]}),
        None,
    )
    .unwrap();
    let cell = |s: &mut Window, r, c| {
        s.run("table.cell", &huge_in, &json!({"row":r,"column":c}), None)
            .unwrap()["cell"]["raw"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert_eq!(cell(&mut s, 2, 2), "User1");
    assert_eq!(cell(&mut s, 3, 2), "NEWROW");
    assert_eq!(cell(&mut s, 4, 2), "User2");
    assert_eq!(cell(&mut s, 6, 2), "SHIFTED");

    let out = dir.path().join("huge-saved.xlsx");
    s.run("table.save", &huge_in, &json!({}), Some(&out)).unwrap();
    let saved = Store::open(File::open(&out).unwrap(), "huge-saved.xlsx", "", &Default::default()).unwrap();
    assert_eq!(saved.rows(), 50_007);
    assert_eq!(saved.raw(1, 1), "User1");
    assert_eq!(saved.raw(2, 1), "NEWROW");
    assert_eq!(saved.raw(3, 1), "User2");
    assert_eq!(saved.raw(5, 1), "SHIFTED");

    // Undo typing NEWROW and undo insertRow -> SHIFTED returns to row 5.
    s.run("table.history", &huge_in, &json!({"act":"undo"}), None).unwrap();
    s.run("table.history", &huge_in, &json!({"act":"undo"}), None).unwrap();
    assert_eq!(cell(&mut s, 5, 2), "SHIFTED");
    assert_eq!(cell(&mut s, 4, 2), "User3");
}

#[test]
fn p2_heading_row_survives_insert_above_below_delete_undo_and_summary_filter_sort() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("orders.xlsx");
    let rows = vec![
        vec!["Campus".into(), "Status".into(), "Amount".into()],
        vec!["Cork".into(), "paid".into(), "10".into()],
        vec!["Dublin".into(), "open".into(), "20".into()],
        vec!["Cork".into(), "open".into(), "30".into()],
    ];
    seed_xlsx(&path, &[("Data", &rows)]);
    let input = Input {
        path,
        name: "orders.xlsx".into(),
        ..Default::default()
    };
    let mut s = Window::default();
    // Insert an empty row inside data (below heading, at row 3).
    let st = s
        .run(
            "table.change",
            &input,
            &json!({"operation":"layout","step":{"op":"insertRow","at":3}}),
            None,
        )
        .unwrap();
    assert_eq!(
        st["heading"], 1,
        "heading row count must remain 1 after inserting below heading"
    );
    // Summary must NOT count heading or empty inserted row as orders.
    let sum = s
        .run(
            "table.summary",
            &input,
            &json!({"config":{"rows":1,"columns":2,"values":3,"calc":"count","period":"display"}}),
            None,
        )
        .unwrap();
    assert_eq!(sum["count"], 3, "empty row and heading must not be counted: {sum}");
    assert_eq!(sum["total"], 3.0);
    // Undo empty row, then insert ABOVE heading (at row 1) -> heading shifts to row 2 (count 2).
    s.run("table.history", &input, &json!({"act":"undo"}), None).unwrap();
    let st2 = s
        .run(
            "table.change",
            &input,
            &json!({"operation":"layout","step":{"op":"insertRow","at":1}}),
            None,
        )
        .unwrap();
    assert_eq!(st2["heading"], 2, "heading row count must follow insert above heading");
    // Filter + sort with shifted heading must keep heading row out of data.
    let view = s
            .run(
                "table.view",
                &input,
                &json!({"query":{"filters":[{"col":1,"op":"equals","value":"Cork"}],"sort":[{"col":3,"number":true,"desc":true}]}}),
                None,
            )
            .unwrap();
    assert_eq!(view["heading"], 2);
    assert_eq!(view["rows"], 4); // blank row 1 + heading row 2 + 2 Cork rows
    let sum2 = s
            .run(
                "table.summary",
                &input,
                &json!({"query":{"filters":[{"col":1,"op":"equals","value":"Cork"}]},"config":{"rows":1,"columns":0,"values":3,"calc":"sum","period":"display"}}),
                None,
            )
            .unwrap();
    assert_eq!(sum2["total"], 40.0);
    // Restore order, delete blank row 1, heading returns to 1.
    let st3 = s
        .run(
            "table.change",
            &input,
            &json!({"operation":"layout","step":{"op":"deleteRow","at":1}}),
            None,
        )
        .unwrap();
    assert_eq!(st3["heading"], 1);
}

#[test]
fn p1b_deleting_or_moving_referenced_rows_columns_and_cross_sheet_refs_matches_excel() {
    let dir = tempfile::tempdir().unwrap();
    let file = Input {
        path: dir.path().join("Untitled.xlsx"),
        name: "Untitled.xlsx".into(),
        ..Default::default()
    };
    save::blank(File::create(&file.path).unwrap()).unwrap();
    let mut s = Window::default();
    s.run(
        "table.change",
        &file,
        &json!({"edits":[
            {"row":2,"column":2,"kind":"number","value":"10"},
            {"row":8,"column":2,"kind":"formula","value":"=B2/0"},
            {"row":8,"column":3,"kind":"formula","value":"=B2/0"}
        ]}),
        None,
    )
    .unwrap();
    let cell = |s: &mut Window, sheet: &str, r, c| {
        s.run("table.cell", &file, &json!({"sheet":sheet,"row":r,"column":c}), None)
            .unwrap()["cell"]
            .clone()
    };
    assert_eq!(cell(&mut s, "Data", 8, 2)["raw"], "#DIV/0!");

    // Delete row 2: =B2/0 moves to B7 and becomes =#REF!/0 showing #REF!.
    s.run(
        "table.change",
        &file,
        &json!({"operation":"layout","step":{"op":"deleteRow","at":2}}),
        None,
    )
    .unwrap();
    assert_eq!(cell(&mut s, "Data", 7, 2)["raw"], "#REF!");
    assert_eq!(cell(&mut s, "Data", 7, 2)["formula"], "#REF!/0");

    let out = dir.path().join("ref-row.xlsx");
    s.run("table.save", &file, &json!({}), Some(&out)).unwrap();
    let saved = Store::open(File::open(&out).unwrap(), "ref-row.xlsx", "Data", &Default::default()).unwrap();
    assert_eq!(saved.raw(6, 1), "#REF!");
    assert_eq!(saved.details(6, 1).formula.as_deref(), Some("#REF!/0"));

    // Undo restores row 2 and =B2/0 in B8.
    s.run("table.history", &file, &json!({"act":"undo"}), None).unwrap();
    assert_eq!(cell(&mut s, "Data", 2, 2)["raw"], "10");
    assert_eq!(cell(&mut s, "Data", 8, 2)["raw"], "#DIV/0!");
    assert_eq!(cell(&mut s, "Data", 8, 2)["formula"], "B2/0");

    // Delete column B: B8 itself is deleted, while C8 (=B2/0) shifts to B8 and becomes =#REF!/0.
    s.run(
        "table.change",
        &file,
        &json!({"operation":"layout","step":{"op":"deleteColumn","at":2}}),
        None,
    )
    .unwrap();
    assert_eq!(cell(&mut s, "Data", 8, 2)["raw"], "#REF!");
    assert_eq!(cell(&mut s, "Data", 8, 2)["formula"], "#REF!/0");
    s.run("table.history", &file, &json!({"act":"undo"}), None).unwrap();
    assert_eq!(cell(&mut s, "Data", 8, 2)["raw"], "#DIV/0!");
    assert_eq!(cell(&mut s, "Data", 8, 3)["raw"], "#DIV/0!");

    // Move row 2 to row 5: formula follows B2 -> B5.
    s.run(
        "table.change",
        &file,
        &json!({"operation":"layout","step":{"op":"moveRow","at":2,"to":5}}),
        None,
    )
    .unwrap();
    assert_eq!(cell(&mut s, "Data", 5, 2)["raw"], "10");
    assert_eq!(cell(&mut s, "Data", 8, 2)["formula"], "B5/0");
    s.run("table.history", &file, &json!({"act":"undo"}), None).unwrap();

    // Cross-sheet formula =Data!B2/0 on Other becomes =#REF!/0 when row 2 deleted on Data.
    let two = dir.path().join("two-ref.xlsx");
    let base = dir.path().join("two-base.xlsx");
    save::blank(File::create(&base).unwrap()).unwrap();
    edit::run(
            &base,
            "two-ref.xlsx",
            &json!({"sheet":"Data","edits":[{"row":2,"column":2,"kind":"number","value":"10"}],"steps":[{"op":"copySheet","name":"Other"}]}),
            Some(&two),
        )
        .unwrap();
    let two_in = Input {
        path: two,
        name: "two-ref.xlsx".into(),
        ..Default::default()
    };
    let mut s2 = Window::default();
    s2.run(
        "table.change",
        &two_in,
        &json!({"sheet":"Other","edits":[{"row":2,"column":1,"kind":"formula","value":"=Data!B2/0"}]}),
        None,
    )
    .unwrap();
    s2.run(
        "table.change",
        &two_in,
        &json!({"sheet":"Data","operation":"layout","step":{"op":"deleteRow","at":2}}),
        None,
    )
    .unwrap();
    let got_other = s2
        .run(
            "table.cell",
            &two_in,
            &json!({"sheet":"Other","row":2,"column":1}),
            None,
        )
        .unwrap()["cell"]
        .clone();
    assert_eq!(got_other["formula"], "#REF!/0");
    assert_eq!(got_other["raw"], "#REF!");
    let out2 = dir.path().join("two-ref-saved.xlsx");
    s2.run("table.save", &two_in, &json!({}), Some(&out2)).unwrap();
    let saved2 = Store::open(
        File::open(&out2).unwrap(),
        "two-ref-saved.xlsx",
        "Other",
        &Default::default(),
    )
    .unwrap();
    assert_eq!(saved2.raw(1, 0), "#REF!");
    assert_eq!(saved2.details(1, 0).formula.as_deref(), Some("#REF!/0"));
    s2.run("table.history", &two_in, &json!({"sheet":"Data","act":"undo"}), None)
        .unwrap();
    let restored_other = s2
        .run(
            "table.cell",
            &two_in,
            &json!({"sheet":"Other","row":2,"column":1}),
            None,
        )
        .unwrap()["cell"]
        .clone();
    assert_eq!(restored_other["formula"], "Data!B2/0");
}

#[test]
fn reviewer_regressions_saved_xml_formulas_whole_rows_moves_and_heading() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base.xlsx");
    save::blank(File::create(&base).unwrap()).unwrap();

    // Seed a workbook with saved XML formulas, a whole-row sum, a multi-row range, and 2 sheets.
    let seeded = dir.path().join("seeded.xlsx");
    edit::run(
        &base,
        "base.xlsx",
        &json!({"sheet":"Data","edits":[
                {"row":1,"column":1,"kind":"text","value":"Item"},
                {"row":1,"column":2,"kind":"text","value":"Val"},
                {"row":2,"column":1,"kind":"text","value":"Alpha"},
                {"row":2,"column":2,"kind":"number","value":"10"},
                {"row":3,"column":1,"kind":"text","value":"Beta"},
                {"row":3,"column":2,"kind":"number","value":"20"},
                {"row":4,"column":1,"kind":"text","value":"Gamma"},
                {"row":4,"column":2,"kind":"number","value":"30"},
                {"row":5,"column":1,"kind":"text","value":"Delta"},
                {"row":5,"column":2,"kind":"number","value":"40"},
                {"row":6,"column":1,"kind":"text","value":"ErrSaved"},
                {"row":6,"column":2,"kind":"formula","value":"=B2/0"},
                {"row":7,"column":1,"kind":"text","value":"RangeSum"},
                {"row":7,"column":2,"kind":"formula","value":"=SUM(B2:B4)"},
                {"row":8,"column":1,"kind":"text","value":"WholeRow"},
                {"row":8,"column":2,"kind":"formula","value":"=SUM(2:2)"},
                {"row":10,"column":1,"kind":"text","value":"TailA"},
                {"row":11,"column":1,"kind":"text","value":"TailB"},
                {"row":12,"column":1,"kind":"text","value":"TailC"}
            ],"steps":[{"op":"copySheet","name":"Other"}]}),
        Some(&seeded),
    )
    .unwrap();
    let src_path = dir.path().join("src.xlsx");
    edit::run(
        &seeded,
        "seeded.xlsx",
        &json!({"sheet":"Other","edits":[
            {"row":2,"column":3,"kind":"formula","value":"=Data!B2/0"}
        ]}),
        Some(&src_path),
    )
    .unwrap();
    let input = Input {
        path: src_path,
        name: "src.xlsx".into(),
        ..Default::default()
    };

    // (a) Moving rows outside SUM(B2:B4) succeeds; splitting SUM(B2:B4) is refused cleanly.
    let mut s = Window::default();
    s.run(
        "table.change",
        &input,
        &json!({"sheet":"Data","operation":"layout","step":{"op":"moveRow","at":10,"to":12}}),
        None,
    )
    .unwrap();
    let err = s
        .run(
            "table.change",
            &input,
            &json!({"sheet":"Data","operation":"layout","step":{"op":"moveRow","at":3,"to":9}}),
            None,
        )
        .unwrap_err();
    assert!(
        err.to_string().contains("row 3") || err.to_string().contains("range"),
        "unexpected error: {err}"
    );

    // (b) Moving the heading row on a clean table keeps heading at row 1 so earlier data stays data.
    let h_path = dir.path().join("heading-move.xlsx");
    edit::run(
        &base,
        "base.xlsx",
        &json!({"sheet":"Data","edits":[
            {"row":1,"column":1,"kind":"text","value":"Name"},
            {"row":2,"column":1,"kind":"text","value":"Alice"},
            {"row":3,"column":1,"kind":"text","value":"Bob"},
            {"row":4,"column":1,"kind":"text","value":"Carol"}
        ]}),
        Some(&h_path),
    )
    .unwrap();
    let h_in = Input {
        path: h_path,
        name: "heading-move.xlsx".into(),
        ..Default::default()
    };
    let mut hs = Window::default();
    let st = hs
        .run(
            "table.change",
            &h_in,
            &json!({"sheet":"Data","operation":"layout","step":{"op":"moveRow","at":1,"to":3}}),
            None,
        )
        .unwrap();
    assert_eq!(st["heading"], 1);
    hs.run("table.history", &h_in, &json!({"sheet":"Data","act":"undo"}), None)
        .unwrap();
    s.run("table.history", &input, &json!({"sheet":"Data","act":"undo"}), None)
        .unwrap();

    // (c) Pre-existing saved XML formula =B2/0 and cross-sheet =Data!B2/0 and whole-row =SUM(2:2)
    //     all turn into #REF! after deleteRow(2) with zero typed edits in this session.
    s.run(
        "table.change",
        &input,
        &json!({"sheet":"Data","operation":"layout","step":{"op":"deleteRow","at":2}}),
        None,
    )
    .unwrap();
    let err_cell = s
        .run("table.cell", &input, &json!({"sheet":"Data","row":5,"column":2}), None)
        .unwrap()["cell"]
        .clone();
    assert_eq!(err_cell["formula"], "#REF!/0");
    assert_eq!(err_cell["raw"], "#REF!");
    let whole_row_cell = s
        .run("table.cell", &input, &json!({"sheet":"Data","row":7,"column":2}), None)
        .unwrap()["cell"]
        .clone();
    assert_eq!(whole_row_cell["formula"], "SUM(#REF!)");
    assert_eq!(whole_row_cell["raw"], "#REF!");
    let range_sum = s
        .run("table.cell", &input, &json!({"sheet":"Data","row":6,"column":2}), None)
        .unwrap()["cell"]
        .clone();
    assert_eq!(range_sum["formula"], "SUM(B2:B3)");
    assert_eq!(range_sum["raw"], "50");

    let out = dir.path().join("saved-after-delete.xlsx");
    s.run("table.save", &input, &json!({}), Some(&out)).unwrap();
    let saved_data = Store::open(File::open(&out).unwrap(), "saved.xlsx", "Data", &Default::default()).unwrap();
    assert_eq!(saved_data.details(4, 1).formula.as_deref(), Some("#REF!/0"));
    assert_eq!(saved_data.raw(4, 1), "#REF!");
    assert_eq!(saved_data.details(5, 1).formula.as_deref(), Some("SUM(B2:B3)"));
    assert_eq!(saved_data.raw(5, 1), "50");
    assert_eq!(saved_data.details(6, 1).formula.as_deref(), Some("SUM(#REF!)"));
    assert_eq!(saved_data.raw(6, 1), "#REF!");

    let saved_other = Store::open(File::open(&out).unwrap(), "saved.xlsx", "Other", &Default::default()).unwrap();
    assert_eq!(saved_other.details(1, 2).formula.as_deref(), Some("#REF!/0"));
    assert_eq!(saved_other.raw(1, 2), "#REF!");
}

#[test]
fn rename_sheet_saves_and_reloads_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("months.xlsx");
    save::blank(File::create(&src).unwrap()).unwrap();
    let input = Input {
        path: src,
        name: "months.xlsx".into(),
        ..Default::default()
    };
    let mut s = Window::default();
    let st = s
        .run(
            "table.change",
            &input,
            &json!({"sheet":"","operation":"layout","step":{"op":"renameSheet","name":"Spring visits"}}),
            None,
        )
        .unwrap();
    assert_eq!(st["name"], "Spring visits");
    let out = dir.path().join("seasons.xlsx");
    s.run("table.save", &input, &json!({}), Some(&out)).unwrap();
    let saved = Store::open(
        File::open(&out).unwrap(),
        "seasons.xlsx",
        "Spring visits",
        &Default::default(),
    )
    .unwrap();
    assert_eq!(saved.name(), "Spring visits");
}
/// Sheets named Data and Other with a few numbers.
fn two_sheets() -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let blank = dir.path().join("blank.xlsx");
    save::blank(File::create(&blank).unwrap()).unwrap();
    let out = dir.path().join("two.xlsx");
    let make = json!({"sheet":"Data","edits":[
            {"row":1,"column":1,"kind":"text","value":"Item"},{"row":1,"column":2,"kind":"text","value":"Count"},
            {"row":2,"column":1,"kind":"text","value":"Seeds"},{"row":2,"column":2,"kind":"number","value":"4"}],
            "steps":[{"op":"copySheet","name":"Other"}]});
    edit::run(&blank, "two.xlsx", &make, Some(&out)).unwrap();
    std::fs::read(out).unwrap()
}
#[test]
fn a_new_sheet_is_used_undone_recovered_and_saved_like_any_other() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.xlsx");
    std::fs::write(&path, two_sheets()).unwrap();
    let before = std::fs::read(&path).unwrap();
    let file = Input {
        path: path.clone(),
        name: "book.xlsx".into(),
        ..Default::default()
    };
    let mut s = Window::default();
    let on = |s: &mut Window, sheet: &str, kind: &str, mut p: Value| {
        p["sheet"] = json!(sheet);
        s.run(kind, &file, &p, None)
    };
    let add = |op: &str, name: &str| json!({"operation":"layout","step":{"op":op,"name":name}});
    let put = |value: &str| json!({"edits":[{"row":2,"column":2,"kind":"number","value":value}]});
    let raw = |s: &mut Window, sheet: &str, row: usize| {
        on(s, sheet, "table.cell", json!({"row":row,"column":2})).unwrap()["cell"]["raw"].clone()
    };
    on(&mut s, "Data", "table.change", put("40")).unwrap();
    // The copy has the change that was not saved yet, and can be edited at once.
    let reply = on(&mut s, "Data", "table.change", add("copySheet", "Data copy")).unwrap();
    assert_eq!(reply["reopen"], "Data copy");
    let opened = on(&mut s, "Data copy", "table.open", json!({})).unwrap();
    assert_eq!(opened["state"]["dirty"], true);
    assert_eq!(opened["state"]["canUndo"], true);
    assert_eq!(raw(&mut s, "Data copy", 2), "40");
    on(&mut s, "Data copy", "table.change", put("41")).unwrap();
    // A second new sheet, with a formula that uses the first one.
    on(&mut s, "Data copy", "table.change", add("addSheet", "Notes")).unwrap();
    on(
        &mut s,
        "Notes",
        "table.change",
        json!({"edits":[{"row":1,"column":1,"kind":"formula","value":"='Data copy'!B2+1"}]}),
    )
    .unwrap();
    let cell = on(&mut s, "Notes", "table.cell", json!({"row":1,"column":1})).unwrap();
    assert_eq!(cell["cell"]["raw"], "42");
    // The recovery copy makes the same workbook again.
    let mut draft = on(&mut s, "Notes", "table.draft", json!({})).unwrap();
    draft["act"] = json!("restore");
    let mut again = Window::default();
    assert_eq!(
        on(&mut again, "Data", "table.history", draft.clone()).unwrap()["reopen"],
        "Notes"
    );
    let out = dir.path().join("copy.xlsx");
    for session in [&mut s, &mut again] {
        session
            .run("table.save", &file, &json!({"sheet":"Notes"}), Some(&out))
            .unwrap();
        let sheet =
            |name: &str| Store::open(File::open(&out).unwrap(), "copy.xlsx", name, &Default::default()).unwrap();
        assert_eq!(sheet("Data").raw(1, 1), "40");
        assert_eq!(sheet("Data copy").raw(1, 1), "41");
        assert_eq!(sheet("Notes").raw(0, 0), "42");
    }
    assert!(on(&mut again, "Notes", "table.history", draft).is_err());
    // Undo goes back over both new sheets, and Redo makes them again.
    let act = |s: &mut Window, sheet: &str, act: &str| on(s, sheet, "table.history", json!({"act":act})).unwrap();
    act(&mut s, "Notes", "undo");
    assert_eq!(act(&mut s, "Notes", "undo")["reopen"], "Data copy");
    assert_eq!(raw(&mut s, "Data copy", 2), "41");
    act(&mut s, "Data copy", "undo");
    assert_eq!(raw(&mut s, "Data copy", 2), "40");
    assert_eq!(act(&mut s, "Data copy", "undo")["reopen"], "Data");
    assert_eq!(raw(&mut s, "Data", 2), "40");
    assert_eq!(act(&mut s, "Data", "redo")["reopen"], "Data copy");
    assert_eq!(act(&mut s, "Data copy", "undo")["reopen"], "Data");
    let last = act(&mut s, "Data", "undo");
    assert_eq!(last["dirty"], false);
    assert_eq!(std::fs::read(&path).unwrap(), before);
}
#[test]
fn a_new_link_on_another_sheet_follows_the_row_it_leads_to() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.xlsx");
    std::fs::write(&path, two_sheets()).unwrap();
    let file = Input {
        path,
        name: "book.xlsx".into(),
        ..Default::default()
    };
    let mut s = Window::default();
    let sheets = s.run("table.open", &file, &json!({}), None).unwrap()["book"]["sheets"].clone();
    let other = sheets[1]["name"].as_str().unwrap();
    let link = json!({"sheet":other,"operation":"layout","step":{"op":"link","firstRow":1,"lastRow":1,
            "firstColumn":1,"lastColumn":1,"address":"#Data!A2"}});
    s.run("table.change", &file, &link, None).unwrap();
    let step = json!({"sheet":"Data","operation":"layout","step":{"op":"insertRow","at":1}});
    assert_eq!(s.run("table.change", &file, &step, None).unwrap()["reopen"], "Data");
    let cell = json!({"sheet":other,"row":1,"column":1});
    assert_eq!(s.run("table.cell", &file, &cell, None).unwrap()["link"], "#Data!A3");
    // Both working copies go with one undo.
    s.run("table.open", &file, &json!({"sheet":"Data"}), None).unwrap();
    s.run("table.history", &file, &json!({"sheet":"Data","act":"undo"}), None)
        .unwrap();
    assert_eq!(s.run("table.cell", &file, &cell, None).unwrap()["link"], "#Data!A2");
}
#[test]
fn a_large_paste_is_one_step_and_rows_can_be_inserted_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.xlsx");
    std::fs::write(&path, two_sheets()).unwrap();
    let file = Input {
        path,
        name: "book.xlsx".into(),
        ..Default::default()
    };
    let mut s = Window::default();
    let on = |s: &mut Window, kind: &str, p: Value| s.run(kind, &file, &p, None);
    let raw = |s: &mut Window, row: usize, column: usize| {
        on(s, "table.cell", json!({"row":row,"column":column})).unwrap()["cell"]["raw"].clone()
    };
    let edit = json!({"edits":[{"row":1,"column":1,"kind":"text","value":"Mine"}]});
    on(&mut s, "table.change", edit).unwrap();
    // More rows than the sheet has, with a formula, an empty cell and a number that is text.
    let mut text = String::from("=1+1\t\n");
    for i in 0..6000 {
        text.push_str(&format!("{i}\t00{i}\n"));
    }
    let paste = json!({"operation":"paste","row":3,"column":4,"text":text,"formulas":true});
    let reply = on(&mut s, "table.change", paste).unwrap();
    assert_eq!(reply["reopen"], "Data");
    let open = on(&mut s, "table.open", json!({})).unwrap();
    assert!(open["rows"].as_u64().unwrap() >= 6003 && open["state"]["dirty"] == true);
    assert_eq!((raw(&mut s, 3, 4), raw(&mut s, 1, 1)), (json!("2"), json!("Mine")));
    assert_eq!(
        (raw(&mut s, 6003, 4), raw(&mut s, 6003, 5)),
        (json!("5999"), json!("005999"))
    );
    let step = json!({"operation":"layout","step":{"op":"insertRow","at":3}});
    on(&mut s, "table.change", step).unwrap();
    assert_eq!(raw(&mut s, 6004, 4), "5999");
    // The recovery copy does the same again.
    let mut draft = on(&mut s, "table.draft", json!({})).unwrap();
    draft["act"] = json!("restore");
    let mut again = Window::default();
    on(&mut again, "table.history", draft).unwrap();
    let out = dir.path().join("out.xlsx");
    for session in [&mut s, &mut again] {
        session.run("table.save", &file, &json!({}), Some(&out)).unwrap();
        let copy = Store::open(File::open(&out).unwrap(), "out.xlsx", "Data", &Default::default()).unwrap();
        assert_eq!(
            (copy.raw(6003, 3), copy.raw(0, 0), copy.raw(3, 3)),
            ("5999", "Mine", "2")
        );
    }
    let act = |s: &mut Window, act: &str| on(s, "table.history", json!({"act":act})).unwrap();
    act(&mut s, "undo");
    assert_eq!(act(&mut s, "undo")["reopen"], "Data");
    assert_eq!((raw(&mut s, 3, 4), raw(&mut s, 1, 1)), (json!(""), json!("Mine")));
    act(&mut s, "redo");
    assert_eq!(raw(&mut s, 6003, 4), "5999");
    act(&mut s, "undo");
    assert_eq!(act(&mut s, "undo")["dirty"], false);
}
#[test]
fn an_edit_after_a_new_sheet_is_never_lost_by_undo_on_another_sheet() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.xlsx");
    std::fs::write(&path, two_sheets()).unwrap();
    let file = Input {
        path,
        name: "book.xlsx".into(),
        ..Default::default()
    };
    let mut s = Window::default();
    let step = json!({"sheet":"Data","operation":"layout","step":{"op":"addSheet","name":"New"}});
    s.run("table.change", &file, &step, None).unwrap();
    let edit = json!({"sheet":"Data","edits":[{"row":2,"column":2,"kind":"number","value":"7"}]});
    s.run("table.change", &file, &edit, None).unwrap();
    let state = s.run("table.open", &file, &json!({"sheet":"New"}), None).unwrap();
    assert_eq!(state["state"]["canUndo"], false);
    assert!(s
        .run("table.history", &file, &json!({"sheet":"New","act":"undo"}), None)
        .is_err());
    // A name that is taken leaves everything as it was.
    let step = json!({"sheet":"New","operation":"layout","step":{"op":"addSheet","name":"data"}});
    assert!(s.run("table.change", &file, &step, None).is_err());
    let cell = s
        .run("table.cell", &file, &json!({"sheet":"Data","row":2,"column":2}), None)
        .unwrap();
    assert_eq!(cell["cell"]["raw"], "7");
}
/// A sheet of six rows whose second column has a check, and a second sheet with a formula that leads there.
fn leading() -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("a.xlsx");
    let out = dir.path().join("b.xlsx");
    std::fs::write(&from, two_sheets()).unwrap();
    let number = |row: usize| json!({"row":row,"column":3,"kind":"number","value":row.to_string()});
    let page = Store::open(File::open(&from).unwrap(), "a.xlsx", "Data", &Default::default()).unwrap();
    let mut page = page.aside_summary(&[])["page"].clone();
    page["area"] = json!([1, 1, 5, 3]);
    page["titleRows"] = json!([1, 1]);
    page["breaks"] = json!([3]);
    let list = json!({"op":"dataCheck","firstRow":2,"lastRow":6,"firstColumn":2,"lastColumn":2,"kind":"list","from":"$C$4:$C$6"});
    let make = json!({"sheets":[
            {"sheet":"Data","edits":(1..=6).map(number).collect::<Vec<_>>(),"steps":[{"op":"pageSetup","page":page},list]},
            {"sheet":"Other","edits":[{"row":1,"column":4,"kind":"formula","value":"=Data!C5"}],"steps":[]}]});
    edit::run(&from, "b.xlsx", &make, Some(&out)).unwrap();
    std::fs::read(out).unwrap()
}
fn at(sheet: &str, row: usize, column: usize) -> Value {
    json!({"sheet":sheet,"row":row,"column":column})
}
fn put(sheet: &str, row: usize, column: usize, kind: &str, value: &str) -> Value {
    json!({"sheet":sheet,"edits":[{"row":row,"column":column,"kind":kind,"value":value}]})
}
fn step(sheet: &str, step: Value) -> Value {
    json!({"sheet":sheet,"operation":"layout","step":step})
}
#[test]
fn edits_that_moved_are_restored_after_a_crash() {
    let dir = tempfile::tempdir().unwrap();
    for changes in [
        // The last row and column move past the end of the original sheet.
        vec![
            put("Data", 6, 3, "number", "60"),
            step("Data", json!({"op":"insertRow","at":1})),
            step("Data", json!({"op":"insertColumn","at":1})),
        ],
        // A value of the list that was only typed, a row that was hidden and cells that were merged afterwards.
        vec![
            put("Data", 6, 3, "text", "New"),
            put("Data", 2, 2, "text", "New"),
            put("Data", 5, 1, "text", "Below"),
            step("Data", json!({"op":"hideRow","at":2})),
            step("Data", json!({"op":"insertRow","at":1})),
        ],
    ] {
        let (file, mut s) = shown_book(dir.path(), Some(leading()));
        for p in &changes {
            s.run("table.change", &file, p, None).unwrap();
        }
        let draft = s.run("table.draft", &file, &json!({"sheet":"Data"}), None).unwrap();
        let saved = |s: &mut Window, name: &str| {
            let out = dir.path().join(name);
            s.run("table.save", &file, &json!({"sheet":"Data"}), Some(&out))
                .unwrap();
            let copy = Store::open(File::open(&out).unwrap(), name, "Data", &Default::default()).unwrap();
            let row = |r: usize| {
                (0..copy.columns())
                    .map(|c| copy.raw(r, c).to_owned())
                    .collect::<Vec<_>>()
            };
            (0..copy.rows()).map(row).collect::<Vec<_>>()
        };
        let before = saved(&mut s, "one.xlsx");
        let mut fresh = Window::default();
        fresh.run("table.open", &file, &json!({"sheet":"Data"}), None).unwrap();
        let p = json!({"sheet":"Data","act":"restore","edits":draft["edits"],"steps":draft["steps"]});
        fresh.run("table.history", &file, &p, None).unwrap();
        assert_eq!(saved(&mut fresh, "two.xlsx"), before);
        // A recovery copy still can't write over a formula or a place that is not there.
        let mut bad = Window::default();
        bad.run("table.open", &file, &json!({"sheet":"Data"}), None).unwrap();
        for (sheet, row, column) in [("Other", 1, 4), ("Data", 1_048_577, 1)] {
            let edits = json!([{"row":row,"column":column,"kind":"number","value":"1"}]);
            let steps = json!([{"op":"hideRow","at":3}]);
            let p = json!({"sheet":sheet,"act":"restore","edits":edits,"steps":steps});
            assert!(bad.run("table.history", &file, &p, None).is_err());
            let open = bad.run("table.open", &file, &json!({"sheet":sheet}), None).unwrap();
            assert_eq!(open["state"]["dirty"], false);
        }
    }
}
#[test]
fn the_page_and_the_checks_follow_a_row_before_it_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let (file, mut s) = shown_book(dir.path(), Some(leading()));
    let insert = step("Data", json!({"op":"insertRow","at":1}));
    let state = s.run("table.change", &file, &insert, None).unwrap();
    let mut page = state["aside"]["page"].clone();
    assert_eq!(page["area"], json!([2, 1, 6, 3]));
    assert_eq!((&page["titleRows"], &page["breaks"]), (&json!([2, 2]), &json!([4])));
    let cell = s.run("table.cell", &file, &at("Data", 4, 2), None).unwrap();
    assert_eq!(cell["check"]["from"], "$C$5:$C$7");
    assert_eq!(cell["check"]["choices"][0]["value"], "4");
    assert!(s
        .run("table.change", &file, &put("Data", 4, 2, "number", "1"), None)
        .is_err());
    // Keeping the page with one change moves nothing back.
    page["landscape"] = json!(true);
    s.run(
        "table.change",
        &file,
        &step("Data", json!({"op":"pageSetup","page":page})),
        None,
    )
    .unwrap();
    let open = s.run("table.open", &file, &json!({"sheet":"Data"}), None).unwrap();
    assert_eq!(open["aside"]["page"], page);
}
#[test]
fn undo_on_one_sheet_keeps_the_later_work_on_another() {
    let dir = tempfile::tempdir().unwrap();
    let (file, mut s) = shown_book(dir.path(), Some(leading()));
    let act = |s: &mut Window, sheet: &str, act: &str| {
        s.run("table.history", &file, &json!({"sheet":sheet,"act":act}), None)
            .unwrap()
    };
    let read = |s: &mut Window, row: usize, column: usize| {
        let cell = s.run("table.cell", &file, &at("Other", row, column), None).unwrap();
        (cell["cell"]["raw"].clone(), cell["cell"]["formula"].clone())
    };
    s.run(
        "table.change",
        &file,
        &put("Other", 2, 4, "formula", "=Data!C2*2"),
        None,
    )
    .unwrap();
    s.run("table.change", &file, &put("Other", 1, 2, "formula", "=Data!C6"), None)
        .unwrap();
    act(&mut s, "Other", "undo");
    s.run(
        "table.change",
        &file,
        &step("Data", json!({"op":"deleteRow","at":2})),
        None,
    )
    .unwrap();
    s.run("table.change", &file, &put("Other", 3, 1, "number", "777"), None)
        .unwrap();
    act(&mut s, "Other", "undo");
    act(&mut s, "Other", "redo");
    s.run(
        "table.change",
        &file,
        &put("Other", 3, 2, "formula", "=Data!C5+1"),
        None,
    )
    .unwrap();
    assert!(read(&mut s, 2, 4).1.as_str().unwrap().contains("#REF!"));
    assert_eq!(read(&mut s, 3, 2).0, "7");
    act(&mut s, "Data", "undo");
    assert_eq!(read(&mut s, 3, 1).0, "777");
    assert_eq!(read(&mut s, 3, 2), (json!("7"), json!("Data!C6+1")));
    assert_eq!(read(&mut s, 2, 4), (json!("4"), json!("Data!C2*2")));
    act(&mut s, "Data", "redo");
    assert_eq!(read(&mut s, 3, 2), (json!("7"), json!("Data!C5+1")));
    assert_eq!(read(&mut s, 3, 1).0, "777");
    assert!(read(&mut s, 2, 4).1.as_str().unwrap().contains("#REF!"));
    // The old formula is found again although it stands elsewhere now.
    s.run(
        "table.change",
        &file,
        &step("Other", json!({"op":"insertRow","at":1})),
        None,
    )
    .unwrap();
    act(&mut s, "Data", "undo");
    assert_eq!(read(&mut s, 3, 4), (json!("4"), json!("Data!C2*2")));
}
#[test]
fn doing_a_row_again_brings_back_the_formulas_that_lost_it() {
    let dir = tempfile::tempdir().unwrap();
    let (file, mut s) = shown_book(dir.path(), Some(leading()));
    let act =
        |s: &mut Window, sheet: &str, act: &str| s.run("table.history", &file, &json!({"sheet":sheet,"act":act}), None);
    let insert = |at: usize| step("Data", json!({"op":"insertRow","at":at}));
    let read = |s: &mut Window| {
        let cell = s.run("table.cell", &file, &at("Other", 2, 4), None).unwrap();
        cell["cell"]["formula"].as_str().unwrap().to_owned()
    };
    s.run("table.change", &file, &insert(2), None).unwrap();
    s.run(
        "table.change",
        &file,
        &put("Other", 2, 4, "formula", "=Data!C2+1"),
        None,
    )
    .unwrap();
    for _ in 0..2 {
        act(&mut s, "Data", "undo").unwrap();
        assert_eq!(read(&mut s), "#REF!+1");
        act(&mut s, "Data", "redo").unwrap();
        assert_eq!(read(&mut s), "Data!C2+1");
    }
    // A formula that lost its cell and waits to be done again stops nobody else.
    act(&mut s, "Data", "undo").unwrap();
    act(&mut s, "Other", "undo").unwrap();
    s.run("table.change", &file, &insert(1), None).unwrap();
    act(&mut s, "Other", "redo").unwrap();
    assert_eq!(read(&mut s), "#REF!+1");
    let out = dir.path().join("out.xlsx");
    s.run("table.save", &file, &json!({"sheet":"Data"}), Some(&out))
        .unwrap();
}
#[test]
fn a_row_moves_on_a_sheet_whose_formulas_lost_a_cell_before() {
    let dir = tempfile::tempdir().unwrap();
    let (file, mut s) = shown_book(dir.path(), Some(leading()));
    s.run(
        "table.change",
        &file,
        &put("Other", 6, 6, "formula", "=Data!C5*2+B2"),
        None,
    )
    .unwrap();
    s.run(
        "table.change",
        &file,
        &step("Other", json!({"op":"insertRow","at":2})),
        None,
    )
    .unwrap();
    s.run(
        "table.change",
        &file,
        &step("Data", json!({"op":"deleteRow","at":5})),
        None,
    )
    .unwrap();
    let out = dir.path().join("out.xlsx");
    s.run("table.save", &file, &json!({"sheet":"Data"}), Some(&out))
        .unwrap();
    let next = Input {
        path: out,
        name: "out.xlsx".into(),
        ..Default::default()
    };
    let mut s = Window::default();
    s.run("table.open", &next, &json!({"sheet":"Other"}), None).unwrap();
    s.run(
        "table.change",
        &next,
        &step("Other", json!({"op":"insertRow","at":1})),
        None,
    )
    .unwrap();
    let cell = s.run("table.cell", &next, &at("Other", 8, 6), None).unwrap();
    assert_eq!(cell["cell"]["formula"], "#REF!*2+B4");
    let last = dir.path().join("last.xlsx");
    s.run("table.save", &next, &json!({"sheet":"Other"}), Some(&last))
        .unwrap();
}
#[test]
fn a_recovery_copy_of_two_sheets_restores_both_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let empty = |row: usize| format!(r#"<row r="{row}"/>{}"#, " ".repeat(1 << 20));
    let much: String = (5..38).map(empty).collect();
    let large = made_book(
        "",
        &format!(
            r#"<sheetData><row r="1"><c r="A1"><v>7</v></c><c r="D1"><f>1+1</f><v>2</v></c></row>{much}</sheetData>"#
        ),
        "",
    );
    for (bytes, other, large) in [(leading(), "Other", false), (large, "More", true)] {
        let (file, mut s) = shown_book(dir.path(), Some(bytes));
        let leads = put(other, 1, 1, "formula", "=Data!A2");
        if !large {
            s.run("table.change", &file, &leads, None).unwrap();
        }
        for p in [
            put("Data", 2, 1, "number", "4711"),
            step("Data", json!({"op":"insertRow","at":1})),
            step(other, json!({"op":"insertRow","at":1})),
            put(other, 1, 4, "number", "5"),
        ] {
            s.run("table.change", &file, &p, None).unwrap();
        }
        let draft = s.run("table.draft", &file, &json!({"sheet":other}), None).unwrap();
        assert_eq!(draft["steps"][0]["op"], "book");
        let mut fresh = Window::default();
        fresh.run("table.open", &file, &json!({"sheet":"Data"}), None).unwrap();
        let p = json!({"sheet":"Data","act":"restore","edits":[],"steps":draft["steps"]});
        assert_eq!(fresh.run("table.history", &file, &p, None).unwrap()["reopen"], "Data");
        let open = fresh.run("table.open", &file, &json!({"sheet":"Data"}), None).unwrap();
        assert_eq!(
            (&open["state"]["dirty"], &open["state"]["canUndo"]),
            (&json!(true), &json!(false))
        );
        assert_eq!(open["state"]["large"], large);
        let mut saved = vec![];
        for (s, name) in [(&mut s, "one.xlsx"), (&mut fresh, "two.xlsx")] {
            let out = dir.path().join(name);
            s.run("table.save", &file, &json!({"sheet":"Data"}), Some(&out))
                .unwrap();
            let read = |sheet: &str| Store::open(File::open(&out).unwrap(), name, sheet, &Default::default()).unwrap();
            let (data, more) = (read("Data"), read(other));
            assert_eq!((data.raw(2, 0), more.raw(0, 3)), ("4711", "5"));
            saved.push((more.details(1, 0).formula, more.details(1, 3).formula));
        }
        assert_eq!(saved[0], saved[1]);
        if !large {
            assert_eq!(saved[0].0.as_deref(), Some("Data!A3"));
        }
    }
}
#[test]
fn undoing_a_recovery_copy_takes_later_formulas_of_other_sheets_back_too() {
    let dir = tempfile::tempdir().unwrap();
    let (file, mut s) = shown_book(dir.path(), Some(leading()));
    s.run(
        "table.change",
        &file,
        &step("Data", json!({"op":"insertRow","at":1})),
        None,
    )
    .unwrap();
    let draft = s.run("table.draft", &file, &json!({"sheet":"Data"}), None).unwrap();
    let mut s = Window::default();
    s.run("table.open", &file, &json!({"sheet":"Other"}), None).unwrap();
    let read = |s: &mut Window, row: usize| {
        s.run("table.cell", &file, &at("Other", row, 4), None).unwrap()["cell"]["formula"].clone()
    };
    s.run("table.change", &file, &put("Other", 2, 4, "formula", "=Data!C4"), None)
        .unwrap();
    let p = json!({"sheet":"Data","act":"restore","edits":draft["edits"],"steps":draft["steps"]});
    s.run("table.history", &file, &p, None).unwrap();
    assert_eq!(read(&mut s, 2), "Data!C5");
    s.run("table.change", &file, &put("Other", 3, 4, "formula", "=Data!C6"), None)
        .unwrap();
    s.run("table.history", &file, &json!({"sheet":"Data","act":"undo"}), None)
        .unwrap();
    assert_eq!((read(&mut s, 2), read(&mut s, 3)), (json!("Data!C4"), json!("Data!C5")));
}
#[test]
fn what_can_be_done_again_follows_a_row_of_another_sheet() {
    let dir = tempfile::tempdir().unwrap();
    let (file, mut s) = shown_book(dir.path(), Some(leading()));
    let act =
        |s: &mut Window, sheet: &str, act: &str| s.run("table.history", &file, &json!({"sheet":sheet,"act":act}), None);
    s.run("table.change", &file, &put("Other", 2, 4, "formula", "=Data!C5"), None)
        .unwrap();
    act(&mut s, "Other", "undo").unwrap();
    s.run(
        "table.change",
        &file,
        &step("Data", json!({"op":"insertRow","at":1})),
        None,
    )
    .unwrap();
    act(&mut s, "Other", "redo").unwrap();
    let cell = s.run("table.cell", &file, &at("Other", 2, 4), None).unwrap();
    assert_eq!(
        (&cell["cell"]["raw"], &cell["cell"]["formula"]),
        (&json!("5"), &json!("Data!C6"))
    );
}
#[test]
fn a_sheet_that_changed_since_cannot_go_on_with_old_places() {
    let dir = tempfile::tempdir().unwrap();
    let (file, mut s) = shown_book(dir.path(), Some(leading()));
    let act =
        |s: &mut Window, sheet: &str, act: &str| s.run("table.history", &file, &json!({"sheet":sheet,"act":act}), None);
    let name = step("Data", json!({"op":"name","name":"One","area":[1,1,2,1]}));
    s.run("table.change", &file, &name, None).unwrap();
    s.run("table.change", &file, &put("Other", 2, 1, "number", "222"), None)
        .unwrap();
    act(&mut s, "Other", "undo").unwrap();
    act(&mut s, "Data", "undo").unwrap();
    s.run(
        "table.change",
        &file,
        &step("Other", json!({"op":"insertRow","at":1})),
        None,
    )
    .unwrap();
    act(&mut s, "Data", "redo").unwrap();
    assert!(act(&mut s, "Other", "redo").is_err());
    let cell = s.run("table.cell", &file, &at("Other", 3, 1), None).unwrap();
    assert_eq!(cell["cell"]["raw"], "Seeds");
}
#[test]
fn a_very_large_workbook_moves_rows_only_when_nothing_is_left_behind() {
    let dir = tempfile::tempdir().unwrap();
    let parts = |first: &str, second: &str, names: &str| {
        let much = " ".repeat(33 << 20);
        made_book(first, &format!("<sheetData>{much}</sheetData>{second}"), names)
    };
    let rule = |f: &str| {
        format!(
            r#"<conditionalFormatting sqref="B1"><cfRule type="expression" priority="1"><formula>{f}</formula></cfRule></conditionalFormatting>"#
        )
    };
    let list = r#"<dataValidations count="1"><dataValidation type="list" sqref="B2"><formula1>$A$1:$A$2</formula1></dataValidation></dataValidations>"#;
    let named = r#"<definedNames><definedName name="N">'data'!$A$1</definedName></definedNames>"#;
    let insert = step("Data", json!({"op":"insertRow","at":1}));
    for (first, second, names) in [
        (
            r#"<hyperlinks><hyperlink ref="A1" location="More!A1"/></hyperlinks>"#,
            "",
            "",
        ),
        (r#"<rowBreaks count="1"><brk id="1"/></rowBreaks>"#, "", ""),
        ("<extLst/>", "", ""),
        ("", rule("Data!A1=1").as_str(), ""),
        ("", "", named),
        ("", rule("SUM(Another:Last!A1)&gt;1").as_str(), ""),
        ("", rule("SUM('An other:La st'!A1)&gt;1").as_str(), ""),
    ] {
        let (file, mut s) = shown_book(dir.path(), Some(parts(first, second, names)));
        let said = s.run("table.change", &file, &insert, None).unwrap_err().to_string();
        assert!(said.contains("other parts of it"), "{first}{second}{names}: {said}");
    }
    // The sheet itself can have a formula that goes over several sheets too.
    let formula = |f: &str| {
        let much = " ".repeat(33 << 20);
        let cells = format!(r#"<sheetData><row r="1"><c r="A1"><f>{f}</f><v>1</v></c></row></sheetData>"#);
        made_sheets(cells, &format!("<sheetData>{much}</sheetData>"), "")
    };
    let (file, mut s) = shown_book(dir.path(), Some(formula("SUM(Data:More!A1)")));
    let said = s.run("table.change", &file, &insert, None).unwrap_err().to_string();
    assert!(said.contains("other parts of it"), "{said}");
    let (file, mut s) = shown_book(dir.path(), Some(formula("Data!#REF!+SUM(More!A1:A3)")));
    s.run("table.change", &file, &insert, None).unwrap();
    // Neither a text nor a cell that is already lost holds a row back.
    let harmless = rule("OR(Data!#REF!=1,B1=\"Note:Ready!\")");
    let (file, mut s) = shown_book(dir.path(), Some(parts("", &harmless, "")));
    s.run("table.change", &file, &insert, None).unwrap();
    let (file, mut s) = shown_book(dir.path(), Some(parts(list, &rule("Mydata!A1=1"), "")));
    s.run("table.change", &file, &insert, None).unwrap();
    let out = dir.path().join("out.xlsx");
    s.run("table.save", &file, &json!({"sheet":"Data"}), Some(&out))
        .unwrap();
    let copy = Store::open(File::open(&out).unwrap(), "out.xlsx", "Data", &Default::default()).unwrap();
    assert_eq!(copy.check_shown(2, 1, &[])["from"], "$A$2:$A$3");
}
#[test]
fn a_formula_comes_back_after_its_own_row_was_deleted_and_brought_back() {
    let dir = tempfile::tempdir().unwrap();
    let (file, mut s) = shown_book(dir.path(), Some(leading()));
    let act = |s: &mut Window, sheet: &str, act: &str| {
        s.run("table.history", &file, &json!({"sheet":sheet,"act":act}), None)
            .unwrap()
    };
    let layout = |s: &mut Window, sheet: &str, op: &str, at: usize| {
        s.run("table.change", &file, &step(sheet, json!({"op":op,"at":at})), None)
            .unwrap()
    };
    let read = |s: &mut Window, row: usize| {
        let cell = s.run("table.cell", &file, &at("Other", row, 6), None).unwrap();
        cell["cell"]["formula"].as_str().unwrap_or("").to_owned()
    };
    let typed = put("Other", 6, 6, "formula", "=Data!C5*2+B2");
    s.run("table.change", &file, &typed, None).unwrap();
    layout(&mut s, "Data", "deleteRow", 5);
    assert_eq!(read(&mut s, 6), "#REF!*2+B2");
    // The row of the formula goes and comes back, and others move while the cell is lost.
    layout(&mut s, "Other", "deleteRow", 6);
    act(&mut s, "Other", "undo");
    act(&mut s, "Data", "undo");
    assert_eq!(read(&mut s, 6), "Data!C5*2+B2");
    act(&mut s, "Data", "redo");
    layout(&mut s, "Other", "insertRow", 1);
    assert_eq!(read(&mut s, 7), "#REF!*2+B3");
    act(&mut s, "Data", "undo");
    assert_eq!(read(&mut s, 7), "Data!C5*2+B3");
    act(&mut s, "Other", "undo");
    assert_eq!(read(&mut s, 6), "Data!C5*2+B2");
    // Two rows of one sheet are lost and come back in turn.
    let typed = put("Other", 6, 6, "formula", "=Data!C5+Data!C2");
    s.run("table.change", &file, &typed, None).unwrap();
    layout(&mut s, "Data", "deleteRow", 5);
    layout(&mut s, "Data", "deleteRow", 2);
    assert_eq!(read(&mut s, 6), "#REF!+#REF!");
    let draft = s.run("table.draft", &file, &json!({"whole":true}), None).unwrap();
    assert!(!draft.to_string().contains("kept"), "{draft}");
    act(&mut s, "Data", "undo");
    assert_eq!(read(&mut s, 6), "#REF!+Data!C2");
    act(&mut s, "Data", "undo");
    assert_eq!(read(&mut s, 6), "Data!C5+Data!C2");
    // A formula that is typed again has nothing to go back to.
    act(&mut s, "Data", "redo");
    let typed = put("Other", 6, 6, "formula", "=#REF!+Data!C2");
    s.run("table.change", &file, &typed, None).unwrap();
    act(&mut s, "Data", "undo");
    assert_eq!(read(&mut s, 6), "#REF!+Data!C2");
}
#[test]
fn very_many_deleted_rows_of_two_sheets_come_back_into_one_sum() {
    let dir = tempfile::tempdir().unwrap();
    let (file, mut s) = shown_book(dir.path(), Some(leading()));
    let act = |s: &mut Window, sheet: &str, act: &str| {
        s.run("table.history", &file, &json!({"sheet":sheet,"act":act}), None)
            .unwrap()
    };
    let read = |s: &mut Window| {
        let cell = s.run("table.cell", &file, &at("Third", 3, 1), None).unwrap();
        cell["cell"]["formula"].as_str().unwrap().to_owned()
    };
    s.run(
        "table.change",
        &file,
        &step("Data", json!({"op":"addSheet","name":"Third"})),
        None,
    )
    .unwrap();
    let sum = "SUM(Data!A2:A60)+IF(B3=\"Data!A2\",SUM(Other!A2:A60),B4)";
    s.run(
        "table.change",
        &file,
        &put("Third", 3, 1, "formula", &format!("={sum}")),
        None,
    )
    .unwrap();
    for _ in 0..25 {
        for sheet in ["Data", "Other"] {
            let first = step(sheet, json!({"op":"deleteRow","at":60}));
            s.run("table.change", &file, &first, None)
                .unwrap_or_else(|e| panic!("{e}"));
            let first = step(sheet, json!({"op":"insertRow","at":2}));
            s.run("table.change", &file, &first, None).unwrap();
        }
    }
    s.run(
        "table.change",
        &file,
        &step("Third", json!({"op":"insertRow","at":1})),
        None,
    )
    .unwrap();
    act(&mut s, "Third", "undo");
    for _ in 0..50 {
        act(&mut s, "Other", "undo");
    }
    for _ in 0..50 {
        act(&mut s, "Data", "undo");
    }
    assert_eq!(read(&mut s), sum);
}
#[test]
fn a_very_large_workbook_saves_lists_colours_merges_and_shown_rows() {
    let dir = tempfile::tempdir().unwrap();
    let first = r#"<sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="1" width="12" customWidth="1"/></cols><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><v>2</v></c></row><row r="2" hidden="1"><c r="A2"><v>30</v></c></row><row r="5"><c r="A5"><v>4</v></c></row></sheetData><conditionalFormatting sqref="B1"><cfRule type="expression" priority="1"><formula>B1=9</formula></cfRule></conditionalFormatting><dataValidations count="1"><dataValidation type="whole" operator="lessThan" showErrorMessage="1" sqref="A5"><formula1>9</formula1></dataValidation></dataValidations><pageMargins left="1" right="1" top="1" bottom="1" header="0" footer="0"/>"#;
    let much = " ".repeat(33 << 20);
    let parts = made_sheets(first.into(), &format!("<sheetData>{much}</sheetData>"), "");
    let (file, mut s) = shown_book(dir.path(), Some(parts));
    let over = |op: &str, area: [usize; 4], more: Value| {
        let [a, b, c, d] = area;
        let mut one = json!({"op":op,"firstRow":a,"firstColumn":b,"lastRow":c,"lastColumn":d});
        one.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        step("Data", one)
    };
    let words = json!({"values":["Yes","No"]});
    for p in [
        over("choiceList", [1, 4, 3, 4], words.clone()),
        over("merge", [3, 1, 3, 2], json!({})),
        over(
            "colourRule",
            [1, 1, 5, 1],
            json!({"kind":"greater","value":"20","fill":"#ff0000"}),
        ),
        step("Data", json!({"op":"unhideRow"})),
        step("Data", json!({"op":"hideRow","at":4})),
        step("Data", json!({"op":"freeze","rows":1,"columns":0})),
    ] {
        let state = s.run("table.change", &file, &p, None).unwrap();
        assert_eq!(state["large"], true);
    }
    // What can't be written is refused at once and not when the work is done.
    for (p, why) in [
        (
            over("choiceList", [4, 1, 6, 1], words.clone()),
            "already has a validation",
        ),
        (over("choiceList", [3, 4, 3, 5], words), "already has a validation"),
        (over("merge", [1, 1, 1, 2], json!({})), "Only the first cell"),
    ] {
        let said = s.run("table.change", &file, &p, None).unwrap_err().to_string();
        assert!(said.contains(why), "{said}");
    }
    let out = dir.path().join("out.xlsx");
    s.run("table.save", &file, &json!({"sheet":"Data"}), Some(&out))
        .unwrap();
    let copy = Store::open(File::open(&out).unwrap(), "out.xlsx", "Data", &Default::default()).unwrap();
    assert_eq!(copy.hidden_rows(), &[4]);
    assert_eq!(copy.merged(), &[[3, 1, 3, 2]]);
    assert_eq!((copy.frozen_rows(), copy.raw(1, 0)), (1, "30"));
    assert_eq!(copy.check_shown(2, 3, &[])["from"], "\"Yes,No\"");
    assert_eq!(copy.check_shown(4, 0, &[])["kind"], "whole");
    assert_eq!(copy.tones().into_keys().collect::<Vec<_>>(), [(1, 0)]);
}
#[test]
fn a_workbook_that_cannot_be_saved_refuses_its_first_change() {
    let dir = tempfile::tempdir().unwrap();
    let typed = put("Data", 1, 1, "number", "7");
    for (names, signed, why) in [
        (r#"<workbookProtection lockStructure="1"/>"#, false, "structure"),
        ("", true, "signed"),
    ] {
        let mut parts = made_book("", "<sheetData/>", names);
        if signed {
            // The name of a part is told in two places of the package.
            let old = b"xl/drawings/drawing1.xml";
            let new = b"_xmlsignatures/sig12.xml";
            let places: Vec<_> = (0..parts.len()).filter(|&i| parts[i..].starts_with(old)).collect();
            assert!(places.len() >= 2);
            places
                .iter()
                .for_each(|&i| parts[i..i + old.len()].copy_from_slice(new));
        }
        let (file, mut s) = shown_book(dir.path(), Some(parts));
        let said = s.run("table.change", &file, &typed, None).unwrap_err().to_string();
        assert!(said.contains(why), "{said}");
        assert_eq!(
            s.run("table.open", &file, &json!({}), None).unwrap()["state"]["dirty"],
            false
        );
    }
}
#[test]
fn a_hidden_sheet_is_shown_by_its_name() {
    let dir = tempfile::tempdir().unwrap();
    let (file, mut s) = shown_book(dir.path(), Some(made_book("", "<sheetData/>", "")));
    let out = dir.path().join("out.xlsx");
    for (op, hidden) in [("hideSheet", true), ("showSheet", false)] {
        let p = step("Data", json!({"op":op,"name":"More"}));
        s.run("table.change", &file, &p, None).unwrap();
        s.run("table.save", &file, &json!({"sheet":"Data"}), Some(&out))
            .unwrap();
        let copy = Store::open(File::open(&out).unwrap(), "out.xlsx", "", &Default::default()).unwrap();
        let sheets = &copy.summary().sheets;
        assert_eq!((sheets[0].hidden, sheets[1].hidden), (false, hidden), "{op}");
        std::fs::remove_file(&out).unwrap();
    }
}
#[test]
fn a_copy_of_an_open_document_sheet_keeps_what_is_hidden() {
    let dir = tempfile::tempdir().unwrap();
    let cell = |text: &str| format!("<table-cell><p>{text}</p></table-cell>");
    let xml = format!(
        r#"<document-content><body><spreadsheet><table name="Orders"><table-column/><table-column visibility="collapse"/><table-row>{}{}</table-row><table-row visibility="collapse">{}{}</table-row><table-row>{}</table-row></table></spreadsheet></body></document-content>"#,
        cell("ID"),
        cell("Cost"),
        cell("a"),
        cell("b"),
        cell("c")
    );
    let file = Input {
        path: dir.path().join("orders.ods"),
        name: "orders.ods".into(),
        ..Default::default()
    };
    let bytes = ff_convert::ooxml::package(&[("content.xml".into(), xml.into_bytes())]).unwrap();
    std::fs::write(&file.path, bytes).unwrap();
    let mut s = Window::default();
    s.run("table.open", &file, &json!({}), None).unwrap();
    s.run("table.change", &file, &put("Orders", 3, 1, "text", "new"), None)
        .unwrap();
    let out = dir.path().join("out.xlsx");
    s.run("table.save", &file, &json!({"sheet":"Orders"}), Some(&out))
        .unwrap();
    let copy = Store::open(File::open(&out).unwrap(), "out.xlsx", "", &Default::default()).unwrap();
    assert_eq!((copy.hidden_rows(), copy.hidden_columns()), (&[2][..], &[2][..]));
    assert_eq!((copy.raw(1, 1), copy.raw(2, 0)), ("b", "new"));
}
#[test]
fn a_very_large_workbook_saves_and_restores_an_edited_row_that_was_hidden() {
    let dir = tempfile::tempdir().unwrap();
    let much = " ".repeat(33 << 20);
    let parts = made_book("", &format!("<sheetData>{much}</sheetData>"), "");
    let (file, mut s) = shown_book(dir.path(), Some(parts));
    for p in [
        step("Data", json!({"op":"insertRow","at":2})),
        put("Data", 3, 1, "text", "Pears"),
        put("Data", 2, 1, "text", "New"),
        step("Data", json!({"op":"hideRow","at":3})),
        step("Data", json!({"op":"hideRow","at":2})),
    ] {
        let state = s.run("table.change", &file, &p, None).unwrap();
        assert_eq!(state["large"], true);
    }
    let draft = s
        .run("table.draft", &file, &json!({"sheet":"Data","whole":true}), None)
        .unwrap();
    let out = dir.path().join("out.xlsx");
    let mut restored = Window::default();
    restored
        .run("table.open", &file, &json!({"sheet":"Data"}), None)
        .unwrap();
    let p = json!({"act":"restore","sheet":"Data","edits":[],"steps":draft["steps"]});
    restored.run("table.history", &file, &p, None).unwrap();
    for s in [&mut s, &mut restored] {
        s.run("table.save", &file, &json!({"sheet":"Data"}), Some(&out))
            .unwrap();
        let copy = Store::open(File::open(&out).unwrap(), "out.xlsx", "Data", &Default::default()).unwrap();
        assert_eq!(copy.hidden_rows(), &[2, 3]);
        assert_eq!(copy.value(copy.source_index(3).unwrap(), 0), "Pears");
        assert_eq!(copy.value(copy.source_index(2).unwrap(), 0), "New");
        std::fs::remove_file(&out).unwrap();
    }
}
