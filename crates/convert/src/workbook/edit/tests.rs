#[path = "formula_matrix_tests.rs"]
mod formula_matrix_tests;

use super::*;
pub(super) fn save(input: &[u8], name: &str, sheet: &str, edits: Value) -> Result<(Value, Vec<u8>)> {
    let out = tempfile::tempdir()?;
    let path = out.path().join("copy.xlsx");
    let v = prepare(input, name, &json!({"sheet":sheet,"edits":edits}), None, Some(&path))?;
    Ok((v, std::fs::read(path)?))
}
#[test]
fn edits_are_sparse_and_formula_text_stays_text() {
    let (v,book)=save(b"id,amount\n000123,5\n000124,10","a.csv","a.csv",json!([
        {"row":2,"column":3,"kind":"formula","value":"=SUM($B$2:B3)*2","style":{"bold":true,"fill":"#ffee55","format":"currency","align":"center"}},
        {"row":5,"column":4,"kind":"formula","value":"=C2+5"},
        {"row":2,"column":4,"kind":"text","value":"=1+1"}
    ])).unwrap();
    assert_eq!(v["results"].as_array().unwrap().len(), 2);
    let mut parsed = Book::open(&book).unwrap();
    let xml = read_text(&mut parsed, "xl/worksheets/sheet1.xml").unwrap();
    assert!(xml.contains("<v>35</v>") && xml.contains("<v>30</v>") && xml.contains(">000123<"));
    assert!(xml.contains(">=1+1<") && !xml.contains("<f>1+1"));
    let (v, copy) = save(
        &book,
        "a.xlsx",
        "Data",
        json!([{"row":2,"column":2,"kind":"number","value":"8"}, {"row":2,"column":3,"style":{"italic":true}}]),
    )
    .unwrap();
    assert_eq!(v["recalculated"], 2);
    let mut parsed = Book::open(&copy).unwrap();
    let xml = read_text(&mut parsed, "xl/worksheets/sheet1.xml").unwrap();
    assert!(xml.contains("<v>41</v>") && xml.contains("<v>36</v>"));
}
#[test]
fn unsafe_formulas_cycles_and_duplicate_edits_are_rejected() {
    for s in [
        "=A1$",
        "=!A1",
        "=''!A1",
        "=A$$1",
        "=A2",
        "=SUM(A1:A2)",
        "=WEBSERVICE(A1)",
        "=[remote]Data!A1",
        "=2+2;3",
        "=1+SUM(B1:XFD900000)",
    ] {
        assert!(
            save(
                b"a,b\n1,2",
                "t.csv",
                "t.csv",
                json!([{"row":2,"column":1,"kind":"formula","value":s}])
            )
            .is_err(),
            "{s}"
        );
    }
    let e = json!({"row":1,"column":1,"kind":"clear"});
    assert!(save(b"x\n3", "t.csv", "t.csv", json!([e, e])).is_err());
}

