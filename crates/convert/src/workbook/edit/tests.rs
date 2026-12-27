use super::*;
pub(super) fn save(input: &[u8], name: &str, sheet: &str, edits: Value) -> Result<(Value, Vec<u8>)> {
    let out = tempfile::tempdir()?;
    let path = out.path().join("copy.xlsx");
    let v = prepare(input, name, &json!({"sheet":sheet,"edits":edits}), Some(&path))?;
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
        "=1/0",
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
        "=INDEX(A2:B4,0,1)",
        "=VLOOKUP(1,A2:C4,3,1)",
        "=LARGE(A2:A4,0)",
        "=AVERAGEIF(A2:A4,\">9\")",
        "=SUMIF(A2:A4,1,C2:C3)",
        "=COUNTIF(A1:A4,\"a\")",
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
