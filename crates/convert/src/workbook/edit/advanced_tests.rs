use super::tests::save;
use super::*;
const SOURCE: &[u8] = b"name,n,key\nA,1,1\nB,2,2\nA,2,3";

#[test]
fn typed_functions_use_real_cells_and_results_survive_the_writer() {
    let checks = [
        (r#"COUNTA(A1:A5)"#, "4"),
        ("COUNTBLANK(A2:A5)", "1"),
        ("SUBTOTAL(9,B2:B4)", "5"),
        ("AND(1,TRUE,B2=1)", "TRUE"),
        ("OR(FALSE,B2>1)", "FALSE"),
        ("NOT(FALSE)", "TRUE"),
        ("XOR(TRUE,1,TRUE)", "TRUE"),
        (r#"SWITCH(A2,"A",1,"B",2,3)"#, "1"),
        ("IFERROR(1/0,8)", "8"),
        ("IFNA(XMATCH(8,B2:B4),9)", "9"),
        ("ISBLANK(G1)", "TRUE"),
        ("ISNUMBER(B2)", "TRUE"),
        ("ISTEXT(A2)", "TRUE"),
        ("ISERROR(1/0)", "TRUE"),
        (r#"XLOOKUP("B",A2:A4,C2:C4)"#, "2"),
        ("XMATCH(3,C2:C4)", "3"),
        ("OFFSET(A1,1,1)", "1"),
        (r#"INDIRECT("A3")"#, "B"),
        ("CONCAT(A2:A4)", "ABA"),
        (r#"TEXTJOIN("|",TRUE,A2:A5)"#, "A|B|A"),
        (r#"LEFT("abc",2)"#, "ab"),
        (r#"RIGHT("你好",1)"#, "好"),
        (r#"MID("abcdef",3,2)"#, "cd"),
        (r#"LEN("বাংলা")"#, "5"),
        (r#"FIND("b","abc")"#, "2"),
        (r#"SEARCH("B","abc")"#, "2"),
        (r#"REPLACE("abc",2,1,"u")"#, "auc"),
        (r#"SUBSTITUTE("tea tea","tea","cup",2)"#, "tea cup"),
        (r#"TRIM(" a   b  ")"#, "a b"),
        ("CLEAN(\"a\tb\")", "ab"),
        (r#"UPPER("abc")"#, "ABC"),
        (r#"LOWER("ABC")"#, "abc"),
        (r#"PROPER("li fe")"#, "Li Fe"),
        (r#"TEXT(4.5,"0.00")"#, "4.50"),
        (r#"VALUE("12.5%")"#, "0.125"),
        (r#"EXACT("A","a")"#, "FALSE"),
        (r#"REPT("é",3)"#, "ééé"),
        ("DATE(2024,2,29)", "2024-02-29"),
        ("TIME(12,0,0)", "0.5"),
        ("YEAR(DATE(2024,1,1))", "2024"),
        ("MONTH(DATE(2024,2,1))", "2"),
        ("DAY(DATE(2024,2,29))", "29"),
        ("HOUR(TIME(12,0,1))", "12"),
        ("MINUTE(TIME(12,7,0))", "7"),
        ("WEEKDAY(DATE(2024,1,1),2)", "1"),
        ("WEEKNUM(DATE(2024,1,8),2)", "2"),
        ("EDATE(DATE(2024,1,31),1)", "2024-02-29"),
        ("EOMONTH(DATE(2024,2,10),0)", "2024-02-29"),
        (r#"DATEDIF(DATE(2023,1,1),DATE(2024,2,1),"M")"#, "13"),
        ("DAYS(DATE(2024,3,1),DATE(2024,2,28))", "2"),
        ("NETWORKDAYS(DATE(2024,1,1),DATE(2024,1,7))", "5"),
        ("WORKDAY(DATE(2024,1,5),1)", "2024-01-08"),
        ("RANDBETWEEN(4,4)", "4"),
        ("NPV(0,B2:B4)", "5"),
        ("RANK(1,B2:B4)", "3"),
        ("IF(A2=A4,\"yes\",\"no\")", "yes"),
        ("SUM(FILTER(B2:B4,A2:A4=\"A\"))", "3"),
        ("CONCAT(SORT(A2:A4))", "AAB"),
        ("CONCAT(UNIQUE(A2:A4))", "AB"),
        ("SUM(SEQUENCE(2,2))", "10"),
        ("CONCAT(TRANSPOSE(A2:B3))", "AB12"),
        ("COUNT(B:B)", "3"),
        ("ISNUMBER(NOW())", "TRUE"),
        ("ISNUMBER(TODAY())", "TRUE"),
        ("AND(RAND()>=0,RAND()<1)", "TRUE"),
        ("ROUND(RATE(1,0,-100,110),5)", "0.1"),
        ("ROUND(IRR(C7:C8),5)", "0.1"),
    ];
    let mut edits: Vec<_> = checks
        .iter()
        .enumerate()
        .map(|(i, (expr, _))| json!({"row":i+1,"column":5,"kind":"formula","value":format!("={expr}")}))
        .collect();
    edits.extend([
        json!({"row":7,"column":3,"kind":"number","value":"-100"}),
        json!({"row":8,"column":3,"kind":"number","value":"110"}),
        json!({"row":7,"column":1,"kind":"date","value":"2024-02-29"}),
        json!({"row":7,"column":2,"kind":"boolean","value":"TRUE"}),
    ]);
    let (reply, file) = save(SOURCE, "notes.csv", "Data", Value::Array(edits)).unwrap();
    let results = reply["results"].as_array().unwrap();
    assert_eq!(results.len(), checks.len());
    for cell in results {
        assert!(cell.get("spillEnd").is_none());
        let (f, expected) = checks[cell["row"].as_u64().unwrap() as usize - 1];
        let got = cell["value"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| cell["value"].as_f64().unwrap().to_string());
        assert_eq!(got, expected, "{f}");
    }
    let mut book = Book::open(&file).unwrap();
    let content = read_text(&mut book, "xl/worksheets/sheet1.xml").unwrap();
    assert!(content.contains("t=\"str\"") && content.contains("t=\"b\""));
    let (again, _) = save(
        &file,
        "book.xlsx",
        "Data",
        json!([{"row":2,"column":1,"kind":"text","value":"Q"}]),
    )
    .unwrap();
    assert!(again["updated"].as_array().unwrap().iter().any(|e| e["value"] == "QBA"));
}

#[test]
fn unsafe_links_unknown_calls_overflow_and_cycles_are_not_caught_as_cell_errors() {
    for expr in [
        r#"INDIRECT("[Elsewhere]Other!A1")"#,
        r#"IFERROR(WEBSERVICE("url"),1)"#,
        r#"IF(1,1,INDIRECT("[bad]A1"))"#,
        "SUM(A1:XFD900000)",
        "A6",
        r#"REPT("a",40000)"#,
        "SEQUENCE(200000,1000)",
        "XLOOKUP(1,B2:B4,A2:A3)",
        "WORKDAY(1,1000000000)",
        "TIME(1,2,-3)",
        "IRR(B2:B4)",
        "RANDBETWEEN(5,2)",
        "OFFSET(A1,-1,0)",
    ] {
        assert!(
            save(
                SOURCE,
                "t.csv",
                "Data",
                json!([{"row":6,"column":1,"kind":"formula","value":format!("={expr}")}])
            )
            .is_err(),
            "{expr}"
        );
    }
}

#[test]
fn array_spills_are_checked_against_source_and_other_edits() {
    let seed = json!({"row":6,"column":2,"kind":"formula","value":"=SEQUENCE(2,2)"});
    let (v, book) = save(SOURCE, "a.csv", "Data", json!([seed])).unwrap();
    assert_eq!(v["updated"].as_array().unwrap().len(), 3);
    assert_eq!(v["results"][0]["spillEnd"], json!([7, 3]));
    assert!(v["updated"]
        .as_array()
        .unwrap()
        .iter()
        .all(|cell| cell.get("spillEnd").is_none()));
    let mut b = Book::open(&book).unwrap();
    let xml = read_text(&mut b, "xl/worksheets/sheet1.xml").unwrap();
    assert!(xml.contains("ref=\"B6:C7\"") && xml.contains("<v>4</v>"));
    assert!(save(
        SOURCE,
        "a.csv",
        "Data",
        json!([seed,{"row":7,"column":3,"kind":"text","value":"keep"}])
    )
    .is_err());
    assert!(save(
        SOURCE,
        "a.csv",
        "Data",
        json!([{"row":1,"column":1,"kind":"formula","value":"=SEQUENCE(3,3)"}])
    )
    .is_err());
}

#[test]
fn empty_wrong_and_excessive_arguments_are_bounded_for_each_new_function() {
    let store = super::super::store::Store::empty("Data", "csv");
    let names="COUNTA COUNTBLANK SUBTOTAL AND OR NOT XOR SWITCH IFERROR IFNA ISBLANK ISNUMBER ISTEXT ISERROR XLOOKUP XMATCH OFFSET INDIRECT CONCAT TEXTJOIN LEFT RIGHT MID LEN FIND SEARCH REPLACE SUBSTITUTE TRIM CLEAN UPPER LOWER PROPER TEXT VALUE EXACT REPT TODAY NOW DATE TIME YEAR MONTH DAY HOUR MINUTE WEEKDAY WEEKNUM EDATE EOMONTH DATEDIF DAYS NETWORKDAYS WORKDAY RAND RANDBETWEEN NPV IRR RATE RANK FILTER SORT UNIQUE SEQUENCE TRANSPOSE";
    for name in names.split_whitespace() {
        let run = |argument: &str| fill_formula(&store, &format!("={name}({argument})"), 1, 1);
        assert_eq!(run("").is_ok(), matches!(name, "TODAY" | "NOW" | "RAND"), "{name}");
        assert!(run("A0").is_err(), "{name}");
        assert!(run("1e999").is_err(), "{name}");
        assert!(run("A1:XFD1048576").is_err(), "{name}");
        assert!(run(&("1,".repeat(255) + "1")).is_err(), "{name}");
    }
    for (expression, expected) in [
        ("=COUNTBLANK(A:A)", "1048576"),
        ("=COUNTA(A1:A5)", "0"),
        ("=IFERROR(1/A1,13)", "13"),
        ("=IFNA(XLOOKUP(9,B2:B4,A2:A4),\"absent\")", "absent"),
        ("=WORKDAY(DATE(2024,1,1),1,DATE(2024,1,2))", "2024-01-03"),
        ("=YEAR(DATE(2020,13,1))", "2021"),
        ("=DAY(60)", "29"),
        ("=DAYS(61,59)", "2"),
        ("=IFERROR(VALUE(\"invalid\"),7)", "7"),
        ("=COUNTA(\"\",B5)", "1"),
        ("=COUNTBLANK(B5)", "1"),
        ("=RANK(1,SEQUENCE(4),1)", "1"),
        ("=IFERROR(XMATCH(2,B2:B4),\"none\")", "none"),
    ] {
        assert_eq!(
            fill_formula(&store, expression, 1, 1).unwrap().1,
            expected,
            "{expression}"
        );
    }
}

#[test]
fn lazy_fill_preserves_quotes_absolute_rows_and_original_coordinates() {
    let store =
        super::super::store::Store::open(Cursor::new(SOURCE), "Data.csv", "", &DataImportOptions::default()).unwrap();
    let (shifted, value, kind) = fill_formula(&store, "=B2+$C2+$C$2", 2, 4).unwrap();
    assert_eq!(shifted, "=B4+$C4+$C$2");
    assert_eq!((value.as_str(), kind), ("6", "number"));
    assert_eq!(
        shift_formula("=\"B2\"&'Q3'!A2&$B2&B$2&1E3", 2, 10).unwrap(),
        "=\"B2\"&'Q3'!A10&$B10&B$2&1E3"
    );
    assert!(shift_formula("=A1", 4, 1).is_err());
    let reply = calculate_store(
        &store,
        &json!([
            {"row":2,"column":3,"kind":"formula","value":"=IF(B2=4,\"Revised\",\"Original\")"},
            {"row":2,"column":2,"kind":"number","value":"4"}
        ]),
    )
    .unwrap();
    assert_eq!(reply["results"][0]["kind"], "text");
    assert_eq!(reply["results"][0]["value"], "Revised");
}

#[test]
fn names_and_saved_unknown_values_survive_changes_to_two_sheets() {
    let mut parts: Vec<_> = save::parts()
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.into_bytes()))
        .collect();
    for (name, data) in &mut parts {
        let text = std::str::from_utf8(data).unwrap();
        *data=match name.as_str(){
            "xl/workbook.xml"=>text.replace("</sheets>",r#"<sheet name="Rates" sheetId="2" r:id="rates"/></sheets><definedNames><definedName name="Tax">Rates!$A$1</definedName></definedNames>"#),
            "xl/_rels/workbook.xml.rels"=>text.replace("</Relationships>",r#"<Relationship Id="rates" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/></Relationships>"#),
            _=>continue,
        }.into_bytes();
    }
    let preserved = r#"<c r="B1"><f>CANNOT(B2)</f><v>55</v></c><c r="C1"><f>A1+2</f><v>99</v></c>"#;
    for i in [1, 2] {
        let extra = if i == 1 { preserved } else { "" };
        parts.push((format!("xl/worksheets/sheet{i}.xml"),format!(r#"<worksheet xmlns="{NS}"><sheetData><row r="1"><c r="A1"><v>{i}</v></c>{extra}</row></sheetData></worksheet>"#).into_bytes()));
    }
    let bytes = package(&parts).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("updated.xlsx");
    let reply = prepare(
        &bytes,
        "a.xlsx",
        &json!({"sheets":[
            {"sheet":"Data","edits":[{"row":2,"column":1,"kind":"formula","value":"=Tax+5"}]},
            {"sheet":"Rates","edits":[{"row":1,"column":1,"kind":"number","value":"8"}]}
        ]}),
        None,
        Some(&dest),
    )
    .unwrap();
    let first = &reply["sheets"][0]["result"];
    assert_eq!(first["pending"], 2);
    assert_eq!(first["marked"].as_array().unwrap().len(), 2);
    assert_eq!(first["results"][0]["value"], 13.);
    let output = std::fs::read(dest).unwrap();
    let mut book = Book::open(&output).unwrap();
    assert!(read_text(&mut book, "xl/worksheets/sheet1.xml")
        .unwrap()
        .contains(preserved));
    assert!(read_text(&mut book, "xl/worksheets/sheet2.xml")
        .unwrap()
        .contains("<v>8</v>"));
}

pub(super) fn steps(file: &[u8], sheet: &str, steps: Value) -> Result<Vec<u8>> {
    let dir = tempfile::tempdir()?;
    let out = dir.path().join("copy.xlsx");
    prepare(
        file,
        "test.xlsx",
        &json!({"sheet":sheet,"steps":steps,"edits":[]}),
        None,
        Some(&out),
    )?;
    Ok(std::fs::read(out)?)
}
#[test]
fn sheet_steps_keep_original_values_and_create_real_independent_sheets() {
    let source = from_text(SOURCE, "csv", &Default::default()).unwrap();
    let output=steps(&source,"Data",json!([
        {"op":"freeze","rows":1,"columns":1},{"op":"hideColumn","at":3},
        {"op":"hideRow","at":4},{"op":"merge","firstRow":6,"lastRow":7,"firstColumn":1,"lastColumn":3},
        {"op":"addSheet","name":"Blank"},{"op":"copySheet","name":"Copy"},{"op":"renameSheet","name":"Income & tax"},
        {"op":"moveSheet","at":2}
    ])).unwrap();
    let mut book = Book::open(&output).unwrap();
    assert_eq!(
        book.sheets.iter().map(|(s, _)| s.name.as_str()).collect::<Vec<_>>(),
        ["Blank", "Income & tax", "Copy"]
    );
    for i in [1, 2] {
        let path = book.sheets[i].1.clone();
        let sheet = read_text(&mut book, &path).unwrap();
        assert!(sheet.contains("topLeftCell=\"B2\"") && sheet.matches("hidden=\"1\"").count() == 2);
        assert!(sheet.contains("ref=\"A6:C7\"") && sheet.contains(">name<"));
    }
    let removed = book.sheets[2].1.clone();
    let output = steps(&output, "Copy", json!([{"op":"deleteSheet"}])).unwrap();
    let mut book = Book::open(&output).unwrap();
    assert_eq!(book.sheets.len(), 2);
    assert!(book.pack.bytes(&removed).is_none());
    assert_eq!(Book::open(&source).unwrap().sheets.len(), 1);
}
#[test]
fn unsafe_sheet_changes_do_not_hide_drop_or_merge_populated_cells() {
    let source = from_text(SOURCE, "csv", &Default::default()).unwrap();
    for step in [
        json!({"op":"freeze","rows":1048576,"columns":0}),
        json!({"op":"hideColumn","at":0}),
        json!({"op":"renameSheet","name":"Bad/Name"}),
        json!({"op":"copySheet","name":"dATa"}),
        json!({"op":"deleteSheet"}),
        json!({"op":"addSheet","name":""}),
        json!({"op":"merge","firstRow":1,"firstColumn":1,"lastRow":2,"lastColumn":2}),
        json!({"op":"unsupported"}),
        json!({"op":"moveSheet","at":9}),
    ] {
        assert!(steps(&source, "Data", json!([step])).is_err(), "{step}");
    }
}
#[test]
fn a_name_that_a_sheet_has_for_itself_goes_before_the_one_of_the_workbook() {
    let names = r#"<definedNames><definedName name="Tax">Data!$A$1</definedName>
        <definedName name="TAX" localSheetId="1">Other!$A$1</definedName></definedNames>"#;
    let file = two_sheets(NUMBER, &NUMBER.replace("<v>1</v>", "<v>2</v>"), names, &[]);
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("updated.xlsx");
    let edits = json!([{"row":2,"column":1,"kind":"formula","value":"=Tax+5"}]);
    let both = json!({"sheets":[{"sheet":"Other","edits":edits},{"sheet":"Data","edits":edits}]});
    prepare(&file, "a.xlsx", &both, None, Some(&dest)).unwrap();
    let output = std::fs::read(dest).unwrap();
    for (i, value) in [(1, 6), (2, 7)] {
        let part = format!("xl/worksheets/sheet{i}.xml");
        let sheet = read_text(&mut Book::open(&output).unwrap(), &part).unwrap();
        assert!(sheet.contains(&format!("Tax+5</f><v>{value}</v>")), "{sheet}");
    }
}
#[test]
fn a_copied_sheet_takes_its_own_names_along() {
    let names = r#"<definedNames><definedName name="Rate">Other!$A$1</definedName>
        <definedName name="Rate" localSheetId="0">Data!$A$1</definedName>
        <definedName name="Far" localSheetId="0" hidden="1">Other!$A$1</definedName></definedNames>"#;
    let file = two_sheets(NUMBER, &NUMBER.replace("<v>1</v>", "<v>2</v>"), names, &[]);
    let copied = steps(
        &file,
        "Data",
        json!([
            {"op":"copySheet","name":"My copy"},{"op":"renameSheet","name":"Income"}
        ]),
    )
    .unwrap();
    let index = read_text(&mut Book::open(&copied).unwrap(), "xl/workbook.xml").unwrap();
    let doc = roxmltree::Document::parse(&index).unwrap();
    let mut seen: Vec<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name((NS, "definedName")))
        .map(|n| {
            let hidden = n.attribute("hidden").is_some();
            (
                n.attribute("localSheetId"),
                n.attribute("name").unwrap(),
                hidden,
                n.text().unwrap(),
            )
        })
        .collect();
    seen.sort();
    assert_eq!(
        seen,
        [
            (None, "Rate", false, "Other!$A$1"),
            (Some("0"), "Far", true, "Other!$A$1"),
            (Some("0"), "Rate", false, "Income!$A$1"),
            (Some("2"), "Far", true, "Other!$A$1"),
            (Some("2"), "Rate", false, "'My copy'!$A$1"),
        ]
    );
    // The copy counts with its own cell, not with the one of the sheet it came from or of the workbook.
    let edits = json!([{"row":1,"column":1,"kind":"number","value":"7"},{"row":2,"column":1,"kind":"formula","value":"=Rate+5"}]);
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("updated.xlsx");
    prepare(
        &copied,
        "a.xlsx",
        &json!({"sheet":"My copy","edits":edits}),
        None,
        Some(&dest),
    )
    .unwrap();
    let output = std::fs::read(dest).unwrap();
    let mut book = Book::open(&output).unwrap();
    let path = book.sheets[2].1.clone();
    assert!(read_text(&mut book, &path).unwrap().contains("Rate+5</f><v>12</v>"));
    // A name that can't be carried safely stops the copy, and says why.
    for words in ["INDIRECT(Data!$A$1)", "SUM(Data:Other!$A$1)"] {
        let names =
            format!(r#"<definedNames><definedName name="Own" localSheetId="0">{words}</definedName></definedNames>"#);
        let file = two_sheets(NUMBER, NUMBER, &names, &[]);
        let refused = steps(&file, "Data", json!([{"op":"copySheet","name":"My copy"}])).unwrap_err();
        assert!(format!("{refused:?}").contains("can't be duplicated"), "{refused:?}");
    }
}
#[test]
fn a_name_without_a_fixed_place_is_never_counted_as_one() {
    for (place, fixed) in [
        ("Data!$A$1", true),
        ("Data!A1", false),
        ("Data!$A1", false),
        ("Data!A$1:$A$1", false),
    ] {
        let names = format!(r#"<definedNames><definedName name="Tax">{place}</definedName></definedNames>"#);
        let file = two_sheets(NUMBER, NUMBER, &names, &[]);
        let edits = json!([{"row":2,"column":2,"kind":"formula","value":"=Tax+5"}]);
        let reply = prepare(&file, "a.xlsx", &json!({"sheet":"Data","edits":edits}), None, None);
        let value = reply.ok().and_then(|r| r["results"][0]["value"].as_f64());
        assert_eq!(value, fixed.then_some(6.), "{place}");
    }
}
/// A workbook with the sheets "Data" and "Other", and any other parts.
pub(super) fn two_sheets(data: &str, other: &str, names: &str, extra: &[(&str, &str)]) -> Vec<u8> {
    let mut parts: Vec<_> = save::parts()
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.into_bytes()))
        .collect();
    for (name, data) in &mut parts {
        let text = std::str::from_utf8(data).unwrap();
        *data = match name.as_str() {
            "xl/workbook.xml" => text.replace(
                "</sheets>",
                &format!(r#"<sheet name="Other" sheetId="2" r:id="r2"/></sheets>{names}"#),
            ),
            "xl/_rels/workbook.xml.rels" => text.replace("</Relationships>", r#"<Relationship Id="r2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/></Relationships>"#),
            _ => continue,
        }
        .into_bytes();
    }
    for (i, inside) in [data, other].iter().enumerate() {
        let text = format!(r#"<worksheet xmlns="{NS}">{inside}</worksheet>"#);
        parts.push((format!("xl/worksheets/sheet{}.xml", i + 1), text.into_bytes()));
    }
    for (path, text) in extra {
        parts.push(((*path).to_owned(), text.as_bytes().to_vec()));
    }
    package(&parts).unwrap()
}
const NUMBER: &str = r#"<sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData>"#;
#[test]
fn a_refused_sheet_change_names_what_stands_in_the_way() {
    let names = r#"<definedNames><definedName name="Costs">Data!$A$1</definedName></definedNames>"#;
    let cell =
        |formula: &str| format!(r#"<sheetData><row r="1"><c r="A1"><f>{formula}</f><v>1</v></c></row></sheetData>"#);
    let hello = r#"<sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Hello!</t></is></c></row></sheetData>"#;
    let part = |path: &str| two_sheets(NUMBER, NUMBER, "", &[(path, "<part/>")]);
    for (file, reason) in [
        (two_sheets(NUMBER, NUMBER, names, &[]), "a named range"),
        (part("xl/charts/chart1.xml"), "a chart"),
        (part("xl/pivotTables/pivotTable1.xml"), "a pivot table"),
        (part("xl/tables/table1.xml"), "a table"),
        (part("xl/calcChain.xml"), "a saved order for its calculations"),
        (two_sheets(NUMBER, &cell("Data!B1"), "", &[]), "a formula or a link"),
        (
            two_sheets(NUMBER, &cell("INDIRECT(B1)"), "", &[]),
            "a formula with INDIRECT",
        ),
        (two_sheets(NUMBER, hello, "", &[]), "an exclamation mark"),
    ] {
        for (step, change) in [
            (json!({"op":"moveSheet","at":2}), "can't be moved"),
            (json!({"op":"deleteSheet"}), "can't be deleted"),
        ] {
            let said = steps(&file, "Data", json!([step])).unwrap_err().to_string();
            assert!(said.contains(change) && said.contains(reason), "{reason}: {said}");
        }
    }
}
#[test]
fn a_new_sheet_name_replaces_only_the_name_in_a_formula() {
    for (before, after) in [
        (
            "SUM(Data!A1:B2)+data!$C$3",
            "SUM('Spring visits'!A1:B2)+'Spring visits'!$C$3",
        ),
        ("'Data'!A1&\"Data\"&\"it's\"", "'Spring visits'!A1&\"Data\"&\"it's\""),
        ("Data!A1:Data!B2", "'Spring visits'!A1:'Spring visits'!B2"),
        ("SUM(Data:March!A1)", "SUM('Spring visits:March'!A1)"),
        ("SUM('Data:Late March'!A1)", "SUM('Spring visits:Late March'!A1)"),
        ("Data!Costs*Data!A:A", "'Spring visits'!Costs*'Spring visits'!A:A"),
        ("Data!#REF!+#REF!+#N/A", "'Spring visits'!#REF!+#REF!+#N/A"),
        ("A1#+Data!A1#", "A1#+'Spring visits'!A1#"),
        // Another workbook, a table, a longer name and a sheet with a similar name.
        ("[1]Data!A1+'[Book.xlsx]Data'!A1", "[1]Data!A1+'[Book.xlsx]Data'!A1"),
        (
            "Data[Data]+Data[[#This Row],[Data'']]]",
            "Data[Data]+Data[[#This Row],[Data'']]]",
        ),
        (
            "MyData!A1+'Data 2'!A1+Data.2!A1+Data+\u{e9}Data!A1",
            "MyData!A1+'Data 2'!A1+Data.2!A1+Data+\u{e9}Data!A1",
        ),
    ] {
        let pair = [("Data".to_owned(), "Spring visits".to_owned())];
        assert_eq!(rename_sheets(before, &pair), after);
    }
    for (name, written) in [
        ("Budget", "Budget"),
        ("Q1", "'Q1'"),
        ("R1C1", "'R1C1'"),
        ("True", "'True'"),
        ("2026", "'2026'"),
        ("Bob's", "'Bob''s'"),
        ("\u{c9}t\u{e9}", "'\u{c9}t\u{e9}'"),
    ] {
        let there = rename_sheets("Data!A1", &[("Data".to_owned(), name.to_owned())]);
        assert_eq!(there, format!("{written}!A1"));
        assert_eq!(
            rename_sheets(&there, &[(name.to_owned(), "Data".to_owned())]),
            "Data!A1"
        );
    }
    assert_eq!(
        rename_sheets("'Data!A1", &[("Data".to_owned(), "New".to_owned())]),
        "'Data!A1"
    );
}
#[test]
fn renaming_a_sheet_updates_formulas_names_rules_and_links_and_nothing_else() {
    let data = r#"<sheetData><row r="1"><c r="A1"><v>4</v></c><c r="B1"><f>A1*2</f><v>8</v></c></row></sheetData>"#;
    let other = r#"<sheetProtection sheet="1"/><sheetData><row r="1"><c r="A1"><f>Data!A1+1</f><v>5</v></c><c r="B1"><f t="shared" ref="B1:B2" si="0">Data!A1&amp;"Data"</f><v>4</v></c></row><row r="2"><c r="B2"><f t="shared" si="0"/><v>0</v></c></row></sheetData><conditionalFormatting sqref="A1"><cfRule type="expression" priority="1"><formula>Data!$A$1&gt;3</formula></cfRule></conditionalFormatting><dataValidations count="1"><dataValidation type="list" sqref="C1"><formula1>Data!$A$1:$A$3</formula1></dataValidation></dataValidations><hyperlinks><hyperlink ref="D1" location="Data!A1" display="Data"/></hyperlinks>"#;
    let names = r#"<definedNames><definedName name="Costs">Data!$A$1</definedName><definedName name="_xlnm.Print_Area" localSheetId="1">Other!$A$1:$B$2</definedName></definedNames>"#;
    let table = r#"<table name="Data"><tableColumn name="Data"><calculatedColumnFormula>Data!A1</calculatedColumnFormula></tableColumn></table>"#;
    let chain = r#"<calcChain><c r="B1" i="1"/></calcChain>"#;
    let chart = r#"<chart><title>Data</title><f>Other!$A$1</f></chart>"#;
    let extra = [
        ("xl/tables/table1.xml", table),
        ("xl/calcChain.xml", chain),
        ("xl/charts/chart1.xml", chart),
        ("xl/printerSettings/printerSettings1.bin", "Data!"),
    ];
    let file = two_sheets(data, other, names, &extra);
    let output = steps(&file, "Data", json!([{"op":"renameSheet","name":"Income & tax"}])).unwrap();
    let mut before = Book::open(&file).unwrap();
    let mut book = Book::open(&output).unwrap();
    assert_eq!(book.sheets[0].0.name, "Income & tax");
    let renamed = |s: &str| s.replace("Data!", "'Income &amp; tax'!");
    let saved = read_text(&mut book, "xl/worksheets/sheet2.xml").unwrap();
    assert_eq!(
        saved,
        renamed(&read_text(&mut before, "xl/worksheets/sheet2.xml").unwrap())
    );
    assert_eq!(read_text(&mut book, "xl/tables/table1.xml").unwrap(), renamed(table));
    assert!(read_text(&mut book, "xl/workbook.xml")
        .unwrap()
        .contains(&renamed(names)));
    for part in [
        "xl/worksheets/sheet1.xml",
        "xl/calcChain.xml",
        "xl/charts/chart1.xml",
        "xl/styles.xml",
    ] {
        assert_eq!(book.pack.bytes(part), before.pack.bytes(part), "{part}");
    }
    let s = super::super::store::Store::open(Cursor::new(&output), "out.xlsx", "Other", &Default::default()).unwrap();
    assert_eq!(s.details(0, 0).formula.as_deref(), Some("'Income & tax'!A1+1"));
    assert_eq!(s.raw(0, 0), "5");
}
#[test]
fn a_chart_follows_the_new_name_of_its_sheet() {
    let chart = "<c><t>Data</t><f>data!$A$1</f><f>&#68;ata!$B$1</f><f>Other!$A$1</f></c>";
    let file = two_sheets(NUMBER, NUMBER, "", &[("xl/charts/chart1.xml", chart)]);
    for (name, written) in [("Budget", "Budget"), ("My Data", "'My Data'")] {
        let out = steps(&file, "Data", json!([{"op":"renameSheet","name":name}])).unwrap();
        let mut book = Book::open(&out).unwrap();
        assert_eq!(
            read_text(&mut book, "xl/charts/chart1.xml").unwrap(),
            format!("<c><t>Data</t><f>{written}!$A$1</f><f>{written}!$B$1</f><f>Other!$A$1</f></c>")
        );
    }
}
#[test]
fn a_sheet_keeps_its_name_when_something_else_uses_it() {
    let formula = |f: &str| format!(r#"<sheetData><row r="1"><c r="A1"><f>{f}</f><v>1</v></c></row></sheetData>"#);
    let with = |path: &str, text: &str| two_sheets(NUMBER, NUMBER, "", &[(path, text)]);
    for (file, reason) in [
        (
            with(
                "xl/charts/chart1.xml",
                r#"<c><f>data!$A$1</f><s from="Data!$A$1"/></c>"#,
            ),
            "a chart",
        ),
        (
            with("xl/charts/chart1.xml", r#"<c><s from="&#68;ata!$A$1"/></c>"#),
            "a chart",
        ),
        (
            with("xl/pivotCache/pivotCacheDefinition1.xml", r#"<s sheet="Data"/>"#),
            "a pivot table",
        ),
        (
            with("xl/drawings/drawing1.xml", r#"<sp textlink="'Data'!$A$1"/>"#),
            "a shape",
        ),
        (
            with(
                "xl/drawings/vmlDrawing1.vml",
                "<xml><br><x:FmlaLink>Data!$A$1</x:FmlaLink></xml>",
            ),
            "a shape",
        ),
        (with("xl/vbaProject.bin", "code"), "macros"),
        (two_sheets(NUMBER, &formula("INDIRECT(B1)"), "", &[]), "INDIRECT"),
        (
            two_sheets(NUMBER, &formula(r##"HYPERLINK("#Data!A1")"##), "", &[]),
            "in text",
        ),
    ] {
        let said = steps(&file, "Data", json!([{"op":"renameSheet","name":"Budget"}]))
            .unwrap_err()
            .to_string();
        assert!(
            said.contains("can't be renamed") && said.contains(reason),
            "{reason}: {said}"
        );
    }
}
#[test]
fn queued_layout_steps_follow_original_records_and_reject_ambiguous_ranges() {
    let source = from_text(
        b"a,b,c,d,e\n11,12,13,14,15\n21,22,23,24,25\n31,32,33,34,35\n41,42,43,44,45",
        "csv",
        &Default::default(),
    )
    .unwrap();
    let output = steps(
        &source,
        "Data",
        json!([
            {"op":"deleteRow","at":2},{"op":"deleteRow","at":3},
            {"op":"deleteColumn","at":2},{"op":"deleteColumn","at":3}
        ]),
    )
    .unwrap();
    let s = super::super::store::Store::open(Cursor::new(&output), "out.xlsx", "Data", &Default::default()).unwrap();
    assert_eq!(s.raw(1, 1), "34");
    assert_eq!(s.raw(2, 2), "45");
    let output = steps(
        &source,
        "Data",
        json!([
            {"op":"insertRow","at":2},{"op":"hideRow","at":3},
            {"op":"moveColumn","at":2,"to":4},{"op":"deleteColumn","at":3}
        ]),
    )
    .unwrap();
    let s = super::super::store::Store::open(Cursor::new(&output), "out.xlsx", "Data", &Default::default()).unwrap();
    assert_eq!(s.hidden_rows(), &[4]);
    assert_eq!(s.raw(2, 1), "14");
    assert_eq!(s.raw(2, 2), "12");
    for plan in [
        json!([{"op":"deleteRow","at":2},{"op":"deleteRow","at":2}]),
        json!([{"op":"deleteColumn","at":3},{"op":"hideColumn","at":3}]),
        json!([{"op":"insertRow","at":3},{"op":"choiceList","firstRow":2,"lastRow":4,"firstColumn":1,"lastColumn":1,"values":["x"]}]),
    ] {
        assert!(steps(&source, "Data", plan).is_err());
    }
}
#[test]
fn insert_rows_makes_absolute_and_relative_references_follow_the_data() {
    let (_, source) = save(
        SOURCE,
        "a.csv",
        "Data",
        json!([{"row":2,"column":4,"kind":"formula","value":"=B2+$C$3"}]),
    )
    .unwrap();
    let output = steps(
        &source,
        "Data",
        json!([{"op":"insertRow","at":2},{"op":"insertColumn","at":2}]),
    )
    .unwrap();
    let mut book = Book::open(&output).unwrap();
    let sheet = read_text(&mut book, "xl/worksheets/sheet1.xml").unwrap();
    assert!(sheet.contains("r=\"E3\"") && sheet.contains("<f>C3+$D$4</f>"));
    let deleted = steps(&output, "Data", json!([{"op":"deleteRow","at":4}])).unwrap();
    let mut book = Book::open(&deleted).unwrap();
    let sheet = read_text(&mut book, "xl/worksheets/sheet1.xml").unwrap();
    assert!(sheet.contains("r=\"E3\"") && sheet.contains("<f>C3+#REF!</f>"));
    let plain = from_text(SOURCE, "csv", &Default::default()).unwrap();
    let changed=steps(&plain,"Data",json!([{"op":"moveColumn","at":2,"to":1},{"op":"moveRow","at":1,"to":3},{"op":"deleteColumn","at":3},{"op":"deleteRow","at":4}])).unwrap();
    let mut book = Book::open(&changed).unwrap();
    let sheet = read_text(&mut book, "xl/worksheets/sheet1.xml").unwrap();
    assert!(sheet.contains("r=\"A3\"") && !sheet.contains("r=\"C1\"") && !sheet.contains("r=\"A4\""));
}

#[test]
fn streamed_formula_rows_require_the_approved_overlay_before_writing() {
    let mut store =
        super::super::store::Store::open(Cursor::new(SOURCE), "Data.csv", "", &DataImportOptions::default()).unwrap();
    let edits = json!([{"row":2,"column":3,"kind":"formula","value":"=B2*2"}]);
    let input = format!(
        r#"<worksheet xmlns="{NS}"><sheetData><row r="2"><c r="C2"><v>7</v></c></row></sheetData></worksheet>"#
    );
    let mut styles = styles::Styles::new(None).unwrap();
    assert!(update_rows(&input, &edits, &store, &mut styles).is_err());
    let mut cell = store.details(1, 2);
    cell.formula = Some("B2*2".into());
    cell.kind = SheetKind::Number;
    cell.raw = "2".into();
    store.changes(HashMap::from([((1, 2), cell)]));
    let out = update_rows(&input, &edits, &store, &mut styles).unwrap();
    assert!(out.contains("<f>B2*2</f><v>2</v>"));
    assert!(update_rows(
        &input,
        &json!([{"row":2,"column":3,"kind":"formula","value":"=WEBSERVICE(A1)"}]),
        &store,
        &mut styles
    )
    .is_err());
}
#[test]
fn dropdown_lists_and_colour_rules_serialize_only_safe_literals() {
    let bytes = from_text(SOURCE, "csv", &Default::default()).unwrap();
    let range = json!({"firstRow":2,"firstColumn":1,"lastRow":4,"lastColumn":1});
    let mut list = range.clone();
    list["op"] = json!("choiceList");
    list["values"] = json!(["A & B", "C"]);
    let mut rule = range;
    rule["op"] = json!("colourRule");
    rule["kind"] = json!("contains");
    rule["fill"] = json!("#a1b2c3");
    rule["value"] = json!("A\"B");
    let mut number = rule.clone();
    number["kind"] = json!("greater");
    number["value"] = json!("10");
    let output = steps(&bytes, "Data", json!([list, rule, number])).unwrap();
    let mut book = Book::open(&output).unwrap();
    let data = read_text(&mut book, "xl/worksheets/sheet1.xml").unwrap();
    let styles = read_text(&mut book, "xl/styles.xml").unwrap();
    assert!(styles.contains("<dxfs count=\"2\"") && styles.contains("FFA1B2C3"));
    assert!(data.contains("type=\"list\"") && data.contains("A &amp; B,C") && data.contains("sqref=\"A2:A4\""));
    assert!(data.contains("containsText") && data.contains("operator=\"greaterThan\"") && data.contains("dxfId=\"1\""));
    number["value"] = json!("=EXTERNAL()");
    assert!(steps(&bytes, "Data", json!([number])).is_err());
    list["values"] = json!(["Not,one"]);
    assert!(steps(&bytes, "Data", json!([list])).is_err());
}

#[test]
fn the_windowed_reader_updates_only_real_formula_positions_and_marks_saved_mismatches() {
    let mut parts: Vec<_> = save::parts()
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.into_bytes()))
        .collect();
    let xml = format!(
        r#"<worksheet xmlns="{NS}"><sheetData>
    <row r="1"><c r="A1"><v>3</v></c><c r="B1"><f>A1*2</f><v>6</v></c></row>
    <row r="2"><c r="A2"><f>UNKNOWN(A1)</f><v>22</v></c><c r="B2"><f>A1+2</f><v>99</v></c></row>
    <row r="50001"><c r="C50001"><v>4</v></c></row></sheetData></worksheet>"#
    );
    parts.push(("xl/worksheets/sheet1.xml".into(), xml.into_bytes()));
    let file = package(&parts).unwrap();
    let s =
        super::super::store::Store::open(Cursor::new(&file), "a.xlsx", "Data", &DataImportOptions::default()).unwrap();
    let reply = calculate_store(&s, &json!([{"row":1,"column":1,"kind":"number","value":"7"}])).unwrap();
    assert_eq!(reply["updated"][0]["value"], 14.);
    assert_eq!(reply["marked"].as_array().unwrap().len(), 2);
    assert_eq!(reply["pending"], 2);
    assert_eq!(s.raw(1, 0), "22");
}

#[test]
fn array_children_are_not_replaced_independently_on_reopen() {
    let (_, source) = save(
        SOURCE,
        "a.csv",
        "Data",
        json!([{"row":5,"column":2,"kind":"formula","value":"=SEQUENCE(2,2)"}]),
    )
    .unwrap();
    assert!(save(
        &source,
        "test.xlsx",
        "Data",
        json!([{"row":6,"column":3,"kind":"number","value":"5"}])
    )
    .is_err());
    let mut b = Book::open(&source).unwrap();
    assert!(read_text(&mut b, "xl/worksheets/sheet1.xml")
        .unwrap()
        .contains("_xlfn.SEQUENCE("));
}

#[test]
fn days_recalculates_in_readers_that_require_the_excel_function_prefix() {
    let (_, bytes) = save(
        SOURCE,
        "a.csv",
        "Data",
        json!([{"row":5,"column":2,"kind":"formula","value":"=DAYS(DATE(2024,3,1),DATE(2024,2,28))"}]),
    )
    .unwrap();
    let mut book = Book::open(&bytes).unwrap();
    assert!(read_text(&mut book, "xl/worksheets/sheet1.xml")
        .unwrap()
        .contains("_xlfn.DAYS(DATE(2024,3,1),DATE(2024,2,28))"));
}

#[test]
fn the_windowed_editor_resolves_names_and_local_qualified_whole_columns() {
    let mut parts: Vec<_> = save::parts()
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.into_bytes()))
        .collect();
    for (name, data) in &mut parts {
        if name == "xl/workbook.xml" {
            *data = std::str::from_utf8(data)
                .unwrap()
                .replace(
                    "</sheets>",
                    r#"</sheets><definedNames><definedName name="Costs">Data!$A$1:$A$2</definedName></definedNames>"#,
                )
                .into_bytes();
        }
    }
    parts.push((
        "xl/worksheets/sheet1.xml".into(),
        format!(
            r#"<worksheet xmlns="{NS}"><sheetData>
    <row r="1"><c r="A1"><v>5</v></c><c r="B1"><f>SUM(Costs)</f><v>12</v></c></row>
    <row r="2"><c r="A2"><v>7</v></c><c r="B2"><v>2</v></c></row></sheetData></worksheet>"#
        )
        .into_bytes(),
    ));
    let file = package(&parts).unwrap();
    let s = super::super::store::Store::open(Cursor::new(&file), "a.xlsx", "Data", &Default::default()).unwrap();
    let edits = json!([{"row":2,"column":1,"kind":"number","value":"1"},{"row":2,"column":2,"kind":"formula","value":"=SUM('Data'!A:A)+SUM(Costs)"}]);
    let v = calculate_store(&s, &edits).unwrap();
    assert_eq!(v["results"][0]["value"], 12.);
    assert_eq!(v["updated"][0]["value"], 6.);
    assert_eq!(v["pending"], 0);
    let unchanged = prepare(&file, "t.xlsx", &json!({"sheet":"Data","edits":[]}), None, None).unwrap();
    assert_eq!(unchanged["recalculated"], 1);
    assert!(prepare(
        &file,
        "t.xlsx",
        &json!({"sheet":"Data","edits":[]}),
        None,
        Some(&tempfile::tempdir().unwrap().path().join("not-used.xlsx"))
    )
    .is_err());
}
#[test]
fn inserting_cells_rebases_named_ranges_and_other_sheet_formulas_without_touching_literals() {
    let mut parts: Vec<_> = save::parts()
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.into_bytes()))
        .collect();
    for (name, data) in &mut parts {
        let text = std::str::from_utf8(data).unwrap();
        *data=match name.as_str(){
            "xl/workbook.xml"=>text.replace("</sheets>",r#"<sheet name="Rate list" sheetId="2" r:id="rates"/></sheets><definedNames><definedName name="Prices">'Rate list'!$A$2:$A$3</definedName></definedNames>"#),
            "xl/_rels/workbook.xml.rels"=>text.replace("</Relationships>",r#"<Relationship Id="rates" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/></Relationships>"#),
            _=>continue,
        }.into_bytes();
    }
    let body1 = r#"<row r="2"><c r="A2"><v>5</v></c><c r="B2"><f>A2+'Rate list'!$A$2</f><v>12</v></c><c r="C2" t="str"><f>"'Rate list'!A2"</f><v>'Rate list'!A2</v></c></row>"#;
    let body2 = r#"<row r="2"><c r="A2"><v>7</v></c><c r="B2"><f>A2+Data!A2</f><v>12</v></c></row><row r="3"><c r="A3"><v>3</v></c></row>"#;
    for (i, body) in [body1, body2].iter().enumerate() {
        parts.push((
            format!("xl/worksheets/sheet{}.xml", i + 1),
            format!(r#"<worksheet xmlns="{NS}"><sheetData>{body}</sheetData></worksheet>"#).into_bytes(),
        ));
    }
    let file = package(&parts).unwrap();
    let result = steps(
        &file,
        "Rate list",
        json!([{"op":"insertRow","at":2},{"op":"insertColumn","at":1}]),
    )
    .unwrap();
    let mut b = Book::open(&result).unwrap();
    let index = read_text(&mut b, "xl/workbook.xml").unwrap();
    let first = read_text(&mut b, "xl/worksheets/sheet1.xml").unwrap();
    let second = read_text(&mut b, "xl/worksheets/sheet2.xml").unwrap();
    assert!(index.contains("'Rate list'!$B$3:$B$4"));
    assert!(first.contains("A2+'Rate list'!$B$3") && first.contains("<f>\"'Rate list'!A2\"</f>"));
    assert!(second.contains("B3+Data!A2"));
}

#[test]
fn the_last_row_of_a_long_formula_run_updates_without_a_full_recalculation() {
    let mut parts: Vec<_> = save::parts()
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.into_bytes()))
        .collect();
    let mut xml = format!(r#"<worksheet xmlns="{NS}"><sheetData>"#);
    for row in 1..=10010 {
        xml.push_str(&format!(
            r#"<row r="{row}"><c r="A{row}"><v>5</v></c><c r="B{row}"><f>A{row}*2</f><v>10</v></c></row>"#
        ));
    }
    xml.push_str("</sheetData></worksheet>");
    parts.push(("xl/worksheets/sheet1.xml".into(), xml.into_bytes()));
    let file = package(&parts).unwrap();
    let s = super::super::store::Store::open(Cursor::new(&file), "a.xlsx", "Data", &Default::default()).unwrap();
    let edits = json!([{"row":10010,"column":1,"kind":"number","value":"6"}]);
    let v = calculate_store(&s, &edits).unwrap();
    assert_eq!(v["recalculated"], 1);
    assert_eq!(v["updated"][0]["row"], 10010);
    assert_eq!(v["updated"][0]["value"], 12.);
}

#[test]
fn inserting_and_deleting_rows_shifts_sum_ranges_merges_rules_and_freeze_panes() {
    let (_, source) = save(
        b"Item,Amount\nApples,10\nOranges,20\nPears,30",
        "sum.csv",
        "Data",
        json!([{"row":5,"column":2,"kind":"formula","value":"=SUM(B2:B4)"}]),
    )
    .unwrap();
    let laid_out = steps(
        &source,
        "Data",
        json!([
            {"op":"freeze","rows":1,"columns":0},
            {"op":"merge","firstRow":6,"lastRow":6,"firstColumn":1,"lastColumn":2},
            {"op":"choiceList","firstRow":2,"lastRow":4,"firstColumn":1,"lastColumn":1,"values":["Apples","Oranges","Pears"]},
            {"op":"colourRule","firstRow":2,"lastRow":4,"firstColumn":2,"lastColumn":2,"kind":"greater","value":"15","fill":"#ffeebb"}
        ]),
    )
    .unwrap();
    // Insert a row at row 2 (above the SUM data and below the frozen header).
    let after_insert = steps(&laid_out, "Data", json!([{"op":"insertRow","at":2}])).unwrap();
    let mut book = Book::open(&after_insert).unwrap();
    let xml = read_text(&mut book, "xl/worksheets/sheet1.xml").unwrap();
    assert!(xml.contains("SUM(B3:B5)"), "xml was: {xml}");
    assert!(xml.contains(r#"ref="A7:B7""#), "xml was: {xml}");
    assert!(xml.contains(r#"sqref="A3:A5""#), "xml was: {xml}");
    assert!(xml.contains(r#"sqref="B3:B5""#), "xml was: {xml}");
    assert!(xml.contains(r#"ySplit="1""#), "xml was: {xml}");

    // Delete row 3 (inside SUM(B3:B5)) -> shrinks to SUM(B3:B4).
    let after_delete = steps(&after_insert, "Data", json!([{"op":"deleteRow","at":3}])).unwrap();
    let mut book2 = Book::open(&after_delete).unwrap();
    let xml2 = read_text(&mut book2, "xl/worksheets/sheet1.xml").unwrap();
    assert!(xml2.contains("SUM(B3:B4)"), "xml2 was: {xml2}");
    assert!(xml2.contains(r#"ref="A6:B6""#), "xml2 was: {xml2}");
    assert!(xml2.contains(r#"sqref="A3:A4""#), "xml2 was: {xml2}");
}

#[test]
fn store_live_layout_updates_grid_formulas_and_undoes_cleanly() {
    let mut parts: Vec<_> = save::parts()
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.into_bytes()))
        .collect();
    parts.push((
        "xl/worksheets/sheet1.xml".into(),
        format!(
            r#"<worksheet xmlns="{NS}"><sheetData>
    <row r="1"><c r="A1"><v>10</v></c></row>
    <row r="2"><c r="A2"><v>20</v></c></row>
    <row r="3"><c r="A3"><v>30</v></c></row>
    <row r="4"><c r="A4"><f>SUM(A1:A3)</f><v>60</v></c></row>
    </sheetData><mergeCells count="1"><mergeCell ref="B1:C1"/></mergeCells></worksheet>"#
        )
        .into_bytes(),
    ));
    let file = package(&parts).unwrap();
    let mut s = super::super::store::Store::open(Cursor::new(&file), "a.xlsx", "Data", &Default::default()).unwrap();
    assert_eq!(s.rows(), 4);
    assert_eq!(s.details(3, 0).formula.as_deref(), Some("SUM(A1:A3)"));

    let insert = vec![json!({"op":"insertRow","at":1})];
    s.apply_layout(&insert).unwrap();
    assert_eq!(s.rows(), 5);
    assert_eq!(s.raw(0, 0), "");
    assert_eq!(s.raw(1, 0), "10");
    assert_eq!(s.details(4, 0).formula.as_deref(), Some("SUM(A2:A4)"));
    assert_eq!(s.raw(4, 0), "60");
    assert_eq!(s.merged(), &[[2, 2, 2, 3]]);

    // Undo restores original layout immediately.
    s.clear_layout();
    assert_eq!(s.rows(), 4);
    assert_eq!(s.raw(0, 0), "10");
    assert_eq!(s.details(3, 0).formula.as_deref(), Some("SUM(A1:A3)"));
    assert_eq!(s.merged(), &[[1, 2, 1, 3]]);

    // Redo re-applies cleanly.
    s.apply_layout(&insert).unwrap();
    assert_eq!(s.rows(), 5);
    assert_eq!(s.details(4, 0).formula.as_deref(), Some("SUM(A2:A4)"));

    // Hide/unhide/freeze/unfreeze/rename sheet all apply live.
    let layout = vec![
        json!({"op":"insertRow","at":1}),
        json!({"op":"hideRow","at":2}),
        json!({"op":"freeze","rows":1,"columns":1}),
        json!({"op":"renameSheet","name":"Totals"}),
    ];
    s.apply_layout(&layout).unwrap();
    assert_eq!(s.hidden_rows(), &[2]);
    assert_eq!((s.frozen_rows(), s.frozen_columns()), (1, 1));
    assert_eq!(s.name(), "Totals");
    assert_eq!(s.summary().sheets[0].name, "Totals");
}

#[test]
fn bulk_paste_fill_and_replace_over_ten_thousand_cells_store_as_one_step() {
    use super::super::store::{BulkStep, Store};
    let mut csv = String::from("Item,Count\n");
    for i in 0..12_000 {
        csv.push_str(&format!("old,{i}\n"));
    }
    let mut s = Store::open(Cursor::new(csv.as_bytes()), "big.csv", "", &Default::default()).unwrap();

    // 1. Bulk paste 12,000 cells in one step.
    let paste_text = "new\n".repeat(12_000);
    let paste_step = BulkStep::paste(&s, 1, 0, paste_text.trim_end(), false).unwrap();
    assert_eq!(paste_step.cell_count(), 12_000);
    let prev = s.set_bulk(vec![paste_step]);
    assert_eq!(s.raw(1, 0), "new");
    assert_eq!(s.raw(12_000, 0), "new");
    // Single undo restores all 12,000 cells immediately.
    let undone = s.set_bulk(prev);
    assert_eq!(s.raw(1, 0), "old");
    assert_eq!(s.raw(12_000, 0), "old");
    // Redo restores all 12,000 cells.
    s.set_bulk(undone);
    assert_eq!(s.raw(1, 0), "new");

    // 2. Bulk replace 12,000 cells in one step.
    let rows: Vec<usize> = (1..=12_000).collect();
    let replace_step = BulkStep::replace(&s, "new", "updated", Some(0), &rows).unwrap();
    assert_eq!(replace_step.cell_count(), 12_000);
    let saved = s.set_bulk(vec![replace_step]);
    assert_eq!(s.raw(1, 0), "updated");
    assert_eq!(s.raw(12_000, 0), "updated");
    s.set_bulk(saved);
    assert_eq!(s.raw(1, 0), "new");

    // 3. Bulk fill series over 12,000 rows in one step.
    let fill_step = BulkStep::fill(&s, 1, 12_000, 1, 1, true).unwrap();
    assert_eq!(fill_step.cell_count(), 11_999);
    s.set_bulk(vec![fill_step]);
    assert_eq!(s.raw(12_000, 1), "11999");
}

pub(super) fn parts_of(bytes: &[u8]) -> HashMap<String, String> {
    let mut zip = ZipArchive::new(Cursor::new(bytes.to_vec())).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut file = zip.by_index(i).unwrap();
            let name = file.name().unwrap().into_owned();
            let mut text = String::new();
            file.read_to_string(&mut text).unwrap();
            (name, text)
        })
        .collect()
}
fn at(op: &str, row: usize, column: usize, key: &str, text: &str) -> Value {
    json!({"op":op,"firstRow":row,"lastRow":row,"firstColumn":column,"lastColumn":column,key:text})
}
#[test]
fn links_and_comments_are_added_changed_moved_and_removed() {
    let open = |bytes: &[u8]| {
        super::super::store::Store::open(Cursor::new(bytes.to_vec()), "a.xlsx", "Data", &Default::default()).unwrap()
    };
    let source = from_text(SOURCE, "csv", &Default::default()).unwrap();
    let first = steps(
        &source,
        "Data",
        json!([
            at("link", 2, 1, "address", "https://example.com/a?b=1&c=2"),
            at("link", 3, 1, "address", "#Data!A5"),
            at("note", 2, 2, "text", "Ask <Kim> & check\nthe sum"),
            at("note", 4, 1, "text", "Second")
        ]),
    )
    .unwrap();
    let store = open(&first);
    assert_eq!(store.link(1, 0), Some("https://example.com/a?b=1&c=2"));
    assert_eq!(store.link(2, 0), Some("#Data!A5"));
    assert_eq!(store.link(3, 0), None);
    assert_eq!(store.comment(1, 1), Some("Ask <Kim> & check\nthe sum"));
    assert_eq!(store.comment(3, 0), Some("Second"));
    let parts = parts_of(&first);
    assert_eq!(parts["xl/drawings/vmlDrawing1.vml"].matches("<v:shape ").count(), 2);
    assert_eq!(parts["[Content_Types].xml"].matches("Extension=\"vml\"").count(), 1);
    // A row above takes both along, and so does the place a link leads to.
    let moved = steps(&first, "Data", json!([{"op":"insertRow","at":2}])).unwrap();
    let store = open(&moved);
    assert_eq!(store.link(1, 0), None);
    assert_eq!(store.link(2, 0), Some("https://example.com/a?b=1&c=2"));
    assert_eq!(store.link(3, 0), Some("#Data!A6"));
    assert_eq!(store.comment(2, 1), Some("Ask <Kim> & check\nthe sum"));
    let drawing = &parts_of(&moved)["xl/drawings/vmlDrawing1.vml"];
    assert!(drawing.contains("<x:Row>2</x:Row>") && drawing.contains("<x:Row>4</x:Row>"));
    let gone = steps(&moved, "Data", json!([{"op":"deleteRow","at":3}])).unwrap();
    let store = open(&gone);
    assert_eq!((store.link(2, 0), store.comment(2, 1)), (Some("#Data!A5"), None));
    assert_eq!(
        parts_of(&gone)["xl/drawings/vmlDrawing1.vml"]
            .matches("<v:shape ")
            .count(),
        1
    );
    // Other words keep the same comment, and an empty one takes it away.
    let last = steps(
        &first,
        "Data",
        json!([
            at("note", 2, 2, "text", "Done"),
            at("note", 4, 1, "text", ""),
            at("link", 2, 1, "address", "")
        ]),
    )
    .unwrap();
    let store = open(&last);
    assert_eq!((store.comment(1, 1), store.comment(3, 0)), (Some("Done"), None));
    assert_eq!((store.link(1, 0), store.link(2, 0)), (None, Some("#Data!A5")));
    assert_eq!(
        parts_of(&last)["xl/drawings/vmlDrawing1.vml"]
            .matches("<v:shape ")
            .count(),
        1
    );
    for bad in [
        "javascript:alert(1)",
        "file:///etc/passwd",
        "https://",
        "http://a b",
        "#",
        "\\\\server\\x",
    ] {
        assert!(
            steps(&source, "Data", json!([at("link", 2, 1, "address", bad)])).is_err(),
            "{bad}"
        );
    }
}
#[test]
fn a_border_changes_only_the_sides_that_were_chosen_and_text_turns() {
    let source = from_text(SOURCE, "csv", &Default::default()).unwrap();
    let look = |bytes: &[u8]| {
        let store =
            super::super::store::Store::open(Cursor::new(bytes.to_vec()), "a.xlsx", "Data", &Default::default())
                .unwrap();
        let cell = store.details(1, 0);
        store.looks()[cell.look].clone()
    };
    let style = |bytes: &[u8], style: Value| {
        super::tests::save(bytes, "a.xlsx", "Data", json!([{"row":2,"column":1,"style":style}]))
            .unwrap()
            .1
    };
    let first = style(
        &source,
        json!({"borderTop":"thick #aa0000","borderLeft":"dashed #0000ff","turn":-45,"wrap":true,"bold":true}),
    );
    let seen = look(&first);
    let line = |s: &str| Some(s.to_owned());
    assert_eq!(seen.edges, [line("thick #aa0000"), None, None, line("dashed #0000ff")]);
    assert_eq!((seen.turn, seen.wrap, seen.bold), (-45, true, true));
    let second = look(&style(
        &first,
        json!({"borderTop":"none","borderBottom":"double #00aa00","turn":255}),
    ));
    assert_eq!(
        second.edges,
        [None, None, line("double #00aa00"), line("dashed #0000ff")]
    );
    assert_eq!((second.turn, second.wrap), (255, true));
    // Unfinished work from an earlier version still says yes or no for all sides.
    assert_eq!(
        look(&style(&first, json!({"border":true}))).edges,
        [(); 4].map(|()| line("thin #000000"))
    );
    assert_eq!(
        look(&style(&first, json!({"border":false}))).edges,
        [None, None, None, None]
    );
    for bad in [
        json!({"borderTop":"wavy"}),
        json!({"borderTop":"thin red"}),
        json!({"turn":100}),
    ] {
        assert!(super::tests::save(&first, "a.xlsx", "Data", json!([{"row":2,"column":1,"style":bad}])).is_err());
    }
}

#[test]
fn a_chart_is_written_read_changed_moved_with_its_cells_and_removed() {
    let open = |bytes: &[u8]| {
        let store =
            super::super::store::Store::open(Cursor::new(bytes.to_vec()), "a.xlsx", "Data", &Default::default());
        store.unwrap().charts().to_vec()
    };
    let source = from_text(
        b"Month,Sales,Costs\nJan,10,5\nFeb,20,8\nMar,15,9\n",
        "csv",
        &Default::default(),
    )
    .unwrap();
    let look = json!({"kind":"Column","title":"Sales & <costs>","firstRow":1,"lastRow":4,"firstColumn":1,"lastColumn":3,
        "across":false,"names":true,"labels":true,"colours":["#12704d","#d89627"],"values":true,"legend":true,"trend":true,
        "xTitle":"Month","yTitle":"Euro","min":0.0,"max":40.5});
    let place = json!({"row":2,"column":5,"x":12.0,"y":3.0,"width":480.0,"height":288.0});
    let chart = |id: usize, place: &Value, look: &Value| json!({"op":"chart","id":id,"place":place,"look":look});
    let first = steps(&source, "Data", json!([chart(1, &place, &look)])).unwrap();
    let list = open(&first);
    assert_eq!(list.len(), 1);
    assert_eq!(
        (&list[0]["look"], &list[0]["place"], &list[0]["own"]),
        (&look, &place, &json!(true))
    );
    let parts = parts_of(&first);
    let xml = &parts["xl/charts/chart1.xml"];
    assert!(xml.contains("<c:f>&apos;Data&apos;!$B$2:$B$4</c:f>") || xml.contains("<c:f>'Data'!$B$2:$B$4</c:f>"));
    assert!(parts["[Content_Types].xml"].contains("drawingml.chart+xml"));
    // Every kind is read as it was written, also with a series in each row.
    for kind in ["Bar", "Column", "Stacked", "Line", "Area", "Pie", "Scatter"] {
        for across in [false, true] {
            let mut next = look.clone();
            next["kind"] = json!(kind);
            next["across"] = json!(across);
            next["trend"] = json!(kind == "Line");
            if kind == "Pie" {
                next[if across { "lastRow" } else { "lastColumn" }] = json!(2);
                for key in ["min", "max"] {
                    next[key] = json!(null);
                }
                next["xTitle"] = json!("");
                next["yTitle"] = json!("");
            }
            let made = steps(&source, "Data", json!([chart(7, &place, &next)])).unwrap();
            let read = open(&made);
            assert_eq!(
                (&read[0]["look"], &read[0]["own"]),
                (&next, &json!(true)),
                "{kind} {across}"
            );
        }
    }
    // Rows and columns take the chart and its cells along.
    let moved = steps(
        &first,
        "Data",
        json!([{"op":"insertRow","at":1},{"op":"insertRow","at":4},{"op":"insertColumn","at":2}]),
    )
    .unwrap();
    let list = open(&moved);
    let mut want = look.clone();
    (want["firstRow"], want["lastRow"], want["lastColumn"]) = (json!(2), json!(6), json!(4));
    assert_eq!(
        (&list[0]["place"]["row"], &list[0]["place"]["column"]),
        (&json!(3), &json!(6))
    );
    assert_eq!((&list[0]["look"], &list[0]["own"]), (&want, &json!(true)));
    let rows = steps(
        &first,
        "Data",
        json!([{"op":"insertRow","at":1},{"op":"deleteRow","at":3}]),
    )
    .unwrap();
    let list = open(&rows);
    assert_eq!(list[0]["look"]["lastRow"], 4);
    assert_eq!(list[0]["own"], true);
    // A second chart, another look for the first and a new place for it.
    let mut line = look.clone();
    line["kind"] = json!("Line");
    let wide = json!({"row":9,"column":1,"x":0.0,"y":0.0,"width":600.0,"height":200.0});
    let both = steps(
        &first,
        "Data",
        json!([chart(1, &wide, &line), chart(2, &place, &look), {"op":"insertRow","at":1}]),
    )
    .unwrap();
    let list = open(&both);
    assert_eq!(list.len(), 2);
    assert_eq!(
        (&list[0]["look"]["kind"], &list[0]["place"]["row"]),
        (&json!("Line"), &json!(10))
    );
    let last = steps(&both, "Data", json!([{"op":"chart","id":1}])).unwrap();
    assert_eq!(open(&last).len(), 1);
    let parts = parts_of(&last);
    assert!(!parts.contains_key("xl/charts/chart1.xml") && parts.contains_key("xl/charts/chart2.xml"));
    assert!(!parts["[Content_Types].xml"].contains("/xl/charts/chart1.xml"));
    // A new name of the sheet goes to its charts.
    let named = steps(&first, "Data", json!([{"op":"renameSheet","name":"It's new"}])).unwrap();
    let store =
        super::super::store::Store::open(Cursor::new(named), "a.xlsx", "It's new", &Default::default()).unwrap();
    assert_eq!(
        (&store.charts()[0]["look"], &store.charts()[0]["own"]),
        (&look, &json!(true))
    );
    for (key, value) in [
        ("kind", json!("Radar")),
        ("lastRow", json!(5000)),
        ("lastColumn", json!(40)),
        ("firstRow", json!(0)),
        ("colours", json!(["red"])),
        ("min", json!(50)),
        ("title", json!("a\u{1}")),
    ] {
        let mut wrong = look.clone();
        wrong[key] = value;
        assert!(
            steps(&source, "Data", json!([chart(1, &place, &wrong)])).is_err(),
            "{key}"
        );
    }
}
#[test]
fn a_chart_of_another_program_can_be_moved_and_removed_but_not_written_again() {
    let source = from_text(b"Month,Sales\nJan,10\nFeb,20\n", "csv", &Default::default()).unwrap();
    let look = json!({"kind":"Column","title":"Sales","firstRow":1,"lastRow":3,"firstColumn":1,"lastColumn":2,"names":true,"labels":true});
    let place = json!({"row":2,"column":5,"width":480,"height":288});
    let made = steps(
        &source,
        "Data",
        json!([{"op":"chart","id":1,"place":place,"look":look}]),
    )
    .unwrap();
    let foreign: Vec<(String, Vec<u8>)> = parts_of(&made)
        .into_iter()
        .map(|(name, text)| {
            let text = match name.as_str() {
                "xl/charts/chart1.xml" => text.replace(r#"<c:gapWidth val="60"/>"#, r#"<c:gapWidth val="219"/>"#),
                "xl/drawings/drawing1.xml" => {
                    let (a, rest) = text.split_once("<xdr:ext ").unwrap();
                    let (_, b) = rest.split_once("/>").unwrap();
                    let to = "<xdr:to><xdr:col>9</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>16</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>";
                    format!("{a}{to}{b}").replace("oneCellAnchor", "twoCellAnchor")
                }
                _ => text,
            };
            (name, text.into_bytes())
        })
        .collect();
    let foreign = package(&foreign).unwrap();
    let open = |bytes: &[u8]| {
        let store =
            super::super::store::Store::open(Cursor::new(bytes.to_vec()), "a.xlsx", "Data", &Default::default());
        store.unwrap().charts().to_vec()
    };
    let list = open(&foreign);
    assert_eq!(
        (&list[0]["own"], &list[0]["look"]["kind"]),
        (&json!(false), &json!("Column"))
    );
    assert!(list[0]["place"]["width"].as_f64().unwrap() > 200. && list[0]["place"]["height"] == 300.0);
    let said = steps(&foreign, "Data", json!([{"op":"chart","id":1,"look":look}])).unwrap_err();
    assert!(said.to_string().contains("another program"));
    let to = json!({"row":6,"column":2,"x":4.0,"y":0.0,"width":500.0,"height":300.0});
    let moved = steps(
        &foreign,
        "Data",
        json!([{"op":"chart","id":1,"place":to},{"op":"insertRow","at":1}]),
    )
    .unwrap();
    assert_eq!(open(&moved)[0]["place"]["row"], 7);
    assert_eq!(open(&moved)[0]["place"]["width"], 500.0);
    assert!(parts_of(&moved)["xl/charts/chart1.xml"].contains(r#"gapWidth val="219""#));
    // The far corner moves too.
    let shifted = steps(&foreign, "Data", json!([{"op":"insertRow","at":1}])).unwrap();
    assert!(parts_of(&shifted)["xl/drawings/drawing1.xml"].contains("<xdr:row>17</xdr:row>"));
    assert_eq!(
        open(&steps(&foreign, "Data", json!([{"op":"chart","id":1}])).unwrap()).len(),
        0
    );
}

#[test]
fn a_tick_box_joins_what_the_workbook_says_about_its_cells() {
    let source = from_text(b"Task,Done\nA,\nB,\n", "csv", &Default::default()).unwrap();
    let tick = |bytes: &[u8], row: usize| {
        let edit = json!([{"row":row,"column":2,"kind":"boolean","value":"TRUE","style":{"tick":true}}]);
        super::tests::save(bytes, "a.xlsx", "Data", edit).unwrap().1
    };
    let part = "xl/featurePropertyBag/featurePropertyBag.xml";
    let first = tick(&source, 2);
    let files = parts_of(&first);
    // This is what Excel and other programs write.
    assert!(files[part].ends_with(concat!(
        r#"<bag type="Checkbox"/><bag type="XFControls"><bagId k="CellControl">0</bagId></bag>"#,
        r#"<bag type="XFComplement"><bagId k="XFControls">1</bagId></bag>"#,
        r#"<bag type="XFComplements" extRef="XFComplementsMapperExtRef"><a k="MappedFeaturePropertyBags"><bagId>2</bagId></a></bag>"#,
        "</FeaturePropertyBags>"
    )));
    assert!(files["[Content_Types].xml"].contains(
        r#"<Override PartName="/xl/featurePropertyBag/featurePropertyBag.xml" ContentType="application/vnd.ms-excel.featurepropertybag+xml"/>"#
    ));
    assert_eq!(
        files["xl/_rels/workbook.xml.rels"]
            .matches("FeaturePropertyBag\"")
            .count(),
        1
    );
    // A second box uses the same words.
    let again = parts_of(&tick(&first, 3));
    assert_eq!(again[part], files[part]);
    assert_eq!(again["[Content_Types].xml"], files["[Content_Types].xml"]);
    // Something else that a newer Excel keeps there stays, and the box is added behind it.
    let other = files[part].replace(r#"type="Checkbox""#, r#"type="Newer""#);
    let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
    for (name, text) in &files {
        zip.start_file(name.as_str(), zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut zip, if name == part { &other } else { text }.as_bytes()).unwrap();
    }
    let foreign = zip.finish().unwrap().into_inner();
    let look = |bytes: &[u8], row: usize| {
        let store =
            super::super::store::Store::open(Cursor::new(bytes.to_vec()), "a.xlsx", "Data", &Default::default());
        let store = store.unwrap();
        store.looks()[store.details(row, 1).look].tick
    };
    assert!(!look(&foreign, 1));
    let made = tick(&foreign, 3);
    let text = &parts_of(&made)[part];
    assert!(text.starts_with(other.split(r#"<bagId>2</bagId>"#).next().unwrap()));
    assert!(text.contains(r#"<bagId>2</bagId><bagId>6</bagId></a>"#), "{text}");
    assert_eq!((look(&made, 1), look(&made, 2)), (false, true));
}
#[test]
fn the_way_of_calculating_changes_only_one_attribute() {
    let source = from_text(b"City,Amount\nRome,10\n", "csv", &Default::default()).unwrap();
    let made = steps(&source, "Data", json!([{"op":"calcMode","manual":true}])).unwrap();
    let main = "xl/workbook.xml";
    let of = |bytes: &[u8]| parts_of(bytes)[main].split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(of(&made).contains(r#"calcMode="manual""#), "{}", of(&made));
    let back = steps(&made, "Data", json!([{"op":"calcMode","manual":false}])).unwrap();
    assert_eq!(of(&back), of(&made).replace("manual", "auto"));
    let (before, after) = (parts_of(&source), parts_of(&made));
    assert_eq!(before.len(), after.len());
    assert!(before.iter().all(|(name, text)| name == main || after[name] == *text));
}

/// Edits a cell and gives the saved parts of both sheets with the number of results that are not certain.
pub(super) fn saved_sheets(file: &[u8], params: Value) -> ([String; 2], u64) {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("copy.xlsx");
    let reply = prepare(file, "test.xlsx", &params, None, Some(&out)).unwrap();
    let bytes = std::fs::read(out).unwrap();
    let mut book = Book::open(&bytes).unwrap();
    let mut part = |n: u32| read_text(&mut book, &format!("xl/worksheets/sheet{n}.xml")).unwrap();
    ([part(1), part(2)], reply["pending"].as_u64().unwrap())
}
#[test]
fn a_saved_copy_has_the_new_results_of_other_sheets_and_counts_those_it_cannot_tell() {
    let data = r#"<sheetData><row r="1"><c r="A1"><v>4</v></c><c r="B1"><f>A1*2</f><v>8</v></c><c r="C1"><f>Other!A2+1</f><v>18</v></c></row></sheetData>"#;
    let other = r#"<sheetData><row r="1"><c r="A1"><f>Data!A1+1</f><v>5</v></c><c r="B1"><f>SUM(Costs)</f><v>4</v></c><c r="C1"><f>Data!A1+3</f><v>99</v></c></row><row r="2"><c r="A2"><f>Data!B1*2+1</f><v>17</v></c><c r="B2"><f>NOTHERE(Data!A1)</f><v>7</v></c></row></sheetData>"#;
    let names = r#"<definedNames><definedName name="Costs">Data!$A$1:$A$3</definedName></definedNames>"#;
    let file = two_sheets(data, other, names, &[]);
    let edits = json!([{"row":1,"column":1,"kind":"number","value":"10"}]);
    let ([first, second], pending) = saved_sheets(&file, json!({"sheet":"Data","edits":edits}));
    // From the cell to a formula, to the other sheet, and back again.
    assert!(
        first.contains("<f>A1*2</f><v>20</v>") && first.contains("<f>Other!A2+1</f><v>42</v>"),
        "{first}"
    );
    assert!(
        second.contains("<v>11</v>") && second.contains("<f>SUM(Costs)</f><v>10</v>"),
        "{second}"
    );
    assert!(second.contains("<f>Data!B1*2+1</f><v>41</v>"), "{second}");
    // A result that this formula did not give before, and an unknown function, stay as they are and are counted.
    assert!(second.contains("<v>99</v>") && second.contains("<v>7</v>"), "{second}");
    assert_eq!(pending, 2);
    // A look alone changes no result and says nothing about them.
    let look = json!([{"row":1,"column":1,"style":{"bold":true}}]);
    assert_eq!(saved_sheets(&file, json!({"sheet":"Data","edits":look})).1, 0);
}
#[test]
fn a_saved_copy_has_the_new_results_of_tables_and_of_formulas_that_fill_several_cells() {
    let data = r#"<sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Qty</t></is></c><c r="B1" t="inlineStr"><is><t>Twice</t></is></c><c r="D1"><f t="array" ref="D1:D2">A2:A3*10</f><v>20</v></c><c r="E1"><f>D2+1</f><v>31</v></c><c r="F1"><f t="array" ref="F1">SUM(A2:A3*2)</f><v>10</v></c><c r="G1"><f t="array" ref="G1:G2">A2:A3+1</f><v>3</v></c></row><row r="2"><c r="A2"><v>2</v></c><c r="B2"><f>Sales[[#This Row],[Qty]]*2</f><v>4</v></c><c r="D2"><v>30</v></c><c r="G2"><v>9</v></c><c r="H2"><f>G2</f><v>9</v></c></row><row r="3"><c r="A3"><v>3</v></c><c r="B3"><f>Sales[[#This Row],[Qty]]*2</f><v>6</v></c></row></sheetData>"#;
    let other = r#"<sheetData><row r="1"><c r="A1"><f>SUM(Sales[Qty])</f><v>5</v></c><c r="B1"><f>SUM(Sales[Twice])&amp;"Sales[Qty]"</f><v>10Sales[Qty]</v></c><c r="C1"><f>ROWS(Sales[#All])</f><v>3</v></c></row></sheetData>"#;
    let other = other.replace(r#"<c r="B1">"#, r#"<c r="B1" t="str">"#);
    let table = r#"<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="1" name="Sales" displayName="Sales" ref="A1:B3"><tableColumns count="2"><tableColumn id="1" name="Qty"/><tableColumn id="2" name="Twice"/></tableColumns></table>"#;
    let rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="t" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/table" Target="../tables/table1.xml"/></Relationships>"#;
    let more = [
        ("xl/tables/table1.xml", table),
        ("xl/worksheets/_rels/sheet1.xml.rels", rels),
    ];
    let file = two_sheets(data, &other, "", &more);
    let edits = json!([{"row":3,"column":1,"kind":"number","value":"7"}]);
    let ([first, second], pending) = saved_sheets(&file, json!({"sheet":"Data","edits":edits}));
    // The whole filled range, the formula that reads its last cell, and the one that fills only its own.
    for wanted in [
        r#"<c r="D2"><v>70</v></c>"#,
        "<f>D2+1</f><v>71</v>",
        "SUM(A2:A3*2)</f><v>18</v>",
        "<v>14</v>",
    ] {
        assert!(first.contains(wanted), "{wanted} {first}");
    }
    assert!(second.contains("<f>SUM(Sales[Qty])</f><v>9</v>"), "{second}");
    assert!(second.contains("<v>18Sales[Qty]</v>"), "{second}");
    // This one did not give what the file has, so its cells stay, and so does what reads them.
    assert!(
        first.contains(r#"<c r="G2"><v>9</v></c>"#) && first.contains("<f>G2</f><v>9</v>"),
        "{first}"
    );
    assert_eq!(pending, 3);
}
#[test]
fn a_formula_that_cells_share_is_calculated_and_rows_can_come_between_them() {
    let data = r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><f t="shared" ref="B1:C2" si="0">A1*3+$A$1</f><v>4</v></c><c r="C1"><f t="shared" si="0"/><v>13</v></c></row><row r="2"><c r="A2"><v>2</v></c><c r="B2"><f t="shared" si="0"/><v>7</v></c><c r="C2"><f t="shared" si="0"/><v>22</v></c></row></sheetData>"#;
    let file = two_sheets(data, "<sheetData/>", "", &[]);
    let edits = json!([{"row":1,"column":1,"kind":"number","value":"8"}]);
    let ([typed, _], pending) = saved_sheets(&file, json!({"sheet":"Data","edits":edits}));
    let values = |xml: &str| -> Vec<String> {
        xml.split("<v>")
            .skip(1)
            .map(|s| s.split_once('<').unwrap().0.to_owned())
            .collect()
    };
    assert_eq!(
        (values(&typed), pending),
        (["8", "32", "104", "2", "14", "50"].map(str::to_owned).to_vec(), 0)
    );
    assert!(
        typed.contains(r#"<f t="shared" ref="B1:C2" si="0">A1*3+$A$1</f>"#),
        "{typed}"
    );
    let step = json!({"sheet":"Data","edits":[],"steps":[{"op":"insertRow","at":2}],"editsAfterLayout":true});
    let ([moved, _], _) = saved_sheets(&file, step);
    assert!(moved.contains(r#"<c r="C3"><f>B3*3+$A$1</f><v>22</v></c>"#), "{moved}");
}