#[test]
fn empty_protection_tags_are_not_locks_and_real_locks_are_refused() {
    assert!(recalc("<workbook><workbookProtection/><calcPr/></workbook>").is_ok());
    assert!(recalc(r#"<workbook><workbookProtection lockStructure="1"/></workbook>"#).is_err());
}
#[test]
fn references_to_another_sheet_use_only_visible_local_numbers() {
    let mut parts: Vec<_> = save::parts()
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.into_bytes()))
        .collect();
    for (name, data) in &mut parts {
        let text = std::str::from_utf8(data).unwrap();
        *data=match name.as_str(){
            "xl/workbook.xml"=>text.replace("</sheets>",r#"<sheet name="Rate list" sheetId="2" r:id="rates"/></sheets>"#),
            "xl/_rels/workbook.xml.rels"=>text.replace("</Relationships>",r#"<Relationship Id="rates" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/></Relationships>"#),
            _=>continue,
        }.into_bytes();
    }
    for i in [1, 2] {
        parts.push((format!("xl/worksheets/sheet{i}.xml"),format!(r#"<worksheet xmlns="{NS}"><sheetData><row r="1"><c r="A1"><v>{i}</v></c></row></sheetData></worksheet>"#).into_bytes()));
    }
    let original = package(&parts).unwrap();
    let edits = json!([{"row":2,"column":3,"kind":"formula","value":"='Rate list'!$A$1+A1"}]);
    let (v, first) = save(&original, "a.xlsx", "Data", edits.clone()).unwrap();
    assert_eq!(v["results"][0]["value"], 3.);
    let (again, _) = save(
        &first,
        "a.xlsx",
        "Data",
        json!([{"row":1,"column":1,"kind":"number","value":"5"}]),
    )
    .unwrap();
    assert_eq!(again["updated"][0]["value"], 7.);
    parts.push(("_xmlsignatures/sig1.xml".into(), b"<signature/>".to_vec()));
    assert!(matches!(
        save(&package(&parts).unwrap(), "a.xlsx", "Data", edits),
        Err(FfError::SignedDocument)
    ));
}

#[test]
fn calculations_use_only_the_requested_ranges_and_test_their_shape() {
    let source = b"id,n,amount\n1,4,10\n2,5,20\n3,6,30";
    let formulas = [
        ("=SUMIF(B2:B4,\">4\",C2:C4)", 50.),
        ("=AVERAGEIF(C2:C4,\"<=20\")", 15.),
        ("=COUNTIF(B2:B4,5)", 1.),
        ("=COUNTIFS(A2:A4,\">1\",B2:B4,\"<6\")", 1.),
        ("=SUMIFS(C2:C4,A2:A4,\">1\",B2:B4,\">=5\")", 50.),
        ("=AVERAGEIFS(C2:C4,A2:A4,\">1\")", 25.),
        ("=MINIFS(B2:B4,A2:A4,\">=2\")", 5.),
        ("=MAXIFS(B2:B4,A2:A4,\"<>3\")", 5.),
        ("=IF(C2>12,99,IF(A2=1,C3,0))", 20.),
        ("=VLOOKUP(2,A2:C4,3,0)", 20.),
        ("=HLOOKUP(4,A2:C4,3,0)", 6.),
        ("=MATCH(5,B2:B4,0)", 2.),
        ("=INDEX(A2:C4,2,2)", 5.),
        ("=LARGE(B2:B4,2)+SMALL(B2:B4,1)", 9.),
        ("=PERCENTILE(B2:B4,0.5)+QUARTILE(B2:B4,3)", 10.5),
        ("=ROWS(A2:C4)+COLUMNS(A2:B3)+ROW(C2)+COLUMN(B2)", 9.),
        ("=CORREL(B2:B4,C2:C4)", 1.),
        ("=SUMPRODUCT(B2:B4,C2:C4)", 320.),
        ("=CEILING(5,2)+FLOOR(5,2)", 10.),
        ("=PMT(0,5,100)", -20.),
        ("=CHOOSE(2,7,9)", 9.),
    ];
    let edits: Vec<_> = formulas
        .iter()
        .enumerate()
        .map(|(i, (f, _))| json!({"row":i+1,"column":4,"kind":"formula","value":f}))
        .collect();
    let (result, _) = save(source, "a.csv", "a.csv", Value::Array(edits)).unwrap();
    let results = result["results"].as_array().unwrap();
    assert_eq!(results.len(), formulas.len());
    for cell in results {
        let (expr, expected) = formulas[cell["row"].as_u64().unwrap() as usize - 1];
        assert!(
            (cell["value"].as_f64().unwrap() - expected).abs() < 1e-8,
            "{expr}: {cell}"
        );
    }
    for f in [
        "=LARGE(A2:A4,0)",
        "=SUMIFS(C2:C3,A2:A4,1)",
        "=MATCH(1,A2:C4,0)",
        "=IF(1,2,WEBSERVICE(A1))",
        "=SUMPRODUCT(A2:A4,B2:B3)",
        "=CHOOSE(0,2,1)",
        "=ROWS(A1:Z60000)",
    ] {
        assert!(
            save(
                source,
                "a.csv",
                "a.csv",
                json!([{"row":1,"column":4,"kind":"formula","value":f}])
            )
            .is_err(),
            "{f}"
        );
    }
}

#[test]
fn formula_error_values_are_saved_propagated_and_caught_properly() {
    let source = b"label,num,denom\nCork,10,0\nDublin,20,2\nGalway,30,3";
    let (v, book) = save(
        source,
        "errors.csv",
        "Data",
        json!([
            {"row":2,"column":4,"kind":"formula","value":"=B2/C2"},
            {"row":3,"column":4,"kind":"formula","value":"=D2+5"},
            {"row":4,"column":4,"kind":"formula","value":"=IFERROR(D2,99)"},
            {"row":5,"column":4,"kind":"formula","value":"=IFNA(D2,99)"},
            {"row":6,"column":4,"kind":"formula","value":"=VLOOKUP(\"Missing\",A2:B4,2,FALSE)"},
            {"row":7,"column":4,"kind":"formula","value":"=IFNA(D6,42)"},
            {"row":8,"column":4,"kind":"formula","value":"=ISERROR(D2)"},
            {"row":9,"column":4,"kind":"formula","value":"=ISNA(D2)"},
            {"row":10,"column":4,"kind":"formula","value":"=ISNA(D6)"},
            {"row":11,"column":4,"kind":"formula","value":"=AVERAGEIF(B2:B4,\">999\")"},
            {"row":12,"column":4,"kind":"formula","value":"=SQRT(-1)"},
            {"row":13,"column":4,"kind":"formula","value":"=\"abc\"+1"}
        ]),
    )
    .unwrap();
    let results = v["results"].as_array().unwrap();
    let by_row = |r: u64| results.iter().find(|c| c["row"] == r).unwrap();
    assert_eq!(by_row(2)["kind"], "error");
    assert_eq!(by_row(2)["value"], "#DIV/0!");
    assert_eq!(by_row(3)["kind"], "error");
    assert_eq!(by_row(3)["value"], "#DIV/0!");
    assert_eq!(by_row(4)["value"], 99.);
    assert_eq!(by_row(5)["kind"], "error");
    assert_eq!(by_row(5)["value"], "#DIV/0!");
    assert_eq!(by_row(6)["kind"], "error");
    assert_eq!(by_row(6)["value"], "#N/A");
    assert_eq!(by_row(7)["value"], 42.);
    assert_eq!(by_row(8)["value"], "TRUE");
    assert_eq!(by_row(9)["value"], "FALSE");
    assert_eq!(by_row(10)["value"], "TRUE");
    assert_eq!(by_row(11)["value"], "#DIV/0!");
    assert_eq!(by_row(12)["value"], "#NUM!");
    assert_eq!(by_row(13)["value"], "#VALUE!");

    let mut parsed = Book::open(&book).unwrap();
    let xml = read_text(&mut parsed, "xl/worksheets/sheet1.xml").unwrap();
    assert!(xml.contains(r#"t="e"><f>B2/C2</f><v>#DIV/0!</v>"#));
    assert!(xml.contains(r#"t="e"><f>VLOOKUP(&quot;Missing&quot;,A2:B4,2,FALSE)</f><v>#N/A</v>"#));

    // Reopen and recalculate: changing C2 from 0 to 5 fixes D2 and dependent D3.
    let (reopened, _) = save(
        &book,
        "errors.xlsx",
        "Data",
        json!([{"row":2,"column":3,"kind":"number","value":"5"}]),
    )
    .unwrap();
    let updated = reopened["updated"].as_array().unwrap();
    assert!(updated.iter().any(|c| c["row"] == 2 && c["value"] == 2.));
    assert!(updated.iter().any(|c| c["row"] == 3 && c["value"] == 7.));
    assert!(updated.iter().any(|c| c["row"] == 4 && c["value"] == 2.));
    assert!(updated.iter().any(|c| c["row"] == 5 && c["value"] == 2.));
}

#[test]
fn text_conditions_lookups_coercion_and_whole_rows_follow_excel() {
    let source = b"city,amount,qty\nCork,10,2\nDublin,20,3\nAthens,30,4";
    let formulas = [
        ("=COUNTIF(A2:A4,\"Cork\")", json!(1.)),
        ("=COUNTIF(A2:A4,\"a*\")", json!(1.)),
        ("=SUMIF(A2:A4,\"<>Cork\",B2:B4)", json!(50.)),
        ("=VLOOKUP(25,B2:C4,2,1)", json!(3.)),
        ("=VLOOKUP(2,B2:C4,2,1)", json!("#N/A")),
        ("=VLOOKUP(\"A*\",A2:B4,2,FALSE)", json!(30.)),
        ("=SUM(INDEX(B2:C4,0,2))", json!(9.)),
        ("=SUM(INDEX(B2:C4,2,0))", json!(23.)),
        ("=SUMPRODUCT((A2:A4=\"Cork\")*B2:B4)", json!(10.)),
        ("=SUM(\"5\",3)", json!(8.)),
        ("=\"5\"+3", json!(8.)),
        ("=\"x\"&TRUE", json!("xTRUE")),
        ("=SUM(2:2)", json!(12.)),
        ("=SUM(2:3)", json!(35.)),
    ];
    let edits: Vec<_> = formulas
        .iter()
        .enumerate()
        .map(|(i, (f, _))| json!({"row":i+10,"column":4,"kind":"formula","value":f}))
        .collect();
    let (v, _) = save(source, "t.csv", "Data", Value::Array(edits)).unwrap();
    let results = v["results"].as_array().unwrap();
    for cell in results {
        let i = cell["row"].as_u64().unwrap() as usize - 10;
        let (f, expected) = &formulas[i];
        assert_eq!(&cell["value"], expected, "{f}: {cell}");
    }
}

#[test]
fn raw_coordinates_cannot_change_hidden_columns_or_merged_cells() {
    let changes = BTreeMap::from([(
        (3, 2),
        Edit {
            row: 3,
            column: 2,
            kind: Some("text".into()),
            value: "changed".into(),
            ..Edit::default()
        },
    )]);
    for (before, after) in [
        (r#"<cols><col min="2" max="4" hidden="1"/></cols>"#, ""),
        (r#"<cols><col min="1" max="2" width="0"/></cols>"#, ""),
        ("", r#"<mergeCells><mergeCell ref="A2:D4"/></mergeCells>"#),
    ] {
        let src = format!(r#"<worksheet xmlns="{NS}">{before}<sheetData/>{after}</worksheet>"#);
        assert!(update_sheet(&src, &changes, &HashMap::new(), &mut styles::Styles::new(None).unwrap()).is_err());
    }
}

#[test]
fn text_lines_vertical_place_and_number_formats_survive_a_save() {
    use crate::workbook::store::Store;
    let open = |bytes: &[u8]| Store::open(Cursor::new(bytes.to_vec()), "a.xlsx", "", &Default::default()).unwrap();
    let (_, first) = save(
        b"id,amount\n1,1234.5\n2,0.125\n3,9",
        "a.csv",
        "a.csv",
        json!([
            {"row":2,"column":2,"style":{"underline":true,"strike":true,"valign":"top","format":"currency","symbol":"€","decimals":1}},
            {"row":3,"column":2,"style":{"format":"percent","decimals":1,"fill":"#ffee55","colour":"#aa0000"}},
            {"row":4,"column":2,"style":{"format":"number","decimals":3}}
        ]),
    )
    .unwrap();
    let store = open(&first);
    let cell = store.details(1, 1);
    assert_eq!(cell.text, "€1,234.5");
    let look = &store.looks()[cell.look];
    assert!(look.underline && look.strike);
    assert_eq!(look.valign, "top");
    assert_eq!(store.details(2, 1).text, "12.5%");
    assert_eq!(store.details(3, 1).text, "9.000");

    // A second save adds to the list of formats, and clearing gives back the normal style.
    let (_, second) = save(
        &first,
        "a.xlsx",
        "Data",
        json!([
            {"row":2,"column":2,"style":{"underline":false,"format":"currency","symbol":"£","decimals":0}},
            {"row":3,"column":2,"style":{"fill":"none","colour":"auto"}},
            {"row":4,"column":2,"style":{"reset":true,"bold":true}}
        ]),
    )
    .unwrap();
    let store = open(&second);
    let cell = store.details(1, 1);
    assert_eq!(cell.text, "£1,235");
    let look = &store.looks()[cell.look];
    assert!(!look.underline && look.strike);
    let cell = store.details(2, 1);
    assert_eq!(cell.text, "12.5%");
    let look = &store.looks()[cell.look];
    assert_eq!((&look.fill, &look.colour), (&None, &None));
    let cell = store.details(3, 1);
    assert_eq!(cell.text, "9");
    assert!(store.looks()[cell.look].bold);
}

#[test]
fn unknown_number_formats_are_refused() {
    for style in [
        json!({"format":"currency","symbol":"\"x"}),
        json!({"format":"number","decimals":11}),
        json!({"format":"0.00"}),
        json!({"valign":"middle"}),
    ] {
        assert!(save(b"a\n1", "a.csv", "a.csv", json!([{"row":2,"column":1,"style":style}])).is_err());
    }
}
