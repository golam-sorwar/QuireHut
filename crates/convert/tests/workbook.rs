use ff_convert::{
    builtin::{ink::Ink, xlsx},
    ooxml, workbook,
};
use ff_core::{DataImportOptions, SheetKind};
use std::process::Command;

#[test]
fn the_workbook_keeps_its_cells_hidden_places_and_original_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let made = Command::new("python3")
        .args(["-I", "../../tests/fixtures/features/make.py"])
        .arg(dir.path())
        .status()
        .unwrap();
    assert!(made.success());
    let path = dir.path().join("orders.xlsx");
    let bytes = std::fs::read(&path).unwrap();
    let options = DataImportOptions::default();
    let book = workbook::summary(&bytes, "orders.xlsx", &options).unwrap();
    assert_eq!(book.sheets.len(), 2);
    assert_eq!(book.sheets[0].name, "Orders");
    assert_eq!((book.sheets[0].rows, book.sheets[0].columns), (89, 6));
    assert!(book.sheets[1].hidden);
    let s = workbook::content(&bytes, "orders.xlsx", "Orders", &options).unwrap();
    assert_eq!(s.merged, [[1, 1, 1, 6]]);
    assert_eq!((s.frozen_rows, s.frozen_columns), (3, 1));
    assert_eq!(s.heading, 3);
    assert_eq!(s.rows[1].row, 3);
    assert_eq!(s.rows.len(), 88);
    let title = &s.rows[0].cells[0];
    assert_eq!(title.text, "Campus orders");
    assert!(s.looks[title.look].bold);
    assert_eq!(s.looks[title.look].fill.as_deref(), Some("#dcefe4"));
    assert!(s.widths[2] > s.widths[0]);
    for (i, row) in s.rows.iter().skip(2).enumerate() {
        assert_eq!(row.row, i + 4);
        assert_eq!(
            row.cells.iter().map(|c| c.column).collect::<Vec<_>>(),
            [1, 2, 3, 4, 5, 6]
        );
        assert_eq!(row.cells[0].raw, format!("{:06}", 127 + i));
        assert_eq!(row.cells[2].raw, (9012345678901234567u64 + i as u64).to_string());
        assert_eq!(row.cells[2].text, row.cells[2].raw);
        assert_eq!(row.cells[3].kind, SheetKind::Date);
        assert_eq!(row.cells[5].formula, Some(format!("E{}*2", i + 4)));
        // The file has no results for these.
        let price: f64 = row.cells[4].raw.parse().unwrap();
        assert_eq!(row.cells[5].raw.parse(), Ok(price * 2.));
        assert!(!row.cells[5].doubtful);
    }
    let hidden = workbook::content(&bytes, "orders.xlsx", "Archive", &options).unwrap();
    assert_eq!(hidden.hidden_columns, [2]);
    assert_eq!(hidden.hidden_rows, [2]);
    assert_eq!(hidden.rows[1].cells[0].text, "000126");
    assert!(workbook::content(&bytes, "orders.xlsx", "Missing", &options).is_err());
    assert_eq!(bytes, std::fs::read(path).unwrap());
}

fn example(late: bool) -> Vec<u8> {
    let book = format!(
        r#"<workbook xmlns:r="{}"><workbookPr date1904="{}"/><sheets><sheet name="Sample" r:id="sheet"/></sheets></workbook>"#,
        ooxml::REL,
        u8::from(late)
    );
    let rels = ooxml::rels(&[
        ("sheet", "worksheet", "worksheets/s.xml"),
        ("styles", "styles", "styles.xml"),
    ]);
    let styles = r#"<styleSheet><numFmts><numFmt numFmtId="165" formatCode="yyyy-mm-dd"/></numFmts>
      <cellXfs><xf numFmtId="0"/><xf numFmtId="165"/></cellXfs></styleSheet>"#;
    let sheet = r#"<worksheet><sheetData>
      <row r="7"><c r="B7" s="1"><v>1</v></c><c r="C7"><v>3</v></c></row>
      <row r="8"><c r="B8"><f>SUM(B7:C7)</f></c><c r="C8"><f>1+1</f><v>9</v></c></row>
      <row r="9"><c r="C9" t="e"><v>#N/A</v></c><c r="E9" t="b"><v>1</v></c></row>
      </sheetData></worksheet>"#;
    ooxml::package(&[
        ("xl/workbook.xml".into(), book.into_bytes()),
        ("xl/_rels/workbook.xml.rels".into(), rels.into_bytes()),
        ("xl/styles.xml".into(), styles.as_bytes().to_vec()),
        ("xl/worksheets/s.xml".into(), sheet.as_bytes().to_vec()),
    ])
    .unwrap()
}

