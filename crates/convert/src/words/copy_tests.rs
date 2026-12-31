//! What a copy keeps of a file from another program: its pictures, order, styles, details and headers.
use super::*;

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    image::RgbImage::new(w, h)
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    out.into_inner()
}
fn file(body: &str, more: &[(&str, &str)]) -> Vec<u8> {
    let mut parts = blank();
    set(
        &mut parts,
        MAIN,
        format!("{HEAD}<w:document xmlns:w=\"{W}\" xmlns:r=\"{REL}\"><w:body>{body}</w:body></w:document>"),
    );
    for (name, text) in more {
        set(&mut parts, name, (*text).to_owned());
    }
    package(&parts).unwrap()
}
fn p(text: &str) -> String {
    format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>")
}
fn part(file: &[u8], name: &str) -> String {
    xml(&unpack(file).unwrap(), name).unwrap().to_owned()
}
fn with_picture(place: Option<&str>) -> Vec<u8> {
    let mut review = read(None).unwrap();
    review.blocks[0].text = "Before".into();
    review.blocks.push(Block {
        picture: Some(picture::Picture {
            description: "A \"red\" roof".into(),
            wrap: place.map(Into::into),
            align: Some("right".into()),
            ..picture::prepare(&png(40, 30)).unwrap()
        }),
        ..Default::default()
    });
    review.blocks.push(Block {
        text: "Words beside it".into(),
        ..Default::default()
    });
    write(None, &review, true).unwrap()
}

#[test]
fn a_picture_keeps_its_place_and_description_through_a_word_file() {
    for place in [None, Some("square"), Some("topBottom"), Some("behind"), Some("front")] {
        let first = with_picture(place);
        let mut review = read(Some(&first)).unwrap();
        let found = review.blocks[1].picture.clone().unwrap();
        assert_eq!(found.wrap.as_deref(), place);
        assert_eq!(found.align.as_deref(), Some("right"));
        assert_eq!(found.description, "A \"red\" roof");
        assert!(found.original && !review.blocks[1].locked && !found.data.is_empty());
        // The file is not written again when nothing changed, and the other way round all of it can change.
        assert_eq!(write(Some(&first), &review, true).unwrap(), first);
        let bytes = |f: &[u8]| {
            unpack(f)
                .unwrap()
                .into_iter()
                .find(|p| p.0.ends_with(".png"))
                .unwrap()
                .1
        };
        for other in [Some("square"), None, Some("topBottom")] {
            let own = review.blocks[1].picture.as_mut().unwrap();
            own.wrap = other.map(Into::into);
            own.vertical = other.map(|_| "top".into());
            own.align = Some("center".into());
            own.width = 80;
            own.description = "Roof & wall".into();
            let own = own.clone();
            let copy = write(Some(&first), &review, true).unwrap();
            let again = read(Some(&copy)).unwrap().blocks[1].picture.clone().unwrap();
            assert_eq!(
                (&again.wrap, &again.align, &again.vertical),
                (&own.wrap, &own.align, &own.vertical)
            );
            assert_eq!((again.width, again.description.as_str()), (80, "Roof & wall"));
            assert_eq!(bytes(&copy), bytes(&first));
            crate::office::built_in(&copy, "docx", &Default::default()).unwrap();
        }
    }
}

