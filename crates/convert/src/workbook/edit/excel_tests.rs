//! Where a formula has to give the same as in Excel, and where it has to say that this isn't certain here.
use super::advanced_tests::{saved_sheets, two_sheets};
use super::*;

/// The cells that the formulas below use.
const CELLS: &str = r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><v>0.1</v></c><c r="C1" t="str"><v>$1,200</v></c><c r="D1" t="str"><v>Item 5</v></c></row><row r="2"><c r="A2"><v>2</v></c><c r="B2"><v>0.2</v></c><c r="C2" t="str"><v>1/2/2024</v></c></row><row r="3"><c r="A3"><v>3</v></c><c r="B3"><v>0.3</v></c><c r="C3" t="str"><v></v></c></row><row r="4"><c r="A4"><v>0</v></c></row></sheetData>"#;

const NUMBERS: &str = r#"<sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData>"#;
/// What a typed formula gives, or nothing when it is refused.
fn typed(file: &[u8], formula: &str) -> Option<String> {
    let edits = json!([{"row":9,"column":9,"kind":"formula","value":format!("={formula}")}]);
    let reply = prepare(file, "a.xlsx", &json!({"sheet":"Data","edits":edits}), None, None).ok()?;
    let value = &reply["results"][0]["value"];
    Some(value.as_str().map_or_else(|| value.to_string(), str::to_owned))
}
#[test]
fn formulas_give_what_excel_gives() {
    let file = two_sheets(CELLS, "<sheetData/>", "", &[]);
    for (formula, wanted) in [
        // Numbers are compared, and joined to a text, with 15 digits.
        ("B1+B2=B3", "TRUE"),
        ("IF(B1+B2>B3,1,2)", "2"),
        ("B1+B2-B3", "0.0"),
        ("LEN(1/3)", "17.0"),
        ("(B1+B2)&\"\"", "0.3"),
        ("1E+20&\"\"", "1E+20"),
        ("123456789012&\"\"", "123456789012"),
        ("0.00001&\"\"", "0.00001"),
        ("-2/3&\"\"", "-0.666666666666667"),
        ("TEXT(1234.5,\"General\")", "1234.5"),
        ("TRUNC(4.35,2)", "4.35"),
        ("TRUNC(-8.9)", "-8.0"),
        ("LOG(8,1)", "#DIV/0!"),
        ("LOG(8,2)", "3.0"),
        // An empty cell asks for zeros, and "=" for cells without anything.
        ("COUNTIF(A1:A5,Z1)", "1.0"),
        ("SUMIF(A1:A4,Z1,B1:B4)", "0.0"),
        ("COUNTIF(C1:C4,\"=\")", "1.0"),
        ("COUNTIF(C1:C4,\"\")", "2.0"),
        // A text that is no number anywhere.
        ("IFERROR(D1+1,\"none\")", "none"),
        ("ISNUMBER(VALUE(\"abc\"))", "FALSE"),
        ("SUMPRODUCT(A1:A3*A1:A3)", "14.0"),
        ("SUMPRODUCT((A:A=2)*1)", "1.0"),
    ] {
        let found = typed(&file, formula);
        let number = |s: &str| s.parse::<f64>().ok();
        let same = match (found.as_deref().and_then(number), number(wanted)) {
            (Some(x), Some(y)) => x == y,
            _ => found.as_deref() == Some(wanted),
        };
        assert!(same, "{formula} gives {found:?}, not {wanted}");
    }
}
#[test]
fn a_text_that_depends_on_the_country_makes_the_whole_formula_uncertain() {
    let file = two_sheets(CELLS, "<sheetData/>", "", &[]);
    for formula in [
        "C1+1",
        "IFERROR(C1*2,0)",
        "ISNUMBER(C2+0)",
        "ISERROR(VALUE(\"2024-01-02\"))",
        "IF(ISERROR(VALUE(C1)),1,2)",
        "SUM(\"1/2/2024\",1)",
        "COUNTIF(A1:A3,\"12:30\")",
        "MATCH(B1+B2,B1:B3,0)",
        "SUMPRODUCT((A:A=\"\")*1)",
        "TEXT(1/3,\"General\")",
    ] {
        assert_eq!(typed(&file, formula), None, "{formula}");
    }
    // Nothing is refused where the text stays a text, or isn't used.
    assert_eq!(typed(&file, "C1&\"!\"").as_deref(), Some("$1,200!"));
    assert_eq!(typed(&file, "IF(A1=1,\"yes\",C1+1)").as_deref(), Some("yes"));
}
#[test]
fn a_formula_with_an_operator_between_ranges_is_written_as_an_array_formula() {
    // The file's own one is no array formula, so Excel shows something else there. It keeps its result.
    let data = CELLS.replace(
        r#"<c r="A4"><v>0</v></c>"#,
        r#"<c r="A4"><v>0</v></c><c r="B4"><f>SUM(A1:A3*A1:A3)</f><v>14</v></c>"#,
    );
    let file = two_sheets(&data, "<sheetData/>", "", &[]);
    let edits = json!([
        {"row":3,"column":1,"kind":"number","value":"4"},
        {"row":6,"column":1,"kind":"formula","value":"=SUM(A1:A3*A1:A3)"},
        {"row":6,"column":2,"kind":"formula","value":"=SUM(A1:A3)"}
    ]);
    let ([data, _], pending) = saved_sheets(&file, json!({"sheet":"Data","edits":edits}));
    assert!(
        data.contains(r#"<f t="array" ref="A6:A6">SUM(A1:A3*A1:A3)</f><v>21</v>"#),
        "{data}"
    );
    assert!(data.contains("<f>SUM(A1:A3)</f><v>7</v>"), "{data}");
    assert!(data.contains("<f>SUM(A1:A3*A1:A3)</f><v>14</v>"), "{data}");
    assert_eq!(pending, 1);
}
#[test]
fn a_part_sum_leaves_out_the_rows_that_a_filter_hides() {
    let sheet = |filter: &str| {
        let rows = r#"<row r="1"><c r="A1" t="str"><v>N</v></c><c r="C1"><f>SUBTOTAL(9,A2:A4)</f><v>5</v></c></row><row r="2"><c r="A2"><v>1</v></c></row><row r="3" hidden="1"><c r="A3"><v>10</v></c></row><row r="4"><c r="A4"><v>4</v></c></row>"#;
        format!("<sheetData>{rows}</sheetData>{filter}")
    };
    let active = r#"<autoFilter ref="A1:A4"><filterColumn colId="0"><filters><filter val="1"/><filter val="4"/></filters></filterColumn></autoFilter>"#;
    let edits = json!([{"row":2,"column":1,"kind":"number","value":"2"},{"row":6,"column":1,"kind":"formula","value":"=SUBTOTAL(9,A2:A4)"}]);
    let saved = |filter: &str| {
        let file = two_sheets(&sheet(filter), "<sheetData/>", "", &[]);
        saved_sheets(&file, json!({"sheet":"Data","edits":edits})).0[0].clone()
    };
    let filtered = saved(active);
    assert_eq!(filtered.matches("<v>6</v>").count(), 2, "{filtered}");
    // A person hid the row. It counts, and the result in the file was another one.
    let hidden = saved("");
    assert!(hidden.contains("<v>16</v>") && hidden.contains("<v>5</v>"), "{hidden}");
}
#[test]
fn a_change_somewhere_else_keeps_the_rounded_results_of_another_program() {
    let data = r#"<sheetData><row r="1"><c r="A1" t="str"><v>a</v></c></row><row r="2"><c r="A2"><v>0.1</v></c><c r="B2"><v>0.2</v></c><c r="C2"><v>0.3</v></c><c r="D2"><f>A2+B2</f><v>0.3</v></c><c r="E2" t="str"><f>IF(INT(D2*10)=INT(C2*10),"OK","CHECK")</f><v>OK</v></c><c r="F2" t="str"><f>"Total: "&amp;D2</f><v>Total: 0.3</v></c></row><row r="3"><c r="A3"><v>1</v></c><c r="D3"><f>A3/3</f><v>0.333333333333333</v></c><c r="E3" t="str"><f>IF(D3*3=1,"OK","CHECK")</f><v>CHECK</v></c></row></sheetData>"#;
    let other = r#"<sheetData><row r="1"><c r="A1" t="str"><v>note</v></c><c r="B1"><f>COUNTIF(Data!E2:E3,"CHECK")</f><v>1</v></c><c r="C1"><f>NOTHERE(Data!A2)</f><v>7.50</v></c></row></sheetData>"#;
    let file = two_sheets(data, other, "", &[]);
    let edits = json!([{"row":1,"column":1,"kind":"text","value":"word"}]);
    let ([first, second], pending) = saved_sheets(&file, json!({"sheet":"Other","edits":edits}));
    assert!(first.contains(data), "{first}");
    assert!(
        second.contains(&other[other.find("<c r=\"B1\"").unwrap()..]),
        "{second}"
    );
    // Nothing that is uncertain here can have changed.
    assert_eq!(pending, 0);
    // The same on the sheet with the formulas, and when a new value gives the old result.
    for edits in [
        json!([{"row":1,"column":1,"kind":"text","value":"b"}]),
        json!([{"row":3,"column":1,"kind":"number","value":"1.0"}]),
    ] {
        let ([first, second], _) = saved_sheets(&file, json!({"sheet":"Data","edits":edits}));
        let same = &data[data.find("<c r=\"D3\"").unwrap()..];
        assert!(first.contains(same) && first.contains("Total: 0.3<"), "{first}");
        assert!(first.contains(r#"<c r="D2"><f>A2+B2</f><v>0.3</v></c>"#), "{first}");
        assert!(second.contains("<v>1</v></c><c r=\"C1\">"), "{second}");
    }
}
#[test]
fn formulas_that_moved_are_checked_as_they_were_in_the_file() {
    let data = r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="C1"><f>SUM(A1:A3)</f><v>6</v></c><c r="D1"><f>A3*2</f><v>99</v></c><c r="E1"><f>SUM(A:A)</f><v>6</v></c><c r="F1"><f>D1+1</f><v>100</v></c></row><row r="2"><c r="A2"><v>2</v></c></row><row r="3"><c r="A3"><v>3</v></c></row></sheetData>"#;
    let other = r#"<sheetData><row r="1"><c r="A1"><f>Data!C1*10</f><v>60</v></c><c r="B1"><f>Data!A3+1</f><v>50</v></c></row></sheetData>"#;
    let file = two_sheets(data, other, "", &[]);
    let moved = |step: Value| {
        saved_sheets(
            &file,
            json!({"sheet":"Data","edits":[],"steps":[step],"editsAfterLayout":true}),
        )
    };
    let ([first, second], pending) = moved(json!({"op":"deleteRow","at":2}));
    // A sum without the row that went away, also of the whole column.
    assert!(first.contains("<f>SUM(A1:A2)</f><v>4</v>"), "{first}");
    assert!(first.contains("<f>SUM(A:A)</f><v>4</v>"), "{first}");
    assert!(second.contains("<f>Data!C1*10</f><v>40</v>"), "{second}");
    // These did not give what the file says before the row went away, so nobody knows what Excel gives now.
    assert!(
        first.contains("<f>A2*2</f><v>99</v>") && first.contains("<v>100</v>"),
        "{first}"
    );
    assert!(second.contains("<f>Data!A2+1</f><v>50</v>"), "{second}");
    assert_eq!(pending, 3);
    let ([first, second], pending) = moved(json!({"op":"insertRow","at":2}));
    assert!(
        first.contains("<f>SUM(A1:A4)</f><v>6</v>") && first.contains("<v>99</v>"),
        "{first}"
    );
    assert!(second.contains("<v>60</v>") && second.contains("<v>50</v>"), "{second}");
    assert_eq!(pending, 3);
}
#[test]
fn a_typed_formula_reads_the_cells_that_one_on_another_sheet_fills() {
    let file = two_sheets(NUMBERS, NUMBERS, "", &[]);
    let params = json!({"sheets":[
        {"sheet":"Data","edits":[{"row":1,"column":3,"kind":"formula","value":"=Other!B2+1"}]},
        {"sheet":"Other","edits":[{"row":1,"column":2,"kind":"formula","value":"=SEQUENCE(3)"}]}
    ]});
    let ([first, second], pending) = saved_sheets(&file, params);
    assert!(first.contains("<f>Other!B2+1</f><v>3</v>"), "{first}");
    assert!(second.contains(r#"<c r="B3"><v>3</v></c>"#), "{second}");
    assert_eq!(pending, 0);
}
#[test]
fn running_sums_beyond_the_limit_are_not_all_tried() {
    let rows = |n: usize| {
        let row =
            |r| format!(r#"<row r="{r}"><c r="A{r}"><v>1</v></c><c r="B{r}"><f>SUM(A$1:A{r})</f><v>{r}</v></c></row>"#);
        format!("<sheetData>{}</sheetData>", (1..=n).map(row).collect::<String>())
    };
    let edits = json!([{"row":1,"column":1,"kind":"number","value":"2"}]);
    let params = json!({"sheet":"Data","edits":edits});
    let file = two_sheets(&rows(1000), "<sheetData/>", "", &[]);
    let ([first, _], pending) = saved_sheets(&file, params.clone());
    assert!(first.contains("<f>SUM(A$1:A1000)</f><v>1001</v>"));
    assert_eq!(pending, 0);
    let file = two_sheets(&rows(6000), "<sheetData/>", "", &[]);
    let ([first, _], pending) = saved_sheets(&file, params);
    // The short ones have the new result, and the others are counted.
    assert!(first.contains("<f>SUM(A$1:A1500)</f><v>1501</v>"));
    assert!(first.contains("<f>SUM(A$1:A6000)</f><v>6000</v>"));
    assert!((3000..4500).contains(&pending), "{pending}");
    // Nothing of this takes any time when the change is somewhere else.
    let edits = json!([{"row":1,"column":5,"kind":"number","value":"2"}]);
    assert_eq!(saved_sheets(&file, json!({"sheet":"Data","edits":edits})).1, 0);
}

/// A row with these cells. One that starts with = is a formula, with its saved result after a bar.
fn row(n: usize, more: &str, cells: &[&str]) -> String {
    let cell = |(i, cell): (usize, &&str)| {
        let at = format!("{}{n}", crate::ooxml::column(i));
        match cell.strip_prefix('=').and_then(|f| f.split_once('|')) {
            _ if cell.is_empty() => String::new(),
            Some((f, v)) => format!(
                r#"<c r="{at}"{}><f>{}</f><v>{v}</v></c>"#,
                if v.parse::<f64>().is_ok() { "" } else { r#" t="str""# },
                x(f)
            ),
            None if cell.parse::<f64>().is_ok() => format!(r#"<c r="{at}"><v>{cell}</v></c>"#),
            None => format!(r#"<c r="{at}" t="str"><v>{cell}</v></c>"#),
        }
    };
    let cells: String = cells.iter().enumerate().map(cell).collect();
    format!(r#"<row r="{n}"{more}>{cells}</row>"#)
}
#[test]
fn a_part_sum_follows_the_rows_that_steps_hide_fold_or_show() {
    let part = "=SUBTOTAL(109,B2:B7)|27";
    let grouped = r#" outlineLevel="1""#;
    let rows: String = [
        row(1, "", &["Item", "Count"]),
        row(2, "", &["a", "2", "", part]),
        row(3, "", &["b", "3", "", "=SUM(B2:B7)|27"]),
        row(
            4,
            "",
            &["c", "4", "", "=SUBTOTAL(9,B2:B7)|27", "=AGGREGATE(9,5,B2:B7)|27"],
        ),
        row(5, grouped, &["d", "5"]),
        row(6, grouped, &["e", "6"]),
        row(7, "", &["f", "7", "", "=NOTHERE(A1)|5"]),
    ]
    .concat();
    let other = format!(
        "<sheetData>{}</sheetData>",
        row(1, "", &["=SUBTOTAL(103,Data!B2:B7)|6", "=D9|0"])
    );
    let file = two_sheets(&format!("<sheetData>{rows}</sheetData>"), &other, "", &[]);
    let saved = |file: &[u8], edits: Value, steps: Value| {
        let params = json!({"sheet":"Data","edits":edits,"steps":steps,"editsAfterLayout":true});
        saved_sheets(file, params)
    };
    let hide = json!([{"op":"hideRow","at":3}]);
    let ([first, second], pending) = saved(&file, json!([]), hide.clone());
    assert!(
        first.contains("<f>SUBTOTAL(109,B2:B7)</f><v>24</v>") && first.contains("<f>SUBTOTAL(9,B2:B7)</f><v>27</v>"),
        "{first}"
    );
    assert!(second.contains("<f>SUBTOTAL(103,Data!B2:B7)</f><v>5</v>"), "{second}");
    // Nobody calculates this one here, so it is counted. The unknown function has nothing to do with the row.
    assert!(first.contains("<f>AGGREGATE(9,5,B2:B7)</f><v>27</v>"), "{first}");
    assert_eq!(pending, 1);
    // With a new value, also in the place that the row gets.
    let new = |row: usize| json!([{"row":row,"column":2,"kind":"number","value":"100"}]);
    let ([first, _], _) = saved(&file, new(2), hide.clone());
    assert!(first.contains("<f>SUBTOTAL(109,B2:B7)</f><v>122</v>"), "{first}");
    let moved = json!([{"op":"insertRow","at":2},{"op":"hideRow","at":4}]);
    let ([first, _], _) = saved(&file, json!([]), moved);
    assert!(first.contains("<f>SUBTOTAL(109,B3:B8)</f><v>24</v>"), "{first}");
    let fold = json!([{"op":"fold","rows":true,"first":5,"last":6,"closed":true}]);
    let ([first, _], _) = saved(&file, json!([]), fold);
    assert!(first.contains("<f>SUBTOTAL(109,B2:B7)</f><v>16</v>"), "{first}");
    // A row that the file hides comes back.
    let shut = rows.replace(r#"<row r="3">"#, r#"<row r="3" hidden="1">"#).replace(
        "<f>SUBTOTAL(109,B2:B7)</f><v>27</v>",
        "<f>SUBTOTAL(109,B2:B7)</f><v>24</v>",
    );
    let file = two_sheets(&format!("<sheetData>{shut}</sheetData>"), "<sheetData/>", "", &[]);
    let ([first, _], _) = saved(&file, json!([]), json!([{"op":"unhideRow"}]));
    assert!(first.contains("<f>SUBTOTAL(109,B2:B7)</f><v>27</v>"), "{first}");
}
#[test]
fn a_part_sum_leaves_out_a_part_that_was_just_typed() {
    let rows = [
        row(1, "", &["1", "=SUBTOTAL(9,A1:A6)|14"]),
        row(2, "", &["2"]),
        row(3, "", &["=SUBTOTAL(9,A1:A2)|3"]),
        row(4, "", &["4"]),
        row(5, "", &["7"]),
    ];
    let file = two_sheets(
        &format!("<sheetData>{}</sheetData>", rows.concat()),
        "<sheetData/>",
        "",
        &[],
    );
    let edits = json!([
        {"row":2,"column":1,"kind":"number","value":"102"},
        {"row":6,"column":1,"kind":"formula","value":"=SUBTOTAL(9,A4:A5)"}
    ]);
    let ([data, _], pending) = saved_sheets(&file, json!({"sheet":"Data","edits":edits}));
    assert!(data.contains("<f>SUBTOTAL(9,A1:A6)</f><v>114</v>"), "{data}");
    assert!(data.contains("<f>SUBTOTAL(9,A4:A5)</f><v>11</v>"), "{data}");
    assert_eq!(pending, 0);
}
#[test]
fn a_criterion_finds_a_text_with_the_same_words_or_is_uncertain() {
    let rows = [
        row(1, "", &["x", "=COUNTIF(A$1:A$3,A1)|2", "TRUE"]),
        row(2, "", &["y", "", "z"]),
        row(3, "", &["x", "", "TRUE"]),
    ];
    let file = two_sheets(
        &format!("<sheetData>{}</sheetData>", rows.concat()),
        "<sheetData/>",
        "",
        &[],
    );
    let saved = |first: &str, third: &str| {
        let edits = json!([
            {"row":1,"column":1,"kind":"text","value":first},
            {"row":3,"column":1,"kind":"text","value":third}
        ]);
        let ([data, _], pending) = saved_sheets(&file, json!({"sheet":"Data","edits":edits}));
        (data.contains("</f><v>2</v>"), data.contains("</f><v>1</v>"), pending)
    };
    assert_eq!(saved("2024-01-05", "2024-01-05"), (true, false, 0));
    assert_eq!(saved("2024-01-05", "2024-01-06"), (false, true, 0));
    // The third of April or the fourth of March, and words that may be a date.
    assert_eq!(saved("3/4/2024", "3/4/2024").2, 1);
    assert_eq!(saved("45658", "1/2").2, 1);
    // A code that can be a day is never the number 7.
    assert_eq!(saved("7", "1/2"), (false, true, 0));
    assert_eq!(typed(&file, "COUNTIF(C1:C3,C1)"), None);
}
#[test]
fn a_sum_with_a_criterion_goes_as_far_as_the_cells_with_the_criterion() {
    let values = |n: usize, more: &[&str]| {
        let own = ["1", ["10", "20", "30", "40", "50"][n - 1]];
        row(n, "", &[&own[..], more].concat())
    };
    let sums = [
        "=SUMIF(A1:A5,\">0\",B1)|150",
        "=AVERAGEIF(A1:A5,\">0\",B1:B2)|30",
        "=SUM(B1)|10",
    ];
    let rows: String = (1..=5).map(|n| values(n, if n == 1 { &sums } else { &[] })).collect();
    let file = two_sheets(&format!("<sheetData>{rows}</sheetData>"), "<sheetData/>", "", &[]);
    let edits = json!([{"row":4,"column":2,"kind":"number","value":"1000"}]);
    let ([data, _], pending) = saved_sheets(&file, json!({"sheet":"Data","edits":edits}));
    assert!(data.contains("<v>1110</v>") && data.contains("<v>222</v>"), "{data}");
    assert_eq!(pending, 0);
}
#[test]
fn what_programs_order_round_or_read_in_their_own_way_is_uncertain() {
    let rows = [
        row(1, "", &["\u{e9}", "1", "03/04/2024"]),
        row(2, "", &["f", "0.1", "04/04/2024"]),
        row(3, "", &["a_b", "0.3"]),
    ];
    let file = two_sheets(
        &format!("<sheetData>{}</sheetData>", rows.concat()),
        "<sheetData/>",
        "",
        &[],
    );
    for formula in [
        "IF(MOD(B1,B2)=0,\"fits\",\"rest\")",
        "MOD(B3,B2)",
        "A1<A2",
        "IF(A2>=A1,1,2)",
        "\"a_b\"<\"ab\"",
        "COUNTIF(A1:A2,\"<f\")",
        "MATCH(\"f\",A1:A3)",
        "LOOKUP(\"f\",A1:A2,B1:B2)",
        "XMATCH(\"g\",A1:A2,-1)",
        "SORT(A1:A2)",
        "MONTH(C1)",
        "DATEVALUE(C1)",
        "YEAR(C1)",
        "COUNTIF(B1:B3,\">=01/02/2024\")",
    ] {
        assert_eq!(typed(&file, formula), None, "{formula}");
    }
    for (formula, wanted) in [
        ("MOD(7,3)", 1.),
        ("MOD(-1,3)", 2.),
        ("MOD(5.5,2)", 1.5),
        ("MOD(B1,0.25)", 0.),
        ("IF(A1=\"\u{c9}\",1,2)", 1.),
        ("MATCH(A1,A1:A3,0)", 1.),
        ("XMATCH(A2,A1:A3)", 2.),
        ("IF(\"a1\"<\"ab\",1,2)", 1.),
        ("IF(\"item 9\">\"Item 10\",1,2)", 1.),
        ("MONTH(C2)", 4.),
        ("MONTH(\"2024-03-04\")", 3.),
        ("MONTH(\"12/24/2024\")", 12.),
        // The decimals of a number of digits don't count, and no number has more than some.
        ("ROUND(2.345,1.5)", 2.3),
        ("ROUND(25.5,-1.5)", 30.),
        ("ROUND(2.345,16)", 2.345),
        ("ROUND(2.345,-16)", 0.),
        ("ROUND(1.23456E-17,18)", 1.2E-17),
        ("ROUNDUP(2.341,2.9)", 2.35),
        ("ROUNDDOWN(2.345,400)", 2.345),
        ("ROUNDDOWN(2.345,-400)", 0.),
        ("TRUNC(2.345,1.9)", 2.3),
        ("TRUNC(12345,-400)", 0.),
        ("TRUNC(1E+20,-16)", 1E+20),
    ] {
        let found = typed(&file, formula).and_then(|v| v.parse::<f64>().ok());
        assert_eq!(found, Some(wanted), "{formula}");
    }
}
#[test]
fn a_large_workbook_with_formulas_of_ordinary_length_keeps_all_results() {
    let long = format!("A1{}", "+0".repeat(100));
    let rows: String = (1..=45_000)
        .map(|n| match n {
            1 => row(1, "", &["1", &format!("={long}|1"), "=SUM(B1:B45000)|45000"]),
            _ => row(n, "", &["1", &format!("={}|1", long.replace("A1", &format!("A{n}")))]),
        })
        .collect();
    let file = two_sheets(&format!("<sheetData>{rows}</sheetData>"), "<sheetData/>", "", &[]);
    let edits = json!([{"row":7,"column":1,"kind":"number","value":"5"}]);
    let ([data, _], pending) = saved_sheets(&file, json!({"sheet":"Data","edits":edits}));
    assert!(data.contains("<v>45004</v>"));
    assert_eq!(pending, 0);
}
#[test]
fn many_sums_with_a_criterion_from_a_cell_are_all_brought_up_to_date() {
    let rows: String = (1..=20_000)
        .map(|n| match n {
            1..=150 => row(
                n,
                "",
                &["1", "1", "1", &format!("=SUMIF(A$1:A$20000,C{n},B$1:B$20000)|20000")],
            ),
            _ => row(n, "", &["1", "1"]),
        })
        .collect();
    let file = two_sheets(&format!("<sheetData>{rows}</sheetData>"), "<sheetData/>", "", &[]);
    let edits = json!([{"row":9,"column":2,"kind":"number","value":"3"}]);
    let ([data, _], pending) = saved_sheets(&file, json!({"sheet":"Data","edits":edits}));
    assert_eq!((data.matches("<v>20002</v>").count(), pending), (150, 0));
}