#[test]
fn both_calendars_show_saved_values_and_the_total_that_the_file_has_no_result_for() {
    for (late, date) in [(false, "1900-01-01"), (true, "1904-01-02")] {
        let bytes = example(late);
        let s = workbook::content(&bytes, "dates.xlsx", "Sample", &Default::default()).unwrap();
        assert_eq!(s.rows[0].row, 7);
        let c = &s.rows[0].cells[0];
        assert_eq!(c.column, 2);
        assert_eq!(c.text, date);
        assert_eq!(c.raw, "1");
        assert_eq!(c.kind, SheetKind::Date);
        // Only the missing result is calculated. The saved 9 stays, although 1+1 is something else.
        assert_eq!(s.rows[1].cells[0].text, "4");
        assert_eq!(s.rows[1].cells[0].formula.as_deref(), Some("SUM(B7:C7)"));
        assert_eq!(s.rows[1].cells[1].text, "9");
        assert_eq!(s.rows[2].cells[0].kind, SheetKind::Error);
        assert_eq!(s.rows[2].cells[1].kind, SheetKind::Boolean);
        let printed = xlsx::read(&bytes, &mut Ink::new()).unwrap();
        assert_eq!(printed[0].cells[&(7, 1)].text[0].0, "4");
    }
}

#[test]
fn a_damaged_or_oversized_package_is_refused_before_reading_the_cells() {
    let options = DataImportOptions::default();
    assert!(workbook::summary(b"PK bad package", "bad.xlsx", &options).is_err());
    let mut large = example(false);
    let central = large.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    large[central + 24..central + 28].copy_from_slice(&(3u32 << 30).to_le_bytes());
    assert!(workbook::summary(&large, "large.xlsx", &options).is_err());
}

#[test]
fn quoted_lines_empty_cells_and_leading_zeroes_survive_delimited_input() {
    let options = DataImportOptions::default();
    let bytes = b"Order,Campus,Note\n000127,,\"one\ntwo\"\n000128,Cork,";
    let s = workbook::content(bytes, "orders.csv", "orders.csv", &options).unwrap();
    assert_eq!(s.delimiter.as_deref(), Some(","));
    assert_eq!(s.rows[1].cells[0].text, "000127");
    assert_eq!(s.rows[1].cells[1].column, 3);
    assert_eq!(s.rows[1].cells[1].text, "one\ntwo");
    assert_eq!(s.rows[2].row, 4);
    let tsv = b"Order\tCampus\n000127\tCork";
    let book = workbook::summary(tsv, "orders.tsv", &options).unwrap();
    assert_eq!(book.sheets[0].columns, 2);
    assert_eq!(book.sheets[0].rows, 2);
}

#[test]
fn a_hundred_thousand_records_reach_the_last_row() {
    let mut body = String::from("Order,Campus\n");
    for i in 0..100_000 {
        body.push_str(&format!("{i:06},Cork\n"));
    }
    let s = workbook::content(body.as_bytes(), "orders.csv", "orders.csv", &Default::default()).unwrap();
    assert_eq!(s.rows.len(), 100_001);
    assert_eq!(s.rows.last().unwrap().cells[0].text, "099999");
}

