use ff_convert::{data, ooxml, workbook::store::Store};
use ff_core::{FoundTable, SheetKind, TableCell};
use std::io::Cursor;

#[test]
fn the_existing_open_document_reader_preserves_repeats_hidden_places_and_merged_cells() {
    let xml = r#"<document-content><body><spreadsheet>
    <table name="Orders">
        <table-column number-columns-repeated="2"/><table-column visibility="collapse"/>
        <table-row><table-cell><p>ID</p></table-cell><table-cell><p>Price</p></table-cell></table-row>
        <table-row number-rows-repeated="2"><table-cell><p>000127</p></table-cell><table-cell value-type="float" value="4"><p>4.00</p></table-cell></table-row>
        <table-row visibility="collapse"><table-cell><p>Hidden</p></table-cell></table-row>
        <table-row><table-cell number-columns-spanned="2"><p>Combined</p></table-cell></table-row>
    </table><table name="Second"><table-row><table-cell><p>Empty</p></table-cell></table-row></table>
    </spreadsheet></body></document-content>"#;
    let bytes = ooxml::package(&[("content.xml".into(), xml.as_bytes().to_vec())]).unwrap();
    let s = Store::open(Cursor::new(&bytes), "orders.ods", "", &Default::default()).unwrap();
    assert_eq!(s.name(), "Orders");
    assert_eq!(s.summary().sheets[1].name, "Second");
    assert_eq!(s.rows(), 5);
    assert_eq!(s.hidden_rows(), [4]);
    assert_eq!(s.hidden_columns(), [3]);
    assert_eq!(s.merged(), [[5, 1, 5, 2]]);
    assert_eq!(s.value(2, 0), "000127");
    assert_eq!(s.value(1, 1), "4.00");
    assert_eq!(s.details(1, 1).kind, SheetKind::Number);
    let next = Store::open(Cursor::new(&bytes), "orders.ods", "Second", &Default::default()).unwrap();
    assert_eq!(next.value(0, 0), "Empty");
}

#[test]
fn a_linked_open_document_sheet_warns_that_external_links_are_not_updated() {
    let xml = r#"<document-content xmlns:xlink="http://www.w3.org/1999/xlink"><body><spreadsheet>
    <table name="Orders" xlink:href="file:///shared/report.ods">
        <table-row><table-cell><p>ID</p></table-cell></table-row>
    </table>
    <table name="Local"><table-row><table-cell><a href="https://example.com"><p>site</p></a></table-cell></table-row></table>
    </spreadsheet></body></document-content>"#;
    let bytes = ooxml::package(&[("content.xml".into(), xml.as_bytes().to_vec())]).unwrap();
    let s = Store::open(Cursor::new(&bytes), "orders.ods", "", &Default::default()).unwrap();
    assert!(s
        .summary()
        .notices
        .iter()
        .any(|n| n == "External links are not updated."));
    let plain = r#"<document-content><body><spreadsheet>
    <table name="Orders"><table-row><table-cell><a href="https://example.com"><p>site</p></a></table-cell></table-row></table>
    </spreadsheet></body></document-content>"#;
    let bytes = ooxml::package(&[("content.xml".into(), plain.as_bytes().to_vec())]).unwrap();
    let s = Store::open(Cursor::new(&bytes), "orders.ods", "", &Default::default()).unwrap();
    assert!(s
        .summary()
        .notices
        .iter()
        .all(|n| n != "External links are not updated."));
}

#[test]
fn structured_imports_keep_the_reader_headings_and_text() {
    for (name,input) in [
        ("orders.json",r#"[{"ID":"000127","Units":7},{"ID":"000128","Units":9}]"#),
        ("orders.xml","<orders><order><ID>000127</ID><Units>7</Units></order><order><ID>000128</ID><Units>9</Units></order></orders>"),
        ("orders.html","<table><tr><th>ID</th><th>Units</th></tr><tr><td>000127</td><td>7</td></tr><tr><td>000128</td><td>9</td></tr></table>"),
    ] {
        let bytes=input.as_bytes();
        let table=data::import_bytes(bytes,name,&Default::default()).unwrap();
        let s=Store::open(Cursor::new(bytes),name,"",&Default::default()).unwrap();
        assert_eq!(s.rows(),3);
        assert!(s.source_row(1)>s.source_row(0));
        assert_eq!(s.columns(),2);
        for (c,label) in table.headers.iter().enumerate() {
            assert_eq!(s.raw(0,c),label);
            for (r,record) in table.rows.iter().enumerate() {
                assert_eq!(s.raw(r+1,c),record.cells[c]);
            }
        }
    }
}

#[test]
fn an_extracted_pdf_table_keeps_review_marks_and_source_rows() {
    let found = FoundTable {
        name: "Catering".into(),
        rows: 2,
        columns: 1,
        cells: vec![
            TableCell {
                text: "Order".into(),
                ..Default::default()
            },
            TableCell {
                row: 1,
                text: "000127".into(),
                doubt: "Check the digits".into(),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let store = Store::from_table(data::from_found_table(&found, "catering.pdf", false)).unwrap();
    assert_eq!(store.rows(), 2);
    assert_eq!(store.raw(1, 0), "000127");
    assert_eq!(store.source_row(1), 2);
    assert!(store.details(1, 0).doubtful);
    assert!(!store.summary().notices.is_empty());
}
