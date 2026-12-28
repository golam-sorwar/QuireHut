//! Charts and comments as other programs write them.
use super::advanced_tests::{parts_of, steps};
use super::*;
use crate::workbook::store::Store;

const D: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
fn store(bytes: &[u8]) -> Store {
    Store::open(Cursor::new(bytes.to_vec()), "a.xlsx", "Data", &Default::default()).unwrap()
}
fn look() -> Value {
    json!({"kind":"Column","title":"Sales","firstRow":1,"lastRow":3,"firstColumn":1,"lastColumn":2,"names":true,"labels":true})
}
/// A workbook with one chart and one comment.
fn made() -> Vec<u8> {
    let source = from_text(b"Month,Sales\nJan,10\nFeb,20\n", "csv", &Default::default()).unwrap();
    let place = json!({"row":2,"column":5,"width":480,"height":288});
    let note = json!({"op":"note","firstRow":2,"lastRow":2,"firstColumn":1,"lastColumn":1,"text":"First"});
    steps(
        &source,
        "Data",
        json!([{"op":"chart","id":1,"place":place,"look":look()}, note]),
    )
    .unwrap()
}
fn rewritten(bytes: &[u8], change: impl Fn(&str, String) -> String) -> Vec<u8> {
    let parts = parts_of(bytes).into_iter();
    let parts = parts.map(|(name, text)| (name.clone(), change(&name, text).into_bytes()));
    package(&parts.collect::<Vec<_>>()).unwrap()
}
fn chart(id: usize, more: Value) -> Value {
    let mut step = json!({"op":"chart","id":id});
    for (k, v) in more.as_object().unwrap() {
        step[k] = v.clone();
    }
    json!([step])
}
#[test]
fn a_chart_over_tall_rows_keeps_its_size_when_it_moves() {
    let tall = rewritten(&made(), |name, text| match name {
        "xl/worksheets/sheet1.xml" => {
            let rows: String = (4..=9)
                .map(|r| format!(r#"<row r="{r}" ht="60" customHeight="1"/>"#))
                .collect();
            text.replace("</sheetData>", &(rows + r#"<row r="10" hidden="1"/></sheetData>"#))
                .replace("<sheetData>", r#"<sheetFormatPr defaultRowHeight="12"/><sheetData>"#)
        }
        "xl/drawings/drawing1.xml" => {
            let (a, rest) = text.split_once("<xdr:ext ").unwrap();
            let (_, b) = rest.split_once("/>").unwrap();
            let to = "<xdr:to><xdr:col>9</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>11</xdr:row><xdr:rowOff>95250</xdr:rowOff></xdr:to>";
            format!("{a}{to}{b}").replace("oneCellAnchor", "twoCellAnchor")
        }
        _ => text,
    });
    let place = store(&tall).charts()[0]["place"].clone();
    // Two rows of 16 pixels, six of 80, a hidden one, one more of 16, and 10 pixels of the next.
    assert_eq!(place["height"], 2. * 16. + 6. * 80. + 16. + 10.);
    let mut to = place.clone();
    to["row"] = json!(20);
    let moved = steps(&tall, "Data", chart(1, json!({"place":to}))).unwrap();
    assert_eq!(store(&moved).charts()[0]["place"], to);
}
#[test]
fn a_chart_with_the_number_0_can_be_moved_and_removed() {
    let zero = rewritten(&made(), |name, text| match name {
        "xl/drawings/drawing1.xml" => text.replace(r#"cNvPr id="1""#, r#"cNvPr id="0""#),
        _ => text,
    });
    assert_eq!(store(&zero).charts()[0]["id"], 0);
    let to = json!({"row":9,"column":2,"x":0.0,"y":0.0,"width":300.0,"height":200.0});
    assert!(chart_checked(&chart(0, json!({"place":to}))[0]).is_ok());
    let moved = steps(&zero, "Data", chart(0, json!({"place":to}))).unwrap();
    assert_eq!(store(&moved).charts()[0]["place"], to);
    let gone = steps(&zero, "Data", chart(0, json!({}))).unwrap();
    assert!(store(&gone).charts().is_empty());
    // A new one never gets it, because some programs take it for none.
    assert!(steps(&gone, "Data", chart(0, json!({"place":to,"look":look()}))).is_err());
}
#[test]
fn a_new_chart_gets_a_number_that_nothing_on_the_drawing_has() {
    let full = rewritten(&made(), |name, text| match name {
        "xl/drawings/drawing1.xml" => {
            let (a, b) = text.split_once("<xdr:oneCellAnchor>").unwrap();
            let anchor = b.split_once("</xdr:wsDr>").unwrap().0;
            let more = |n: usize| {
                format!(
                    "<xdr:oneCellAnchor>{}",
                    anchor.replace(r#"id="1""#, &format!(r#"id="{n}""#))
                )
            };
            let picture = r#"<xdr:oneCellAnchor><xdr:pic><xdr:nvPicPr><xdr:cNvPr id="90" name="Logo"/></xdr:nvPicPr></xdr:pic></xdr:oneCellAnchor>"#;
            let all: String = (1..=70).map(more).collect();
            format!("{a}{all}{picture}</xdr:wsDr>")
        }
        _ => text,
    });
    let s = store(&full);
    assert_eq!((s.charts().len(), s.drawn()), (64, 90));
}
/// A drawing without a prefix, and comments that name their spaces in each shape.
fn plain() -> Vec<u8> {
    rewritten(&made(), |name, text| match name {
        "xl/drawings/drawing1.xml" => text.replace("xmlns:xdr=", "xmlns=").replace("xdr:", ""),
        "xl/drawings/vmlDrawing1.vml" => {
            let vml = "urn:schemas-microsoft-com:vml";
            let office = "urn:schemas-microsoft-com:office:office";
            let excel = "urn:schemas-microsoft-com:office:excel";
            format!(
                r##"<xml><ns2:shapetype xmlns:ns2="{vml}" id="_x0000_t202" coordsize="21600,21600"/><ns0:shape xmlns:ns0="{vml}" xmlns:ns1="{office}" type="#_x0000_t202" ns1:insetmode="auto" id="_x0000_s1026"><ns2:ClientData xmlns:ns2="{excel}" ObjectType="Note"><ns2:AutoFill>False</ns2:AutoFill><ns2:Row>1</ns2:Row><ns2:Column>0</ns2:Column></ns2:ClientData></ns0:shape></xml>"##
            )
        }
        _ => text,
    })
}
#[test]
fn charts_of_a_drawing_without_a_prefix_can_be_moved_and_joined() {
    let plain = plain();
    let to = json!({"row":9,"column":2,"x":1.0,"y":2.0,"width":480.0,"height":288.0});
    let moved = steps(&plain, "Data", chart(1, json!({"place":to}))).unwrap();
    assert_eq!(store(&moved).charts()[0]["place"], to);
    let both = steps(&moved, "Data", chart(2, json!({"place":to,"look":look()}))).unwrap();
    let both = steps(&both, "Data", json!([{"op":"insertRow","at":1}])).unwrap();
    let mut next = to.clone();
    next["row"] = json!(30);
    // Also the one that was added, which names the space itself.
    let both = steps(&both, "Data", chart(2, json!({"place":next}))).unwrap();
    let rows: Vec<_> = store(&both)
        .charts()
        .iter()
        .map(|c| c["place"]["row"].clone())
        .collect();
    assert_eq!(rows, [10, 30]);
    let xml = &parts_of(&both)["xl/drawings/drawing1.xml"];
    let doc = tree(xml).unwrap();
    let known = doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "from");
    assert!(known.clone().count() == 2 && known.into_iter().all(|n| n.tag_name().namespace() == Some(D)));
}
#[test]
fn comments_that_name_their_spaces_in_each_shape_can_be_changed() {
    let plain = plain();
    let note = |row: usize, text: &str| json!({"op":"note","firstRow":row,"lastRow":row,"firstColumn":1,"lastColumn":1,"text":text});
    let made = steps(
        &plain,
        "Data",
        json!([note(3, "Second"), note(2, "Changed"), {"op":"insertRow","at":1}]),
    )
    .unwrap();
    let s = store(&made);
    assert_eq!((s.comment(2, 0), s.comment(3, 0)), (Some("Changed"), Some("Second")));
    let xml = &parts_of(&made)["xl/drawings/vmlDrawing1.vml"];
    let doc = tree(xml).unwrap();
    let shapes: Vec<_> = doc
        .root_element()
        .children()
        .filter(|n| n.tag_name().name() == "shape")
        .collect();
    assert_eq!(shapes.len(), 2);
    assert!(shapes
        .iter()
        .all(|s| s.tag_name().namespace() == Some("urn:schemas-microsoft-com:vml")));
    let gone = steps(&made, "Data", json!([note(3, "")])).unwrap();
    assert_eq!(store(&gone).comment(2, 0), None);
}
