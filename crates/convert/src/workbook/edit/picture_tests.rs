//! Pictures as other programs write them, and new ones.
use super::*;
use crate::workbook::store::Store;
use std::sync::Arc;

const D: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
type Parts = BTreeMap<String, Vec<u8>>;
fn parts(bytes: &[u8]) -> Parts {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut out = Parts::new();
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        let mut data = vec![];
        f.read_to_end(&mut data).unwrap();
        let name = f.name().unwrap().into_owned();
        out.insert(name, data);
    }
    out
}
fn packed(parts: &Parts) -> Vec<u8> {
    package(&parts.iter().map(|(n, d)| (n.clone(), d.clone())).collect::<Vec<_>>()).unwrap()
}
fn text(parts: &Parts, name: &str) -> String {
    String::from_utf8(parts[name].clone()).unwrap()
}
fn png(shade: u8) -> Vec<u8> {
    let mut out = Cursor::new(vec![]);
    let own = image::RgbImage::from_pixel(40, 20, image::Rgb([shade, 0, 0]));
    own.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}
fn run(bytes: &[u8], steps: Value, media: &Media) -> Result<Vec<u8>> {
    let dir = tempfile::tempdir()?;
    let out = dir.path().join("copy.xlsx");
    let params = json!({"sheet":"Data","steps":steps,"edits":[]});
    prepare_with(bytes, "a.xlsx", &params, None, media.clone(), Some(&out))?;
    Ok(std::fs::read(out)?)
}
fn listed(bytes: &[u8]) -> Vec<Value> {
    let store = Store::open(Cursor::new(bytes.to_vec()), "a.xlsx", "Data", &Default::default()).unwrap();
    store.pictures().0.to_vec()
}
fn plain() -> Vec<u8> {
    from_text(b"Month,Sales\nJan,10\nFeb,20\n", "csv", &Default::default()).unwrap()
}
const NEW: &str = "0123456789abcdef0123456789abcdef";
fn place(row: i64) -> Value {
    json!({"from":[row,1,9525,9525],"to":[row,2,95250,19050],"size":[400_000,100_000]})
}
fn pic(id: usize, blip: &str) -> String {
    format!(
        r#"<xdr:pic><xdr:nvPicPr><xdr:cNvPr id="{id}" name="Logo {id}" descr="Our &amp; logo"/><xdr:cNvPicPr/></xdr:nvPicPr><xdr:blipFill><a:blip {blip}/><a:srcRect l="25000"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill><xdr:spPr><a:xfrm rot="5400000"><a:off x="0" y="0"/><a:ext cx="1" cy="2"/></a:xfrm></xdr:spPr></xdr:pic>"#
    )
}
/// Pictures of every form: two that use one file, one of an unknown kind, a linked one, a group and one beside cells.
fn foreign() -> Vec<u8> {
    let media = Media::from([(NEW.into(), Arc::new(png(1)))]);
    let step = json!([{"op":"picture","id":1,"place":place(1),"text":"","source":NEW}]);
    let mut p = parts(&run(&plain(), step, &media).unwrap());
    let from = r#"<xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>1</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>"#;
    let to = from.replace("from", "to").replace(">1<", ">3<");
    let two = |inner: String| format!("<xdr:twoCellAnchor>{from}{to}{inner}<xdr:clientData/></xdr:twoCellAnchor>");
    let one = |inner: String| {
        format!(
            r#"<xdr:oneCellAnchor>{from}<xdr:ext cx="500000" cy="250000"/>{inner}<xdr:clientData/></xdr:oneCellAnchor>"#
        )
    };
    let all = [
        two(pic(2, r#"r:embed="a""#)),
        one(pic(3, r#"r:embed="b""#)),
        two(pic(4, r#"r:embed="c""#)),
        two(pic(5, r#"r:link="d""#)),
        two(format!(
            r#"<xdr:grpSp><xdr:nvGrpSpPr><xdr:cNvPr id="6" name="Group" descr="Two logos"/></xdr:nvGrpSpPr>{}</xdr:grpSp>"#,
            pic(7, r#"r:embed="a""#)
        )),
        format!(
            r#"<xdr:absoluteAnchor><xdr:pos x="0" y="0"/><xdr:ext cx="9525" cy="9525"/>{}<xdr:clientData/></xdr:absoluteAnchor>"#,
            pic(8, r#"r:embed="a""#)
        ),
        two(r#"<xdr:sp><xdr:nvSpPr><xdr:cNvPr id="9" name="Box"/></xdr:nvSpPr></xdr:sp>"#.into()),
    ];
    let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    p.insert(
        "xl/drawings/drawing1.xml".into(),
        format!(
            r#"<xdr:wsDr xmlns:xdr="{D}" xmlns:a="{A}" xmlns:r="{rel}">{}</xdr:wsDr>"#,
            all.join("\n")
        )
        .into_bytes(),
    );
    let link = |id: &str, to: &str| format!(r#"<Relationship Id="{id}" Type="{rel}/image" Target="{to}"/>"#);
    p.insert(
        "xl/drawings/_rels/drawing1.xml.rels".into(),
        format!(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{}{}{}{}</Relationships>"#,
            link("a", "../media/image1.png"),
            link("b", "../media/image1.png"),
            link("c", "../media/image2.emf"),
            link("d", "file:///C:/secret.png").replace("/>", r#" TargetMode="External"/>"#),
        )
        .into_bytes(),
    );
    p.insert("xl/media/image2.emf".into(), vec![1, 0, 0, 0]);
    let types = text(&p, TYPES_PART);
    let types = types.replace(
        "</Types>",
        r#"<Default Extension="emf" ContentType="image/x-emf"/></Types>"#,
    );
    p.insert(TYPES_PART.into(), types.into_bytes());
    packed(&p)
}
const TYPES_PART: &str = "[Content_Types].xml";

#[test]
fn a_new_picture_is_written_once_with_exactly_its_bytes() {
    let source = plain();
    let (one, two) = (Arc::new(png(200)), "f".repeat(32));
    let jpeg = {
        let mut out = Cursor::new(vec![]);
        let own = image::RgbImage::from_pixel(8, 8, image::Rgb([9, 9, 9]));
        own.write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
        Arc::new(out.into_inner())
    };
    let media = Media::from([(NEW.into(), one.clone()), (two.clone(), jpeg.clone())]);
    let step = |id: usize, source: &str| json!({"op":"picture","id":id,"place":place(id as i64),"text":"A \"red\" & <flat> box","source":source});
    let saved = run(&source, json!([step(1, NEW), step(2, NEW), step(3, &two)]), &media).unwrap();
    let (old, new) = (parts(&source), parts(&saved));
    assert_eq!(new["xl/media/image1.png"], *one);
    assert_eq!(new["xl/media/image2.jpeg"], *jpeg);
    assert_eq!(new.keys().filter(|n| n.contains("media")).count(), 2);
    // Every change asks Excel to calculate again when it opens the file, and nothing else in this part is new.
    let index = |p: &Parts| {
        let text = text(p, "xl/workbook.xml");
        let doc = roxmltree::Document::parse(&text).unwrap();
        let calc = doc
            .descendants()
            .find(|n| n.has_tag_name((NS, "calcPr")))
            .map(|n| n.range());
        calc.map_or(text.clone(), |r| text[..r.start].to_owned() + &text[r.end..])
    };
    assert_eq!(index(&old), index(&new));
    let touched = ["xl/worksheets/sheet1.xml", "xl/workbook.xml", TYPES_PART];
    for (name, data) in old.iter().filter(|(n, _)| !touched.contains(&n.as_str())) {
        assert!(new[name] == *data, "{name}");
    }
    assert!(text(&new, TYPES_PART).contains(r#"Extension="png""#));
    let list = listed(&saved);
    assert_eq!(list.len(), 3);
    for (i, p) in list.iter().enumerate() {
        assert_eq!(
            (p["editable"].as_bool(), p["state"].as_str()),
            (Some(true), Some("shown"))
        );
        assert_eq!(p["text"], "A \"red\" & <flat> box");
        assert_eq!(p["place"]["from"], place(i as i64 + 1)["from"]);
        assert_eq!(p["place"]["to"], place(i as i64 + 1)["to"]);
    }
    // Without its bytes nothing is saved, and a trial says that the rest is right.
    let none = Media::default();
    assert!(run(&source, json!([step(1, NEW)]), &none).is_err());
    let params = json!({"sheet":"Data","steps":[step(1, NEW)],"edits":[]});
    prepare_with(&source, "a.xlsx", &params, None, none, None).unwrap();
    // The number is taken.
    assert!(run(&saved, json!([step(1, NEW)]), &media).is_err());
}
#[test]
fn every_form_of_picture_is_listed_and_only_simple_ones_can_be_changed() {
    let bytes = foreign();
    let list = listed(&bytes);
    let say = |p: &Value| {
        (
            p["id"].as_u64().unwrap(),
            p["state"].as_str().unwrap().to_owned(),
            p["editable"] == true,
        )
    };
    let found: Vec<_> = list.iter().map(say).collect();
    let want = [
        (2, "shown", true),
        (3, "shown", true),
        (4, "other", true),
        (5, "linked", false),
        (6, "group", false),
        (8, "shown", false),
    ];
    assert_eq!(found, want.map(|(id, state, own)| (id, state.to_owned(), own)));
    assert_eq!(list[0]["text"], "Our & logo");
    assert_eq!(list[0]["turn"], 90.);
    assert_eq!(list[0]["cut"], json!([0.25, 0., 0., 0.]));
    assert_eq!(list[4]["text"], "Two logos");
    for id in [5, 6, 7, 8, 9, 77] {
        for more in [json!({"gone":true}), json!({"text":"x"})] {
            let mut step = json!({"op":"picture","id":id});
            step.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            // One that lies beside the cells can be described and removed, but the page does not offer it.
            if id != 8 {
                assert!(run(&bytes, json!([step]), &Media::default()).is_err(), "{id}");
            }
        }
    }
}
#[test]
fn a_change_touches_only_the_picture_it_is_for() {
    let bytes = foreign();
    let old = parts(&bytes);
    let mut place = listed(&bytes)[1]["place"].clone();
    (place["from"], place["size"]) = (json!([5, 3, 100, 200]), json!([600_000, 300_000]));
    let step = json!([{"op":"picture","id":3,"place":place,"text":"New"}]);
    let saved = run(&bytes, step, &Media::default()).unwrap();
    let new = parts(&saved);
    let name = "xl/drawings/drawing1.xml";
    for (part, data) in old.iter().filter(|(n, _)| *n != name) {
        assert!(new[part] == *data, "{part}");
    }
    let (a, b) = (text(&old, name), text(&new, name));
    let (a, b): (Vec<_>, Vec<_>) = (a.lines().collect(), b.lines().collect());
    assert_eq!(a.len(), b.len());
    for (i, (a, b)) in a.iter().zip(&b).enumerate() {
        assert_eq!(a == b, i != 1, "{i}");
    }
    let now = &listed(&saved)[1];
    assert_eq!((&now["place"], now["text"].as_str()), (&place, Some("New")));
    assert!(b[1].contains(r#"rot="5400000""#) && b[1].contains(r#"<a:ext cx="600000" cy="300000"/>"#));
}
#[test]
fn the_file_of_a_removed_picture_goes_only_when_nothing_uses_it() {
    let bytes = foreign();
    let gone =
        |bytes: &[u8], id: usize| run(bytes, json!([{"op":"picture","id":id,"gone":true}]), &Media::default()).unwrap();
    let one = gone(&bytes, 4);
    assert!(!parts(&one).contains_key("xl/media/image2.emf"));
    // The relationship b goes, but a still leads to the same file.
    let two = parts(&gone(&one, 3));
    assert!(two.contains_key("xl/media/image1.png"));
    assert!(!text(&two, "xl/drawings/_rels/drawing1.xml.rels").contains(r#""b""#));
    let three = gone(&packed(&two), 2);
    assert!(parts(&three).contains_key("xl/media/image1.png"));
    assert_eq!(listed(&three).len(), 3);
}
#[test]
fn a_picture_follows_the_rows_and_columns_under_it() {
    let follow = |how: &str, step: Value| {
        let picture = json!({"op":"picture","id":1,"place":{"from":[3,2,50,60],"to":[6,4,70,80],"how":how}});
        let next = shift_overlay_step(&picture, &step, "Data").unwrap().unwrap();
        serde_json::from_value::<([i64; 4], [i64; 4])>(json!([next["place"]["from"], next["place"]["to"]])).unwrap()
    };
    let same = ([3, 2, 50, 60], [6, 4, 70, 80]);
    for (how, step, want) in [
        (
            "both",
            json!({"op":"insertRow","at":2}),
            ([4, 2, 50, 60], [7, 4, 70, 80]),
        ),
        (
            "both",
            json!({"op":"insertRow","at":5}),
            ([3, 2, 50, 60], [7, 4, 70, 80]),
        ),
        ("move", json!({"op":"insertRow","at":5}), same),
        ("stay", json!({"op":"insertRow","at":1}), same),
        ("both", json!({"op":"insertRow","at":7}), same),
        (
            "both",
            json!({"op":"deleteRow","at":3}),
            ([3, 2, 0, 60], [5, 4, 70, 80]),
        ),
        (
            "both",
            json!({"op":"deleteRow","at":6}),
            ([3, 2, 50, 60], [6, 4, 0, 80]),
        ),
        ("move", json!({"op":"deleteRow","at":3}), same),
        (
            "both",
            json!({"op":"moveRow","at":3,"to":10}),
            ([10, 2, 50, 60], [13, 4, 70, 80]),
        ),
        (
            "both",
            json!({"op":"moveRow","at":1,"to":10}),
            ([2, 2, 50, 60], [5, 4, 70, 80]),
        ),
        (
            "both",
            json!({"op":"deleteColumn","at":2}),
            ([3, 2, 50, 0], [6, 3, 70, 80]),
        ),
        (
            "both",
            json!({"op":"insertColumn","at":1}),
            ([3, 3, 50, 60], [6, 5, 70, 80]),
        ),
    ] {
        assert_eq!(follow(how, step.clone()), want, "{how} {step}");
    }
}
#[test]
fn a_sheet_with_thousands_of_pictures_lists_only_some_and_keeps_all() {
    let mut p = parts(&foreign());
    let name = "xl/drawings/drawing1.xml";
    let all = text(&p, name);
    let line = all.lines().nth(1).unwrap().to_owned();
    let many: String = (100..5100)
        .map(|id| line.replace(r#"id="3""#, &format!(r#"id="{id}""#)))
        .collect();
    p.insert(
        name.into(),
        all.replace("</xdr:wsDr>", &(many + "</xdr:wsDr>")).into_bytes(),
    );
    let bytes = packed(&p);
    let store = Store::open(Cursor::new(bytes.clone()), "a.xlsx", "Data", &Default::default()).unwrap();
    assert_eq!(
        (store.pictures().0.len(), store.pictures().1),
        (PICTURES, 5006 - PICTURES)
    );
    let saved = run(&bytes, json!([{"op":"insertRow","at":1}]), &Media::default()).unwrap();
    let new = text(&parts(&saved), name);
    assert_eq!(
        new.matches("<xdr:pic>").count(),
        all.matches("<xdr:pic>").count() + 5000
    );
}
#[test]
fn broken_places_are_refused_and_never_panic() {
    let bytes = foreign();
    for place in [
        json!({"from":[0,1,0,0],"to":[1,1,0,0]}),
        json!({"from":[1,1,0,0]}),
        json!({"from":[1,20_000,0,0],"to":[1,1,0,0]}),
        json!({"from":[1,1,i64::MAX,0],"to":[1,1,0,0]}),
        json!({"from":[1,1,0,0],"to":[1,1,0,0],"size":[-1,0]}),
        json!({"from":[1,1,0,0],"to":[1,1,0,0],"how":"sheet"}),
        json!({"from":[1,1,0,0],"to":[1,1,0,0],"path":"/etc/passwd"}),
    ] {
        let step = json!([{"op":"picture","id":2,"place":place}]);
        assert!(run(&bytes, step, &Media::default()).is_err(), "{place}");
    }
    let mut p = parts(&bytes);
    let name = "xl/drawings/drawing1.xml";
    let wild = text(&p, name).replace("<xdr:row>1</xdr:row>", "<xdr:row>9223372036854775807</xdr:row>");
    p.insert(name.into(), wild.into_bytes());
    assert_eq!(listed(&packed(&p)).len(), 1);
}