#[test]
fn a_ragged_file_does_not_pad_each_row_to_the_width_of_the_widest() {
    let body = format!("Order{}Note\n{}", ",".repeat(1999), "000127\n".repeat(3000));
    let s = workbook::content(
        body.as_bytes(),
        "ragged.csv",
        "ragged.csv",
        &DataImportOptions {
            delimiter: Some(','),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(s.rows[0].cells[1].column, 2000);
    assert_eq!(s.rows.iter().map(|r| r.cells.len()).sum::<usize>(), 3002);
    assert!(!s.notices.is_empty());
}

#[test]
fn the_reading_choices_keep_the_title_and_the_actual_heading_addresses() {
    let source = b"Orders\nCode;City;Paid\n001;Cork;31/01/2024\n002;Dubl\xedn;17/03/2024\n";
    let options = DataImportOptions {
        delimiter: Some(';'),
        encoding: Some("windows-1252".into()),
        header_row: Some(1),
        date_convention: Some("dmy".into()),
        ..Default::default()
    };
    let sheet = workbook::content(source, "orders.csv", "orders.csv", &options).unwrap();
    assert_eq!((sheet.heading, sheet.rows[0].row), (2, 1));
    assert_eq!(sheet.rows[2].cells[0].kind, SheetKind::Text);
    assert_eq!(sheet.rows[3].cells[1].text, "Dublín");
    assert_eq!(sheet.rows[3].cells[2].kind, SheetKind::Date);
    assert_eq!(sheet.encoding, "windows-1252");
    assert_eq!(sheet.delimiter.as_deref(), Some(";"));
    assert_eq!(sheet.date_convention, "dmy");
}

#[test]
fn large_sheet_does_not_block_others_or_expose_hidden_cells_in_the_plain_table() {
    let index = format!(
        r#"<workbook xmlns:r="{}"><sheets><sheet name="Large" r:id="large"/><sheet name="Safe" r:id="safe"/></sheets></workbook>"#,
        ooxml::REL
    );
    let rels = ooxml::rels(&[
        ("large", "worksheet", "worksheets/large.xml"),
        ("safe", "worksheet", "worksheets/safe.xml"),
    ]);
    let large = format!(
        "<worksheet><cols>{}</cols><sheetData/></worksheet>",
        r#"<col min="1" max="16384"/>"#.repeat(306)
    );
    let safe = r#"<worksheet><cols><col min="2" max="2" hidden="1"/></cols><sheetData>
    <row r="3"><c t="str"><v>ID</v></c><c t="str"><v>Secret</v></c><c t="str"><v>Count</v></c></row>
    <row r="4"><c t="str"><v>000127</v></c><c t="str"><v>Secret</v></c><c><f>3+4</f><v>7</v></c></row>
    <row r="5" hidden="1"><c t="str"><v>Secret</v></c></row>
    <row r="6"><c><v>9012345678901234567</v></c><c r="C6"><f t="shared" si="0"/></c></row>
    </sheetData></worksheet>"#;
    let bytes = ooxml::package(&[
        ("xl/workbook.xml".into(), index.into_bytes()),
        ("xl/_rels/workbook.xml.rels".into(), rels.into_bytes()),
        ("xl/worksheets/large.xml".into(), large.into_bytes()),
        ("xl/worksheets/safe.xml".into(), safe.as_bytes().to_vec()),
    ])
    .unwrap();
    let options = DataImportOptions::default();
    let summary = workbook::summary(&bytes, "book.xlsx", &options).unwrap();
    assert_eq!(summary.sheets[1].rows, 6);
    assert!(workbook::content(&bytes, "book.xlsx", "Large", &options).is_err());
    let json = workbook::plain(&bytes, "book.xlsx", "Safe", &options).unwrap();
    assert!(!json.to_string().contains("Secret"));
    assert_eq!(json["heading"], 3);
    assert_eq!(json["hiddenRows"], serde_json::json!([5]));
    assert_eq!(json["hiddenColumns"], serde_json::json!([2]));
    let table: ff_core::DataTable = serde_json::from_value(json).unwrap();
    assert_eq!(table.headers, ["ID", "Count"]);
    assert_eq!(table.rows.len(), 2);
    assert_eq!(table.rows[0].cells, ["000127", "7"]);
    assert_eq!(table.rows[0].formulas[1].as_deref(), Some("3+4"));
    assert_eq!(table.rows[1].source_row, 6);
    assert_eq!(table.rows[1].cells, ["9012345678901234567", ""]);
    assert_eq!(table.rows[1].doubtful, [1]);
}

#[test]
fn blank_records_survive_both_csv_views_but_quoted_lines_do_not_add_a_row() {
    let bytes = b"ID,Note\n000127,\"a\nb\"\n,\n000128,end";
    let opts = DataImportOptions {
        delimiter: Some(','),
        ..Default::default()
    };
    let sheet = workbook::content(bytes, "book.csv", "book.csv", &opts).unwrap();
    assert_eq!(sheet.rows[2].row, 4);
    let json = workbook::plain(bytes, "book.csv", "book.csv", &opts).unwrap();
    assert_eq!(json["rows"][1]["sourceRow"], 4);
    assert_eq!(json["rows"][2]["cells"][0], "000128");
}
