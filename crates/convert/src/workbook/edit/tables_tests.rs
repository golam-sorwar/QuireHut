use super::advanced_tests::steps;
use super::*;
use crate::workbook::{store::Store, tables::Table};

const SHEET: &str = "xl/worksheets/sheet1.xml";
fn sheet(text: &str) -> Vec<u8> {
    from_text(text.as_bytes(), "csv", &Default::default()).unwrap()
}
fn sales() -> Vec<u8> {
    sheet("Name,Region,Total\nAnn,North,10\nBen,South,20\nCara,North,30\n,,\nend,,\n")
}
fn made(source: &[u8], area: [usize; 4], wish: Value) -> Result<Vec<u8>> {
    let [a, b, c, d] = area;
    let step = json!({"op":"table","firstRow":a,"firstColumn":b,"lastRow":c,"lastColumn":d,"wish":wish});
    steps(source, "Data", json!([step]))
}
fn typed(file: &[u8], edits: Value) -> Result<Vec<u8>> {
    let dir = tempfile::tempdir()?;
    let out = dir.path().join("copy.xlsx");
    let params = json!({"sheet":"Data","edits":edits,"editsAfterLayout":true});
    prepare(file, "a.xlsx", &params, None, Some(&out))?;
    Ok(std::fs::read(out)?)
}
fn store(file: &[u8]) -> Store {
    Store::open(Cursor::new(file.to_vec()), "a.xlsx", "Data", &Default::default()).unwrap()
}
fn text(file: &[u8], path: &str) -> String {
    read_text(&mut Book::open(file).unwrap(), path).unwrap()
}
/// The tables of the first sheet, after a check that each says the same as its cells.
fn tables(file: &[u8]) -> Vec<Table> {
    let mut book = Book::open(file).unwrap();
    let names = book.pack.names();
    let types = read_text(&mut book, "[Content_Types].xml").unwrap();
    let mut listed = vec![];
    let rels = "xl/worksheets/_rels/sheet1.xml.rels".to_owned();
    if names.contains(&rels) {
        let rels = read_text(&mut book, &rels).unwrap();
        let doc = tree(&rels).unwrap();
        for r in doc.root_element().kids("Relationship") {
            if r.at("Type").unwrap().ends_with("/table") {
                listed.push((
                    r.at("Id").unwrap().to_owned(),
                    attach::full(r.at("Target").unwrap()).unwrap(),
                ));
            }
        }
    }
    let own = read_text(&mut book, SHEET).unwrap();
    let doc = tree(&own).unwrap();
    let parts: Vec<_> = doc.root_element().kids("tableParts").collect();
    let ids: Vec<_> = parts
        .iter()
        .flat_map(|p| p.kids("tablePart"))
        .map(|t| t.rel("id").unwrap())
        .collect();
    assert_eq!(ids.len(), listed.len());
    assert!(parts.is_empty() == listed.is_empty() && listed.iter().all(|(id, _)| ids.contains(&id.as_str())));
    let files = names.iter().filter(|n| n.starts_with("xl/tables/")).count();
    assert_eq!(files, listed.len(), "{names:?}");
    let shown = store(file);
    let mut out: Vec<Table> = vec![];
    let mut numbers = HashSet::new();
    for (_, path) in &listed {
        assert!(types.contains(&format!("PartName=\"/{path}\"")));
        let src = read_text(&mut book, path).unwrap();
        let doc = tree(&src).unwrap();
        let root = doc.root_element();
        let table = Table::read(root).unwrap_or_else(|| panic!("{src}"));
        assert!(numbers.insert(root.at("id").unwrap().to_owned()));
        let [a, b, c, d] = table.area;
        assert!(c > a);
        assert_eq!(root.kid("autoFilter").unwrap().at("ref"), root.at("ref"));
        let list = root.kid("tableColumns").unwrap();
        assert_eq!(list.at("count").unwrap(), (d - b + 1).to_string());
        let ids: HashSet<_> = list.kids("tableColumn").map(|c| c.at("id").unwrap()).collect();
        assert_eq!(ids.len(), table.columns.len());
        let unlike: HashSet<_> = table.columns.iter().map(|c| c.to_lowercase()).collect();
        assert_eq!(unlike.len(), table.columns.len());
        for (i, name) in table.columns.iter().enumerate() {
            assert_eq!(shown.value(a - 1, b - 1 + i), name.as_str(), "{src}");
            assert!(!name.trim().is_empty());
        }
        assert!(out.iter().all(|t| !t.meets(table.area) && t.name != table.name));
        out.push(table);
    }
    out.sort_by_key(|t| t.area);
    out
}
#[test]
fn a_table_has_the_words_of_its_first_row_as_headings() {
    let file = made(
        &sales(),
        [1, 1, 4, 3],
        json!({"name":"Sales","look":"TableStyleLight9","first":true}),
    )
    .unwrap();
    let list = tables(&file);
    assert_eq!(list.len(), 1);
    assert_eq!((list[0].name.as_str(), list[0].area), ("Sales", [1, 1, 4, 3]));
    assert_eq!(list[0].columns, ["Name", "Region", "Total"]);
    assert_eq!(
        (list[0].look.as_str(), list[0].marks),
        ("TableStyleLight9", [true, true, false])
    );
    // Only the sheet and what lists its parts change.
    let mut before = Book::open(&sales()).unwrap().pack.names();
    let mut after = Book::open(&file).unwrap().pack.names();
    before.sort();
    after.retain(|n| !n.contains("table") && !n.ends_with("sheet1.xml.rels"));
    after.sort();
    assert_eq!(before, after);
    let store = store(&file);
    assert!(store.has_tables() && store.in_table([4, 3, 9, 9]) && !store.in_table([5, 1, 9, 9]));
    assert_eq!(store.value(1, 0), "Ann");
}
#[test]
fn empty_and_double_headings_get_a_name_and_numbers_become_words() {
    let source = sheet("Name,,name,,Column2,\na,b,c,d,e,f\n");
    let source = typed(&source, json!([{"row":1,"column":4,"kind":"number","value":"2026"}])).unwrap();
    let step = json!({"op":"table","firstRow":1,"firstColumn":1,"lastRow":1,"lastColumn":6,"shown":["","","","2 026"]});
    let file = steps(&source, "Data", json!([step])).unwrap();
    let list = tables(&file);
    assert_eq!(
        list[0].columns,
        ["Name", "Column3", "name2", "2 026", "Column2", "Column4"]
    );
    assert_eq!((list[0].name.as_str(), list[0].area), ("Table1", [1, 1, 2, 6]));
    let long = "x".repeat(300);
    let file = made(&sheet(&format!("{long},{long}\n1,2\n")), [1, 1, 2, 2], json!({})).unwrap();
    assert!(tables(&file)[0].columns.iter().all(|c| c.len() <= 255));
}
#[test]
fn cells_that_a_table_can_not_have_are_refused() {
    let file = made(&sales(), [1, 1, 4, 3], json!({"name":"Sales"})).unwrap();
    for (area, wish) in [
        ([4, 3, 6, 4], json!({})),
        ([5, 1, 6, 1], json!({"name":"sales"})),
        ([5, 1, 6, 1], json!({"name":"A1"})),
        ([5, 1, 6, 1], json!({"name":"two words"})),
        ([5, 1, 6, 1], json!({"look":"TableStyleMedium99"})),
        ([5, 1, 6, 1], json!({"look":"Mine\"/>"})),
        ([6, 1, 5, 1], json!({})),
        ([1_048_576, 1, 1_048_576, 1], json!({})),
    ] {
        assert!(made(&file, area, wish.clone()).is_err(), "{area:?} {wish}");
    }
    let merged = json!([{"op":"merge","firstRow":5,"firstColumn":2,"lastRow":5,"lastColumn":3}]);
    let file = steps(&file, "Data", merged).unwrap();
    assert!(made(&file, [5, 1, 6, 2], json!({})).is_err());
    let inside = json!([{"op":"merge","firstRow":4,"firstColumn":3,"lastRow":4,"lastColumn":4}]);
    assert!(steps(&file, "Data", inside).is_err());
    let formula = typed(&sales(), json!([{"row":1,"column":4,"kind":"formula","value":"=1+1"}])).unwrap();
    assert!(made(&formula, [1, 1, 4, 4], json!({})).is_err());
    let locked = steps(&sales(), "Data", json!([{"op":"protect","on":true}])).unwrap();
    assert!(made(&locked, [1, 1, 4, 3], json!({})).is_err());
}
#[test]
fn a_new_word_in_a_heading_reaches_its_table_and_the_formulas() {
    let file = made(&sales(), [1, 1, 4, 3], json!({"name":"Sales"})).unwrap();
    let formula = r##"SUM(Sales[Total])+Sales[[#Totals],[Total]]+SUM(Sales[[Region]:[total]])&amp;"Sales[Total]""##;
    let row = format!(r#"<row r="9"><c r="B9"><f>{formula}</f><v>60</v></c></row></sheetData>"#);
    let src = text(&file, SHEET).replacen("</sheetData>", &row, 1);
    let file = replaced(&file, SHEET, &src);
    let edit = json!([{"row":1,"column":3,"kind":"text","value":"Sum [EUR]"},{"row":1,"column":2,"kind":"number","value":"7"}]);
    let next = typed(&file, edit).unwrap();
    assert_eq!(tables(&next)[0].columns, ["Name", "7", "Sum [EUR]"]);
    let now =
        r##"SUM(Sales[Sum '[EUR']])+Sales[[#Totals],[Sum '[EUR']]]+SUM(Sales[[7]:[Sum '[EUR']]])&amp;"Sales[Total]""##;
    assert!(text(&next, SHEET).contains(now), "{}", text(&next, SHEET));
    for (kind, value) in [("clear", ""), ("text", " "), ("text", "name"), ("formula", "=1+1")] {
        let edit = json!([{"row":1,"column":3,"kind":kind,"value":value}]);
        assert!(typed(&file, edit).is_err(), "{kind} {value}");
    }
    // Two headings can change places in one step.
    let swap =
        json!([{"row":1,"column":1,"kind":"text","value":"Region"},{"row":1,"column":2,"kind":"text","value":"Name"}]);
    assert_eq!(
        tables(&typed(&file, swap).unwrap())[0].columns,
        ["Region", "Name", "Total"]
    );
    // A new line is written as a code in the table.
    let lines = json!([{"row":1,"column":1,"kind":"text","value":"Full\nname _x000a_ <&\""}]);
    assert_eq!(
        tables(&typed(&file, lines).unwrap())[0].columns[0],
        "Full\nname _x000a_ <&\""
    );
}
/// The same workbook with another text in one part.
fn replaced(file: &[u8], path: &str, text: &str) -> Vec<u8> {
    let mut parts = super::advanced_tests::parts_of(file);
    assert!(parts.insert(path.to_owned(), text.to_owned()).is_some());
    let parts: Vec<_> = parts.into_iter().map(|(n, t)| (n, t.into_bytes())).collect();
    crate::ooxml::package(&parts).unwrap()
}
#[test]
fn rows_and_columns_go_in_and_out_of_a_table() {
    let file = made(&sales(), [1, 1, 4, 3], json!({"name":"Sales"})).unwrap();
    let after = |step: Value| tables(&steps(&file, "Data", json!([step])).unwrap()).remove(0);
    let refused = |step: Value| steps(&file, "Data", json!([step])).unwrap_err().to_string();
    assert_eq!(after(json!({"op":"insertRow","at":1})).area, [2, 1, 5, 3]);
    assert_eq!(after(json!({"op":"insertRow","at":2})).area, [1, 1, 5, 3]);
    assert_eq!(after(json!({"op":"insertRow","at":5})).area, [1, 1, 4, 3]);
    assert_eq!(after(json!({"op":"deleteRow","at":4})).area, [1, 1, 3, 3]);
    assert_eq!(after(json!({"op":"moveRow","at":2,"to":4})).area, [1, 1, 4, 3]);
    assert_eq!(after(json!({"op":"moveRow","at":6,"to":1})).area, [2, 1, 5, 3]);
    let wider = after(json!({"op":"insertColumn","at":2}));
    assert_eq!(
        (wider.area, wider.columns.join(",")),
        ([1, 1, 4, 4], "Name,Column1,Region,Total".into())
    );
    assert_eq!(after(json!({"op":"insertColumn","at":1})).area, [1, 2, 4, 4]);
    let less = after(json!({"op":"deleteColumn","at":2}));
    assert_eq!((less.area, less.columns.join(",")), ([1, 1, 4, 2], "Name,Total".into()));
    let moved = after(json!({"op":"moveColumn","at":1,"to":3}));
    assert_eq!(
        (moved.area, moved.columns.join(",")),
        ([1, 1, 4, 3], "Region,Total,Name".into())
    );
    assert!(refused(json!({"op":"deleteRow","at":1})).contains("headings"));
    assert!(refused(json!({"op":"moveRow","at":1,"to":3})).contains("headings"));
    assert!(refused(json!({"op":"moveRow","at":6,"to":3})).contains("Add a new one"));
    assert!(refused(json!({"op":"moveRow","at":3,"to":6})).contains("inside of the table"));
    let two = steps(
        &file,
        "Data",
        json!([{"op":"deleteRow","at":2},{"op":"deleteRow","at":3}]),
    )
    .unwrap();
    assert_eq!(tables(&two)[0].area, [1, 1, 2, 3]);
    assert!(steps(&two, "Data", json!([{"op":"deleteRow","at":2}])).is_err());
}
#[test]
fn a_column_that_a_formula_uses_stays_in_its_table() {
    let file = made(&sales(), [1, 1, 4, 3], json!({"name":"Sales"})).unwrap();
    let names = r#"<definedNames><definedName name="All">SUM(Sales[Total])</definedName></definedNames>"#;
    let index = text(&file, "xl/workbook.xml").replace("</sheets>", &format!("</sheets>{names}"));
    let file = replaced(&file, "xl/workbook.xml", &index);
    assert!(steps(&file, "Data", json!([{"op":"deleteColumn","at":3}])).is_err());
    assert!(steps(&file, "Data", json!([{"op":"deleteColumn","at":2}])).is_ok());
    assert!(steps(&file, "Data", json!([{"op":"dropTable","table":"Sales"}])).is_err());
    let step = |more: Value| {
        let mut step = json!({"op":"changeTable","table":"SALES"});
        for (k, v) in more.as_object().unwrap() {
            step[k] = v.clone();
        }
        steps(&file, "Data", json!([step]))
    };
    assert!(step(json!({"area":[1,1,4,2]})).is_err());
    let named = step(json!({"wish":{"name":"Orders","look":"","bands":false}})).unwrap();
    assert!(text(&named, "xl/workbook.xml").contains("SUM(Orders[Total])"));
    let own = &tables(&named)[0];
    assert_eq!(
        (own.name.as_str(), own.look.as_str(), own.marks[0]),
        ("Orders", "", false)
    );
    assert!(step(json!({"wish":{"name":"all"}})).is_err());
}
#[test]
fn a_table_takes_in_new_cells_and_goes_without_its_contents() {
    let file = made(&sales(), [1, 1, 3, 2], json!({"name":"Sales"})).unwrap();
    let sized = |area: [usize; 4]| steps(&file, "Data", json!([{"op":"changeTable","table":"Sales","area":area}]));
    let wide = sized([1, 1, 5, 4]).unwrap();
    assert_eq!(tables(&wide)[0].columns, ["Name", "Region", "Total", "Column1"]);
    assert_eq!(tables(&sized([1, 2, 2, 3]).unwrap())[0].columns, ["Region", "Total"]);
    assert!(sized([2, 1, 5, 2]).is_err() && sized([1, 3, 5, 4]).is_err());
    let gone = steps(&file, "Data", json!([{"op":"dropTable","table":"Sales"}])).unwrap();
    assert!(tables(&gone).is_empty());
    assert_eq!(store(&gone).value(1, 0), "Ann");
    assert!(steps(&gone, "Data", json!([{"op":"dropTable","table":"Sales"}])).is_err());
    // Made and taken away in one step, nothing is left.
    let both = json!([{"op":"table","firstRow":1,"firstColumn":1,"lastRow":3,"lastColumn":1,"wish":{"name":"T_1"}},{"op":"dropTable","table":"T_1"}]);
    assert!(tables(&steps(&sales(), "Data", both).unwrap()).is_empty());
}
#[test]
fn the_colours_of_a_table_lie_under_its_cells() {
    let file = made(&sales(), [1, 1, 4, 3], json!({"last":true})).unwrap();
    let own = store(&file);
    let head = own.table_tone(0, 0).unwrap();
    assert!(head.fill.is_some() && head.colour.as_deref() == Some("#ffffff") && head.bold == Some(true));
    assert!(own.table_tone(1, 0).unwrap().fill.is_some());
    assert_eq!(own.table_tone(2, 0), None);
    assert_eq!(own.table_tone(2, 2).unwrap().bold, Some(true));
    assert_eq!(own.table_tone(4, 0), None);
    let said = own.aside_summary(&[]);
    assert_eq!(said["tables"]["list"][0]["area"], json!([1, 1, 4, 3]));
    assert_eq!(said["tables"]["looks"].as_array().unwrap().len(), 28);
}
#[test]
fn a_filter_of_the_sheet_gives_way_only_when_it_hides_nothing() {
    let src = text(&sales(), SHEET);
    let with = |inner: &str| {
        let filter = format!(r#"</sheetData><autoFilter ref="A1:C4">{inner}</autoFilter>"#);
        replaced(&sales(), SHEET, &src.replacen("</sheetData>", &filter, 1))
    };
    let file = made(&with(""), [1, 1, 4, 3], json!({})).unwrap();
    assert!(!text(&file, SHEET).contains("autoFilter") && tables(&file).len() == 1);
    let used = r#"<filterColumn colId="0"><filters><filter val="Ann"/></filters></filterColumn>"#;
    assert!(made(&with(used), [1, 1, 4, 3], json!({})).is_err());
    assert_eq!(tables(&made(&with(used), [5, 1, 6, 3], json!({})).unwrap()).len(), 1);
}
#[test]
fn many_random_changes_leave_every_table_whole() {
    let mut seed = 7u64;
    let mut next = |most: usize| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as usize % most
    };
    let mut file = sheet("a,b,c,,e\n1,2,3,4,5\n1,2,3,4,5\n1,2,3,4,5\nf,g,h,a,a\n1,2,3,4,5\n6,7,8,9,0\n");
    let (mut went, mut refused, mut most) = (0, 0, 0);
    for turn in 0..400 {
        let (a, b, c, d) = (1 + next(9), 1 + next(6), 1 + next(9), 1 + next(6));
        let name = tables(&file).get(next(3)).map_or("none".to_owned(), |t| t.name.clone());
        let area = [a.min(c), b.min(d), a.max(c), b.max(d)];
        let result = match next(11) {
            0 | 1 => made(&file, area, json!({"bands":turn % 2 == 0})),
            2 => typed(
                &file,
                json!([{"row":a,"column":b,"kind":"text","value":format!("w{}", next(5))}]),
            ),
            n => {
                let step = match n {
                    3 => json!({"op":"insertRow","at":a}),
                    4 => json!({"op":"deleteRow","at":a}),
                    5 => json!({"op":"insertColumn","at":b}),
                    6 => json!({"op":"deleteColumn","at":b}),
                    7 => json!({"op":"moveColumn","at":b,"to":d}),
                    8 => json!({"op":"moveRow","at":a,"to":c}),
                    9 => json!({"op":"changeTable","table":name,"area":area,"wish":{"name":format!("N_{}", next(4))}}),
                    _ => json!({"op":"dropTable","table":name}),
                };
                steps(&file, "Data", json!([step]))
            }
        };
        match result {
            Ok(done) => {
                file = done;
                went += 1;
                most = most.max(tables(&file).len());
            }
            Err(_) => refused += 1,
        }
    }
    assert!(went > 100 && refused > 20 && most > 1, "{went} {refused} {most}");
}
#[test]
fn a_sheet_whose_part_has_capital_letters_keeps_what_belongs_to_it() {
    let link = json!([{"op":"link","firstRow":2,"firstColumn":1,"lastRow":2,"lastColumn":1,"address":"https://example.com/a"}]);
    let source = steps(&sales(), "Data", link).unwrap();
    let source = made(&source, [1, 1, 4, 3], json!({"name":"Sales"})).unwrap();
    let files = super::advanced_tests::parts_of(&source);
    let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
    for (name, text) in &files {
        let big = |s: &str| {
            s.replace("sheet1.xml", "Sheet1.xml")
                .replace("table1.xml", "Table1.xml")
        };
        zip.start_file(big(name), zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut zip, big(text).as_bytes()).unwrap();
    }
    let source = zip.finish().unwrap().into_inner();
    let rels = |file: &[u8]| super::advanced_tests::parts_of(file)["xl/worksheets/_rels/Sheet1.xml.rels"].clone();
    // A second table leaves the link and the first table where they are.
    let two = made(&source, [1, 5, 3, 6], json!({"name":"More"})).unwrap();
    let kept = rels(&two);
    assert!(kept.contains("https://example.com/a") && kept.contains("Table1.xml") && kept.contains("table2.xml"));
    // The first table follows its rows, and gets a new heading.
    let file = "xl/tables/Table1.xml";
    let row = steps(&source, "Data", json!([{"op":"insertRow","at":3}])).unwrap();
    assert!(super::advanced_tests::parts_of(&row)[file].contains(r#"ref="A1:C5""#));
    let head = typed(&source, json!([{"row":1,"column":2,"kind":"text","value":"Area"}])).unwrap();
    assert!(super::advanced_tests::parts_of(&head)[file].contains(r#"name="Area""#));
    // A table that is taken away does not stay behind in the file.
    let gone = steps(&source, "Data", json!([{"op":"dropTable","table":"Sales"}])).unwrap();
    assert!(!super::advanced_tests::parts_of(&gone).contains_key(file));
    assert!(rels(&gone).contains("https://example.com/a"));
}
/// How Excel writes the buttons and boxes of a form.
const CONTROLS: &str = r#"<legacyDrawing r:id="rId7"/><mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice Requires="x14"><controls><mc:AlternateContent><mc:Choice Requires="x14"><control shapeId="1025" r:id="rId8" name="Box 1"/></mc:Choice></mc:AlternateContent></controls></mc:Choice></mc:AlternateContent>"#;
const RELATIONS: &str = r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
/// What stands in a sheet, with the name of what is in a wrapper.
fn order(src: &str) -> Vec<String> {
    let doc = tree(src).unwrap();
    let parts = doc.root_element().children().filter(|c| c.is_element());
    let inside = |n: &El| n.is("controls") || n.is("oleObjects");
    parts
        .map(|c| {
            let own = c.is("AlternateContent").then(|| c.descendants().find(inside).unwrap());
            own.unwrap_or(c).tag_name().name().to_owned()
        })
        .collect()
}
#[test]
fn a_new_table_stands_behind_the_controls_of_a_form() {
    let files = super::advanced_tests::parts_of(&sales())
        .into_iter()
        .map(|(name, text)| {
            let text = match name.as_str() {
                SHEET => text
                    .replace("<worksheet ", &format!("<worksheet {RELATIONS} "))
                    .replace("</worksheet>", &format!("{CONTROLS}</worksheet>")),
                _ => text,
            };
            (name, text.into_bytes())
        });
    let source = crate::ooxml::package(&files.collect::<Vec<_>>()).unwrap();
    let file = made(&source, [1, 1, 4, 3], json!({"name":"Sales"})).unwrap();
    assert_eq!(tables(&file).len(), 1);
    let src = text(&file, SHEET);
    assert!(src.contains(CONTROLS));
    let order = order(&src);
    assert_eq!(order[order.len() - 3..], ["legacyDrawing", "controls", "tableParts"]);
}
#[test]
fn every_part_of_a_sheet_goes_where_the_format_wants_it() {
    // The end of a sheet as the format lists it.
    let all = [
        "pageMargins",
        "pageSetup",
        "headerFooter",
        "drawing",
        "legacyDrawing",
        "legacyDrawingHF",
        "drawingHF",
        "picture",
        "oleObjects",
        "controls",
        "webPublishItems",
        "tableParts",
        "extLst",
    ];
    let wrapped = |name: &str| match name {
        "oleObjects" | "controls" => {
            format!(
                r#"<mc:AlternateContent xmlns:mc="mc"><mc:Choice Requires="x14"><{name}/></mc:Choice><mc:Fallback/></mc:AlternateContent>"#
            )
        }
        _ => format!("<{name}/>"),
    };
    for new in all {
        let rest: String = all.iter().filter(|n| **n != new).map(|n| wrapped(n)).collect();
        let src = format!("<worksheet><sheetData/>{rest}</worksheet>");
        let doc = tree(&src).unwrap();
        let next = attach::place(&src, doc.root_element(), new, format!("<{new}/>")).unwrap();
        assert_eq!(order(&next)[1..], all, "{new}");
    }
}
/// The same file with other parts, and with new text in front of an old one in those that it has.
fn with(source: &[u8], put: &[(&str, &str, &str)], new: &[(&str, &str)]) -> Vec<u8> {
    let mut files = super::advanced_tests::parts_of(source);
    for (name, before, text) in put {
        let old = files.get_mut(*name).unwrap();
        assert!(old.contains(before), "{old}");
        *old = old.replacen(before, &format!("{text}{before}"), 1);
    }
    files.extend(new.iter().map(|(name, text)| (name.to_string(), text.to_string())));
    let files: Vec<_> = files.into_iter().map(|(n, t)| (n, t.into_bytes())).collect();
    crate::ooxml::package(&files).unwrap()
}
const INDEX: &str = "xl/workbook.xml";
const TYPES: &str = "[Content_Types].xml";
/// Two tables. The first has a slicer for its region and one for its name, the second has one. They are written as Excel
/// writes them, with one part of buttons for the sheet.
fn sliced() -> Vec<u8> {
    let source = made(&sales(), [1, 1, 4, 3], json!({"name":"Sales"})).unwrap();
    let source = made(&source, [1, 5, 3, 6], json!({"name":"Other"})).unwrap();
    let source = steps(&source, "Data", json!([{"op":"name","name":"Rate","area":[5,1,5,1]}])).unwrap();
    let cache = |name: &str, table: usize, column: usize| {
        format!(
            r#"<slicerCacheDefinition xmlns="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" xmlns:x="{NS}" name="Slicer_{name}" sourceName="{name}"><extLst><x:ext xmlns:x15="http://schemas.microsoft.com/office/spreadsheetml/2010/11/main" uri="{{2F2917AC-EB37-4324-AD4E-5DD8C200BD13}}"><x15:tableSlicerCache tableId="{table}" column="{column}"/></x:ext></extLst></slicerCacheDefinition>"#
        )
    };
    let buttons: String = ["Region", "Name", "More"]
        .map(|n| format!(r#"<slicer name="{n}" cache="Slicer_{n}" caption="{n}" rowHeight="241300"/>"#))
        .concat();
    let anchor = |name: &str| {
        format!(
            r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice Requires="sle15"><xdr:graphicFrame macro=""><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/drawing/2010/slicer"><sle:slicer xmlns:sle="http://schemas.microsoft.com/office/drawing/2010/slicer" name="{name}"/></a:graphicData></a:graphic></xdr:graphicFrame></mc:Choice><mc:Fallback><xdr:sp><xdr:txBody>{name}</xdr:txBody></xdr:sp></mc:Fallback></mc:AlternateContent>"#
        )
    };
    let place = |what: &str| format!("<xdr:twoCellAnchor>{what}<xdr:clientData/></xdr:twoCellAnchor>");
    let drawing = format!(
        r#"<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">{}{}{}</xdr:wsDr>"#,
        place(&anchor("Region")),
        place(&format!(
            "<xdr:grpSp><xdr:grpSpPr/>{}<xdr:cxnSp/></xdr:grpSp>",
            anchor("Name")
        )),
        place(&anchor("More")),
    );
    let relation =
        |id: &str, kind: &str, target: &str| format!(r#"<Relationship Id="{id}" Type="{kind}" Target="{target}"/>"#);
    let (office, microsoft) = (
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
        "http://schemas.microsoft.com/office/2007/relationships",
    );
    let x14 = r#"xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main""#;
    let link = format!(r#"xmlns:r="{office}""#);
    let caches = [("Region", 1, 2), ("Name", 1, 1), ("More", 2, 1)];
    let kind = "application/vnd.ms-excel.slicer";
    let types: String = (1..=3)
        .map(|n| format!(r#"<Override PartName="/xl/slicerCaches/slicerCache{n}.xml" ContentType="{kind}Cache+xml"/>"#))
        .collect();
    let types = format!(r#"{types}<Override PartName="/xl/slicers/slicer1.xml" ContentType="{kind}+xml"/>"#);
    let index: String = (1..=3)
        .map(|n| {
            relation(
                &format!("rC{n}"),
                &format!("{microsoft}/slicerCache"),
                &format!("slicerCaches/slicerCache{n}.xml"),
            )
        })
        .collect();
    let items: String = (1..=3).map(|n| format!(r#"<x14:slicerCache r:id="rC{n}"/>"#)).collect();
    let names = ["Region", "Name", "More"].map(|n| format!(r#"<definedName name="Slicer_{n}">#N/A</definedName>"#));
    let new: Vec<(String, String)> = caches
        .iter()
        .enumerate()
        .map(|(i, (n, t, c))| (format!("xl/slicerCaches/slicerCache{}.xml", i + 1), cache(n, *t, *c)))
        .chain([
            ("xl/slicers/slicer1.xml".into(), format!(r#"<slicers xmlns="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main">{buttons}</slicers>"#)),
            ("xl/drawings/drawing1.xml".into(), drawing),
        ])
        .collect();
    let new: Vec<_> = new.iter().map(|(n, t)| (n.as_str(), t.as_str())).collect();
    with(
        &source,
        &[
            (TYPES, "</Types>", &types),
            ("xl/_rels/workbook.xml.rels", "</Relationships>", &index),
            (
                INDEX,
                "</workbook>",
                &format!(
                    r#"<extLst><ext uri="{{46BE6895-7355-4a93-B00E-2C351335B9C9}}" xmlns:x15="x15"><x15:slicerCaches {x14} {link}>{items}</x15:slicerCaches></ext></extLst>"#
                ),
            ),
            (INDEX, "</definedNames>", &names.concat()),
            (
                "xl/worksheets/_rels/sheet1.xml.rels",
                "</Relationships>",
                &(relation("rD", &format!("{office}/drawing"), "../drawings/drawing1.xml")
                    + &relation("rS", &format!("{microsoft}/slicer"), "../slicers/slicer1.xml")),
            ),
            (SHEET, "<tableParts", &format!(r#"<drawing {link} r:id="rD"/>"#)),
            (
                SHEET,
                "</worksheet>",
                &format!(
                    r#"<extLst><ext uri="{{3A4CF648-6AED-40f4-86FF-DC5316D8AED3}}"><x14:slicerList {x14} {link}><x14:slicer r:id="rS"/></x14:slicerList></ext></extLst>"#
                ),
            ),
        ],
        &new,
    )
}
/// Every part of the workbook that a list leads to is there, and every part has something that leads to it.
fn whole(file: &[u8]) {
    let files = super::advanced_tests::parts_of(file);
    let mut seen = HashSet::new();
    for (name, text) in files.iter().filter(|(n, _)| n.ends_with(".rels")) {
        let owner = name.replace("_rels/", "");
        let owner = owner.strip_suffix(".rels").unwrap();
        assert!(owner.is_empty() || files.contains_key(owner), "{name}");
        let dir = owner.rsplit_once('/').map_or("", |(d, _)| d);
        let doc = tree(text).unwrap();
        for r in doc.root_element().kids("Relationship") {
            let target = r.at("Target").unwrap();
            let path = match (target.strip_prefix('/'), target.strip_prefix("../")) {
                (Some(path), _) => path.to_owned(),
                (_, Some(path)) => format!("xl/{path}"),
                _ => format!("{dir}/{target}").trim_start_matches('/').to_owned(),
            };
            assert!(files.contains_key(&path), "{name} leads to {path}");
            let kind = r.at("Type").unwrap().rsplit('/').next().unwrap();
            if ["slicer", "slicerCache", "table", "drawing", "worksheet"].contains(&kind) {
                assert!(
                    files[owner].contains(&format!(r#":id="{}""#, r.at("Id").unwrap())),
                    "{name} {kind}"
                );
            }
            seen.insert(path);
        }
    }
    // And the other way round: what a part asks for is in its list.
    for (name, text) in files.iter().filter(|(n, _)| *n != TYPES && !n.ends_with(".rels")) {
        let (dir, file) = name.rsplit_once('/').unwrap();
        let list = files.get(&format!("{dir}/_rels/{file}.rels"));
        for part in tree(text).unwrap().descendants() {
            for a in part.attributes().filter(|a| {
                a.namespace()
                    .is_some_and(|n| n.ends_with("officeDocument/2006/relationships"))
            }) {
                let own = format!(r#"Id="{}""#, a.value());
                assert!(list.is_some_and(|l| l.contains(&own)), "{name} asks for {own}");
            }
        }
    }
    let types = tree(&files[TYPES]).unwrap();
    for o in types.root_element().kids("Override") {
        assert!(files.contains_key(&o.at("PartName").unwrap()[1..]), "{o:?}");
    }
    for name in files.keys().filter(|n| *n != TYPES && !n.ends_with(".rels")) {
        assert!(seen.contains(name), "nothing leads to {name}");
    }
}
#[test]
fn the_slicers_of_a_table_go_with_it() {
    let source = sliced();
    whole(&source);
    let slicers = |file: &[u8]| {
        let said = store(file).aside_summary(&[]);
        let list = said["tables"]["list"].as_array().unwrap().clone();
        list.iter().map(|t| t["slicers"] == true).collect::<Vec<_>>()
    };
    assert_eq!(slicers(&source), [true, true]);
    let drop = |file: &[u8], name: &str| steps(file, "Data", json!([{"op":"dropTable","table":name}])).unwrap();
    let one = drop(&source, "Sales");
    whole(&one);
    assert_eq!((tables(&one).len(), slicers(&one)), (1, vec![true]));
    let files = super::advanced_tests::parts_of(&one);
    // Only the slicer of the other table is left, in each place that knew them.
    for name in [INDEX, "xl/slicers/slicer1.xml", "xl/drawings/drawing1.xml"] {
        assert!(
            !files[name].contains("Region") && !files[name].contains(r#"Slicer_Name""#),
            "{name}"
        );
    }
    assert!(files["xl/slicers/slicer1.xml"].contains(r#"cache="Slicer_More""#));
    assert!(files[INDEX].contains("Slicer_More") && files[INDEX].contains(r#"name="Rate""#));
    assert!(files[SHEET].contains(r#"<x14:slicer r:id="rS"/>"#));
    let drawing = &files["xl/drawings/drawing1.xml"];
    assert_eq!(drawing.matches("<xdr:twoCellAnchor>").count(), 2);
    assert!(
        drawing.contains("<xdr:grpSp><xdr:grpSpPr/><xdr:cxnSp/></xdr:grpSp>") && drawing.contains(r#"name="More""#)
    );
    let none = drop(&one, "Other");
    whole(&none);
    let files = super::advanced_tests::parts_of(&none);
    assert!(files
        .iter()
        .all(|(n, t)| !n.contains("slicer") && !t.contains("licer") && !t.contains("extLst")));
    // Both at once is the same.
    let both = json!([{"op":"dropTable","table":"Other"},{"op":"dropTable","table":"Sales"}]);
    assert_eq!(
        super::advanced_tests::parts_of(&steps(&source, "Data", both).unwrap()).len(),
        files.len()
    );
}
#[test]
fn a_removed_slicer_stays_away_when_the_list_of_sheets_changes_too() {
    let source = steps(&sliced(), "Data", json!([{"op":"addSheet","name":"Two"}])).unwrap();
    whole(&source);
    let drop = json!({"op":"dropTable","table":"Sales"});
    for all in [
        json!([{"op":"renameSheet","name":"New"}, drop]),
        json!([{"op":"hideSheet","name":"Two"}, drop]),
        json!([drop, {"op":"addSheet","name":"Third"}]),
    ] {
        let done = steps(&source, "Data", all.clone()).unwrap();
        whole(&done);
        let files = super::advanced_tests::parts_of(&done);
        assert!(!files[INDEX].contains("Slicer_Region"), "{all}");
        // The other name follows a new name of its sheet as before.
        let place = if all[0]["op"] == "renameSheet" { "New" } else { "Data" };
        assert!(
            files[INDEX].replace('\'', "").contains(&format!("{place}!$A$5")),
            "{}",
            files[INDEX]
        );
    }
}
#[test]
fn a_name_follows_a_new_row_when_another_sheet_is_hidden_too() {
    let two = json!([{"op":"name","name":"Rate","area":[5,1,5,1]},{"op":"addSheet","name":"Two"}]);
    let source = steps(&sales(), "Data", two).unwrap();
    let all = json!([{"op":"insertRow","at":2},{"op":"hideSheet","name":"Two"}]);
    let files = super::advanced_tests::parts_of(&steps(&source, "Data", all).unwrap());
    assert!(files[INDEX].contains("'Data'!$A$6"), "{}", files[INDEX]);
    assert!(files[INDEX].contains(r#"state="hidden""#));
}
#[test]
fn a_group_of_slicers_goes_as_a_whole_and_a_name_of_the_person_stays() {
    let mut files = super::advanced_tests::parts_of(&sliced());
    let drawing = files.get_mut("xl/drawings/drawing1.xml").unwrap();
    // Excel puts the group itself beside a shape for older programs.
    *drawing = drawing
        .replace(
            "<xdr:grpSp><xdr:grpSpPr/>",
            r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice Requires="sle15"><xdr:grpSp><xdr:grpSpPr/><xdr:grpSp><xdr:grpSpPr/>"#,
        )
        .replace(
            "<xdr:cxnSp/></xdr:grpSp>",
            "</xdr:grpSp></xdr:grpSp></mc:Choice><mc:Fallback><xdr:sp/></mc:Fallback></mc:AlternateContent>",
        );
    let index = files.get_mut(INDEX).unwrap();
    *index = index.replace(
        r#"<definedName name="Slicer_Region">#N/A<"#,
        r#"<definedName name="Slicer_Region">Data!$A$2<"#,
    );
    let files: Vec<_> = files.into_iter().map(|(n, t)| (n, t.into_bytes())).collect();
    let source = crate::ooxml::package(&files).unwrap();
    whole(&source);
    let gone = steps(&source, "Data", json!([{"op":"dropTable","table":"Sales"}])).unwrap();
    whole(&gone);
    let files = super::advanced_tests::parts_of(&gone);
    let drawing = &files["xl/drawings/drawing1.xml"];
    assert_eq!(drawing.matches("<xdr:twoCellAnchor>").count(), 1);
    assert!(!drawing.contains("grpSp") && drawing.contains(r#"name="More""#));
    assert!(files[INDEX].contains(">Data!$A$2<") && !files[INDEX].contains(r#""Slicer_Name""#));
}
#[test]
fn a_column_with_a_slicer_stays_in_its_table() {
    let source = sliced();
    let sized = |file: &[u8], columns: [usize; 2]| {
        let area = [1, columns[0], 4, columns[1]];
        steps(file, "Data", json!([{"op":"changeTable","table":"Sales","area":area}]))
    };
    let refused = sized(&source, [2, 3]).map(|_| ()).unwrap_err();
    assert!(refused.to_string().contains("slicer"));
    whole(&sized(&source, [1, 2]).unwrap());
}
#[test]
fn the_query_of_a_linked_table_goes_with_it() {
    let source = made(&sales(), [1, 1, 4, 3], json!({"name":"Sales"})).unwrap();
    let office = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let relation = |id: &str, kind: &str, target: &str| {
        format!(r#"<Relationship Id="{id}" Type="{office}/{kind}" Target="{target}"/>"#)
    };
    let kind = "application/vnd.openxmlformats-officedocument.spreadsheetml";
    let query = |n: usize| {
        format!(
            r#"<queryTable xmlns="{NS}" name="ExternalData_{n}" connectionId="1" autoFormatId="16"><queryTableRefresh nextId="4"/></queryTable>"#
        )
    };
    let list = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{}</Relationships>"#,
        relation("rId1", "queryTable", "../queryTables/queryTable1.xml")
    );
    let source = with(
        &source,
        &[
            (
                TYPES,
                "</Types>",
                &format!(
                    r#"<Override PartName="/xl/queryTables/queryTable1.xml" ContentType="{kind}.queryTable+xml"/><Override PartName="/xl/queryTables/queryTable2.xml" ContentType="{kind}.queryTable+xml"/><Override PartName="/xl/connections.xml" ContentType="{kind}.connections+xml"/>"#
                ),
            ),
            (
                "xl/_rels/workbook.xml.rels",
                "</Relationships>",
                &relation("rC", "connections", "connections.xml"),
            ),
            // Cells that are filled without a table have a query of their own.
            (
                "xl/worksheets/_rels/sheet1.xml.rels",
                "</Relationships>",
                &relation("rQ", "queryTable", "../queryTables/queryTable2.xml"),
            ),
            (
                INDEX,
                "<calcPr",
                r#"<definedNames><definedName name="ExternalData_1" localSheetId="0" hidden="1">Data!$A$1:$C$4</definedName><definedName name="ExternalData_2" localSheetId="0" hidden="1">Data!$A$6:$C$6</definedName></definedNames>"#,
            ),
            (
                "xl/tables/table1.xml",
                r#"totalsRowShown="0""#,
                r#"tableType="queryTable" "#,
            ),
        ],
        &[
            ("xl/tables/_rels/table1.xml.rels", &list),
            ("xl/queryTables/queryTable1.xml", &query(1)),
            ("xl/queryTables/queryTable2.xml", &query(2)),
            (
                "xl/connections.xml",
                &format!(
                    r#"<connections xmlns="{NS}"><connection id="1" name="Orders" type="5" refreshedVersion="8"/></connections>"#
                ),
            ),
        ],
    );
    whole(&source);
    assert_eq!(store(&source).aside_summary(&[])["tables"]["list"][0]["linked"], true);
    let gone = steps(&source, "Data", json!([{"op":"dropTable","table":"Sales"}])).unwrap();
    whole(&gone);
    let files = super::advanced_tests::parts_of(&gone);
    let queries: Vec<_> = files.keys().filter(|n| n.contains("queryTable")).collect();
    assert_eq!(queries, ["xl/queryTables/queryTable2.xml"]);
    assert!(!files.keys().any(|n| n.starts_with("xl/tables/")));
    // The connection belongs to the workbook, and the other cells still use it.
    assert_eq!(
        files["xl/connections.xml"],
        super::advanced_tests::parts_of(&source)["xl/connections.xml"]
    );
    assert!(!files[INDEX].contains("ExternalData_1") && files[INDEX].contains("ExternalData_2"));
    assert_eq!(store(&gone).value(1, 0), "Ann");
}
