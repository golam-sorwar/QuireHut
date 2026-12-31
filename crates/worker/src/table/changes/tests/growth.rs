//! Cells after the last row and column of a sheet, from the first letter to the saved copy.
use super::*;

fn plain(dir: &Path, name: &str, bytes: &[u8]) -> (Input, Window) {
    let file = Input {
        path: dir.join(name),
        name: name.into(),
        ..Default::default()
    };
    std::fs::write(&file.path, bytes).unwrap();
    let mut s = Window::default();
    s.run("table.open", &file, &json!({}), None).unwrap();
    (file, s)
}
fn open_document() -> Vec<u8> {
    let cell = |text: &str| format!("<table-cell><p>{text}</p></table-cell>");
    let row = |a: &str, b: &str| format!("<table-row>{}{}</table-row>", cell(a), cell(b));
    let rows = row("Item", "Note") + &row("0001", "a") + &row("0002", "b");
    let xml = format!(
        r#"<document-content><body><spreadsheet><table name="Data">{rows}</table></spreadsheet></body></document-content>"#
    );
    ff_convert::ooxml::package(&[("content.xml".into(), xml.into_bytes())]).unwrap()
}
/// Writes in a place of the screen, as the page does.
fn write(row: usize, column: usize, value: &str) -> Value {
    json!({"view":true,"edits":[{"row":row,"column":column,"kind":"text","value":value}]})
}
fn step_of(step: Value) -> Value {
    json!({"operation":"layout","step":step})
}
fn size(state: &Value) -> [u64; 3] {
    ["rows", "columns", "usedRows"].map(|k| state[k].as_u64().unwrap())
}
fn saved(s: &mut Window, file: &Input, dir: &Path) -> Store {
    let out = dir.join("copy.xlsx");
    let _ = std::fs::remove_file(&out);
    s.run("table.save", file, &json!({}), Some(&out)).unwrap();
    Store::open(File::open(&out).unwrap(), "copy.xlsx", "", &Default::default()).unwrap()
}

