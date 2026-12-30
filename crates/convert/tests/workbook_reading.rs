use ff_convert::workbook::{self, store::Store};
use ff_core::{DataImportOptions, SheetKind};
use serde_json::json;
use std::io::Cursor;

#[test]
fn prices_are_numeric_but_identifiers_versions_and_unsupported_precision_stay_text() {
    let source = b"List\nStudent ID;Version;Amount;Precise;Local;Identifier;Order IDs\n00123;1.10;12.50;12345678901234.56;1.234,50;1.200;1.10\n9007199254740993;1.20;25.00;12345678901234.57;12,50;1.210;1.20";
    let options = DataImportOptions {
        delimiter: Some(';'),
        header_row: Some(1),
        ..Default::default()
    };
    let name = "list.csv";
    let full = workbook::content(source, name, name, &options).unwrap();
    let window = Store::open(Cursor::new(source), name, name, &options).unwrap();
    for row in [2, 3] {
        assert_eq!(full.rows[row].cells.len(), 7);
        for (col, cell) in full.rows[row].cells.iter().enumerate() {
            assert_eq!(cell.kind, if col == 2 { SheetKind::Number } else { SheetKind::Text });
            let shown = window.details(row, col);
            assert_eq!(cell.kind, shown.kind);
            assert_eq!(cell.raw, shown.raw);
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join(name);
    let output = dir.path().join("copy.xlsx");
    std::fs::write(&input, source).unwrap();
    let params = json!({"sheet":name,"options":options,"edits":[
        {"row":3,"column":5,"kind":"number","value":"1234.50"},
        {"row":4,"column":5,"kind":"number","value":"12.50"}
    ]});
    workbook::edit::run(&input, name, &params, Some(&output)).unwrap();
    let saved = Store::open(
        std::fs::File::open(output).unwrap(),
        "copy.xlsx",
        "Data",
        &Default::default(),
    )
    .unwrap();
    for row in [2, 3] {
        for col in [0, 1, 3, 5, 6] {
            assert_eq!(saved.details(row, col).kind, SheetKind::Text);
            assert_eq!(saved.raw(row, col), window.raw(row, col));
        }
        assert_eq!(saved.details(row, 2).kind, SheetKind::Number);
        assert_eq!(saved.details(row, 4).kind, SheetKind::Number);
    }
    assert_eq!(saved.raw(2, 4).parse::<f64>().unwrap(), 1234.5);
    assert_eq!(saved.raw(3, 4).parse::<f64>().unwrap(), 12.5);
    assert_eq!(std::fs::read(input).unwrap(), source);
}

#[test]
fn a_numeric_sample_does_not_turn_later_codes_into_numbers() {
    let source = format!("Value\n{}00123\n9007199254740993\n12.50\n", "1\n".repeat(256));
    let store = Store::open(Cursor::new(source), "mixed.csv", "", &Default::default()).unwrap();
    assert_eq!(store.details(257, 0).kind, SheetKind::Text);
    assert_eq!(store.details(258, 0).kind, SheetKind::Text);
    assert_eq!(store.details(259, 0).kind, SheetKind::Number);
}
