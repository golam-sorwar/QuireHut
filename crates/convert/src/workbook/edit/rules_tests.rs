use super::advanced_tests::{parts_of, steps};
use super::*;
use crate::{ooxml::REL, workbook::store::Store};

fn sheet(text: &str) -> Vec<u8> {
    from_text(text.as_bytes(), "csv", &Default::default()).unwrap()
}
fn store(bytes: &[u8]) -> Store {
    Store::open(Cursor::new(bytes.to_vec()), "a.xlsx", "Data", &Default::default()).unwrap()
}
fn on(op: &str, [a, b, c, d]: [usize; 4], more: Value) -> Value {
    let mut step = json!({"op":op,"firstRow":a,"firstColumn":b,"lastRow":c,"lastColumn":d});
    for (k, v) in more.as_object().unwrap() {
        step[k] = v.clone();
    }
    step
}
#[test]
fn every_colour_rule_shows_the_cells_that_excel_would_colour() {
    let source = sheet("Name,Score\nAnn,10\nBen,20\nAnn,30\nCara,40\n");
    let filled = |more: Value| -> Vec<(usize, String)> {
        let area = [2, if more["kind"] == "duplicate" { 1 } else { 2 }, 5, 2];
        let made = steps(&source, "Data", json!([on("colourRule", area, more)])).unwrap();
        let tones = store(&made).tones();
        tones.into_iter().filter_map(|(p, t)| Some((p.0, t.fill?))).collect()
    };
    let red = "#f8696b";
    let rows = |more: Value| -> Vec<usize> {
        let mut more = more;
        more["fill"] = json!(red);
        let found = filled(more);
        assert!(found.iter().all(|f| f.1 == red));
        found.into_iter().map(|f| f.0).collect()
    };
    assert_eq!(rows(json!({"kind":"greater","value":"20"})), [3, 4]);
    assert_eq!(rows(json!({"kind":"less","value":"20"})), [1]);
    assert_eq!(rows(json!({"kind":"equal","value":"20"})), [2]);
    assert_eq!(rows(json!({"kind":"between","value":"20","other":"30"})), [2, 3]);
    assert_eq!(rows(json!({"kind":"top","value":"1"})), [4]);
    assert_eq!(rows(json!({"kind":"bottom","value":"2"})), [1, 2]);
    assert_eq!(rows(json!({"kind":"above"})), [3, 4]);
    assert_eq!(rows(json!({"kind":"below"})), [1, 2]);
    assert_eq!(rows(json!({"kind":"duplicate"})), [1, 3]);
    let graded = filled(json!({"kind":"scale","colours":["#ffffff","#000000"]}));
    assert_eq!(graded[0], (1, "#ffffff".into()));
    assert_eq!(graded[3], (4, "#000000".into()));
    let bars = on("colourRule", [2, 2, 5, 2], json!({"kind":"bars","fill":"#5b9bd5"}));
    let tones = store(&steps(&source, "Data", json!([bars])).unwrap()).tones();
    assert_eq!(tones[&(4, 1)].bar, Some((1., "#5b9bd5".into(), false)));
    assert_eq!(tones[&(1, 1)].bar.as_ref().unwrap().0, 0.25);
    for more in [
        json!({"kind":"top","value":"0","fill":red}),
        json!({"kind":"scale","colours":["#ffffff"]}),
        json!({"kind":"bars","fill":"red"}),
        json!({"kind":"between","value":"1","other":"x","fill":red}),
        json!({"kind":"icons","fill":red}),
    ] {
        assert!(steps(&source, "Data", json!([on("colourRule", [2, 2, 5, 2], more)])).is_err());
    }
}
#[test]
fn rows_take_turns_and_every_other_rule_stays_above_the_stripes() {
    let source = sheet("Score\n10\n20\n30\n40\n50\n");
    let top = on(
        "colourRule",
        [2, 1, 6, 1],
        json!({"kind":"top","value":"1","fill":"#ff0000"}),
    );
    let low = on(
        "colourRule",
        [2, 1, 6, 1],
        json!({"kind":"bottom","value":"1","fill":"#00ff00"}),
    );
    let stripes = |first: usize| {
        on(
            "colourRule",
            [first, 1, 6, 1],
            json!({"kind":"stripes","fill":"#e8eef7"}),
        )
    };
    let filled = |bytes: &[u8]| -> Vec<(usize, String)> {
        let tones = store(bytes).tones();
        tones
            .into_iter()
            .filter_map(|(p, t)| Some((p.0 + 1, t.fill?)))
            .collect()
    };
    let own = |rows: &[usize]| -> Vec<(usize, String)> { rows.iter().map(|r| (*r, "#e8eef7".into())).collect() };
    let made_with_stripes = steps(&source, "Data", json!([stripes(2)])).unwrap();
    assert_eq!(filled(&made_with_stripes), own(&[3, 5]));
    assert_eq!(
        filled(&steps(&source, "Data", json!([stripes(1)])).unwrap()),
        own(&[2, 4, 6])
    );
    let made = steps(&source, "Data", json!([low, stripes(1), top])).unwrap();
    let mut wanted = own(&[4]);
    wanted.insert(0, (2, "#00ff00".into()));
    wanted.push((6, "#ff0000".into()));
    assert_eq!(filled(&made), wanted);
    // What other programs write for the same thing.
    for (formula, rows) in [
        ("ISEVEN(ROW())", &[2, 4, 6][..]),
        ("isodd( row() )", &[3, 5]),
        ("MOD(ROW(),3)=0", &[3, 6]),
        ("MOD(COLUMN(),2)=1", &[2, 3, 4, 5, 6]),
        ("MOD(ROW(),0)=0", &[]),
        ("MOD(ROW()+A1,2)=0", &[]),
    ] {
        let made = by_hand(&made_with_stripes, ("MOD(ROW(),2)=1", formula), "");
        assert!(parts_of(&made)["xl/worksheets/sheet1.xml"].contains(formula));
        assert_eq!(filled(&made), own(rows), "{formula}");
    }
}
#[test]
fn the_newest_colour_rule_comes_first() {
    let source = sheet("Score\n10\n20\n");
    let bars = on(
        "colourRule",
        [2, 1, 3, 1],
        json!({"kind":"scale","colours":["#ffffff","#000000"]}),
    );
    let made = steps(&source, "Data", json!([bars])).unwrap();
    let top = |n: &str| on("colourRule", [2, 1, 3, 1], json!({"kind":"top","value":"1","fill":n}));
    let made = steps(&made, "Data", json!([top("#ff0000")])).unwrap();
    let fill = |bytes: &[u8]| store(bytes).tones()[&(2, 0)].fill.clone().unwrap();
    assert_eq!(fill(&made), "#ff0000");
    let made = steps(&made, "Data", json!([top("#00ff00")])).unwrap();
    assert_eq!(fill(&made), "#00ff00");
    let xml = &parts_of(&made)["xl/worksheets/sheet1.xml"];
    for n in 1..=3 {
        assert_eq!(xml.matches(&format!(r#"priority="{n}""#)).count(), 1);
    }
}
#[test]
fn a_part_of_a_rule_can_be_cleared_and_the_rest_stays() {
    let source = sheet("Score\n10\n20\n30\n40\n50\n");
    let rule = on("colourRule", [2, 1, 6, 1], json!({"kind":"bars","fill":"#5b9bd5"}));
    let check = json!({"kind":"whole","how":"between","from":"1","to":"9"});
    let made = steps(&source, "Data", json!([rule, on("dataCheck", [2, 1, 6, 1], check)])).unwrap();
    let left = steps(&made, "Data", json!([on("clearRules", [3, 1, 4, 1], json!({}))])).unwrap();
    let left = store(&left);
    assert_eq!(left.tones().into_keys().map(|p| p.0).collect::<Vec<_>>(), [1, 4, 5]);
    assert!(left.check_typed(2, 0, "number", "50").is_ok());
    assert!(left.check_typed(4, 0, "number", "50").is_err());
    let none = steps(&made, "Data", json!([on("clearRules", [1, 1, 9, 9], json!({}))])).unwrap();
    let xml = &parts_of(&none)["xl/worksheets/sheet1.xml"];
    assert!(!xml.contains("conditionalFormatting") && !xml.contains("dataValidation"));
    // This one counts from its first cell, so a part of it can't go without a change of its meaning.
    let words = on(
        "colourRule",
        [2, 1, 6, 1],
        json!({"kind":"contains","value":"a","fill":"#5b9bd5"}),
    );
    let made = steps(&source, "Data", json!([words])).unwrap();
    let clear = |area| steps(&made, "Data", json!([on("clearRules", area, json!({}))]));
    assert!(clear([2, 1, 3, 1]).is_err());
    assert!(clear([5, 1, 6, 1]).is_ok());
}
#[test]
fn a_check_refuses_what_does_not_fit_and_says_why() {
    let source = sheet("Item,Number,Day,Kind\nA,1,2025-01-01,x\nB,2,2025-01-02,y\n");
    let area = |c: usize| [2, c, 9, c];
    let made = steps(
        &source,
        "Data",
        json!([
            on(
                "dataCheck",
                area(1),
                json!({"kind":"textLength","how":"lessThanOrEqual","from":"3"})
            ),
            on(
                "dataCheck",
                area(2),
                json!({"kind":"whole","how":"between","from":"1","to":"10",
                "title":"Number","message":"Use 1 to 10 & nothing else."})
            ),
            on(
                "dataCheck",
                area(3),
                json!({"kind":"date","how":"greaterThan","from":"2025-01-01"})
            ),
            on("dataCheck", area(4), json!({"kind":"list","from":"$A$2:$A$3"})),
        ]),
    )
    .unwrap();
    let s = store(&made);
    let ok = |c: usize, kind: &str, v: &str| s.check_typed(1, c, kind, v);
    assert!(ok(0, "text", "abc").is_ok());
    assert!(ok(0, "text", "abcd").unwrap_err().to_string().contains("of at most 3"));
    assert!(ok(1, "number", "10").is_ok() && ok(1, "clear", "").is_ok());
    for bad in ["11", "1.5"] {
        let said = ok(1, "number", bad).unwrap_err().to_string();
        assert!(said.contains("Number: Use 1 to 10 & nothing else."), "{said}");
    }
    assert!(ok(1, "text", "five").is_err());
    assert!(ok(2, "date", "2025-02-01").is_ok());
    let said = ok(2, "date", "2024-02-01").unwrap_err().to_string();
    assert!(said.contains("2025-01-01"), "{said}");
    assert!(ok(3, "text", "B").is_ok() && ok(3, "text", "C").is_err());
    let shown = |v: &str| json!({"text":v,"kind":"text","value":v});
    assert_eq!(s.check_shown(1, 3, &[])["choices"], json!([shown("A"), shown("B")]));
    assert!(s.check_shown(20, 3, &[]).is_null());
    // A new check takes the place of the old one in its cells only.
    let next = on(
        "dataCheck",
        [2, 2, 3, 2],
        json!({"kind":"decimal","how":"greaterThan","from":"0"}),
    );
    let s = store(&steps(&made, "Data", json!([next])).unwrap());
    assert!(s.check_typed(1, 1, "number", "11.5").is_ok());
    assert!(s.check_typed(3, 1, "number", "11.5").is_err());
    for wrong in [
        json!({"kind":"whole","how":"between","from":"5","to":"1"}),
        json!({"kind":"whole","how":"equal","from":"1.5"}),
        json!({"kind":"custom","from":"A1>1"}),
        json!({"kind":"list","from":"Other!A1"}),
        json!({"kind":"decimal","how":"equal","from":"1","message":"m".repeat(226)}),
    ] {
        assert!(steps(&source, "Data", json!([on("dataCheck", area(2), wrong)])).is_err());
    }
}
#[test]
fn the_page_is_read_as_it_was_set_and_follows_the_rows() {
    let source = sheet("Item,Number\nA,1\nB,2\nC,3\nD,4\n");
    let page = json!({"paper":"a4","landscape":true,"scale":100,"fit":[1,0],"margins":[20.0,15.0,20.0,15.0],
        "grid":true,"headings":false,"centre":[true,false],"across":false,"first":3,
        "header":["","Page {page} of {pages}","R&D"],"footer":["2024","",""],"own":[true,false],"firstHeader":["","Cover",""],"firstFooter":["","",""],
        "evenHeader":["","",""],"evenFooter":["","",""],"notes":"end","breaks":[3],"columnBreaks":[],
        "area":[1,1,5,2],"titleRows":[1,1],"titleColumns":null});
    let made = steps(&source, "Data", json!([{"op":"pageSetup","page":page}])).unwrap();
    let mut read = store(&made).aside_summary(&[])["page"].clone();
    // A digit at the start would be read as the size of the letters.
    assert_eq!(read["footer"][0], " 2024");
    read["footer"][0] = json!("2024");
    assert_eq!(read, page);
    let parts = parts_of(&made);
    let xml = &parts["xl/worksheets/sheet1.xml"];
    assert!(xml.contains(r#"<headerFooter differentFirst="1"><oddHeader>"#) && xml.contains(r#"cellComments="atEnd""#));
    assert!(
        xml.contains("</oddFooter><firstHeader>&amp;CCover</firstHeader></headerFooter>"),
        "{xml}"
    );
    let index = &parts["xl/workbook.xml"];
    assert!(index.contains(r#"<definedName name="_xlnm.Print_Titles" localSheetId="0">'Data'!$1:$1</definedName>"#));
    // Rows of one batch are counted as they were before it.
    let moved = steps(
        &made,
        "Data",
        json!([{"op":"insertRow","at":1},{"op":"insertRow","at":3}]),
    )
    .unwrap();
    let read = store(&moved).aside_summary(&[])["page"].clone();
    assert_eq!(read["breaks"], json!([5]));
    assert_eq!(
        (&read["area"], &read["titleRows"]),
        (&json!([2, 1, 7, 2]), &json!([2, 2]))
    );
    // Everything can be taken back, and nothing is left behind.
    let plain = json!({"scale":100,"margins":[19.1,17.8,19.1,17.8],"header":["","",""],"footer":["","",""]});
    let bare = steps(&made, "Data", json!([{"op":"pageSetup","page":plain}])).unwrap();
    let parts = parts_of(&bare);
    assert!(!parts["xl/workbook.xml"].contains("definedName"));
    let xml = &parts["xl/worksheets/sheet1.xml"];
    assert!(!xml.contains("headerFooter>&") && !xml.contains("rowBreaks") && !xml.contains("gridLines"));
    for (key, value) in [
        ("scale", json!(5)),
        ("paper", json!("wall")),
        ("notes", json!("somewhere")),
        ("fit", json!([0, 0])),
        ("titleRows", json!([3, 1])),
        ("margins", json!([-1, 0, 0, 0])),
        ("header", json!(["", "m".repeat(260), ""])),
    ] {
        let mut wrong = page.clone();
        wrong[key] = value;
        let said = steps(&source, "Data", json!([{"op":"pageSetup","page":wrong}]));
        assert!(said.is_err(), "{key}");
    }
}
#[test]
fn a_header_with_a_font_or_picture_stays_when_the_page_changes() {
    let source = sheet("Item\nA\n");
    let parts = parts_of(&source).into_iter().map(|(name, text)| {
        let text = text.replace(
            "</worksheet>",
            r#"<headerFooter differentFirst="1"><oddHeader>&amp;C&amp;"Arial,Bold"Plan</oddHeader><firstFooter>x</firstFooter></headerFooter></worksheet>"#,
        );
        (name, text.into_bytes())
    });
    let source = package(&parts.collect::<Vec<_>>()).unwrap();
    let mut page = store(&source).aside_summary(&[])["page"].clone();
    assert!(page["header"].is_null());
    page["landscape"] = json!(true);
    page["footer"] = json!(["", "{page}", ""]);
    let made = steps(&source, "Data", json!([{"op":"pageSetup","page":page}])).unwrap();
    let xml = &parts_of(&made)["xl/worksheets/sheet1.xml"];
    assert!(xml.contains(r#"<oddHeader>&amp;C&amp;"Arial,Bold"Plan</oddHeader><oddFooter>&amp;C&amp;P</oddFooter><firstFooter>x</firstFooter>"#), "{xml}");
    // The first page can be like the others again. Its text waits in the file, as in Excel.
    assert_eq!(
        (&page["own"], &page["firstFooter"]),
        (&json!([true, false]), &json!(["", "x", ""]))
    );
    page["own"] = json!([false, true]);
    page["evenFooter"] = json!(["{page}", "", ""]);
    let made = steps(&source, "Data", json!([{"op":"pageSetup","page":page}])).unwrap();
    let xml = &parts_of(&made)["xl/worksheets/sheet1.xml"];
    assert!(
        xml.contains(r#"<headerFooter differentOddEven="1"><oddHeader>"#),
        "{xml}"
    );
    assert!(
        xml.contains("<evenFooter>&amp;L&amp;P</evenFooter><firstFooter>x</firstFooter>"),
        "{xml}"
    );
}
#[test]
fn a_protected_sheet_takes_only_what_was_left_open() {
    let source = sheet("Item,Number\nA,1\nB,2\n");
    let run = |bytes: &[u8], edits: Value, steps: Value| {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("a.xlsx"), dir.path().join("b.xlsx"));
        std::fs::write(&from, bytes).unwrap();
        let p = json!({"sheet":"Data","edits":edits,"steps":steps,"editsAfterLayout":true});
        super::run(&from, "a.xlsx", &p, Some(&to)).map(|_| std::fs::read(&to).unwrap())
    };
    let open = json!([{"row":2,"column":2,"style":{"locked":false}}]);
    let made = run(&source, open, json!([{"op":"protect","on":true}])).unwrap();
    let s = store(&made);
    assert!(s.protected() && s.unlocked(1, 1) && !s.unlocked(2, 1));
    let typed = |row: usize| json!([{"row":row,"column":2,"kind":"number","value":"7"}]);
    assert_eq!(store(&run(&made, typed(2), json!([])).unwrap()).raw(1, 1), "7");
    let said = run(&made, typed(3), json!([])).unwrap_err().to_string();
    assert!(said.contains("protected"), "{said}");
    assert!(run(&made, json!([{"row":2,"column":2,"style":{"bold":true}}]), json!([])).is_err());
    let back = run(&made, typed(3), json!([{"op":"protect","on":false}])).unwrap();
    assert!(!store(&back).protected());
    assert_eq!(store(&back).raw(2, 1), "7");
    let closed = parts_of(&made).into_iter().map(|(name, text)| {
        let text = text.replace("<sheetProtection ", concat!("<sheetProtection pass", "word=\"CC1A\" "));
        (name, text.into_bytes())
    });
    let closed = package(&closed.collect::<Vec<_>>()).unwrap();
    assert_eq!(store(&closed).aside_summary(&[])["password"], true);
    let said = run(&closed, json!([]), json!([{"op":"protect","on":false}])).unwrap_err();
    assert!(said.to_string().contains("password"));
}
#[test]
fn a_name_stands_for_cells_and_stays_while_a_formula_uses_it() {
    let source = sheet("Item,Number\nA,1\nB,2\n");
    let made = steps(&source, "Data", json!([{"op":"name","name":"Sales","area":[2,2,3,2]}])).unwrap();
    let s = store(&made);
    assert_eq!(s.aside_summary(&[])["names"], json!([["Sales", "'Data'!$B$2:$B$3"]]));
    let dir = tempfile::tempdir().unwrap();
    let (from, to) = (dir.path().join("a.xlsx"), dir.path().join("b.xlsx"));
    std::fs::write(&from, &made).unwrap();
    let p = json!({"sheet":"Data","edits":[{"row":4,"column":2,"kind":"formula","value":"=SUM(Sales)"}]});
    super::run(&from, "a.xlsx", &p, Some(&to)).unwrap();
    let used = std::fs::read(&to).unwrap();
    assert_eq!(store(&used).raw(3, 1), "3");
    let gone = json!([{"op":"name","name":"sales"}]);
    assert!(steps(&used, "Data", gone.clone())
        .unwrap_err()
        .to_string()
        .contains("still uses this name"));
    let gone = steps(&made, "Data", gone).unwrap();
    assert!(!parts_of(&gone)["xl/workbook.xml"].contains("definedName"));
    for wrong in ["A1", "R1C1", "r", "C", "2nd", "two words", "TRUE", "a-b", "", "AB12"] {
        assert!(name_checked(wrong).is_err(), "{wrong}");
    }
    for fine in ["Sales", "_x", "Tax.2024", "Größe", "Quarter1", "Rate"] {
        assert!(name_checked(fine).is_ok(), "{fine}");
    }
}
/// The workbook with a part of its sheet and of its list of names changed by hand.
fn by_hand(source: &[u8], (from, to): (&str, &str), names: &str) -> Vec<u8> {
    let parts = parts_of(source).into_iter().map(|(name, text)| {
        let text = match name.as_str() {
            "xl/worksheets/sheet1.xml" => {
                assert!(text.contains(from), "{text}");
                text.replacen(from, to, 1)
            }
            "xl/workbook.xml" if !names.is_empty() => {
                text.replace("</sheets>", &format!("</sheets><definedNames>{names}</definedNames>"))
            }
            _ => text,
        };
        (name, text.into_bytes())
    });
    package(&parts.collect::<Vec<_>>()).unwrap()
}
fn page_of(bytes: &[u8]) -> Value {
    store(bytes).aside_summary(&[])["page"].clone()
}
#[test]
fn a_page_keeps_what_the_person_did_not_change() {
    let source = sheet("Item,Number\nA,1\nB,2\n");
    let end = "</worksheet>";
    let breaks: String = (1..=1200).map(|n| format!(r#"<brk id="{n}" man="1"/>"#)).collect();
    let print = |name: &str, target: &str| {
        format!(r#"<definedName name="_xlnm.Print_{name}" localSheetId="0">{target}</definedName>"#)
    };
    let kept = [
        r#"<pageMargins left="0.7012" right="0.123456" top="0.75" bottom="0.333333" header="0.3" footer="0.3"/>"#,
        r#"<pageSetup paperSize="43" scale="5" fitToWidth="0" fitToHeight="0" firstPageNumber="0" useFirstPageNumber="1"/>"#,
        "<headerFooter><oddHeader>&amp;LOne\nTwo&amp;R2024</oddHeader></headerFooter>",
        &format!(r#"<rowBreaks count="1200" manualBreakCount="1200">{breaks}</rowBreaks>"#),
        r#"<colBreaks count="1" manualBreakCount="1"><brk id="2" max="7" man="1"/></colBreaks>"#,
    ];
    let areas = [
        "Data!$A$1:$B$2,Data!$A$3:$B$3",
        "Data!$A:$B",
        "Data!$A$1",
        "OFFSET(Data!$A$1,0,0,2,2)",
        "'a,b'!$A$1:$B$2",
    ];
    for area in areas {
        let names = print("Area", area) + &print("Titles", "Data!$A:$A,Data!$1:$1");
        let bytes = by_hand(&source, (end, &format!("{}{end}", kept.concat())), &names);
        let fit = by_hand(&bytes, ("<worksheet ", "<worksheet "), "");
        assert_eq!(page_of(&fit)["titleColumns"], json!([1, 1]));
        let mut page = page_of(&fit);
        page["grid"] = json!(true);
        let made = steps(&fit, "Data", json!([{"op":"pageSetup","page":page}])).unwrap();
        let parts = parts_of(&made);
        for part in &kept {
            assert!(parts["xl/worksheets/sheet1.xml"].contains(part), "{part}");
        }
        assert!(
            parts["xl/workbook.xml"].contains(&names),
            "{}",
            parts["xl/workbook.xml"]
        );
        assert!(page_of(&made)["grid"] == true);
        // Only what is changed is written, and a new area takes the place of the old one.
        page["margins"][0] = json!(30.);
        page["header"][2] = json!("End");
        page["area"] = json!([1, 1, 2, 1]);
        let made = parts_of(&steps(&fit, "Data", json!([{"op":"pageSetup","page":page}])).unwrap());
        let xml = &made["xl/worksheets/sheet1.xml"];
        for side in [
            r#"left="0.7012""#,
            r#"right="0.123456""#,
            r#"top="1.181""#,
            r#"bottom="0.333333""#,
        ] {
            assert!(xml.contains(side), "{side}");
        }
        assert!(xml.contains("<oddHeader>&amp;LOne\nTwo&amp;REnd</oddHeader>"), "{xml}");
        assert!(made["xl/workbook.xml"].contains("'Data'!$A$1:$A$2</definedName>"));
        page["breaks"] = json!([1]);
        let said = steps(&fit, "Data", json!([{"op":"pageSetup","page":page}])).unwrap_err();
        assert!(said.to_string().contains("page breaks"), "{said}");
    }
}
#[test]
fn a_print_area_that_cannot_be_shown_is_told_of() {
    let source = sheet("Item,Number\nA,1\nB,2\n");
    let with = |name: &str, target: &str| {
        let item = format!(r#"<definedName name="_xlnm.Print_{name}" localSheetId="0">{target}</definedName>"#);
        let made = by_hand(&source, ("<worksheet ", "<worksheet "), &item);
        (page_of(&made), made)
    };
    let one = with("Area", "Data!$B$2").0;
    assert_eq!((&one["area"], one.get("areaOther")), (&json!([2, 2, 2, 2]), None));
    for other in ["Data!$A$1:$A$2,Data!$B$1:$B$2", "Data!$A:$B", "#REF!"] {
        let page = with("Area", other).0;
        assert!(page["area"].is_null() && page["areaOther"] == true, "{other}");
    }
    let (mut page, made) = with("Titles", "Data!$1:$1,Data!$3:$3");
    assert!(page["titleRows"].is_null() && page["titlesOther"] == true);
    page["titleRows"] = json!([1, 1]);
    let said = steps(&made, "Data", json!([{"op":"pageSetup","page":page}])).unwrap_err();
    assert!(said.to_string().contains("repeated rows"), "{said}");
}
#[test]
fn very_many_rules_do_not_hide_the_page_and_the_protection() {
    let source = sheet("Item,Number\nA,1\nB,2\n");
    let rule = r#"<conditionalFormatting sqref="A1"><cfRule type="expression" priority="1"><formula>A1="xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"</formula></cfRule></conditionalFormatting>"#;
    let more = format!(
        r#"</sheetData><sheetProtection sheet="1"/>{}<pageSetup orientation="landscape"/>"#,
        rule.repeat(14_000)
    );
    let made = by_hand(&source, ("</sheetData>", &more), "");
    let said = store(&made).aside_summary(&[]);
    assert_eq!(
        (&said["protected"], &said["page"]["landscape"]),
        (&json!(true), &json!(true))
    );
}
#[test]
fn the_cells_that_a_check_names_move_with_the_rows() {
    let source = sheet("Item,Kind,Words\nA,x,\nB,y,\nC,z,\n");
    let list = on("dataCheck", [2, 2, 4, 2], json!({"kind":"list","from":"$A$2:$A$4"}));
    let words = on("dataCheck", [2, 3, 4, 3], json!({"kind":"words","from":"A2\nDon't"}));
    let made = steps(&source, "Data", json!([list, words])).unwrap();
    let after = |steps_: Value| store(&steps(&made, "Data", steps_).unwrap());
    let s = after(json!([{"op":"insertRow","at":1}]));
    assert_eq!(s.check_shown(2, 1, &[])["from"], "$A$3:$A$5");
    assert_eq!(s.check_shown(2, 2, &[])["from"], "\"A2,Don't\"");
    assert!(s.check_typed(2, 1, "text", "A").is_ok() && s.check_typed(2, 1, "text", "Item").is_err());
    let s = after(json!([{"op":"insertColumn","at":1}]));
    assert_eq!(s.check_shown(1, 2, &[])["from"], "$B$2:$B$4");
    let s = after(json!([{"op":"deleteRow","at":3}]));
    assert_eq!(s.check_shown(1, 1, &[])["from"], "$A$2:$A$3");
    let said = steps(&made, "Data", json!([{"op":"deleteColumn","at":1}])).unwrap_err();
    assert!(said.to_string().contains("check for typed values"), "{said}");
}
#[test]
fn rules_of_newer_versions_go_with_the_others() {
    let source = sheet("Score,Kind\n10,a\n20,b\n30,c\n");
    let bars = on("colourRule", [2, 1, 4, 1], json!({"kind":"bars","fill":"#5b9bd5"}));
    let made = steps(&source, "Data", json!([bars])).unwrap();
    let ext = |rules: &str, checks: &str| {
        format!(
            r#"<extLst><ext xmlns:x14="u:14" uri="{{78C0D931}}"><x14:conditionalFormattings>{rules}</x14:conditionalFormattings></ext><ext xmlns:x14="u:14" uri="{{CCE6A557}}"><x14:dataValidations xmlns:xm="u:m" count="2">{checks}</x14:dataValidations></ext></extLst></worksheet>"#
        )
    };
    let rule = r#"<x14:conditionalFormatting xmlns:xm="u:m"><x14:cfRule type="dataBar" priority="2" id="{A}"/><xm:sqref>A2:A4</xm:sqref></x14:conditionalFormatting>"#;
    let check = |cells: &str| {
        format!(
            r#"<x14:dataValidation type="list"><x14:formula1><xm:f>Lists!$A$1:$A$3</xm:f></x14:formula1><xm:sqref>{cells}</xm:sqref></x14:dataValidation>"#
        )
    };
    let all = ext(rule, &(check("B2:B4") + &check("C2:C4")));
    let made = by_hand(&made, ("</worksheet>", &all), "");
    // They are not shown, and not as a rule without cells either.
    let said = store(&made).aside_summary(&[]);
    assert_eq!((&said["checks"], &said["newerChecks"]), (&json!([]), &json!(true)));
    let run =
        |step: Value| steps(&made, "Data", json!([step])).map(|b| parts_of(&b)["xl/worksheets/sheet1.xml"].clone());
    let xml = run(on("clearRules", [1, 1, 9, 1], json!({}))).unwrap();
    assert!(
        !xml.contains("cfRule") && !xml.contains("conditionalFormatting"),
        "{xml}"
    );
    assert!(xml.contains(&check("B2:B4")) && xml.contains(&check("C2:C4")));
    let xml = run(on("clearRules", [3, 1, 3, 2], json!({}))).unwrap();
    assert!(
        xml.contains("<xm:sqref>A2 A4</xm:sqref>") && xml.contains("<xm:sqref>B2 B4</xm:sqref>"),
        "{xml}"
    );
    let xml = run(on("dataCheck", [2, 2, 4, 2], json!({"kind":"words","from":"a\nb"}))).unwrap();
    assert!(
        !xml.contains("B2:B4</xm:sqref>") && xml.contains(r#"xmlns:xm="u:m" count="1">"#),
        "{xml}"
    );
    let xml = run(on("clearRules", [1, 1, 9, 9], json!({}))).unwrap();
    assert!(!xml.contains("extLst"), "{xml}");
    let said = run(on("choiceList", [2, 2, 4, 2], json!({"values":["a"]}))).unwrap_err();
    assert!(said.to_string().contains("already has"), "{said}");
    // A new rule comes before all others.
    let xml = run(on(
        "colourRule",
        [2, 1, 4, 1],
        json!({"kind":"top","value":"1","fill":"#ff0000"}),
    ))
    .unwrap();
    assert!(xml.contains(r#"type="dataBar" priority="3" id="{A}""#), "{xml}");
}
#[test]
fn a_name_stays_while_another_name_a_chart_or_a_link_uses_it() {
    let source = sheet("Item,Number\nA,1\nB,2\n");
    let name = |n: &str, to: &str| format!(r#"<definedName name="{n}">{to}</definedName>"#);
    let gone = json!([{"op":"name","name":"sales"}]);
    let own = name("Sales", "Data!$B$2:$B$3");
    let plain = by_hand(&source, ("<worksheet ", "<worksheet "), &own);
    assert!(steps(&plain, "Data", gone.clone()).is_ok());
    let second = by_hand(
        &source,
        ("<worksheet ", "<worksheet "),
        &(own.clone() + &name("Total", "SUM(Sales)")),
    );
    let link = r#"</sheetData><hyperlinks><hyperlink ref="A1" location="Sales"/></hyperlinks>"#;
    let linked = by_hand(&source, ("</sheetData>", link), &own);
    let mut parts: Vec<_> = parts_of(&plain).into_iter().map(|(n, t)| (n, t.into_bytes())).collect();
    let chart =
        br#"<c:chartSpace xmlns:c="u:c"><c:val><c:numRef><c:f>Plan.xlsx!Sales</c:f></c:numRef></c:val></c:chartSpace>"#;
    parts.push(("xl/charts/chart1.xml".into(), chart.to_vec()));
    let charted = package(&parts).unwrap();
    for made in [second, linked, charted] {
        let said = steps(&made, "Data", gone.clone()).unwrap_err().to_string();
        assert!(said.contains("still uses this name"), "{said}");
    }
}
#[test]
fn what_a_protected_sheet_allows_is_kept_while_the_protection_is_off() {
    let source = sheet("Item,Number\nA,1\nB,2\n");
    let own = r#"</sheetData><sheetProtection sheet="1" objects="1" scenarios="1" sort="0" autoFilter="0"/>"#;
    let made = by_hand(&source, ("</sheetData>", own), "");
    let switch = |bytes: &[u8], on: bool| steps(bytes, "Data", json!([{"op":"protect","on":on}])).unwrap();
    let off = switch(&made, false);
    assert!(!store(&off).protected());
    // Everything can be changed meanwhile, also its rows.
    let off = steps(
        &off,
        "Data",
        json!([{"op":"insertRow","at":2},{"op":"freeze","rows":1,"columns":0}]),
    )
    .unwrap();
    let on = switch(&off, true);
    assert!(store(&on).protected());
    let xml = &parts_of(&on)["xl/worksheets/sheet1.xml"];
    let tag = xml.split("<sheetProtection").nth(1).unwrap().split('>').next().unwrap();
    for said in [r#"sheet="1""#, r#"sort="0""#, r#"autoFilter="0""#, r#"objects="1""#] {
        assert!(tag.contains(said), "{tag}");
    }
    // Nothing is left of the plain one.
    let plain = switch(&switch(&source, true), false);
    assert!(!parts_of(&plain)["xl/worksheets/sheet1.xml"].contains("sheetProtection"));
}
#[test]
fn a_list_takes_the_values_of_its_cells_and_not_how_they_look() {
    let source = sheet("Pick,Day,Word,Sizes,Days\n,,,1000,2024-01-06\n,,,2000,2024-02-07\n");
    let source = {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("a.xlsx"), dir.path().join("b.xlsx"));
        std::fs::write(&from, &source).unwrap();
        let day = |row: usize, value: &str| json!({"row":row,"column":5,"kind":"date","value":value});
        let look = |row: usize| json!({"row":row,"column":4,"style":{"format":"number","decimals":0}});
        let edits = json!([day(2, "2024-01-06"), day(3, "2024-02-07"), look(2), look(3)]);
        super::run(&from, "a.xlsx", &json!({"sheet":"Data","edits":edits}), Some(&to)).unwrap();
        std::fs::read(&to).unwrap()
    };
    let list = |c: usize, from: &str| on("dataCheck", [2, c, 9, c], json!({"kind":"list","from":from}));
    let words = on("dataCheck", [2, 3, 9, 3], json!({"kind":"words","from":"1\n2\nAll"}));
    let made = steps(
        &source,
        "Data",
        json!([list(1, "$D$2:$D$3"), list(2, "$E$2:$E$3"), words]),
    )
    .unwrap();
    let s = store(&made);
    let ok = |c: usize, kind: &str, v: &str| s.check_typed(1, c, kind, v).is_ok();
    assert_eq!(
        s.check_shown(1, 0, &[])["choices"][1],
        json!({"text":"2,000","kind":"number","value":"2000"})
    );
    assert!(ok(0, "number", "2000") && ok(0, "number", "2000.0"));
    assert!(!ok(0, "text", "2,000") && !ok(0, "text", "2000") && !ok(0, "number", "3000"));
    let day = &s.check_shown(1, 1, &[])["choices"][0];
    assert_eq!((&day["kind"], &day["value"]), (&json!("date"), &json!("2024-01-06")));
    assert!(ok(1, "date", "2024-01-06") && !ok(1, "date", "2024-01-07"));
    assert_eq!(s.check_shown(1, 2, &[])["choices"][1], json!({"text":"2"}));
    assert!(ok(2, "number", "2") && ok(2, "text", "All") && !ok(2, "number", "3"));
}
#[test]
fn rules_for_very_many_empty_cells_end_soon() {
    let source = sheet(&format!("Number\n5\n{}", "1\n".repeat(15_000)));
    let bars = |cells: &str, priority: usize| {
        format!(
            r#"<conditionalFormatting sqref="{cells}"><cfRule type="dataBar" priority="{priority}"><dataBar><cfvo type="min"/><cfvo type="max"/><color rgb="FF00FF00"/></dataBar></cfRule></conditionalFormatting>"#
        )
    };
    // None of these cells is there, but each of the groups has all rows.
    let far: Vec<String> = (1..=4000).map(|n| format!("XF{n}:XF15000")).collect();
    let rule = |n: usize| format!(r#"<cfRule type="top10" priority="{}" rank="1"/>"#, n + 2);
    let far = format!(
        r#"<conditionalFormatting sqref="{}">{}</conditionalFormatting>"#,
        far.join(" "),
        (0..900).map(rule).collect::<String>()
    );
    let more = format!("</sheetData>{}{far}{}", bars("A2", 1), bars("A3", 2000));
    let made = by_hand(&source, ("</sheetData>", &more), "");
    // The first rule is shown. The last one comes after more than a sheet can be asked for.
    assert_eq!(store(&made).tones().into_keys().collect::<Vec<_>>(), [(1, 0)]);
}
#[test]
fn a_rule_for_very_long_texts_ends_soon() {
    let source = sheet(&format!("Text\n{}", "a\n".repeat(4000)));
    let area = [2, 1, 4001, 1];
    let step = on(
        "colourRule",
        area,
        json!({"kind":"contains","value":"x","fill":"#ff0000"}),
    );
    let made = steps(&source, "Data", json!([step])).unwrap();
    let shared = |text: &str| {
        let mut parts = parts_of(&made);
        let cell = r#"t="inlineStr"><is><t xml:space="preserve">a</t></is></c>"#;
        let sheet = parts.get_mut("xl/worksheets/sheet1.xml").unwrap();
        assert!(sheet.contains(cell));
        *sheet = sheet.replace(cell, r#"t="s"><v>0</v></c>"#);
        let rel = format!(
            r#"<Relationship Id="rText" Type="{REL}/sharedStrings" Target="sharedStrings.xml"/></Relationships>"#
        );
        let rels = parts.get_mut("xl/_rels/workbook.xml.rels").unwrap();
        *rels = rels.replace("</Relationships>", &rel);
        let list = format!(r#"<sst xmlns="{NS}"><si><t>{text}</t></si></sst>"#);
        parts.insert("xl/sharedStrings.xml".into(), list);
        let parts: Vec<_> = parts.into_iter().map(|(n, t)| (n, t.into_bytes())).collect();
        store(&package(&parts).unwrap()).tones().len()
    };
    assert_eq!(shared("x"), 4000);
    // One text of 30,000 letters in each cell is small in the file and a lot to read.
    assert_eq!(shared(&"x".repeat(30_000)), 0);
}
#[test]
fn a_condition_counts_from_the_next_cell_when_its_first_one_is_deleted() {
    let source = sheet("Item,Kind,Words\nA,x,k\nB,y,l\nC,z,m\n");
    let check = |f: &str| {
        format!(r#"<dataValidation type="custom" sqref="A2:A4 C3:C4"><formula1>{f}</formula1></dataValidation>"#)
    };
    let with = |f: &str| {
        let rule = format!(
            r#"</sheetData><conditionalFormatting sqref="B2:B4"><cfRule type="expression" priority="1"><formula>{f}</formula></cfRule></conditionalFormatting><dataValidations count="1">{}</dataValidations>"#,
            check(f)
        );
        by_hand(&source, ("</sheetData>", &rule), "")
    };
    let after = |f: &str, step: Value| {
        let made = steps(&with(f), "Data", json!([step])).unwrap();
        let xml = parts_of(&made)["xl/worksheets/sheet1.xml"].clone();
        let read = |tag: &str| {
            let (_, rest) = xml.split_once(&format!("<{tag}>")).unwrap();
            rest.split_once("</").unwrap().0.to_owned()
        };
        (read("formula"), read("formula1"))
    };
    let row = |op: &str, at: usize| json!({"op":op,"at":at});
    for (before, now) in [
        ("LEN(A2)&gt;0", "LEN(A2)&gt;0"),
        ("COUNTIF($A$2:$A$4,A2)=1", "COUNTIF($A$2:$A$3,A2)=1"),
        ("INDIRECT(A2)", "INDIRECT(A2)"),
        ("Q1!B2+B$1", "Q1!B3+B$1"),
        // A comparison with the row above goes on for the cells that still have one.
        ("B3&gt;B2", "B3&gt;B2"),
        ("ISERROR(#REF!)+#N/A+B2", "ISERROR(#REF!)+#N/A+B2"),
    ] {
        assert_eq!(after(before, row("deleteRow", 2)), (now.into(), now.into()), "{before}");
    }
    // Where only one cell of the first group goes, the condition is told for the next group.
    let alone = with("A2&lt;&gt;\"x\"").to_vec();
    let made = steps(&alone, "Data", json!([row("deleteColumn", 1)])).unwrap();
    let xml = &parts_of(&made)["xl/worksheets/sheet1.xml"];
    assert!(
        xml.contains(r#"sqref="B3:B4"><formula1>B3&lt;&gt;&quot;x&quot;</formula1>"#),
        "{xml}"
    );
    // What stands in a text is no cell, and whole columns move with their column.
    let same = "INDIRECT(\"Table1[Name]\")&amp;\"Don't\"";
    let same = same.replace('"', "&quot;");
    assert_eq!(after(&same, row("insertRow", 1)), (same.clone(), same.clone()));
    assert_eq!(after(&same, row("insertColumn", 1)).1, same);
    let counted = "COUNTIF($A:$A,$D$1)=SUM(B:C)";
    let moved = "COUNTIF($B:$B,$E$1)=SUM(C:D)";
    assert_eq!(after(counted, row("insertColumn", 1)), (moved.into(), moved.into()));
    assert_eq!(after(counted, row("insertRow", 1)).0, "COUNTIF($A:$A,$D$2)=SUM(B:C)");
}
#[test]
fn a_condition_of_several_groups_follows_when_its_first_cell_goes() {
    let source = sheet("Item,Number\nA,1\nB,2\n");
    let after = |cells: &str, f: &str, row: usize| {
        let rule = format!(
            r#"</sheetData><conditionalFormatting sqref="{cells}"><cfRule type="expression" priority="1"><formula>{f}</formula></cfRule></conditionalFormatting>"#
        );
        let made = by_hand(&source, ("</sheetData>", &rule), "");
        let made = steps(&made, "Data", json!([{"op":"deleteRow","at":row}])).unwrap();
        let xml = parts_of(&made)["xl/worksheets/sheet1.xml"].clone();
        let (_, rest) = xml.split_once(r#"sqref=""#).unwrap();
        let (cells, rest) = rest.split_once('"').unwrap();
        let (_, rest) = rest.split_once("<formula>").unwrap();
        (cells.to_owned(), rest.split_once("</").unwrap().0.to_owned())
    };
    // Before the first column comes the last one.
    let left = after("B12 A2:A9", "A12=1", 12);
    assert_eq!(left, ("A2:A9".into(), "XFD2=1".into()));
    let left = after("D12 A2:A9", "A12=1", 12);
    assert_eq!(left, ("A2:A9".into(), "XFB2=1".into()));
    // Three rows above, which the cells further down still have.
    let above = after("A5 A2:A9", "A2&gt;0", 5);
    assert_eq!(above.1, "A1048575&gt;0");
    let above = after("A1:A9", "A1048576&lt;A1", 4);
    assert_eq!(above, ("A1:A8".into(), "A1048576&lt;A1".into()));
}
#[test]
fn what_is_not_in_the_file_yet_is_shown_where_the_cells_are_now() {
    let source = sheet("Item,Kind\nA,x\nB,y\nC,z\nD,z\n");
    let mut page = store(&source).aside_summary(&[])["page"].clone();
    page["area"] = json!([2, 1, 5, 2]);
    page["titleRows"] = json!([2, 2]);
    page["titleColumns"] = json!([1, 1]);
    page["breaks"] = json!([3, 4]);
    page["columnBreaks"] = json!([1]);
    let list = on("dataCheck", [2, 2, 5, 2], json!({"kind":"list","from":"$A$3:$A$5"}));
    let name = json!({"op":"name","name":"Items","area":[2,1,5,1]});
    let made = steps(&source, "Data", json!([{"op":"pageSetup","page":page}, list, name])).unwrap();
    let row = |op: &str, at: usize| json!({"op":op,"at":at});
    for moves in [
        json!([row("insertRow", 1)]),
        json!([row("deleteRow", 2)]),
        json!([row("deleteRow", 4), row("insertRow", 2), row("insertColumn", 1)]),
        json!([row("deleteColumn", 2), row("insertRow", 4)]),
    ] {
        let mut live = store(&made);
        live.apply_live_layout(moves.as_array().unwrap()).unwrap();
        let saved = store(&steps(&made, "Data", moves.clone()).unwrap());
        assert_eq!(live.aside_summary(&[]), saved.aside_summary(&[]), "{moves}");
        for r in 0..live.rows() {
            for c in 0..live.columns() {
                assert_eq!(
                    live.check_shown(r, c, &[]),
                    saved.check_shown(r, c, &[]),
                    "{moves} {r} {c}"
                );
            }
        }
    }
    let other = [("Data".to_owned(), row("insertRow", 1))];
    let mut elsewhere = Store::open(Cursor::new(made.clone()), "a.xlsx", "Data", &Default::default()).unwrap();
    elsewhere.apply_live_layout(&[row("insertRow", 9)]).unwrap_or_default();
    assert_eq!(elsewhere.aside_summary(&other)["names"][0][1], "'Data'!$A$3:$A$6");
}
#[test]
fn a_name_can_go_when_only_a_sheet_or_a_text_is_called_the_same() {
    let source = sheet("Item,Number\nA,1\nB,2\n");
    let own = r#"<definedName name="Sales">Data!$B$2:$B$3</definedName>"#;
    let gone = json!([{"op":"name","name":"Sales"}]);
    for (formula, stays) in [
        ("Sales!A1", false),
        ("'Sales'!A1", false),
        ("LEN(&quot;Sales&quot;)", false),
        ("SUM(Data!Sales)", true),
        ("Sales", true),
    ] {
        let rule = format!(
            r#"</sheetData><conditionalFormatting sqref="B2:B3"><cfRule type="expression" priority="1"><formula>{formula}</formula></cfRule></conditionalFormatting>"#
        );
        let made = by_hand(&source, ("</sheetData>", &rule), own);
        assert_eq!(steps(&made, "Data", gone.clone()).is_err(), stays, "{formula}");
    }
}
#[test]
fn a_part_of_a_list_can_go_when_its_source_is_the_same_for_every_cell() {
    let source = sheet("Item,Number\nA,1\nB,2\nC,3\n");
    for (from, fixed) in [
        ("Items", true),
        ("$A:$A", true),
        ("INDIRECT(&quot;A2&quot;)", true),
        ("A$2:A$3", false),
    ] {
        let list = format!(
            r#"</sheetData><dataValidations count="1"><dataValidation type="list" sqref="B2:B4"><formula1>{from}</formula1></dataValidation></dataValidations>"#
        );
        let made = by_hand(&source, ("</sheetData>", &list), "");
        let step = on("clearRules", [2, 2, 2, 2], json!({"what":"checks"}));
        assert_eq!(steps(&made, "Data", json!([step])).is_ok(), fixed, "{from}");
    }
}

#[test]
fn each_word_of_a_list_can_have_its_own_colour() {
    let source = sheet("Task,State,Other\nA,Open,\nB,done,\nC,,\nD,Late,\n");
    // A number chosen from a list is a number.
    let five = json!([{"row":4,"column":2,"kind":"number","value":"5"}]);
    let source = super::tests::save(&source, "a.xlsx", "Data", five).unwrap().1;
    let area = [2, 2, 6, 2];
    let list = |words: &str, colours: Value| {
        on(
            "dataCheck",
            area,
            json!({"kind":"words","from":words,"colours":colours}),
        )
    };
    let filled = |bytes: &[u8]| -> Vec<(usize, String)> {
        let tones = store(bytes).tones();
        tones
            .into_iter()
            .filter_map(|(p, t)| Some((p.0 + 1, t.fill?)))
            .collect()
    };
    let choices = |bytes: &[u8]| store(bytes).check_shown(5, 1, &[])["choices"].clone();
    let own = on(
        "colourRule",
        area,
        json!({"kind":"contains","value":"late","fill":"#0000ff"}),
    );
    let first = list("Open\nDone\n5\nLate", json!(["#ff0000", "#00ff00", "#ff0000", ""]));
    let made = steps(&source, "Data", json!([own, first])).unwrap();
    let red = |row: usize| (row, "#ff0000".to_owned());
    let (green, blue) = ((3, "#00ff00".to_owned()), (5, "#0000ff".to_owned()));
    assert_eq!(filled(&made), [red(2), green, red(4), blue.clone()]);
    // An empty cell of the list offers the words with their colours.
    assert_eq!(
        choices(&made),
        json!([{"text":"Open","fill":"#ff0000"},{"text":"Done","fill":"#00ff00"},{"text":"5","fill":"#ff0000"},{"text":"Late"}])
    );
    let xml = &parts_of(&made)["xl/worksheets/sheet1.xml"];
    assert!(
        xml.contains(r#"<formula>&quot;Open&quot;</formula>"#) && xml.contains("<formula>5</formula>"),
        "{xml}"
    );
    // Words that look the same share their look.
    assert_eq!(parts_of(&made)["xl/styles.xml"].matches("<dxf>").count(), 3);
    // A new list takes the place of the old one with its colours. Rules made by hand stay.
    let next = steps(&made, "Data", json!([list("Open\nLate", json!(["", ""]))])).unwrap();
    assert_eq!(filled(&next), std::slice::from_ref(&blue));
    assert_eq!(choices(&next), json!([{"text":"Open"},{"text":"Late"}]));
    let gone = steps(&made, "Data", json!([on("clearRules", area, json!({"what":"checks"}))])).unwrap();
    assert_eq!(filled(&gone), std::slice::from_ref(&blue));
    // Without a list a rule for one word is a rule like any other.
    let lone = on("colourRule", area, json!({"kind":"equal","value":"5","fill":"#ff0000"}));
    let made = steps(&source, "Data", json!([lone, list("Open\nLate", json!([]))])).unwrap();
    let gone = steps(&made, "Data", json!([on("clearRules", area, json!({"what":"checks"}))])).unwrap();
    assert_eq!(filled(&gone), [red(4)]);
    assert!(steps(&source, "Data", json!([list("Open", json!(["red"]))])).is_err());
}
#[test]
fn a_list_given_again_keeps_the_letters_that_its_rules_have() {
    let source = sheet("Task,State\nA,Yes\nB,No\nC,Late\n");
    let area = [2, 2, 4, 2];
    let list = |words: &str, colours: Value| {
        let more = json!({"kind":"words","from":words,"colours":colours,"message":"Choose one."});
        on("dataCheck", area, more)
    };
    let words = "Yes\nNo\nLate";
    let made = steps(
        &source,
        "Data",
        json!([list(words, json!(["#00ff00", "#ff0000", "#ffff00"]))]),
    )
    .unwrap();
    // Another program made one of them bold on its colour, and one bold and red without a colour behind it.
    let fill = |c: &str| format!(r#"<dxf><fill><patternFill><bgColor rgb="FF{c}"/></patternFill></fill></dxf>"#);
    let files = parts_of(&made);
    let styles = files["xl/styles.xml"]
        .replace(
            &fill("FF0000"),
            &fill("FF0000").replace("<fill>", "<font><b/></font><fill>"),
        )
        .replace(
            &fill("FFFF00"),
            r#"<dxf><font><b/><color rgb="FFFF0000"/></font></dxf>"#,
        );
    let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
    for (name, text) in &files {
        zip.start_file(name.as_str(), zip::write::SimpleFileOptions::default())
            .unwrap();
        let text = if name == "xl/styles.xml" { &styles } else { text };
        std::io::Write::write_all(&mut zip, text.as_bytes()).unwrap();
    }
    let other = zip.finish().unwrap().into_inner();
    let look = |bytes: &[u8], row: usize| {
        let tones = store(bytes).tones();
        let tone = tones.get(&(row - 1, 1));
        tone.map(|t| (t.fill.clone(), t.bold, t.colour.clone()))
            .unwrap_or_default()
    };
    let red = Some("#ff0000".to_owned());
    let yes = (Some("#00ff00".to_owned()), None, None);
    let shown = [yes.clone(), (red.clone(), Some(true), None), (None, Some(true), red)];
    assert_eq!([2, 3, 4].map(|r| look(&other, r)), shown);
    // The page sends back the colours that it knows.
    let again = json!([list(words, json!(["#00ff00", "#ff0000", ""]))]);
    let same = steps(&other, "Data", again).unwrap();
    assert_eq!([2, 3, 4].map(|r| look(&same, r)), shown);
    // Another colour, or none, changes only what is behind the letters.
    let next = steps(&other, "Data", json!([list(words, json!(["", "", "#0000ff"]))])).unwrap();
    assert_eq!(look(&next, 2), (None, None, None));
    assert_eq!(look(&next, 3), (None, Some(true), None));
    let blue = Some("#0000ff".to_owned());
    assert_eq!(look(&next, 4), (blue, Some(true), Some("#ff0000".to_owned())));
}
