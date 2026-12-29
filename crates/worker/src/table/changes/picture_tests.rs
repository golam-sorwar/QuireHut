use super::*;
use image::{ImageFormat, Rgb, RgbImage};

const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
fn picture(w: u32, h: u32, kind: ImageFormat) -> Vec<u8> {
    let mut out = std::io::Cursor::new(vec![]);
    let own = RgbImage::from_fn(w, h, |x, y| Rgb([(x * 5) as u8, (y * 7) as u8, 40]));
    own.write_to(&mut out, kind).unwrap();
    out.into_inner()
}
/// Rows and columns of several sizes, some hidden, and pictures that follow them in every way.
fn book(filled: bool) -> Vec<u8> {
    let cells = |r: usize| {
        let one = |c: char| format!(r#"<c r="{c}{r}"><v>{r}</v></c>"#);
        ('A'..='H').map(one).collect::<String>()
    };
    let rows: String = (1..=14)
        .map(|r| {
            let own = match r {
                3 => r#" ht="45" customHeight="1""#,
                5 => r#" hidden="1""#,
                6 => r#" ht="30" customHeight="1" hidden="1""#,
                9 => r#" ht="9" customHeight="1""#,
                _ => "",
            };
            format!(r#"<row r="{r}"{own}>{}</row>"#, cells(r))
        })
        .collect();
    // One with a height of its own past the last cell.
    let rows = if filled {
        rows + r#"<row r="17" ht="60" customHeight="1"/>"#
    } else {
        String::new()
    };
    let columns = r#"<cols><col min="2" max="2" width="20" customWidth="1"/><col min="4" max="4" width="12" hidden="1" customWidth="1"/><col min="6" max="6" width="3" customWidth="1"/><col min="10" max="10" width="30" customWidth="1"/></cols>"#;
    let sheet = format!(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{REL}"><sheetFormatPr defaultRowHeight="15"/>{columns}<sheetData>{rows}</sheetData><drawing r:id="d"/></worksheet>"#
    );
    let corner = |tag: &str, [row, column, down, across]: [i64; 4]| {
        format!(
            "<xdr:{tag}><xdr:col>{column}</xdr:col><xdr:colOff>{across}</xdr:colOff><xdr:row>{row}</xdr:row><xdr:rowOff>{down}</xdr:rowOff></xdr:{tag}>"
        )
    };
    let pic = |id: usize| {
        format!(
            r#"<xdr:pic><xdr:nvPicPr><xdr:cNvPr id="{id}" name="P{id}" descr="Number {id}"/><xdr:cNvPicPr/></xdr:nvPicPr><xdr:blipFill><a:blip r:embed="a"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill><xdr:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="9" cy="9"/></a:xfrm></xdr:spPr></xdr:pic><xdr:clientData/>"#
        )
    };
    let two = |id: usize, how: &str, from: [i64; 4], to: [i64; 4]| {
        format!(
            r#"<xdr:twoCellAnchor editAs="{how}">{}{}{}</xdr:twoCellAnchor>"#,
            corner("from", from),
            corner("to", to),
            pic(id)
        )
    };
    let all = [
        two(1, "twoCell", [1, 1, 9525, 9525], [7, 4, 95250, 95250]),
        two(2, "oneCell", [2, 0, 0, 0], [3, 2, 0, 190_500]),
        two(3, "absolute", [8, 2, 0, 0], [17, 10, 0, 0]),
        format!(
            r#"<xdr:oneCellAnchor>{}<xdr:ext cx="1500000" cy="700000"/>{}</xdr:oneCellAnchor>"#,
            corner("from", [6, 4, 0, 0]),
            pic(4)
        ),
        format!(
            r#"<xdr:absoluteAnchor><xdr:pos x="800000" y="400000"/><xdr:ext cx="600000" cy="600000"/>{}</xdr:absoluteAnchor>"#,
            pic(5)
        ),
        two(6, "twoCell", [4, 3, 0, 0], [5, 3, 95250, 95250]),
    ];
    let drawing = format!(
        r#"<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="{REL}">{}</xdr:wsDr>"#,
        all.concat()
    );
    let rels = |list: &[(&str, &str, &str)]| {
        let one = |(id, kind, to): &(&str, &str, &str)| {
            format!(r#"<Relationship Id="{id}" Type="{REL}/{kind}" Target="{to}"/>"#)
        };
        let list: String = list.iter().map(one).collect();
        format!(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{list}</Relationships>"#
        )
    };
    let styles = r#"<fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="1"><fill><patternFill patternType="none"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/></cellXfs>"#;
    let main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let types = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/></Types>"#;
    let part = |name: &str, text: String| (name.to_owned(), text.into_bytes());
    ff_convert::ooxml::package(&[
        part("[Content_Types].xml", types.into()),
        part("_rels/.rels", rels(&[("a", "officeDocument", "xl/workbook.xml")])),
        part(
            "xl/workbook.xml",
            format!(r#"<workbook xmlns="{main}" xmlns:r="{REL}"><sheets><sheet name="Data" sheetId="1" r:id="a"/></sheets></workbook>"#),
        ),
        part(
            "xl/_rels/workbook.xml.rels",
            rels(&[("a", "worksheet", "worksheets/sheet1.xml"), ("c", "styles", "styles.xml")]),
        ),
        part("xl/styles.xml", format!(r#"<styleSheet xmlns="{main}">{styles}</styleSheet>"#)),
        part("xl/worksheets/sheet1.xml", sheet),
        part("xl/worksheets/_rels/sheet1.xml.rels", rels(&[("d", "drawing", "../drawings/drawing1.xml")])),
        part("xl/drawings/drawing1.xml", drawing),
        part("xl/drawings/_rels/drawing1.xml.rels", rels(&[("a", "image", "../media/image1.png")])),
        ("xl/media/image1.png".into(), picture(30, 20, ImageFormat::Png)),
    ])
    .unwrap()
}
struct Desk {
    dir: tempfile::TempDir,
    file: Input,
    photos: Vec<Input>,
    s: Window,
}
fn input(dir: &Path, name: &str) -> Input {
    Input {
        path: dir.join(name),
        name: name.into(),
        ..Default::default()
    }
}
impl Desk {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let file = input(dir.path(), "a.xlsx");
        std::fs::write(&file.path, book(true)).unwrap();
        let photos = [
            ("a.png", 300, 100, ImageFormat::Png),
            ("b.jpg", 90, 160, ImageFormat::Jpeg),
        ];
        let photos = photos.map(|(name, w, h, kind)| {
            let own = input(dir.path(), name);
            std::fs::write(&own.path, picture(w, h, kind)).unwrap();
            own
        });
        Self {
            dir,
            file,
            photos: photos.into(),
            s: Window::default(),
        }
    }
    fn layout(&mut self, step: Value, photo: Option<usize>) -> Result<Value> {
        let photos: Vec<_> = photo.map(|i| self.photos[i].clone()).into_iter().collect();
        let p = json!({"operation":"layout","step":step});
        self.s.run_with("table.change", &self.file, &photos, &p, None)
    }
    fn act(&mut self, act: &str) {
        self.s
            .run("table.history", &self.file, &json!({"act":act}), None)
            .unwrap();
    }
    fn save(&mut self) -> Input {
        let out = input(self.dir.path(), "b.xlsx");
        self.s
            .run("table.save", &self.file, &json!({}), Some(&out.path))
            .unwrap();
        out
    }
    fn seen(&mut self) -> Vec<Value> {
        seen(&self.file, &mut self.s)
    }
}
/// What the page gets, without the names that only count while a file is open.
fn seen(of: &Input, s: &mut Window) -> Vec<Value> {
    let p = json!({"rows":[],"columns":[],"charts":true});
    let mut reply = s.run("table.window", of, &p, None).unwrap();
    let mut list = serde_json::from_value::<Vec<Value>>(reply["pictures"].take()).unwrap();
    for picture in &mut list {
        picture["key"].take();
    }
    list
}
/// The saved copy has the same pictures in the same places. The file only knows whole units, so parts of a cell can
/// differ by less than anyone can see.
fn same(a: &[Value], b: &[Value], why: &str) {
    assert_eq!(a.len(), b.len(), "{why}");
    for (a, b) in a.iter().zip(b) {
        for key in [
            "id",
            "text",
            "state",
            "editable",
            "row",
            "column",
            "lastRow",
            "lastColumn",
        ] {
            assert_eq!(a[key], b[key], "{key} {why}\n{a}\n{b}");
        }
        for key in ["top", "left", "bottom", "right", "ratio"] {
            let of = |v: &Value| v[key].as_f64().unwrap_or(-1.);
            assert!((of(a) - of(b)).abs() < 0.001, "{key} {why}\n{a}\n{b}");
        }
    }
}
fn tables(of: &Input, s: &mut Window) -> Value {
    s.run("table.open", of, &json!({}), None).unwrap()["aside"]["tables"]["list"].clone()
}
#[test]
fn pictures_on_the_screen_are_the_pictures_of_the_saved_file() {
    let mut n = 11u64;
    let mut pick = |most: usize| {
        n = n
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (n >> 33) as usize % most
    };
    let (mut done, mut own, mut both) = (0, 0, 0);
    for round in 0..40 {
        let mut desk = Desk::new();
        let mut before = vec![];
        for _ in 0..14 {
            let state = desk.seen();
            let rows = pick(2) == 0;
            let name = |op: &str| format!("{op}{}", if rows { "Row" } else { "Column" });
            let (a, b) = (pick(if rows { 16 } else { 8 }) + 1, pick(if rows { 14 } else { 8 }) + 1);
            let owned: Vec<_> = state.iter().filter(|p| p["editable"] == true).collect();
            let some = (!owned.is_empty()).then(|| owned[pick(owned.len())]["id"].clone());
            let mut photo = None;
            let step = match (pick(16), some) {
                (0, _) => json!({"op":name("insert"),"at":a}),
                (1, _) => json!({"op":name("delete"),"at":a}),
                (2 | 3, _) => json!({"op":name("move"),"at":a,"to":b}),
                (4, _) => json!({"op":name("hide"),"at":a}),
                (5, _) => json!({"op":name("unhide")}),
                (6 | 7, _) => {
                    photo = Some(pick(2));
                    json!({"op":"picture","row":pick(16) + 1,"column":pick(9) + 1})
                }
                (8 | 9, Some(id)) => {
                    let at = json!({"row":pick(18) + 1,"column":pick(9) + 1,"top":pick(10) as f64 / 10.,"left":pick(10) as f64 / 10.});
                    json!({"op":"picture","id":id,"at":at})
                }
                (12 | 14 | 15, _) => {
                    json!({"op":"table","firstRow":a.min(b),"firstColumn":1 + a % 4,"lastRow":a.max(b),
                    "lastColumn":4 + b % 4})
                }
                (13, _) => json!({"op":"dropTable","table":format!("Table{}", 1 + pick(2))}),
                (10, Some(id)) => json!({"op":"picture","id":id,"grow":0.3 + pick(20) as f64 / 10.}),
                (_, Some(id)) if pick(2) == 0 => json!({"op":"picture","id":id,"gone":true}),
                (_, Some(id)) => json!({"op":"picture","id":id,"text":format!("Words {}", pick(9))}),
                _ => continue,
            };
            // Some are refused, such as a picture in a hidden cell. Then nothing changes.
            if desk.layout(step.clone(), photo).is_err() {
                assert_eq!(desk.seen(), state, "{step}");
                continue;
            }
            done += 1;
            own += usize::from(step["op"] == "picture");
            both += usize::from(step["op"] == "table" && !state.is_empty());
            before.push(state);
            let here = desk.seen();
            let out = desk.save();
            same(&here, &seen(&out, &mut Window::default()), &format!("{round} {step}"));
            let saved = tables(&out, &mut Window::default());
            assert_eq!(tables(&desk.file.clone(), &mut desk.s), saved, "{round} {step}");
        }
        let last = desk.seen();
        for state in before.iter().rev() {
            desk.act("undo");
            assert_eq!(&desk.seen(), state);
        }
        for _ in &before {
            desk.act("redo");
        }
        assert_eq!(desk.seen(), last);
    }
    assert!(done > 300 && own > 100 && both > 10, "{done} {own} {both}");
}
#[test]
fn a_new_picture_is_shown_described_removed_and_leaves_no_trace() {
    let mut desk = Desk::new();
    let start = desk.seen();
    let reply = desk
        .layout(json!({"op":"picture","row":2,"column":2}), Some(0))
        .unwrap();
    assert_eq!(reply["photo"], json!({"cleaned":false,"reduced":false}));
    let list = desk.seen();
    let new = list.last().unwrap();
    assert_eq!(
        (new["id"].as_u64(), new["row"].as_f64(), new["lastRow"].as_f64()),
        (Some(7), Some(2.), Some(2.))
    );
    assert!((new["ratio"].as_f64().unwrap() - 3.).abs() < 0.01);
    let raw = desk
        .s
        .run(
            "table.window",
            &desk.file,
            &json!({"rows":[],"columns":[],"charts":true}),
            None,
        )
        .unwrap();
    for picture in raw["pictures"].as_array().unwrap() {
        let p = json!({"key":picture["key"],"side":400});
        let shown = desk.s.run("table.picture", &desk.file, &p, None).unwrap();
        assert!(shown["data"].as_str().unwrap().starts_with("data:image/"));
        // Neither units nor names of parts are for the page.
        for key in ["place", "part", "source", "op"] {
            assert!(picture.get(key).is_none(), "{key}");
        }
    }
    let other = json!({"key":"xl/workbook.xml","side":400});
    assert!(desk.s.run("table.picture", &desk.file, &other, None).is_err());
    desk.layout(json!({"op":"picture","id":7,"text":"A map"}), None)
        .unwrap();
    assert_eq!(desk.seen().last().unwrap()["text"], "A map");
    let state = desk.layout(json!({"op":"picture","id":7,"gone":true}), None).unwrap();
    assert_eq!((desk.seen(), state["changes"].as_u64()), (start, Some(0)));
    // A file that is not a picture, and a second file that nobody asked for.
    desk.photos[0].path = desk.file.path.clone();
    assert!(desk
        .layout(json!({"op":"picture","row":2,"column":2}), Some(0))
        .is_err());
    assert!(desk.layout(json!({"op":"insertRow","at":1}), Some(1)).is_err());
}
#[test]
fn a_recovery_copy_brings_new_pictures_back_also_through_a_new_sheet() {
    for stage in [false, true] {
        let mut desk = Desk::new();
        desk.layout(json!({"op":"picture","row":2,"column":2}), Some(0))
            .unwrap();
        if stage {
            desk.layout(json!({"op":"addSheet","name":"New"}), None).unwrap();
            let p = json!({"sheet":"Data","operation":"layout","step":{"op":"picture","row":4,"column":1}});
            let photo = [desk.photos[1].clone()];
            desk.s.run_with("table.change", &desk.file, &photo, &p, None).unwrap();
        }
        let list = desk.seen();
        let draft = desk
            .s
            .run("table.draft", &desk.file, &json!({"whole":stage}), None)
            .unwrap();
        let mut names = vec![];
        sources(&draft["steps"], &mut names);
        assert_eq!(names.len(), 1 + usize::from(stage));
        let kept: Vec<_> = names
            .iter()
            .map(|name| {
                let own = input(desk.dir.path(), name);
                let p = json!({ "keep": name });
                desk.s.run("table.picture", &desk.file, &p, Some(&own.path)).unwrap();
                own
            })
            .collect();
        let p = json!({"act":"restore","edits":draft["edits"],"steps":draft["steps"]});
        let mut fresh = Window::default();
        let said = fresh
            .run("table.history", &desk.file, &p, None)
            .unwrap_err()
            .to_string();
        assert!(said.contains("no longer at hand"), "{said}");
        fresh.run_with("table.history", &desk.file, &kept, &p, None).unwrap();
        assert_eq!(seen(&desk.file, &mut fresh), list);
        // Someone could have changed the copy on the disk.
        std::fs::write(&kept[0].path, picture(9, 9, ImageFormat::Png)).unwrap();
        let mut other = Window::default();
        assert!(other.run_with("table.history", &desk.file, &kept, &p, None).is_err());
    }
}
#[test]
fn a_filtered_or_sorted_view_shows_a_picture_at_its_first_row_that_is_there() {
    let mut desk = Desk::new();
    let mut look = |query: Value| {
        let p = json!({"rows":[],"columns":[],"charts":true,"query":query});
        let reply = desk.s.run("table.window", &desk.file, &p, None).unwrap();
        reply["pictures"].clone()
    };
    // Rows 8, 9 … 14 are left. The first picture lies on rows 2 to 8, the second only on rows 3 and 4.
    let filtered = look(json!({"filters":[{"col":1,"op":"greater","value":"7"}],"sort":[]}));
    let heading = filtered[0]["row"].as_f64().unwrap();
    assert_eq!(
        (filtered[0]["lastRow"].as_f64(), filtered[0]["top"].as_f64()),
        (Some(heading), Some(0.))
    );
    assert!(filtered[1]["row"].is_null());
    let sorted = look(json!({"filters":[],"sort":[{"col":1,"number":true,"desc":true}]}));
    assert!(sorted[1]["row"].as_f64().unwrap() > 8.);
}
#[test]
fn a_sheet_with_nothing_but_pictures_is_not_empty() {
    let mut desk = Desk::new();
    std::fs::write(&desk.file.path, book(false)).unwrap();
    let open = desk.s.run("table.open", &desk.file, &json!({}), None).unwrap();
    assert_eq!((open["rows"].as_u64(), open["columns"].as_u64()), (Some(1), Some(1)));
    assert_eq!(desk.seen().len(), 6);
    desk.layout(json!({"op":"picture","row":1,"column":1}), Some(0))
        .unwrap();
    let (here, out) = (desk.seen(), desk.save());
    same(&here, &seen(&out, &mut Window::default()), "only pictures");
}
