//! What is shown and edited of an OpenDocument sheet.
use super::*;

#[test]
fn an_open_document_is_filtered_by_its_own_words_and_a_day_is_edited_as_a_day() {
    let dir = tempfile::tempdir().unwrap();
    let cell = |kind: &str, value: &str, words: &str| {
        format!(r#"<table-cell value-type="{kind}" {kind}-value="{value}" value="{value}"><p>{words}</p></table-cell>"#)
    };
    let row = |day: &str, shown: &str, yes: &str, said: &str, sum: &str| {
        let sum = format!(r#"<table-cell value-type="float" value="{sum}"><p>{sum} kg</p></table-cell>"#);
        let cells = cell("date", day, shown) + &cell("boolean", yes, said) + &sum;
        format!("<table-row>{cells}</table-row>")
    };
    let head = "<table-row><table-cell><p>When</p></table-cell><table-cell><p>Paid</p></table-cell><table-cell><p>Load</p></table-cell></table-row>";
    let rows = row("2026-03-04", "04-03-2026", "true", "WAAR", "12.5")
        + &row("2025-12-31", "31-12-2025", "false", "ONWAAR", "700");
    let xml = format!(
        r#"<document-content><body><spreadsheet><table name="Data">{head}{rows}</table></spreadsheet></body></document-content>"#
    );
    let book = ff_convert::ooxml::package(&[("content.xml".into(), xml.into_bytes())]).unwrap();
    let file = Input {
        path: dir.path().join("list.ods"),
        name: "list.ods".into(),
        ..Default::default()
    };
    std::fs::write(&file.path, book).unwrap();
    let mut s = Window::default();
    let mut rows = |col: usize, op: &str, value: &str| {
        let query = json!({"filters":[{"col":col,"op":op,"value":value}]});
        let view = s.run("table.view", &file, &json!({"query":query}), None).unwrap();
        view["rows"].as_u64().unwrap() - 1
    };
    assert_eq!(rows(1, "equals", "04-03-2026"), 1);
    assert_eq!(rows(1, "contains", "2026"), 1);
    assert_eq!(rows(2, "equals", "WAAR"), 1);
    assert_eq!(rows(3, "equals", "12.5"), 1);
    assert_eq!(rows(3, "greater", "100"), 1);
    let cell = s.run("table.cell", &file, &json!({"row":2,"column":1}), None).unwrap();
    assert_eq!(cell["typed"], "2026-03-04");
}
