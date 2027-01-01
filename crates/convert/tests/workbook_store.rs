use ff_convert::{
    ooxml,
    workbook::{self, store::Store},
};
use ff_core::{DataImportOptions, SheetKind};
use std::io::{Cursor, Write};

fn open(bytes: &[u8], name: &str) -> Store {
    Store::open(Cursor::new(bytes), name, "", &Default::default()).unwrap()
}

#[test]
fn workbook_notices_follow_package_evidence_and_only_edited_copies_keep_it() {
    use serde_json::json;
    use std::io::Read;
    const NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let name = "orders.xlsm";
    assert!(open(&example(false, ""), name).summary().notices.is_empty());
    let index = format!(
        r#"<workbook xmlns="{NS}" xmlns:r="{}"><sheets><sheet name="Orders" sheetId="1" r:id="a"/></sheets>
        <externalReferences><externalReference r:id="b"/></externalReferences></workbook>"#,
        ooxml::REL
    );
    let rels = ooxml::rels(&[
        ("a", "worksheet", "worksheets/sheet1.xml"),
        ("b", "externalLink", "externalLinks/externalLink1.xml"),
        ("c", "connections", "custom.xml"),
    ]);
    let sheet = format!(
        r#"<worksheet xmlns="{NS}"><sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData></worksheet>"#
    );
    let parts: [(&str, &[u8]); 3] = [
        ("xl/vbaProject.bin", b"\x00\xffInert marker"),
        ("xl/externalLinks/externalLink1.xml", b"<externalLink/>"),
        (
            "xl/custom.xml",
            b"<connections><connection name='private'/></connections>",
        ),
    ];
    let package = |worksheet: &str| {
        let mut files = vec![
            ("[Content_Types].xml".into(), ooxml::types(&[]).into_bytes()),
            ("xl/workbook.xml".into(), index.as_bytes().to_vec()),
            ("xl/_rels/workbook.xml.rels".into(), rels.as_bytes().to_vec()),
            ("xl/worksheets/sheet1.xml".into(), worksheet.as_bytes().to_vec()),
        ];
        files.extend(parts.map(|(path, data)| (path.to_string(), data.to_vec())));
        ooxml::package(&files).unwrap()
    };
    let bytes = package(&sheet);
    let expected = [
        "Macros are not run. Check the saved values.",
        "External links are not updated.",
        "Data connections are not refreshed.",
    ];
    let options = DataImportOptions::default();
    let preview = Store::preview(Cursor::new(&bytes), name, "", &options).unwrap();
    assert_eq!(preview.summary().notices, expected);
    assert_eq!(workbook::summary(&bytes, name, &options).unwrap().notices, expected);
    let store = open(&bytes, name);
    assert_eq!(store.summary().notices, expected);

    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join(name);
    let edited = dir.path().join("edited.xlsm");
    let values = dir.path().join("values.xlsx");
    std::fs::write(&source, &bytes).unwrap();
    let edit = json!({"sheet":"Orders","edits":[{"row":1,"column":1,"kind":"number","value":"2"}]});
    workbook::edit::run(&source, name, &edit, Some(&edited)).unwrap();
    workbook::give_back::export(&store, &json!({"scope":"all","format":"xlsx"}), &values, &[], &[], 0).unwrap();
    let reopened = open(&std::fs::read(&edited).unwrap(), name);
    assert_eq!(reopened.raw(0, 0), "2");
    assert_eq!(reopened.summary().notices, expected);
    let exported = open(&std::fs::read(&values).unwrap(), "values.xlsx");
    assert_eq!(exported.raw(0, 0), "1");
    assert!(exported.summary().notices.is_empty());
    let mut saved = zip::ZipArchive::new(std::fs::File::open(edited).unwrap()).unwrap();
    let flat = zip::ZipArchive::new(std::fs::File::open(values).unwrap()).unwrap();
    for (path, data) in parts {
        let mut kept = Vec::new();
        saved.by_name(path).unwrap().read_to_end(&mut kept).unwrap();
        assert_eq!(kept, data, "{path}");
        assert!(flat.index_for_name(path).is_none());
    }
    assert_eq!(std::fs::read(source).unwrap(), bytes);

    // Reading a value does not mean we can safely rewrite its worksheet.
    let blocked = dir.path().join("blocked.xlsm");
    let copy = dir.path().join("copy.xlsm");
    for unsupported in [
        sheet.replace(&format!(r#" xmlns="{NS}""#), ""),
        sheet.replace("</worksheet>", r#"<sheetProtection sheet="1"/></worksheet>"#),
        sheet.replace(r#"<c r="A1""#, r#"<c r="A1" vm="1""#),
    ] {
        let original = package(&unsupported);
        assert_eq!(open(&original, name).raw(0, 0), "1");
        std::fs::write(&blocked, &original).unwrap();
        assert!(
            workbook::edit::run(&blocked, name, &edit, Some(&copy)).is_err(),
            "{unsupported}"
        );
        assert!(!copy.exists());
        assert_eq!(std::fs::read(&blocked).unwrap(), original);
    }
}

#[test]
fn two_hundred_generated_files_agree_with_the_existing_reader() {
    for n in 0..200 {
        let (name, bytes) = if n % 4 == 0 {
            (
                "orders.xlsx",
                example(
                    n % 8 == 0,
                    &format!(
                        r#"<row r="2"><c r="A2" t="s"><v>0</v></c><c r="B2" s="1"><v>{}</v></c><c r="C2"><f>B2*2</f><v>{}</v></c></row>"#,
                        n + 1,
                        (n + 1) * 2
                    ),
                ),
            )
        } else {
            let delim = [',', '\t', ';'][n % 3];
            let body = format!("Order{delim}Place{delim}Note\r\n{n:06}{delim}\"Cork {delim} city\"{delim}\"one\r\n\"\"two\"\"\"\r\n000127{delim}Spáinn{delim}中文");
            (
                if delim == '\t' { "orders.tsv" } else { "orders.csv" },
                body.into_bytes(),
            )
        };
        let store = open(&bytes, name);
        let reference = workbook::content(&bytes, name, store.name(), &Default::default()).unwrap();
        assert_eq!(store.source_row(store.heading()), reference.heading);
        for row in reference.rows {
            let at = (0..store.rows()).find(|&at| store.source_row(at) == row.row).unwrap();
            for cell in row.cells {
                let actual = store.details(at, cell.column - 1);
                assert_eq!(actual.text, cell.text);
                assert_eq!(actual.raw, cell.raw);
                assert_eq!(actual.formula, cell.formula);
                assert_eq!(actual.kind, cell.kind);
            }
        }
    }
}

fn example(late: bool, rows: &str) -> Vec<u8> {
    let book = format!(
        r#"<workbook xmlns:r="{}"><workbookPr date1904="{}"/><sheets><sheet name="Orders" r:id="main"/><sheet name="Other" state="hidden" r:id="other"/></sheets></workbook>"#,
        ooxml::REL,
        u8::from(late)
    );
    let rels = ooxml::rels(&[
        ("main", "worksheet", "worksheets/one.xml"),
        ("other", "worksheet", "worksheets/two.xml"),
        ("styles", "styles", "styles.xml"),
        ("strings", "sharedStrings", "sharedStrings.xml"),
    ]);
    let styles = r#"<styleSheet><numFmts><numFmt numFmtId="165" formatCode="yyyy-mm-dd"/></numFmts><fonts><font/><font><b/></font></fonts><cellXfs><xf numFmtId="0"/><xf numFmtId="165" fontId="1"/></cellXfs></styleSheet>"#;
    let sheet = format!(
        r#"<worksheet><sheetViews><sheetView><pane xSplit="1" ySplit="1" state="frozen"/></sheetView></sheetViews><cols><col min="4" max="4" hidden="1"/><col min="1" max="1" width="21"/></cols><sheetData>
    <row r="1"><c r="A1" t="inlineStr"><is><t>Order &amp; number</t></is></c><c r="B1" t="str"><v>Date</v></c></row>
    {rows}</sheetData><mergeCells><mergeCell ref="A7:B7"/></mergeCells></worksheet>"#
    );
    ooxml::package(&[
        ("xl/workbook.xml".into(), book.into_bytes()),
        ("xl/_rels/workbook.xml.rels".into(), rels.into_bytes()),
        ("xl/styles.xml".into(), styles.as_bytes().to_vec()),
        (
            "xl/sharedStrings.xml".into(),
            b"<sst><si><t>000127</t></si></sst>".to_vec(),
        ),
        ("xl/worksheets/one.xml".into(), sheet.into_bytes()),
        (
            "xl/worksheets/two.xml".into(),
            b"<worksheet><sheetData/></worksheet>".to_vec(),
        ),
        (
            "xl/worksheets/_rels/one.xml.rels".into(),
            ooxml::rels(&[("comments", "comments", "../comments.xml")]).into_bytes(),
        ),
        (
            "xl/comments.xml".into(),
            br#"<comments><commentList><comment ref="A1"><text><t>Check</t></text></comment></commentList></comments>"#
                .to_vec(),
        ),
    ])
    .unwrap()
}

#[test]
fn streaming_excel_keeps_styles_sparse_positions_and_saved_results() {
    let bytes = example(
        true,
        r#"<row r="2"><c r="A2"><v>9012345678901234567</v></c><c r="B2" s="1"><v>1</v></c><c r="C2"><f t="shared" si="0" ref="C2:C3">B2*2</f><v>0</v></c></row>
    <row r="3" hidden="1"><c r="C3"><f t="shared" si="0"/></c></row>
    <row r="1048576"><c r="XFD1048576" t="b"><v>1</v></c></row>"#,
    );
    let s = open(&bytes, "orders.xlsm");
    assert_eq!(s.rows(), 1_048_576);
    assert_eq!(s.columns(), 16_384);
    assert_eq!(s.value(1, 0), "9012345678901234567");
    assert_eq!(s.value(1, 1), "1904-01-02");
    assert_eq!(s.details(1, 1).kind, SheetKind::Date);
    assert!(s.looks()[s.details(1, 1).look].bold);
    assert_eq!(s.raw(1, 1), "1");
    assert_eq!(s.value(1, 2), "0");
    assert_eq!(s.details(1, 2).formula.as_deref(), Some("B2*2"));
    // This one has no result in the file.
    assert_eq!(s.value(2, 2), "0");
    assert!(!s.details(2, 2).doubtful);
    assert_eq!(s.hidden_rows(), [3]);
    assert_eq!(s.hidden_columns(), [4]);
    assert!(s.widths()[0] > s.widths()[1]);
    assert_eq!(s.merged(), [[7, 1, 7, 2]]);
    assert_eq!((s.frozen_rows(), s.frozen_columns()), (1, 1));
    assert_eq!(s.comment(0, 0), Some("Check"));
    assert!(s.summary().sheets[1].hidden);
    assert_eq!(s.value(1_048_575, 16_383), "TRUE");
    assert_eq!(s.value(1_048_575, 16_382), "");
    assert_eq!(s.raw(usize::MAX, usize::MAX), "");
}

#[test]
fn a_shared_formula_moves_its_cells_and_leaves_names_and_sheets() {
    let first = "Rate2*A2+Other1!B2+LOG10(A2)+$A$2+_x1+Größe3+A2:B3";
    let rows = format!(
        r#"<row r="2"><c r="C2"><f t="shared" si="0" ref="C2:C3">{first}</f><v>0</v></c></row>
    <row r="3"><c r="C3"><f t="shared" si="0"/><v>0</v></c></row>"#
    );
    let s = open(&example(false, &rows), "orders.xlsx");
    let next = s.details(2, 2).formula.unwrap();
    assert_eq!(next, "Rate2*A3+Other1!B3+LOG10(A3)+$A$2+_x1+Größe3+A3:B4");
}

#[test]
fn malformed_excel_addresses_packages_and_nested_markup_are_refused() {
    for rows in [
        "<row r='1048577'/>",
        "<row r='2'><c r='XFE2'/></row>",
        "<row r='2'><c r='A3'/></row>",
        "<row r='2'><c><v>2</v></row>",
        "<row><c t='s'><v>20</v></c></row>",
        &format!("{}{}", "<a>".repeat(205), "</a>".repeat(205)),
    ] {
        assert!(
            Store::open(
                Cursor::new(example(false, rows)),
                "orders.xlsx",
                "",
                &Default::default()
            )
            .is_err(),
            "{rows}"
        );
    }
    assert!(Store::open(Cursor::new(b"PK bad"), "orders.xlsx", "", &Default::default()).is_err());
}

#[test]
fn a_ragged_csv_keeps_line_numbers_headings_encoding_and_field_boundaries() {
    let bytes = b"Orders\r\nOrder;Place;Amount\r\n000127;Dubl\xedn;23\r\n;;\r\n999999;\"a\r\nb\";1\r\n000128";
    let options = DataImportOptions {
        delimiter: Some(';'),
        encoding: Some("windows-1252".into()),
        header_row: Some(1),
        ..Default::default()
    };
    let s = Store::open(Cursor::new(bytes), "orders.csv", "", &options).unwrap();
    assert_eq!((s.rows(), s.heading(), s.columns()), (6, 1, 3));
    assert_eq!(s.raw(2, 1), "Dublín");
    assert_eq!(s.raw(3, 0), "");
    assert_eq!(s.value(4, 1), "a\r\nb");
    assert_eq!(s.source_row(5), 7);
    assert_eq!(s.raw(5, 2), "");
    assert!(!s.summary().notices.is_empty());
}

#[test]
fn text_after_a_closing_quote_stays_in_its_field() {
    let source = "Size,Note\n\"5\" tall,\"a \"\"b\"\"\" c\n\"x\",y\n";
    let s = Store::open(Cursor::new(source.as_bytes()), "sizes.csv", "", &Default::default()).unwrap();
    assert_eq!((s.raw(1, 0), s.raw(1, 1)), ("5 tall", "a \"b\" c"));
    assert_eq!((s.raw(2, 0), s.raw(2, 1)), ("x", "y"));
}

#[test]
fn an_early_window_and_a_parallel_scan_agree_across_multiline_records() {
    let mut body = b"Order,Message,Price\n".to_vec();
    for i in 0..100_001 {
        writeln!(body, "{i:08},\"line 1\nline \"\"2\"\"\",9.99").unwrap();
    }
    let first = Store::preview(Cursor::new(&body), "orders.csv", "", &Default::default()).unwrap();
    assert_eq!(first.rows(), 128);
    let s = open(&body, "orders.csv");
    assert_eq!(s.rows(), 100_002);
    assert_eq!(s.raw(127, 0), first.raw(127, 0));
    for r in 1..s.rows() {
        assert_eq!(s.source_row(r), 2 * r);
        assert_eq!(s.raw(r, 0), format!("{:08}", r - 1));
        assert_eq!(s.raw(r, 1), "line 1\nline \"2\"");
        assert_eq!(s.raw(r, 2), "9.99");
    }
}

/// Optional large fixtures are generated outside the measured interval.
#[test]
fn measured_reader() {
    use std::{io::BufWriter, time::Instant};
    use zip::{write::SimpleFileOptions, ZipWriter};
    let spec = std::env::var("QH_SHEET_MEASURE").unwrap_or_else(|_| "csv:1000".into());
    let (kind, n) = spec.split_once(':').unwrap();
    let n: usize = n.parse().unwrap();
    assert!(matches!(kind, "csv" | "xlsx") && n >= 128 && n <= if kind == "csv" { 5_000_000 } else { 1_048_575 });
    let name = format!("orders.{kind}");
    let mut file = tempfile::tempfile().unwrap();
    if kind == "csv" {
        let mut out = BufWriter::with_capacity(1 << 20, &mut file);
        writeln!(out, "Order,Campus,Date,Reference,Place,Price,Rate,Units,State,Product").unwrap();
        for row in 1..=n {
            writeln!(
                out,
                "{row:08},North Hall,2026-04-04,9012345678901234567,Cork,200.35,27.50,12,Confirmed,Product 41"
            )
            .unwrap();
        }
        out.flush().unwrap();
    } else {
        let mut zip = ZipWriter::new(&mut file);
        let options = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .compression_level(Some(1));
        zip.start_file("xl/workbook.xml", options).unwrap();
        write!(
            zip,
            r#"<workbook xmlns:r="{}"><sheets><sheet name="Orders" r:id="main"/></sheets></workbook>"#,
            ooxml::REL
        )
        .unwrap();
        zip.start_file("xl/_rels/workbook.xml.rels", options).unwrap();
        write!(zip, "{}", ooxml::rels(&[("main", "worksheet", "worksheets/one.xml")])).unwrap();
        zip.start_file("xl/worksheets/one.xml", options).unwrap();
        let mut out = BufWriter::with_capacity(1 << 20, &mut zip);
        write!(out, r#"<worksheet><sheetData><row r="1">"#).unwrap();
        for header in [
            "Order",
            "Campus",
            "Date",
            "Reference",
            "Place",
            "Price",
            "Rate",
            "Units",
            "Total",
            "Product",
        ] {
            write!(out, r#"<c t="str"><v>{header}</v></c>"#).unwrap();
        }
        write!(out, "</row>").unwrap();
        for i in 1..=n {
            let r = i + 1;
            write!(out,r#"<row r="{r}"><c r="A{r}" t="str"><v>{i:08}</v></c><c r="B{r}" t="str"><v>North Hall</v></c><c r="C{r}"><v>46116</v></c><c r="D{r}"><v>9012345678901234567</v></c><c r="E{r}" t="str"><v>Cork</v></c><c r="F{r}"><v>200</v></c><c r="G{r}"><v>27.5</v></c><c r="H{r}"><v>12</v></c><c r="I{r}"><f>F{r}*H{r}</f><v>2400</v></c><c r="J{r}" t="str"><v>Product 41</v></c></row>"#).unwrap();
        }
        write!(out, "</sheetData></worksheet>").unwrap();
        out.flush().unwrap();
        drop(out);
        zip.finish().unwrap();
    }
    let bytes = file.metadata().unwrap().len();
    let start = Instant::now();
    let initial = Store::preview(&mut file, &name, "", &Default::default()).unwrap();
    let initial_us = start.elapsed().as_micros();
    assert_eq!(initial.rows(), 128);
    assert_eq!(initial.raw(1, 0), "00000001");
    drop(initial);
    let start = Instant::now();
    let s = Store::open(&mut file, &name, "", &Default::default()).unwrap();
    let open_us = start.elapsed().as_micros();
    assert_eq!(s.rows(), n + 1);
    assert_eq!(s.columns(), 10);
    assert_eq!(s.raw(n, 0), format!("{n:08}"));
    let start = Instant::now();
    let mut window = Vec::new();
    for row in n / 2..n / 2 + 36 {
        for col in 0..10 {
            window.push(s.details(row, col))
        }
    }
    let payload = serde_json::to_vec(&window).unwrap();
    let window_us = start.elapsed().as_micros();
    assert!(payload.len() < 1 << 20);
    assert_eq!(window[3].raw, "9012345678901234567");
    if kind == "xlsx" {
        assert_eq!(s.details(n, 8).formula, Some(format!("F{}*H{}", n + 1, n + 1)));
        assert_eq!(s.raw(n, 8), "2400");
    }
    println!(
        "{}",
        serde_json::json!({"kind":kind,"rows":n,"bytes":bytes,"previewUs":initial_us,"openUs":open_us,"windowUs":window_us,"windowBytes":payload.len()})
    );
}

#[test]
fn streamed_cells_and_formula_references_cross_chunk_boundaries() {
    let mut rows = String::new();
    for row in 2..=18_001 {
        use std::fmt::Write as _;
        write!(rows,r#"<row r="{row}"><c r="A{row}" t="str"><v>North Hall &amp; South Hall</v></c><c r="B{row}"><v>{row}</v></c><c r="C{row}"><f>B{row}*$D$2</f><v>{row}</v></c><c r="D{row}"><v>1</v></c><c r="E{row}" t="inlineStr"><is><t>Repeated order</t></is></c></row>"#).unwrap();
    }
    assert!(rows.len() > 4 << 20);
    let s = open(&example(false, &rows), "orders.xlsx");
    for row in 2..=18_001 {
        assert_eq!(s.raw(row - 1, 0), "North Hall & South Hall");
        assert_eq!(s.raw(row - 1, 1), row.to_string());
        assert_eq!(s.details(row - 1, 2).formula, Some(format!("B{row}*$D$2")));
    }
    rows.push_str("<row r='18002'><c></row>");
    assert!(Store::open(
        Cursor::new(example(false, &rows)),
        "orders.xlsx",
        "",
        &Default::default()
    )
    .is_err());
}

#[test]
fn xlsx_missing_widths_stay_distinct_and_are_not_written_on_save() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base.xlsx");
    ff_convert::workbook::save::blank(std::fs::File::create(&base).unwrap()).unwrap();
    let path = dir.path().join("widths.xlsx");
    {
        let mut z = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let mut src = zip::ZipArchive::new(std::fs::File::open(&base).unwrap()).unwrap();
        for i in 0..src.len() {
            let mut f = src.by_index(i).unwrap();
            let name = f.name().unwrap().into_owned();
            let opts = zip::write::SimpleFileOptions::default();
            if name == "xl/worksheets/sheet1.xml" {
                let xml = r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><cols><col min="2" max="2" width="20" customWidth="1"/><col min="3" max="3" hidden="1"/></cols><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Date</t></is></c><c r="B1" t="inlineStr"><is><t>Name</t></is></c><c r="C1" t="inlineStr"><is><t>Secret</t></is></c></row><row r="2"><c r="A2" t="d"><v>2024-03-15</v></c><c r="B2" t="inlineStr"><is><t>Alice</t></is></c><c r="C2" t="inlineStr"><is><t>x</t></is></c></row></sheetData></worksheet>"#;
                z.start_file(&name, opts).unwrap();
                z.write_all(xml.as_bytes()).unwrap();
            } else {
                z.start_file(&name, opts).unwrap();
                std::io::copy(&mut f, &mut z).unwrap();
            }
        }
        z.finish().unwrap();
    }
    let store = Store::open(
        std::fs::File::open(&path).unwrap(),
        "widths.xlsx",
        "",
        &Default::default(),
    )
    .unwrap();
    assert_eq!(store.widths()[0], -1.0, "missing width must be -1, not 84");
    assert_eq!(store.widths()[1], 140.0, "explicit width=20 must stay 140px");
    assert_eq!(store.widths()[2], 0.0, "hidden col must stay 0");
    assert_eq!(store.hidden_columns(), &[3]);

    let out = dir.path().join("widths-saved.xlsx");
    ff_convert::workbook::edit::run(
        &path,
        "widths.xlsx",
        &serde_json::json!({"sheet":"Data","edits":[{"row":2,"column":2,"kind":"text","value":"Bob"}]}),
        Some(&out),
    )
    .unwrap();
    let reopened = Store::open(
        std::fs::File::open(&out).unwrap(),
        "widths-saved.xlsx",
        "",
        &Default::default(),
    )
    .unwrap();
    assert_eq!(reopened.widths()[0], -1.0, "save must not invent a width for col A");
    assert_eq!(reopened.widths()[1], 140.0);
    assert_eq!(reopened.hidden_columns(), &[3]);
}