#[test]
fn three_rows_and_a_column_can_be_typed_after_the_data_of_every_kind_of_file() {
    let much = " ".repeat(33 << 20);
    for (name, bytes, rows) in [
        ("list.csv", b"Item,Note\n0001,a\n0002,b\n".to_vec(), 3),
        ("list.ods", open_document(), 3),
        ("list.xlsx", made_book("", "<sheetData/>", ""), 2),
        (
            "large.xlsx",
            made_book("", &format!("<sheetData>{much}</sheetData>"), ""),
            2,
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (file, mut s) = plain(dir.path(), name, &bytes);
        let before = std::fs::read(&file.path).unwrap();
        // Something to compare with, taken back again.
        let first = s.run("table.change", &file, &write(1, 1, "x"), None).unwrap();
        let used = size(&first);
        assert_eq!((used[0], used[1]), (rows, 2), "{name}");
        s.run("table.history", &file, &json!({"act":"undo"}), None).unwrap();
        let mut state = Value::Null;
        for i in 1..=3 {
            let row = rows as usize + i;
            state = s
                .run("table.change", &file, &write(row, 1, &format!("new {i}")), None)
                .unwrap();
            assert_eq!(size(&state), [row as u64, 2, used[2] + i as u64], "{name}");
            assert_eq!(state["after"]["row"], row + 1, "{name}");
        }
        state = s
            .run("table.change", &file, &write(1, 3, "More"), None)
            .unwrap_or(state);
        assert_eq!(size(&state)[..2], [rows + 3, 3], "{name}");
        assert_eq!(state["after"]["column"], 4, "{name}");
        let copy = saved(&mut s, &file, dir.path());
        let last = rows as usize;
        assert_eq!((copy.rows(), copy.columns()), (last + 3, 3), "{name}");
        for i in 1..=3 {
            assert_eq!(copy.raw(last + i - 1, 0), format!("new {i}"), "{name}");
        }
        assert_eq!(copy.raw(0, 2), "More", "{name}");
        assert_eq!(copy.raw(last - 1, 1), if last == 3 { "b" } else { "4" }, "{name}");
        // Every step can be taken back, and then nothing of the new cells is left.
        for _ in 0..4 {
            state = s.run("table.history", &file, &json!({"act":"undo"}), None).unwrap();
        }
        assert_eq!((size(&state)[0], size(&state)[1]), (rows, 2), "{name}");
        assert_eq!(state["dirty"], false, "{name}");
        state = s.run("table.history", &file, &json!({"act":"redo"}), None).unwrap();
        assert_eq!(size(&state)[0], rows + 1, "{name}");
        assert_eq!(std::fs::read(&file.path).unwrap(), before, "{name}");
    }
}
#[test]
fn a_recovery_copy_brings_back_what_was_typed_after_the_data() {
    let dir = tempfile::tempdir().unwrap();
    let (file, mut s) = plain(dir.path(), "list.csv", b"Item,Note\n0001,a\n");
    s.run("table.change", &file, &write(5, 4, "far"), None).unwrap();
    let draft = s.run("table.draft", &file, &json!({}), None).unwrap();
    let mut again = Window::default();
    again.run("table.open", &file, &json!({}), None).unwrap();
    let p = json!({"act":"restore","edits":draft["edits"],"steps":draft["steps"]});
    let state = again.run("table.history", &file, &p, None).unwrap();
    // The rows between are empty, so they are rows of the sheet but not of the data.
    assert_eq!(size(&state), [5, 4, 2]);
    assert_eq!(saved(&mut again, &file, dir.path()).raw(4, 3), "far");
}
#[test]
fn empty_cells_after_the_data_are_never_kept() {
    let dir = tempfile::tempdir().unwrap();
    let (file, mut s) = shown_book(dir.path(), Some(made_book("", "<sheetData/>", "")));
    let clear = json!({"view":true,"edits":[{"row":9,"column":7,"kind":"clear"}]});
    let state = s.run("table.change", &file, &clear, None).unwrap();
    assert_eq!((size(&state)[0], state["canUndo"].clone()), (2, json!(false)));
    // Clearing the only typed cell ends the sheet where it did, and that can be taken back.
    s.run("table.change", &file, &write(9, 7, "a"), None).unwrap();
    let state = s.run("table.change", &file, &clear, None).unwrap();
    assert_eq!(size(&state), [2, 2, size(&state)[2]]);
    let state = s.run("table.history", &file, &json!({"act":"undo"}), None).unwrap();
    assert_eq!((size(&state)[0], size(&state)[1]), (9, 7));
    let copy = saved(&mut s, &file, dir.path());
    assert_eq!((copy.rows(), copy.columns(), copy.raw(8, 6)), (9, 7, "a"));
}
#[test]
fn a_filter_or_sorting_has_no_rows_below_but_still_columns_beside() {
    let dir = tempfile::tempdir().unwrap();
    let (file, mut s) = plain(dir.path(), "list.csv", b"Item,Note\n0001,a\n0002,b\n");
    let query = json!({"filters":[{"col":2,"op":"equals","value":"b"}]});
    s.run("table.view", &file, &json!({"query":query}), None).unwrap();
    let mut below = write(3, 1, "lost?");
    below["query"] = query.clone();
    let said = s.run("table.change", &file, &below, None).unwrap_err().to_string();
    assert!(said.contains("Clear filters"), "{said}");
    let mut beside = write(2, 3, "here");
    beside["query"] = query;
    let state = s.run("table.change", &file, &beside, None).unwrap();
    assert_eq!(state["columns"], 3);
    // The page needs to know where the sheet goes on when the filter is cleared.
    assert_eq!(state["after"]["row"], 4);
    assert_eq!(saved(&mut s, &file, dir.path()).raw(2, 2), "here");
}
#[test]
fn a_cell_that_is_too_far_away_is_refused_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (file, mut s) = plain(dir.path(), "list.csv", b"Item,Note\n0001,a\n");
    let far = json!({"edits":[{"row":1_048_576,"column":16_384,"kind":"text","value":"x"}]});
    let said = s.run("table.change", &file, &far, None).unwrap_err().to_string();
    assert!(said.contains("too far"), "{said}");
    for (row, column) in [(1_048_577, 1), (1, 16_385), (0, 1)] {
        let p = json!({"edits":[{"row":row,"column":column,"kind":"text","value":"x"}]});
        assert!(s.run("table.change", &file, &p, None).is_err());
    }
    let state = s.run("table.change", &file, &write(3, 1, "next"), None).unwrap();
    assert_eq!(size(&state), [3, 2, 2]);
}
#[test]
fn a_formula_counts_typed_rows_and_a_row_step_after_them_keeps_every_value() {
    let dir = tempfile::tempdir().unwrap();
    let (file, mut s) = shown_book(dir.path(), Some(made_book("", "<sheetData/>", "")));
    let number = |row: usize, value: &str| json!({"edits":[{"row":row,"column":1,"kind":"number","value":value}]});
    s.run("table.change", &file, &number(3, "5"), None).unwrap();
    s.run("table.change", &file, &number(4, "7"), None).unwrap();
    s.run(
        "table.change",
        &file,
        &put("Data", 6, 1, "formula", "=SUM(A1:A5)"),
        None,
    )
    .unwrap();
    let cell = |s: &mut Window, row: usize| {
        s.run("table.cell", &file, &at("Data", row, 1), None).unwrap()["cell"]["raw"].clone()
    };
    assert_eq!(cell(&mut s, 6), "16");
    s.run(
        "table.change",
        &file,
        &step("Data", json!({"op":"insertRow","at":4})),
        None,
    )
    .unwrap();
    assert_eq!(cell(&mut s, 7), "16");
    let copy = saved(&mut s, &file, dir.path());
    assert_eq!([2, 4, 6].map(|r| copy.raw(r, 0).to_owned()), ["5", "7", "16"]);
}
#[test]
fn an_export_ends_with_the_data_when_empty_cells_after_it_are_selected() {
    let dir = tempfile::tempdir().unwrap();
    let (file, mut s) = plain(dir.path(), "list.csv", b"Item,Note\n0001,a\n");
    s.run("table.change", &file, &write(3, 1, "next"), None).unwrap();
    let out = dir.path().join("part.csv");
    let area = json!({"firstRow":2,"firstColumn":1,"lastRow":60,"lastColumn":12});
    let p = json!({"scope":"selection","format":"csv","selection":area});
    let done = s.run("table.export", &file, &p, Some(&out)).unwrap();
    assert_eq!((done["rows"].clone(), done["columns"].clone()), (json!(2), json!(2)));
    let text = std::fs::read_to_string(out).unwrap();
    assert!(text.contains("0001,a") && text.contains("next,"), "{text}");
}
#[test]
fn a_formula_filled_down_a_new_column_and_new_rows_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let (file, mut s) = plain(dir.path(), "list.csv", b"Item,Count\na,2\nb,3\n");
    let mut change = |p: Value| s.run("table.change", &file, &p, None);
    for (row, column, kind, value) in [(4, 2, "number", "4"), (6, 2, "number", "6"), (2, 3, "formula", "=B2*2")] {
        change(json!({"edits":[{"row":row,"column":column,"kind":kind,"value":value}]})).unwrap();
    }
    let fill = json!({"operation":"fill","range":{"firstRow":2,"lastRow":6,"firstColumn":3,"lastColumn":3}});
    // Row 5 is still empty, so there is nothing to calculate with. That keeps what was typed.
    let refused = change(fill.clone()).unwrap_err();
    assert!(format!("{refused:?}").contains("B5 needs"), "{refused:?}");
    change(json!({"edits":[{"row":5,"column":2,"kind":"number","value":"5"}]})).unwrap();
    let mut done = change(fill).unwrap();
    while done.get("progress").is_some() {
        done = change(json!({"operation":"continueFill"})).unwrap();
    }
    let copy = saved(&mut s, &file, dir.path());
    let column = |c: usize| (1..copy.rows()).map(|r| copy.raw(r, c).to_owned()).collect::<Vec<_>>();
    assert_eq!(column(1), ["2", "3", "4", "5", "6"]);
    assert_eq!(column(2), ["4", "6", "8", "10", "12"]);
}
#[test]
fn steps_on_typed_rows_are_restored_after_a_crash_and_saved_when_the_rows_are_empty_again() {
    let dir = tempfile::tempdir().unwrap();
    let (file, mut s) = shown_book(dir.path(), Some(made_book("", "<sheetData/>", "")));
    let put = |row: usize, kind: &str, value: &str| json!({"edits":[{"row":row,"column":4,"kind":kind,"value":value}]});
    s.run("table.change", &file, &put(8, "number", "9"), None).unwrap();
    for step in [
        json!({"op":"hideRow","at":7}),
        json!({"op":"freeze","rows":5,"columns":3}),
        json!({"op":"merge","firstRow":5,"firstColumn":1,"lastRow":6,"lastColumn":2}),
    ] {
        s.run("table.change", &file, &step_of(step), None).unwrap();
    }
    let draft = s.run("table.draft", &file, &json!({}), None).unwrap();
    let mut again = Window::default();
    again.run("table.open", &file, &json!({}), None).unwrap();
    let back = json!({"act":"restore","edits":draft["edits"],"steps":draft["steps"]});
    again.run("table.history", &file, &back, None).unwrap();
    for s in [&mut again, &mut s] {
        assert_eq!(saved(s, &file, dir.path()).raw(7, 3), "9");
        s.run("table.change", &file, &put(8, "clear", ""), None).unwrap();
        let copy = saved(s, &file, dir.path());
        assert!(copy.hides_row(7));
        assert_eq!((copy.frozen_rows(), copy.frozen_columns()), (5, 3));
    }
    // A new step still needs a row of the sheet.
    let said = s.run("table.change", &file, &step_of(json!({"op":"hideRow","at":900})), None);
    assert!(said.unwrap_err().to_string().contains("valid row"));
    let far = json!({"op":"merge","firstRow":900,"firstColumn":1,"lastRow":901,"lastColumn":2});
    let said = s
        .run("table.change", &file, &step_of(far), None)
        .unwrap_err()
        .to_string();
    assert!(said.contains("inside the used part"), "{said}");
}
#[test]
fn a_filter_and_a_sort_go_with_their_column_when_typing_is_undone() {
    let dir = tempfile::tempdir().unwrap();
    let (file, mut s) = plain(dir.path(), "list.csv", b"Item,Note\n0001,a\n0002,b\n");
    let typed = json!({"edits":[{"row":2,"column":3,"kind":"number","value":"9"}]});
    s.run("table.change", &file, &typed, None).unwrap();
    let query = json!({"filters":[{"col":3,"op":"equals","value":"9"}],"sort":[{"col":3,"desc":true}]});
    s.run("table.view", &file, &json!({"query":query}), None).unwrap();
    let undo = json!({"act":"undo","query":query});
    let state = s.run("table.history", &file, &undo, None).unwrap();
    assert_eq!((&state["rows"], &state["columns"]), (&json!(3), &json!(2)));
    let state = s.run("table.history", &file, &json!({"act":"redo"}), None).unwrap();
    assert_eq!(state["columns"], 3);
}
