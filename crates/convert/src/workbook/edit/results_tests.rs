//! Formulas that have no result in the file, as programs write them that do not calculate.
use super::advanced_tests::parts_of;
use super::*;
use crate::workbook::{content, store::Store, stream_save};

/// A workbook with these sheets, each with the text of its cells.
fn book(sheets: &[(&str, &str)]) -> Vec<u8> {
    let mut parts: Vec<(String, Vec<u8>)> = save::parts()
        .into_iter()
        .map(|(name, text)| (name.to_owned(), text.into_bytes()))
        .collect();
    let (mut list, mut links, mut types) = (String::new(), vec![], String::new());
    for (i, (name, rows)) in sheets.iter().enumerate() {
        let n = i + 1;
        list += &format!(r#"<sheet name="{name}" sheetId="{n}" r:id="s{n}"/>"#);
        links.push((format!("s{n}"), format!("worksheets/sheet{n}.xml")));
        types += &format!(
            r#"<Override PartName="/xl/worksheets/sheet{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#
        );
        let xml = format!(r#"<worksheet xmlns="{NS}"><sheetData>{rows}</sheetData></worksheet>"#);
        parts.push((format!("xl/worksheets/sheet{n}.xml"), xml.into_bytes()));
    }
    for (name, data) in &mut parts {
        let text = String::from_utf8(data.clone()).unwrap();
        *data = match name.as_str() {
            "xl/workbook.xml" => {
                let (start, rest) = text.split_once("<sheets>").unwrap();
                let (_, end) = rest.split_once("</sheets>").unwrap();
                format!("{start}<sheets>{list}</sheets>{end}")
            }
            "xl/_rels/workbook.xml.rels" => {
                let own: String = links
                    .iter()
                    .map(|(id, to)| format!(r#"<Relationship Id="{id}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="{to}"/>"#))
                    .collect();
                text.replace("</Relationships>", &(own + "</Relationships>"))
            }
            "[Content_Types].xml" if sheets.len() > 1 => {
                let (_, more) = types.split_once("/>").unwrap();
                text.replace("</Types>", &(more.to_owned() + "</Types>"))
            }
            _ => continue,
        }
        .into_bytes();
    }
    package(&parts).unwrap()
}
fn row(n: usize, cells: &[&str]) -> String {
    let cells: String = cells
        .iter()
        .enumerate()
        .map(|(i, cell)| {
            let at = format!("{}{n}", crate::ooxml::column(i));
            match cell.strip_prefix('=') {
                Some(f) => format!(
                    r#"<c r="{at}"><f>{}</f></c>"#,
                    f.replace('&', "&amp;").replace('<', "&lt;")
                ),
                None if cell.starts_with('<') => cell.replacen("<c", &format!(r#"<c r="{at}""#), 1),
                None if cell.is_empty() => String::new(),
                None if cell.parse::<f64>().is_ok() => format!(r#"<c r="{at}"><v>{cell}</v></c>"#),
                None => format!(r#"<c r="{at}" t="inlineStr"><is><t>{cell}</t></is></c>"#),
            }
        })
        .collect();
    format!(r#"<row r="{n}">{cells}</row>"#)
}
fn open(bytes: &[u8], sheet: &str) -> Store {
    Store::open(Cursor::new(bytes.to_vec()), "a.xlsx", sheet, &Default::default()).unwrap()
}
fn copy(bytes: &[u8], sheet: &str, edits: Value) -> Vec<u8> {
    tests::save(bytes, "a.xlsx", sheet, edits).unwrap().1
}
fn part(bytes: &[u8], name: &str) -> String {
    parts_of(bytes).into_iter().find(|p| p.0 == name).unwrap().1
}

#[test]
fn missing_results_are_calculated_shown_and_written_into_the_copy() {
    let first = [
        row(1, &["Item", "Net", "Tax", "Gross"]),
        row(2, &["Tea", "10", "=B2*0.19", "=B2+C2"]),
        row(3, &["Cups", "20", "=B3*0.19", "=B3+C3"]),
        row(
            4,
            &[
                "Sum",
                "=SUM(B2:B3)",
                "=SUM(C2:C3)",
                "=IF(D2<D3,\"up\",\"down\")",
                "=D3>D2",
            ],
        ),
    ];
    let second = [row(1, &["=Sales!B4*2", "=A2+1"]), row(2, &["=A1+1"])];
    let bytes = book(&[("Sales", &first.concat()), ("Total", &second.concat())]);
    let sales = open(&bytes, "Sales");
    let shown = |s: &Store, at: &[(usize, usize)]| at.iter().map(|&(r, c)| s.raw(r, c).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        shown(&sales, &[(1, 2), (2, 2), (1, 3), (3, 1), (3, 3), (3, 4)]),
        ["1.9", "3.8", "11.9", "30", "up", "1"]
    );
    assert_eq!(sales.value(3, 4), "TRUE");
    assert!(!sales.details(3, 1).doubtful);
    assert_eq!(
        sales.summary().notices,
        ["8 results were calculated here, because the file has none."]
    );
    // A formula of another sheet, and one that needs a row further down.
    assert_eq!(
        shown(&open(&bytes, "Total"), &[(0, 0), (1, 0), (0, 1)]),
        ["60", "61", "62"]
    );

    let saved = copy(
        &bytes,
        "Sales",
        json!([{"row":2,"column":2,"kind":"number","value":"30"}]),
    );
    let sheet = part(&saved, "xl/worksheets/sheet1.xml");
    for cell in [
        r#"<f>B2*0.19</f><v>5.7</v>"#,
        r#"<f>SUM(B2:B3)</f><v>50</v>"#,
        r#"<v>down</v>"#,
    ] {
        assert!(sheet.contains(cell), "{cell} {sheet}");
    }
    assert!(!sheet.contains("</f></c>"), "{sheet}");
    let other = part(&saved, "xl/worksheets/sheet2.xml");
    assert!(other.contains("<f>Sales!B4*2</f><v>100</v>"), "{other}");
    assert!(other.contains("<f>A2+1</f><v>102</v>"), "{other}");
    assert!(open(&saved, "Sales").summary().notices.is_empty());
}
#[test]
fn a_saved_result_that_differs_from_ours_is_never_replaced() {
    let rows = [
        row(1, &["4", r#"<c><f>A1*2</f><v>999</v></c>"#, "=B1+1"]),
        row(2, &["5", r#"<c t="str"><f>A2*2</f><v>old</v></c>"#, "=A2*2"]),
    ];
    let bytes = book(&[("Data", &rows.concat())]);
    let store = open(&bytes, "Data");
    assert_eq!((store.raw(0, 1), store.raw(1, 1)), ("999", "old"));
    assert_eq!((store.raw(0, 2), store.raw(1, 2)), ("1000", "10"));
    let saved = part(
        &copy(
            &bytes,
            "Data",
            json!([{"row":5,"column":1,"kind":"number","value":"1"}]),
        ),
        "xl/worksheets/sheet1.xml",
    );
    assert!(
        saved.contains("<f>A1*2</f><v>999</v>") && saved.contains("<f>A2*2</f><v>old</v>"),
        "{saved}"
    );
    assert!(saved.contains("<f>B1+1</f><v>1000</v>"), "{saved}");
}
#[test]
fn what_cannot_be_calculated_stays_empty_and_is_named_with_its_cell() {
    let rows = [
        row(1, &["1", "=B1+1", "=C2", "=A1+1"]),
        row(2, &["2", "=NOSUCHTHING(A1)", "=C1", "=B2*2"]),
        row(
            3,
            &[
                "text",
                r#"<c><f t="array" ref="B3:B4">A1:A2*2</f></c>"#,
                "=A3*2",
                "=1/0",
            ],
        ),
    ];
    let bytes = book(&[("Data", &rows.concat())]);
    let store = open(&bytes, "Data");
    assert_eq!((store.raw(0, 3), store.raw(2, 3)), ("2", "#DIV/0!"));
    for (r, c) in [(0, 1), (0, 2), (1, 1), (1, 2), (1, 3), (2, 1), (2, 2)] {
        assert_eq!(store.raw(r, c), "", "{r} {c}");
        assert!(store.details(r, c).doubtful);
        assert!(
            store.empty_reason(r, c).is_some_and(|why| why.ends_with('.')),
            "{r} {c}"
        );
    }
    assert!(store.empty_reason(1, 1).unwrap().contains("NOSUCHTHING"));
    let notices = store.summary().notices;
    assert_eq!(notices[0], "2 results were calculated here, because the file has none.");
    assert!(notices[1].starts_with("7 formulas stay empty. B1: "), "{}", notices[1]);
    assert!(notices[1].ends_with(" 5 more are empty too."), "{}", notices[1]);
    let saved = copy(
        &bytes,
        "Data",
        json!([{"row":9,"column":1,"kind":"number","value":"1"}]),
    );
    let saved = part(&saved, "xl/worksheets/sheet1.xml");
    assert!(saved.contains("<f>NOSUCHTHING(A1)</f></c>"), "{saved}");
    assert!(saved.contains("<f>A1+1</f><v>2</v>"), "{saved}");
}
#[test]
fn shared_formulas_are_followed_down_and_to_the_right() {
    let rows = [
        row(
            1,
            &[
                "1",
                "2",
                r#"<c><f t="shared" ref="C1:D3" si="0">A1*$A$1+B$1</f></c>"#,
                r#"<c><f t="shared" si="0"/></c>"#,
            ],
        ),
        row(
            2,
            &[
                "3",
                "4",
                r#"<c><f t="shared" si="0"/></c>"#,
                r#"<c><f t="shared" si="0"/></c>"#,
            ],
        ),
        row(
            3,
            &[
                "5",
                "6",
                r#"<c><f t="shared" si="0"/></c>"#,
                r#"<c><f t="shared" si="9"/></c>"#,
            ],
        ),
    ];
    let bytes = book(&[("Data", &rows.concat())]);
    let store = open(&bytes, "Data");
    let shown: Vec<_> = (0..3).flat_map(|r| [store.raw(r, 2), store.raw(r, 3)]).collect();
    // D is one to the right: B1*$A$1+C$1.
    assert_eq!(shown, ["3", "5", "5", "7", "7", ""]);
    let saved = part(
        &copy(
            &bytes,
            "Data",
            json!([{"row":1,"column":1,"kind":"number","value":"2"}]),
        ),
        "xl/worksheets/sheet1.xml",
    );
    // 2*2+2, 2*2+6, 3*2+2, 4*2+6 and 5*2+2.
    for value in ["<v>6</v>", "<v>10</v>", "<v>8</v>", "<v>14</v>", "<v>12</v>"] {
        assert!(saved.contains(value), "{value} {saved}");
    }
}
#[test]
fn a_new_formula_can_use_cells_that_were_calculated_here() {
    let rows = [
        row(1, &["north", "=2*5", "=SUBTOTAL(9,B1:B2)"]),
        row(2, &["south", "=2*6", "=SUBTOTAL(9,B1:C1)"]),
        row(3, &["north", "=2*7"]),
    ];
    let bytes = book(&[("Data", &rows.concat())]);
    let store = open(&bytes, "Data");
    // A part of a sum is not counted twice.
    assert_eq!((store.raw(0, 2), store.raw(1, 2)), ("22", "10"));
    let edits = json!([{"row":5,"column":1,"kind":"formula","value":"=SUMIFS(B1:B3,A1:A3,\"north\")"}]);
    let (reply, saved) = tests::save(&bytes, "a.xlsx", "Data", edits.clone()).unwrap();
    assert_eq!(reply["results"][0]["value"], 24.);
    assert_eq!(open(&saved, "Data").raw(4, 0), "24");
    let large = calculate_store(&store, &edits).unwrap();
    assert_eq!(large["results"][0]["value"], 24.);
}
#[test]
fn a_long_chain_and_very_many_formulas_end_with_results_or_a_reason() {
    // Each needs the one below it, over many more cells than one formula may follow.
    let chain: String = (1..=3000)
        .map(|r| row(r, &[&format!("=A{}+1", r + 1)]))
        .chain([row(3001, &["1"])])
        .collect();
    let store = open(&book(&[("Data", &chain)]), "Data");
    assert_eq!((store.raw(0, 0), store.raw(2999, 0)), ("3001", "2"));
    let many: String = (1..=30_000).map(|r| row(r, &["2", &format!("=A{r}*2")])).collect();
    let store = open(&book(&[("Data", &many)]), "Data");
    assert_eq!(store.raw(29_999, 1), "4");
    assert_eq!(
        store.summary().notices,
        ["30000 results were calculated here, because the file has none."]
    );
}
#[test]
fn a_streamed_copy_holds_the_results_too() {
    let rows = [
        row(1, &["4", "=A1*2", "=B1+1"]),
        row(2, &["5", "=A2*2", "=NOSUCHTHING(1)"]),
        row(3, &["6", r#"<c><f>A3*2</f><v>999</v></c>"#]),
    ];
    let bytes = book(&[("Data", &rows.concat())]);
    let dir = tempfile::tempdir().unwrap();
    let (source, target) = (dir.path().join("a.xlsx"), dir.path().join("b.xlsx"));
    std::fs::write(&source, &bytes).unwrap();
    let edits = json!([{"row":3,"column":3,"kind":"number","value":"1"}]);
    let store = open(&bytes, "Data");
    stream_save::export(&source, &target, &store, &edits).unwrap();
    let saved = part(&std::fs::read(&target).unwrap(), "xl/worksheets/sheet1.xml");
    for cell in [
        "<f>A1*2</f><v>8</v>",
        "<f>B1+1</f><v>9</v>",
        "<f>A2*2</f><v>10</v>",
        "<f>NOSUCHTHING(1)</f></c>",
        "<f>A3*2</f><v>999</v>",
    ] {
        assert!(saved.contains(cell), "{cell} {saved}");
    }
}
#[test]
fn the_view_with_a_chosen_heading_shows_the_same_results() {
    let rows = [
        row(1, &["Name", "Double"]),
        row(2, &["4", "=A2*2"]),
        row(3, &["5", "=NOSUCHTHING(1)"]),
    ];
    let sheet = content(
        &book(&[("Data", &rows.concat())]),
        "a.xlsx",
        "Data",
        &Default::default(),
    )
    .unwrap();
    let cell = |r: usize| sheet.rows[r].cells[1].clone();
    assert_eq!((cell(1).text.as_str(), cell(1).doubtful), ("8", false));
    assert_eq!((cell(2).text.as_str(), cell(2).doubtful), ("", true));
    assert_eq!(
        sheet.notices[0],
        "One result was calculated here, because the file has none."
    );
    assert!(
        sheet.notices[1].starts_with("One formula stays empty. B3: "),
        "{}",
        sheet.notices[1]
    );
}
#[test]
fn names_tables_and_formulas_of_one_array_cell_give_results_too() {
    let rows = [
        row(1, &["Item", "Net", "", "=Rate*2"]),
        row(
            2,
            &[
                "Tea",
                "10",
                "=SUM(Sales[Net])",
                r#"<c><f t="array" ref="D2">SUM(B2:B3*2)</f></c>"#,
            ],
        ),
        row(3, &["Cups", "20", "=Sales[[#This Row],[Net]]*3"]),
    ];
    let bytes = book(&[("Data", &rows.concat()), ("Other", &row(1, &["=Rate"]))]);
    let table = format!(
        r#"<table xmlns="{NS}" id="1" name="Sales" displayName="Sales" ref="A1:B3"><tableColumns count="2"><tableColumn id="1" name="Item"/><tableColumn id="2" name="Net"/></tableColumns></table>"#
    );
    let mut parts: Vec<(String, Vec<u8>)> = parts_of(&bytes).into_iter().map(|(n, t)| (n, t.into_bytes())).collect();
    for (name, data) in &mut parts {
        if name == "xl/workbook.xml" {
            let text = String::from_utf8(data.clone()).unwrap();
            let names = r#"</sheets><definedNames><definedName name="Rate">5</definedName><definedName name="Rate" localSheetId="0">7</definedName></definedNames>"#;
            *data = text.replace("</sheets>", names).into_bytes();
        }
    }
    let rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="t1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/table" Target="../tables/table1.xml"/></Relationships>"#;
    parts.push(("xl/worksheets/_rels/sheet1.xml.rels".into(), rels.as_bytes().to_vec()));
    parts.push(("xl/tables/table1.xml".into(), table.into_bytes()));
    let bytes = package(&parts).unwrap();
    let store = open(&bytes, "Data");
    let shown = [(0, 3), (1, 2), (1, 3), (2, 2)].map(|(r, c)| store.raw(r, c));
    // The name of the sheet goes before the one of the workbook.
    assert_eq!(shown, ["14", "30", "60", "60"]);
    assert_eq!(open(&bytes, "Other").raw(0, 0), "5");
    let edits = json!([{"row":2,"column":2,"kind":"number","value":"40"}]);
    let saved = part(&copy(&bytes, "Data", edits), "xl/worksheets/sheet1.xml");
    for cell in [
        "<f>SUM(Sales[Net])</f><v>60</v>",
        "SUM(B2:B3*2)</f><v>120</v>",
        "<f>Rate*2</f><v>14</v>",
    ] {
        assert!(saved.contains(cell), "{cell} {saved}");
    }
}
#[test]
fn a_change_of_looks_alone_supplies_results_and_touches_no_saved_one() {
    let rows = [
        row(1, &["4", "=A1*2", r#"<c><f>A1*3</f><v>12.0</v></c>"#]),
        row(2, &["5", "=NOSUCHTHING(1)", r#"<c><f>A2*3</f><v>999</v></c>"#]),
    ];
    let bytes = book(&[("Data", &rows.concat()), ("Next", &row(1, &["=Data!B1+1"]))]);
    let saved = copy(&bytes, "Data", json!([{"row":1,"column":1,"style":{"bold":true}}]));
    let first = part(&saved, "xl/worksheets/sheet1.xml");
    for cell in [
        "<f>A1*2</f><v>8</v>",
        "<f>A1*3</f><v>12.0</v>",
        "<f>A2*3</f><v>999</v>",
        "<f>NOSUCHTHING(1)</f></c>",
    ] {
        assert!(first.contains(cell), "{cell} {first}");
    }
    let next = part(&saved, "xl/worksheets/sheet2.xml");
    assert!(next.contains("<f>Data!B1+1</f><v>9</v>"), "{next}");
}
#[test]
fn a_missing_result_that_counts_on_an_uncertain_one_stays_empty() {
    // The saved 999 can't be explained. It counts as long as nothing under it changes.
    let rows = [
        row(1, &["4", r#"<c><f>A1*2</f><v>999</v></c>"#, "=B1+A2", "=C1*2"]),
        row(2, &["1", r#"<c><f>C1+1</f><v>7</v></c>"#, "=A2+3"]),
    ];
    let bytes = book(&[("Data", &rows.concat())]);
    let saved = |row: usize| {
        let edits = json!([{"row":row,"column":1,"kind":"number","value":"5"}]);
        let (reply, bytes) = tests::save(&bytes, "a.xlsx", "Data", edits).unwrap();
        (part(&bytes, "xl/worksheets/sheet1.xml"), reply["pending"].clone())
    };
    let (sheet, pending) = saved(2);
    for cell in [
        "<v>999</v>",
        "<f>B1+A2</f><v>1004</v>",
        "<f>C1*2</f><v>2008</v>",
        "<v>7</v>",
        "<v>8</v>",
    ] {
        assert!(sheet.contains(cell), "{cell} {sheet}");
    }
    assert_eq!(pending, 1);
    let (sheet, pending) = saved(1);
    for cell in [
        "<v>999</v>",
        "<f>B1+A2</f></c>",
        "<f>C1*2</f></c>",
        "<v>7</v>",
        "<f>A2+3</f><v>4</v>",
    ] {
        assert!(sheet.contains(cell), "{cell} {sheet}");
    }
    assert_eq!(pending, 4);
}
#[test]
fn a_sheet_that_is_read_alone_never_takes_an_unknown_result_for_an_empty_cell() {
    let chain: String = (1..=100)
        .map(|r| row(r, &[&format!("=A{}+1", r + 1)]))
        .chain([
            row(101, &["1"]),
            row(
                102,
                &[r#"<c><f t="array" ref="A102:A103">A100:A101*2</f></c>"#, "=A103+1"],
            ),
        ])
        .collect();
    let store = open(&book(&[("Data", &chain)]), "Data");
    let missing: Vec<_> = (0..100).map(|r| (r, 0)).chain([(101, 0), (101, 1)]).collect();
    // As for a file that is too large to be read as a whole, where nothing was calculated yet.
    let bytes = book(&[("Data", &chain)]);
    let bare = Store::preview(Cursor::new(bytes), "a.xlsx", "Data", &Default::default()).unwrap();
    let solved = missing_results(None, &bare, &missing);
    assert_eq!(solved.cells.get(&(1, 1)).map(Data::cached).as_deref(), Some("101"));
    assert!(!solved.cells.contains_key(&(102, 2)));
    // The list of missing results can end before the last of them.
    assert!(missing_results(None, &bare, &missing[..50]).cells.is_empty());
    assert_eq!((store.raw(0, 0), store.raw(101, 1)), ("101", ""));
}
