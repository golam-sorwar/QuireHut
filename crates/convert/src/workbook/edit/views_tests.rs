use super::advanced_tests::{parts_of, steps};
use super::*;
use crate::{ooxml::package, workbook::store::Store};

const ID: &str = "{0A1B2C3D-1111-4222-8333-ABCDEF012345}";
const OTHER: &str = "{FA1B2C3D-1111-4222-8333-ABCDEF012345}";
const PART: &str = "xl/namedSheetViews/namedSheetView1.xml";
const SHEET: &str = "xl/worksheets/sheet1.xml";

fn book() -> Vec<u8> {
    from_text(
        b"City,Amount,Day\nRome,10,x\nBerlin,20,y\nrome,30,z\n",
        "csv",
        &Default::default(),
    )
    .unwrap()
}
fn store(bytes: &[u8]) -> Store {
    Store::open(Cursor::new(bytes.to_vec()), "a.xlsx", "Data", &Default::default()).unwrap()
}
fn view(id: &str, name: &str) -> Value {
    json!({"op":"view","id":id,"name":name,"view":{"area":[1,1,4,3],
        "filters":[{"col":1,"op":"any","values":["Rome","Köln & \"<x>\"",""],"days":["2024-03","2024-03-15"]},
                   {"col":2,"op":"greater","value":"5"},{"col":2,"op":"less","value":"25.5"},
                   {"col":3,"op":"contains","value":"a*b~"}],
        "sort":[{"col":2,"desc":true},{"col":1}]}})
}
fn views(bytes: &[u8]) -> Value {
    store(bytes).aside_summary(&[])["views"].clone()
}
fn changed(bytes: &[u8], step: Value) -> Result<Vec<u8>> {
    steps(bytes, "Data", json!([step]))
}
#[test]
fn a_view_is_written_as_excel_writes_it_and_read_again() {
    let source = book();
    let made = changed(&source, view(ID, "North")).unwrap();
    let parts = parts_of(&made);
    let filter = "{F5E4D3C2-1111-4222-8333-ABCDEF012345}";
    let sheet = &parts[SHEET];
    assert!(
        sheet.contains(&format!(r#"<autoFilter ref="A1:C4" xr:uid="{filter}"/>"#)),
        "{sheet}"
    );
    assert!(sheet.contains(r#"mc:Ignorable="xr""#));
    let xml = &parts[PART];
    for said in [
        &*format!(r#"<nsvFilter filterId="{filter}" ref="A1:C4" tableId="0">"#),
        &format!(r#"name="North" id="{ID}""#),
        r#"<x:filters blank="1"><x:filter val="Rome"/>"#,
        r#"<x:dateGroupItem year="2024" month="3" dateTimeGrouping="month"/>"#,
        r#"<x:customFilters and="1"><x:customFilter operator="greaterThan" val="5"/>"#,
        r#"<x:customFilter val="*a~*b~~*"/>"#,
        r#"<sortRule colId="1"><sortCondition descending="1" ref="B2:B4"/></sortRule>"#,
    ] {
        assert!(xml.contains(said), "{said}\n{xml}");
    }
    let types = &parts["[Content_Types].xml"];
    assert!(types.contains("application/vnd.ms-excel.namedsheetviews+xml"));
    assert!(parts["xl/worksheets/_rels/sheet1.xml.rels"]
        .contains(r#"Type="http://schemas.microsoft.com/office/2019/04/relationships/namedSheetView""#));
    let seen = views(&made);
    assert_eq!(seen["more"], 0);
    assert_eq!(seen["list"][0]["name"], "North");
    assert_eq!(
        seen["list"][0]["sort"],
        json!([{"col":2,"desc":true},{"col":1,"desc":false}])
    );
    let mut filters = view(ID, "")["view"]["filters"].clone();
    // An empty value is written apart from the others.
    filters[0]["values"] = json!(["Rome", "Köln & \"<x>\"", ""]);
    assert_eq!(seen["list"][0]["filters"], filters);
    // The cells are as they were.
    let cells = |b: &[u8]| {
        parts_of(b)[SHEET]
            .split_once("<sheetData")
            .unwrap()
            .1
            .split_once("</sheetData")
            .unwrap()
            .0
            .to_owned()
    };
    assert_eq!(cells(&source), cells(&made));
}
#[test]
fn views_are_renamed_changed_and_deleted_without_a_trace() {
    let source = book();
    let two = steps(&source, "Data", json!([view(ID, "North"), view(OTHER, "South")])).unwrap();
    assert_eq!(views(&two)["list"].as_array().unwrap().len(), 2);
    let named = changed(&two, json!({"op":"view","id":ID,"name":"East & West"})).unwrap();
    assert_eq!(views(&named)["list"][0]["name"], "East & West");
    assert_eq!(views(&named)["list"][0]["filters"], views(&two)["list"][0]["filters"]);
    assert!(changed(&two, json!({"op":"view","id":ID,"name":"SOUTH"})).is_err());
    let mut other = view(ID, "North");
    other["view"]["filters"] = json!([{"col":1,"op":"empty"}]);
    let next = changed(&two, other).unwrap();
    assert_eq!(views(&next)["list"][0]["filters"], json!([{"col":1,"op":"empty"}]));
    assert_eq!(views(&next)["list"][1], views(&two)["list"][1]);
    let one = changed(&two, json!({"op":"view","id":ID})).unwrap();
    assert_eq!(views(&one)["list"][0]["name"], "South");
    let none = changed(&one, json!({"op":"view","id":OTHER})).unwrap();
    let parts = parts_of(&none);
    assert!(!parts.contains_key(PART));
    assert!(!parts["[Content_Types].xml"].contains("namedsheetviews"));
    assert!(!parts["xl/worksheets/_rels/sheet1.xml.rels"].contains("namedSheetView"));
}
#[test]
fn a_view_that_cannot_be_written_is_refused() {
    let source = book();
    let bad = |change: &dyn Fn(&mut Value)| {
        let mut step = view(ID, "North");
        change(&mut step);
        assert!(changed(&source, step.clone()).is_err(), "{step}");
    };
    bad(&|s| s["id"] = json!("{0a1b2c3d-1111-4222-8333-abcdef012345}"));
    bad(&|s| s["id"] = json!("\"/><x"));
    bad(&|s| s["name"] = json!(" North"));
    bad(&|s| s["name"] = json!("x".repeat(65)));
    bad(&|s| s["name"] = Value::Null);
    bad(&|s| s["view"]["area"] = json!([4, 1, 4, 3]));
    bad(&|s| s["view"]["filters"][0]["col"] = json!(4));
    bad(&|s| s["view"]["filters"][0]["days"] = json!(["2024-13"]));
    bad(&|s| s["view"]["filters"][0]["values"] = json!(["a\nb"]));
    bad(&|s| s["view"]["filters"][1]["value"] = json!("NaN"));
    bad(&|s| s["view"]["filters"][1]["op"] = json!("colour"));
    bad(&|s| s["view"]["filters"][3]["col"] = json!(2));
    bad(&|s| s["view"]["sort"][0]["col"] = json!(9));
    assert!(changed(&source, json!({"op":"view","id":ID})).is_err());
}
/// The workbook with a view that another program wrote.
fn foreign(inner: &str) -> Vec<u8> {
    let made = changed(&book(), view(ID, "North")).unwrap();
    let parts = parts_of(&made).into_iter().map(|(name, text)| {
        let text = match name.as_str() {
            PART => text.replace("</namedSheetViews>", &format!("{inner}</namedSheetViews>")),
            _ => text,
        };
        (name, text.into_bytes())
    });
    package(&parts.collect::<Vec<_>>()).unwrap()
}
#[test]
fn views_that_only_excel_can_show_are_counted_and_keep_their_bytes() {
    let space = r#"xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#;
    let wrap = |body: &str| {
        format!(
            r#"<namedSheetView {space} name="Top" id="{OTHER}"><nsvFilter filterId="{ID}" ref="A1:C4" tableId="0">{body}</nsvFilter></namedSheetView>"#
        )
    };
    let column = |body: &str| {
        wrap(&format!(
            r#"<columnFilter colId="1"><filter colId="1">{body}</filter></columnFilter>"#
        ))
    };
    for inner in [
        column(r#"<x:top10 val="3"/>"#),
        column(r#"<x:dynamicFilter type="aboveAverage"/>"#),
        column(r#"<x:customFilters><x:customFilter val="a"/><x:customFilter val="b"/></x:customFilters>"#),
        column(
            r#"<x:filters><x:dateGroupItem year="2024" month="3" day="1" hour="5" dateTimeGrouping="hour"/></x:filters>"#,
        ),
        wrap(r#"<columnFilter colId="1"><dxf/></columnFilter>"#),
        wrap(
            r#"<sortRules><sortRule colId="1"><sortCondition sortBy="cellColor" ref="B2:B4"/></sortRule></sortRules>"#,
        ),
        column(r#"<x:filters><x:filter val="a"/></x:filters>"#).replace(r#"tableId="0""#, r#"tableId="7""#),
        column(r#"<x:filters><x:filter val="a"/></x:filters>"#).replace(r#"colId="1""#, r#"colId="99999999""#),
    ] {
        let file = foreign(&inner);
        let seen = views(&file);
        assert_eq!(
            (seen["more"].as_u64(), seen["list"].as_array().unwrap().len()),
            (Some(1), 1),
            "{inner}"
        );
        let next = changed(&file, json!({"op":"view","id":ID,"name":"Other"})).unwrap();
        assert!(parts_of(&next)[PART].contains(&inner));
        let next = changed(&file, json!({"op":"view","id":ID})).unwrap();
        assert!(parts_of(&next)[PART].contains(&inner));
    }
}
#[test]
fn views_follow_their_columns_and_rows() {
    let made = changed(&book(), view(ID, "North")).unwrap();
    let after = |step: Value| {
        // What is told while the change is not saved yet is what the saved file says.
        let mut live = store(&made);
        live.apply_live_layout(std::slice::from_ref(&step)).unwrap();
        let shown = live.aside_summary(&[])["views"].clone();
        let saved = changed(&made, step.clone()).unwrap();
        assert_eq!(shown, views(&saved), "{step}");
        (shown["list"][0].clone(), parts_of(&saved))
    };
    let (seen, parts) = after(json!({"op":"insertColumn","at":2}));
    assert_eq!(seen["filters"][1]["col"], 3);
    assert_eq!(seen["sort"][0]["col"], 3);
    assert!(parts[PART].contains(r#"ref="A1:D4""#) && parts[PART].contains(r#"ref="C2:C4""#));
    assert!(parts[SHEET].contains(r#"<autoFilter ref="A1:D4""#));
    let (seen, _) = after(json!({"op":"deleteColumn","at":2}));
    assert_eq!(seen["filters"].as_array().unwrap().len(), 2);
    assert_eq!(seen["sort"], json!([{"col":1,"desc":false}]));
    let (seen, _) = after(json!({"op":"moveColumn","at":1,"to":3}));
    assert_eq!(
        seen["filters"][0]["col"].as_u64().unwrap() + seen["sort"][1]["col"].as_u64().unwrap(),
        6
    );
    let (_, parts) = after(json!({"op":"insertRow","at":3}));
    assert!(parts[PART].contains(r#"ref="A1:C5""#) && parts[PART].contains(r#"ref="B2:B5""#));
    let (_, parts) = after(json!({"op":"moveRow","at":2,"to":4}));
    assert!(parts[PART].contains(r#"ref="A1:C4""#) && parts[PART].contains(r#"ref="B2:B4""#));
    assert!(changed(&made, json!({"op":"deleteRow","at":1})).is_err());
}
#[test]
fn a_filter_of_the_sheet_follows_its_columns() {
    let parts = parts_of(&book()).into_iter().map(|(name, text)| {
        let text = match name.as_str() {
            SHEET => text.replace(
                "</sheetData>",
                r#"</sheetData><autoFilter ref="A1:C4"><filterColumn colId="1"><filters><filter val="20"/></filters></filterColumn></autoFilter>"#,
            ),
            _ => text,
        };
        (name, text.into_bytes())
    });
    let file = package(&parts.collect::<Vec<_>>()).unwrap();
    let next = changed(&file, json!({"op":"insertColumn","at":1})).unwrap();
    assert!(parts_of(&next)[SHEET].contains(r#"<autoFilter ref="B1:D4"><filterColumn colId="1">"#));
    let next = changed(&file, json!({"op":"insertColumn","at":2})).unwrap();
    assert!(parts_of(&next)[SHEET].contains(r#"<autoFilter ref="A1:D4"><filterColumn colId="2">"#));
    let next = changed(&file, json!({"op":"deleteColumn","at":2})).unwrap();
    assert!(parts_of(&next)[SHEET].contains(r#"<autoFilter ref="A1:B4"></autoFilter>"#));
    // Its rows are hidden already, so another view does not fit beside it.
    assert!(changed(&file, view(ID, "North")).is_err());
}