#[test]
fn a_picture_that_is_cropped_or_cannot_be_drawn_stays_protected_and_no_picture_disappears() {
    let whole = with_picture(Some("square"));
    let mut parts = unpack(&whole).unwrap();
    let main = xml(&parts, MAIN)
        .unwrap()
        .replace("<a:stretch>", r#"<a:srcRect l="25000"/><a:stretch>"#);
    set(&mut parts, MAIN, main);
    let cropped = package(&parts).unwrap();
    let mut parts = unpack(&whole).unwrap();
    parts.iter_mut().find(|p| p.0.ends_with(".png")).unwrap().1 = b"another kind".to_vec();
    let strange = package(&parts).unwrap();
    for source in [cropped, strange] {
        let mut review = read(Some(&source)).unwrap();
        assert!(review.blocks[1].locked && review.blocks[1].picture.is_none());
        review.blocks[0].text = "Changed".into();
        let copy = write(Some(&source), &review, true).unwrap();
        let object = |f: &[u8]| {
            let raw = part(f, MAIN);
            raw[raw.find("<w:drawing>").unwrap()..raw.find("</w:drawing>").unwrap()].to_owned()
        };
        assert_eq!(object(&copy), object(&source));
    }
    let mut review = read(Some(&whole)).unwrap();
    review.blocks.remove(1);
    assert!(write(Some(&whole), &review, true).is_err());
    let mut review = read(Some(&whole)).unwrap();
    review.blocks[1].source = None;
    assert!(write(Some(&whole), &review, true).is_err());
}

#[test]
fn whole_sections_of_a_file_move_with_every_byte_they_have() {
    let table = "<w:tbl><w:tblPr><w:tblStyle w:val=\"Odd\"/></w:tblPr><w:tr><w:tc><w:p><w:r><w:t>Cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl>";
    let odd = r#"<w:p><w:r><w:t>Odd</w:t></w:r><w:unknown w:x="1"/></w:p>"#;
    let source = file(
        &format!(
            r#"{}{table}<w:bookmarkStart w:id="4" w:name="here"/>{}<w:bookmarkEnd w:id="4"/>{odd}<w:sectPr/>"#,
            p("One"),
            p("Two")
        ),
        &[],
    );
    let read_again = read(Some(&source)).unwrap();
    let ties: Vec<_> = read_again
        .styles
        .as_ref()
        .unwrap()
        .blocks
        .iter()
        .map(|b| b.as_ref().unwrap().tied)
        .collect();
    assert_eq!(ties, [false, false, false, true]);
    let ordered = |order: &[usize], change: &str| {
        let mut review = read(Some(&source)).unwrap();
        let old = std::mem::take(&mut review.blocks);
        review.blocks = order.iter().map(|i| old[*i].clone()).collect();
        for b in review.blocks.iter_mut().filter(|b| b.text == "One") {
            b.text.push_str(change);
        }
        write(Some(&source), &review, true)
    };
    let copy = ordered(&[2, 3, 0, 1], " more").unwrap();
    let main = part(&copy, MAIN);
    let words: Vec<_> = read(Some(&copy)).unwrap().blocks.into_iter().map(|b| b.text).collect();
    assert_eq!(words, ["Two", "Odd", "One more", "Cell"]);
    assert!(main.contains(table) && main.contains(odd));
    assert!(main.find("bookmarkStart").unwrap() < main.find("bookmarkEnd").unwrap());
    // Nothing goes missing or comes twice, and what belongs together is not torn apart.
    assert!(ordered(&[2, 0, 1, 3], "").is_err());
    assert!(ordered(&[2, 3, 0], "").is_err());
    assert!(ordered(&[2, 3, 0, 1, 1], "").is_err());
}

#[test]
fn a_part_does_not_move_over_the_end_of_a_section() {
    let source = file(
        &format!(
            r#"{}<w:p><w:pPr><w:sectPr><w:pgSz w:w="9000" w:h="9000"/></w:sectPr></w:pPr><w:r><w:t>End</w:t></w:r></w:p>{}<w:sectPr/>"#,
            p("One"),
            p("Two")
        ),
        &[],
    );
    let mut review = read(Some(&source)).unwrap();
    review.blocks.swap(0, 2);
    assert!(write(Some(&source), &review, true).is_err());
}

#[test]
fn details_of_a_file_change_one_by_one_and_personal_ones_can_go() {
    let core = r#"<?xml version="1.0"?><cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/"><dc:title>Plan</dc:title><dc:creator>Someone</dc:creator><cp:lastModifiedBy>Other</cp:lastModifiedBy><dcterms:created>2020-01-01T00:00:00Z</dcterms:created></cp:coreProperties>"#;
    let names = r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/custom-properties" Target="docProps/custom.xml"/></Relationships>"#;
    let custom = r#"<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/custom-properties"><property pid="2" name="Client"/></Properties>"#;
    let source = file(
        &p("Text"),
        &[
            ("_rels/.rels", names),
            ("docProps/core.xml", core),
            ("docProps/custom.xml", custom),
        ],
    );
    let mut review = read(Some(&source)).unwrap();
    assert_eq!((review.about.author.as_str(), review.about.custom), ("Someone", 1));
    let mut about = review.about.clone();
    review.blocks[0].about = Some(about.clone());
    assert_eq!(write(Some(&source), &review, true).unwrap(), source);
    about.title = "Plan <2> & more".into();
    (about.author, about.changed_by, about.custom) = (String::new(), String::new(), 0);
    about.company = "Office".into();
    review.blocks[0].about = Some(about.clone());
    let copy = write(Some(&source), &review, true).unwrap();
    assert_eq!(read(Some(&copy)).unwrap().about, about);
    let raw = part(&copy, "docProps/core.xml");
    assert!(raw.contains("2020-01-01") && !raw.contains("Someone") && !raw.contains("Other"));
    assert!(!part(&copy, "docProps/custom.xml").contains("Client"));
    // A new document says nothing about anyone by itself.
    let new = write(None, &read(None).unwrap(), true).unwrap();
    assert_eq!(read(Some(&new)).unwrap().about, Default::default());
    about.title = "two\nlines".into();
    review.blocks[0].about = Some(about);
    assert!(write(Some(&source), &review, true).is_err());
}

#[test]
fn a_changed_style_reaches_every_paragraph_and_keeps_what_else_it_says() {
    let sheet = format!(
        r#"{HEAD}<w:styles xmlns:w="{W}"><w:style w:type="paragraph" w:default="1" w:styleId="Usual"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:pPr><w:keepNext/><w:spacing w:before="400" w:after="10"/></w:pPr><w:rPr><w:caps/><w:color w:val="112233" w:themeColor="accent1"/></w:rPr></w:style></w:styles>"#
    );
    let source = file(
        r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Title</w:t></w:r></w:p><w:p><w:r><w:t>Text</w:t></w:r></w:p>"#,
        &[("word/styles.xml", &sheet)],
    );
    let look = |v: serde_json::Value| serde_json::from_value::<format::Appearance>(v).unwrap();
    let mut review = read(Some(&source)).unwrap();
    review.blocks[0].styling = [
        (0, look(serde_json::json!({"font":"Georgia","size":12}))),
        (1, look(serde_json::json!({"color":"AA0000","after":120}))),
        (2, look(serde_json::json!({"italic":true}))),
    ]
    .into();
    let copy = write(Some(&source), &review, true).unwrap();
    assert_eq!(part(&copy, MAIN), part(&source, MAIN));
    let raw = part(&copy, "word/styles.xml");
    assert!(
        raw.contains(r#"<w:keepNext/><w:spacing w:before="400" w:after="120"/>"#),
        "{raw}"
    );
    assert!(raw.contains("<w:caps/>") && !raw.contains("themeColor") && raw.contains("Heading2"));
    let again = read(Some(&copy)).unwrap();
    let looks = again.styles.unwrap();
    assert_eq!(looks.normal.unwrap().size_pt, Some(12.0));
    assert_eq!(looks.headings[&1].color.as_deref(), Some("AA0000"));
    assert!(again.blocks[0].styling.is_empty());
}

/// The headers of a file from another program, where every second page has its own. LibreOffice reads the result too,
/// when the folder for it is named in the environment.
#[test]
fn even_and_odd_headers_of_a_file_stay_apart_when_its_text_or_one_header_changes() {
    let kinds = [("default", "Odd side"), ("even", "Even side"), ("first", "Title side")];
    let mut refs = String::new();
    let mut names = r#"<Relationship Id="rSet" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings" Target="settings.xml"/>"#.to_owned();
    let mut types = r#"<Override PartName="/word/settings.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"/>"#.to_owned();
    let mut parts = blank();
    for (i, (kind, words)) in kinds.iter().enumerate() {
        refs.push_str(&format!(r#"<w:headerReference w:type="{kind}" r:id="rH{i}"/>"#));
        names.push_str(&format!(
            r#"<Relationship Id="rH{i}" Type="{REL}/header" Target="head{i}.xml"/>"#
        ));
        types.push_str(&format!(r#"<Override PartName="/word/head{i}.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml"/>"#));
        set(
            &mut parts,
            &format!("word/head{i}.xml"),
            format!(r#"{HEAD}<w:hdr xmlns:w="{W}">{}</w:hdr>"#, p(words)),
        );
    }
    set(
        &mut parts,
        "word/settings.xml",
        format!(r#"{HEAD}<w:settings xmlns:w="{W}"><w:mirrorMargins/><w:evenAndOddHeaders/></w:settings>"#),
    );
    append(&mut parts, RELS, "Relationships", &names).unwrap();
    append(&mut parts, TYPES, "Types", &types).unwrap();
    let page = |n: usize| format!(r#"<w:p><w:pPr><w:pageBreakBefore/></w:pPr><w:r><w:t>Body {n}</w:t></w:r></w:p>"#);
    let body: String = (1..=5).map(page).collect();
    set(
        &mut parts,
        MAIN,
        format!(
            r#"{HEAD}<w:document xmlns:w="{W}" xmlns:r="{REL}"><w:body>{body}<w:sectPr>{refs}<w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1000" w:bottom="1440" w:left="2400" w:header="708" w:footer="708" w:gutter="0"/><w:titlePg/></w:sectPr></w:body></w:document>"#
        ),
    );
    let source = package(&parts).unwrap();
    let mut review = read(Some(&source)).unwrap();
    assert!(review.book.even_pages && review.book.mirrored);
    review.blocks[1].text = "Body 2 changed".into();
    let mut paper = review.setup.clone().unwrap();
    paper.headers.even.as_mut().unwrap().lines[0].left[0].text = "Even side changed".into();
    review.blocks[0].paper = Some(paper);
    let copy = write(Some(&source), &review, true).unwrap();
    let (old, new) = (unpack(&source).unwrap(), unpack(&copy).unwrap());
    for name in ["word/head0.xml", "word/head2.xml", "word/settings.xml"] {
        assert_eq!(xml(&old, name).unwrap(), xml(&new, name).unwrap());
    }
    let (pdf, _) = crate::office::built_in(&copy, "docx", &Default::default()).unwrap();
    let pdf = ff_pdf::Pdfium::get().unwrap().open(pdf, None).unwrap();
    assert_eq!(pdf.pages, 5);
    for i in 0..5 {
        let words = pdf.text(i).unwrap().plain();
        let wanted = ["Title side", "Even side changed", "Odd side"][if i == 0 { 0 } else { 1 + (i + 1) % 2 }];
        assert!(words.contains(wanted), "{i}: {words}");
    }
    if let Some(to) = std::env::var_os("WORD_COPIES") {
        let to = std::path::Path::new(&to);
        std::fs::write(to.join("even-odd.docx"), copy).unwrap();
        for (name, place) in [
            ("inline", None),
            ("square", Some("square")),
            ("topBottom", Some("topBottom")),
        ] {
            std::fs::write(to.join(format!("picture-{name}.docx")), with_picture(place)).unwrap();
        }
    }
}

#[test]
fn a_style_with_another_name_inside_the_file_is_refused_and_never_written_twice() {
    let sheet = format!(
        r#"{HEAD}<w:styles xmlns:w="{W}"><w:style w:type="paragraph" w:default="1" w:styleId="Standard"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="berschrift1"><w:name w:val="Heading 1"/><w:rPr><w:color w:val="112233"/></w:rPr></w:style></w:styles>"#
    );
    let text = r#"<w:p><w:pPr><w:pStyle w:val="berschrift1"/></w:pPr><w:r><w:t>Titel</w:t></w:r></w:p>"#;
    let german = file(text, &[("word/styles.xml", &sheet)]);
    let mut parts = unpack(&german).unwrap();
    parts.iter_mut().find(|p| p.0 == "word/styles.xml").unwrap().0 = "word/styles2.xml".into();
    for name in [RELS, TYPES] {
        let text = xml(&parts, name).unwrap().replace("styles.xml", "styles2.xml");
        set(&mut parts, name, text);
    }
    let elsewhere = package(&parts).unwrap();
    let change = |source: &[u8], level: u8| {
        let mut review = read(Some(source)).unwrap();
        let look = format::Appearance {
            size: Some(30.0),
            ..Default::default()
        };
        review.blocks[0].styling = [(level, look)].into();
        write(Some(source), &review, true)
    };
    let fixed = |source: &[u8]| read(Some(source)).unwrap().styles.unwrap().fixed;
    assert_eq!(fixed(&german), [1]);
    assert!(change(&german, 1).is_err());
    for level in [0, 2] {
        let raw = part(&change(&german, level).unwrap(), "word/styles.xml").to_lowercase();
        assert_eq!(raw.matches("\"heading 1\"").count(), 1);
        assert_eq!(raw.matches("\"normal\"").count(), 1);
    }
    // LibreOffice writes no word about the usual style.
    let office = file(
        text,
        &[(
            "word/styles.xml",
            &sheet.replace(r#" w:default="1" w:styleId="Standard""#, r#" w:styleId="Normal""#),
        )],
    );
    assert_eq!(fixed(&office), [1]);
    let raw = part(&change(&office, 0).unwrap(), "word/styles.xml").to_lowercase();
    assert!(raw.matches("\"normal\"").count() == 2 && raw.contains("w:sz w:val=\"60\""));
    assert_eq!(fixed(&elsewhere).len(), 10);
    assert!(change(&elsewhere, 0).is_err() && change(&elsewhere, 1).is_err());
    assert!(fixed(&with_picture(None)).is_empty());
}

#[test]
fn a_moving_picture_is_refused_before_its_pictures_are_drawn() {
    let still = png(20, 10);
    assert!(picture::small(&still, None, "").is_some() && picture::prepare(&still).is_ok());
    // The part that says how many pictures follow stands before the first of them. No other one is there at all, so
    // that drawing would fail with another message.
    let at = still.windows(4).position(|w| w == b"IDAT").unwrap() - 4;
    let more = [&370u32.to_be_bytes()[..], &[0; 4]].concat();
    let mut chunk = 8u32.to_be_bytes().to_vec();
    chunk.extend(b"acTL");
    chunk.extend(&more);
    chunk.extend(crc32(&chunk[4..]).to_be_bytes());
    let moving = [&still[..at], &chunk, &still[at..]].concat();
    assert!(picture::small(&moving, None, "").is_none());
    let e = picture::prepare(&moving).unwrap_err().to_string();
    assert!(e.contains("still picture"), "{e}");
}
fn crc32(b: &[u8]) -> u32 {
    !b.iter().fold(!0, |c, b| {
        (0..8).fold(c ^ u32::from(*b), |c, _| {
            if c & 1 == 1 {
                c >> 1 ^ 0xedb8_8320
            } else {
                c >> 1
            }
        })
    })
}

#[test]
fn a_style_keeps_a_size_with_half_a_point() {
    let mut review = read(None).unwrap();
    let look = |size: f32| format::Appearance {
        size: Some(size),
        ..Default::default()
    };
    review.blocks[0].styling = [(0, look(10.5))].into();
    let copy = write(None, &review, true).unwrap();
    assert_eq!(
        read(Some(&copy)).unwrap().styles.unwrap().normal.unwrap().size_pt,
        Some(10.5)
    );
    review.blocks[0].styling = [(0, look(10.3))].into();
    assert!(write(None, &review, true).is_err());
}

#[test]
fn every_author_goes_when_a_file_names_several() {
    let core = r#"<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:creator/><dc:creator>First</dc:creator><dc:title>Plan</dc:title><dc:creator>Second</dc:creator></cp:coreProperties>"#;
    let names = xml(&blank(), "_rels/.rels").unwrap().replace(
        "</Relationships>",
        r#"<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/></Relationships>"#,
    );
    let source = file(&p("Text"), &[("_rels/.rels", &names), ("docProps/core.xml", core)]);
    let mut review = read(Some(&source)).unwrap();
    let mut about = review.about.clone();
    assert_eq!(about.author, "First");
    for author in ["", "Third"] {
        about.author = author.into();
        review.blocks[0].about = Some(about.clone());
        let copy = write(Some(&source), &review, true).unwrap();
        let raw = part(&copy, "docProps/core.xml");
        assert!(!raw.contains("First") && !raw.contains("Second") && raw.contains("Plan"));
        assert_eq!(read(Some(&copy)).unwrap().about, about);
    }
}

/// A file can use one picture in thousands of places, and hold many that take long to draw.
#[test]
fn a_picture_in_many_places_is_drawn_once_and_the_work_for_all_has_an_end() {
    let mut parts = unpack(&with_picture(None)).unwrap();
    let main = xml(&parts, MAIN).unwrap().to_owned();
    let (from, to) = (main.find("<w:p>").unwrap(), main.rfind("<w:sectPr").unwrap());
    let body = &main[from..to];
    let draw = body.find("<w:drawing>").unwrap();
    let start = body[..draw].rfind("<w:p>").unwrap();
    let one = &body[start..draw + body[draw..].find("</w:p>").unwrap() + 6];
    let id = "rPicture";
    let id = &one[one.find(id).unwrap()..].split('"').next().unwrap().to_owned();
    let (mut text, mut names) = (String::new(), String::new());
    let mut kinds = String::new();
    for n in 0..6 {
        names.push_str(&format!(
            r#"<Relationship Id="rBig{n}" Type="{REL}/image" Target="media/big{n}.png"/>"#
        ));
        kinds.push_str(&format!(
            r#"<Override PartName="/word/media/big{n}.png" ContentType="image/png"/>"#
        ));
        for _ in 0..40 {
            text.push_str(&one.replace(id.as_str(), &format!("rBig{n}")));
        }
    }
    set(&mut parts, MAIN, format!("{}{text}{}", &main[..from], &main[to..]));
    append(&mut parts, RELS, "Relationships", &names).unwrap();
    append(&mut parts, TYPES, "Types", &kinds).unwrap();
    let big = png(7000, 5000);
    for n in 0..5 {
        parts.push((format!("word/media/big{n}.png"), big.clone()));
    }
    parts.push(("word/media/big5.png".into(), b"another kind".to_vec()));
    let source = package(&parts).unwrap();
    let review = read(Some(&source)).unwrap();
    let looks = review.styles.as_ref().unwrap();
    let state = |i: usize| (review.blocks[i].locked, looks.blocks[i].as_ref().and_then(|l| l.unseen));
    assert_eq!(review.blocks.len(), 240);
    for i in 0..160 {
        assert_eq!(state(i), (false, None), "{i}");
    }
    for i in 160..200 {
        assert_eq!(state(i), (true, Some(picture::Unseen::Room)), "{i}");
    }
    for i in 200..240 {
        assert_eq!(state(i), (true, Some(picture::Unseen::Kind)), "{i}");
    }
    assert_eq!(write(Some(&source), &review, true).unwrap(), source);
}
