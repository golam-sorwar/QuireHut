use super::tests::{said, words_of};
use super::*;

const PARAGRAPH: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
/// A file with these paragraphs and these header parts, named rId1, rId2 and so on.
fn file(body: &str, edges: &[(&str, &str)]) -> Vec<u8> {
    let mut parts = blank();
    let mut links = String::new();
    for (i, (kind, inside)) in edges.iter().enumerate() {
        let (n, tag) = (i + 1, if *kind == "header" { "hdr" } else { "ftr" });
        links.push_str(&format!(
            r#"<Relationship Id="rId{n}" Type="{REL}/{kind}" Target="{kind}{n}.xml"/>"#
        ));
        let data = format!(r#"{HEAD}<w:{tag} xmlns:w="{W}" xmlns:r="{REL}">{inside}</w:{tag}>"#);
        set(&mut parts, &format!("word/{kind}{n}.xml"), data);
        append(&mut parts, TYPES, "Types", &format!(r#"<Override PartName="/word/{kind}{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.{kind}+xml"/>"#)).unwrap();
    }
    assert!(xml(&parts, RELS).unwrap().contains(PARAGRAPH));
    append(&mut parts, RELS, "Relationships", &links).unwrap();
    let main = format!(r#"{HEAD}<w:document xmlns:w="{W}" xmlns:r="{REL}"><w:body>{body}</w:body></w:document>"#);
    set(&mut parts, MAIN, main);
    package(&parts).unwrap()
}
fn main_of(file: &[u8]) -> String {
    xml(&unpack(file).unwrap(), MAIN).unwrap().to_owned()
}
fn part(file: &[u8], name: &str) -> String {
    xml(&unpack(file).unwrap(), name).unwrap().to_owned()
}
fn p(text: &str) -> String {
    format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>")
}
fn setup(file: &[u8]) -> page::Paper {
    read(Some(file)).unwrap().setup.unwrap()
}
/// Saves the file with other pages for its last section.
fn with(source: &[u8], change: impl FnOnce(&mut page::Paper)) -> Vec<u8> {
    let mut state = read(Some(source)).unwrap();
    let mut paper = state.setup.clone().unwrap();
    change(&mut paper);
    state.blocks[0].paper = Some(paper);
    write(Some(source), &state, true).unwrap()
}

#[test]
fn four_margins_and_an_odd_paper_are_shown_and_only_the_changed_one_is_written() {
    let end = r#"<w:sectPr w:rsidR="00AB12CD"><w:pgSz w:w="9999" w:h="7777" w:code="77"/><w:pgMar w:top="-1111" w:right="1001" w:bottom="1002" w:left="1003" w:header="333" w:footer="444" w:gutter="55"/><w:pgBorders w:zOrder="back"><w:top w:val="apples" w:sz="20"/></w:pgBorders><w:lnNumType w:countBy="5"/><w:docGrid w:linePitch="360"/></w:sectPr>"#;
    let file = file(&(p("One") + end), &[]);
    let old = setup(&file);
    assert_eq!((old.width, old.height), (9999, 7777));
    assert_eq!([old.top, old.right, old.bottom, old.left], [-1111, 1001, 1002, 1003]);
    assert_eq!((old.head, old.foot, old.binding), (333, 444, 55));
    let changed = main_of(&with(&file, |p| p.left = 1500));
    let wanted = main_of(&file)
        .replace("w:left=\"1003\"", "")
        .replace("w:gutter=\"55\"/>", "w:gutter=\"55\" w:left=\"1500\"/>");
    assert_eq!(changed.replace("  ", " "), wanted.replace("  ", " "));
    // Nothing that was not changed is lost, also when everything else is.
    let all = main_of(&with(&file, |p| {
        (p.width, p.height) = (11906, 16838);
        p.columns = 2;
        p.divided = true;
        p.vertical = Some("center".into());
        p.number_from = Some(5);
        p.number_format = Some("lowerRoman".into());
        p.first_page = true;
    }));
    let section = &all[all.find("<w:sectPr").unwrap()..];
    let order = [
        "pgSz",
        "pgMar",
        "apples",
        "lnNumType",
        "pgNumType",
        "w:cols",
        "vAlign",
        "titlePg",
        "docGrid",
    ];
    let places: Vec<_> = order
        .iter()
        .map(|n| section.find(n).unwrap_or_else(|| panic!("{n} in {section}")))
        .collect();
    assert!(places.is_sorted(), "{section}");
    assert!(section.contains("w:rsidR=\"00AB12CD\"") && section.contains("w:fmt=\"lowerRoman\" w:start=\"5\""));
}

#[test]
fn a_file_without_a_paper_is_letter_and_a_new_one_says_what_it_is() {
    let source = file(&p("Old"), &[]);
    assert_eq!((setup(&source).width, setup(&source).height), (12240, 15840));
    let mut state = read(Some(&source)).unwrap();
    state.blocks[0].text = "Other".into();
    assert!(!main_of(&write(Some(&source), &state, true).unwrap()).contains("sectPr"));
    let mut state = read(None).unwrap();
    state.blocks[0].text = "New".into();
    let new = write(None, &state, true).unwrap();
    assert_eq!((setup(&new).width, setup(&new).height), (11906, 16838));
}

#[test]
fn margins_that_leave_no_room_are_refused_with_a_reason() {
    let source = file(&p("Text"), &[]);
    let mut state = read(Some(&source)).unwrap();
    let mut paper = state.setup.clone().unwrap();
    (paper.left, paper.right) = (6000, 5500);
    state.blocks[0].paper = Some(paper.clone());
    let e = write(Some(&source), &state, true).unwrap_err();
    assert!(format!("{e:?}").contains("no room for text"));
    (paper.left, paper.right, paper.columns, paper.gap) = (1440, 1440, 6, 1200);
    state.blocks[0].paper = Some(paper);
    let e = write(Some(&source), &state, true).unwrap_err();
    assert!(format!("{e:?}").contains("too narrow"));
}

#[test]
fn sections_have_pages_of_their_own_and_only_the_changed_one_is_written() {
    let first = r#"<w:p><w:pPr><w:jc w:val="center"/><w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:cols w:num="2" w:space="300"/></w:sectPr></w:pPr><w:r><w:t>Ends one</w:t></w:r></w:p>"#;
    let last = r#"<w:sectPr><w:type w:val="continuous"/><w:pgSz w:w="12240" w:h="15840"/></w:sectPr>"#;
    let source = file(&(p("Start") + first + &p("Two") + last), &[]);
    let mut state = read(Some(&source)).unwrap();
    let ends = state.blocks[1].ends.clone().unwrap();
    assert_eq!(
        (ends.width, ends.columns, ends.gap, ends.origin),
        (11906, 2, 300, Some(0))
    );
    assert!(!state.blocks[1].locked && state.blocks[0].ends.is_none());
    assert_eq!(state.setup.as_ref().unwrap().start.as_deref(), Some("continuous"));
    // Words and pages of the same paragraph can both change.
    state.blocks[1].ends.as_mut().unwrap().columns = 1;
    state.blocks[1].text = "Ends it".into();
    let main = main_of(&write(Some(&source), &state, true).unwrap());
    assert!(
        main.contains(last) && main.contains("Ends it") && main.contains("<w:jc w:val=\"center\"/><w:sectPr><w:pgSz")
    );
    assert!(!main.contains("w:num=\"2\""));
    // Without the paragraph its section goes on with the next one, as in Word.
    state.blocks.remove(1);
    let main = main_of(&write(Some(&source), &state, true).unwrap());
    assert_eq!(main.matches("<w:sectPr").count(), 1);
    assert!(main.contains(last));
}

#[test]
fn a_new_section_copies_the_old_one_and_new_text_does_not_take_its_end_along() {
    let end = r#"<w:sectPr><w:headerReference w:type="default" r:id="rId1"/><w:pgSz w:w="11906" w:h="16838"/><w:docGrid w:linePitch="360"/></w:sectPr>"#;
    let source = file(&(p("One") + &p("Two") + end), &[("header", &p("Same head"))]);
    let mut state = read(Some(&source)).unwrap();
    let old = state.setup.clone().unwrap();
    state.blocks[0].ends = Some(old.clone());
    let wide = page::Paper {
        width: old.height,
        height: old.width,
        ..old
    };
    state.blocks[0].paper = Some(wide);
    let saved = write(Some(&source), &state, true).unwrap();
    let main = main_of(&saved);
    assert_eq!(main.matches("w:linePitch=\"360\"").count(), 2);
    assert_eq!(main.matches("r:id=\"rId1\"").count(), 2);
    let mut state = read(Some(&saved)).unwrap();
    assert_eq!(state.blocks[0].ends.as_ref().unwrap().width, 11906);
    // A paragraph split off the one that ends the section has the end. The first part gives it away.
    let ends = state.blocks[0].ends.take();
    let new = Block {
        text: "Split off".into(),
        like: Some(0),
        ends: ends.clone(),
        ..Default::default()
    };
    state.blocks.insert(1, new);
    let split = write(Some(&saved), &state, true).unwrap();
    let state = read(Some(&split)).unwrap();
    let sections: Vec<_> = state.blocks.iter().map(|b| b.ends.is_some()).collect();
    assert_eq!(sections, [false, true, false]);
    // A header of one section can change without the other.
    let mut state = read(Some(&saved)).unwrap();
    let ends = state.blocks[0].ends.as_mut().unwrap();
    ends.headers.usual.as_mut().unwrap().lines[0].left[0].text = "Only here".into();
    let saved = write(Some(&saved), &state, true).unwrap();
    let state = read(Some(&saved)).unwrap();
    assert_eq!(words_of(&state.blocks[0].ends.as_ref().unwrap().headers), "Only here||");
    assert_eq!(words_of(&state.setup.unwrap().headers), "Same head||");
}

#[test]
fn a_locked_paragraph_can_end_a_section_and_keeps_its_bytes() {
    let odd = r#"<w:p><w:r><w:object><w:t>Strange</w:t></w:object></w:r></w:p>"#;
    for (raw, with) in [
        (odd.to_owned(), odd.replacen("<w:p>", "<w:p><w:pPr>S</w:pPr>", 1)),
        (
            odd.replacen("<w:p>", "<w:p><w:pPr/>", 1),
            odd.replacen("<w:p>", "<w:p><w:pPr>S</w:pPr>", 1),
        ),
        (
            odd.replacen("<w:p>", "<w:p><w:pPr><w:keepNext/></w:pPr>", 1),
            odd.replacen("<w:p>", "<w:p><w:pPr><w:keepNext/>S</w:pPr>", 1),
        ),
    ] {
        let source = file(&(raw + &p("Next") + "<w:sectPr><w:cols/></w:sectPr>"), &[]);
        let mut state = read(Some(&source)).unwrap();
        assert!(state.blocks[0].locked);
        state.blocks[0].ends.clone_from(&state.setup);
        let main = main_of(&write(Some(&source), &state, true).unwrap());
        assert!(
            main.contains(
                &with
                    .replace('S', "<w:sectPr><w:cols/></w:sectPr>")
                    .replace("<w:sectPr><w:cols/></w:sectPr>trange", "Strange")
            ),
            "{main}"
        );
    }
}

#[test]
fn a_header_of_word_is_read_with_its_three_parts_and_fields() {
    let tabs = r#"<w:pPr><w:pStyle w:val="Header"/><w:tabs><w:tab w:val="clear" w:pos="100"/><w:tab w:val="center" w:pos="4513"/><w:tab w:val="right" w:pos="9026"/></w:tabs></w:pPr>"#;
    let number = r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> PAGE  \* MERGEFORMAT </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:rPr><w:b/><w:noProof/></w:rPr><w:t>7</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#;
    let logo = r#"<w:r><w:drawing><a:x xmlns:a="urn:a" r:embed="rPic"/></w:drawing></w:r>"#;
    let head = format!(
        r#"<w:p>{tabs}{logo}<w:r><w:t xml:space="preserve"> School</w:t></w:r><w:r><w:tab/><w:t>Middle</w:t></w:r><w:r><w:tab/></w:r><w:r><w:t xml:space="preserve">Page </w:t></w:r>{number}</w:p>"#
    );
    // Word puts a page number into a box of its own.
    let foot = format!(
        r#"<w:sdt><w:sdtPr><w:id w:val="1"/></w:sdtPr><w:sdtContent><w:p><w:pPr><w:jc w:val="center"/></w:pPr>{number}</w:p></w:sdtContent></w:sdt>"#
    );
    let end = r#"<w:sectPr><w:headerReference w:type="default" r:id="rId1"/><w:footerReference w:type="default" r:id="rId2"/><w:pgSz w:w="11906" w:h="16838"/></w:sectPr>"#;
    let source = file(&(p("Text") + end), &[("header", &head), ("footer", &foot)]);
    let old = setup(&source);
    assert_eq!(words_of(&old.headers), "Picture School|Middle|Page 7");
    assert_eq!(words_of(&old.footers), "|7|");
    let line = &old.headers.usual.as_ref().unwrap().lines[0];
    assert_eq!(line.left[0].field.as_deref(), Some("kept"));
    assert_eq!(line.right[1].field.as_deref(), Some("page"));
    assert_eq!(line.right[1].format.as_ref().unwrap().bold, Some(true));
    // One word changes. The picture and the number keep their bytes, and the part keeps its place.
    let saved = with(&source, |p| {
        p.headers.usual.as_mut().unwrap().lines[0].middle[0].text = "Centre".into();
    });
    let after = part(&saved, "word/header1.xml");
    assert!(after.contains(logo) && after.contains(number) && after.contains("Centre") && !after.contains("Middle"));
    assert!(after.contains("w:pStyle"));
    assert_eq!(part(&saved, "word/footer2.xml"), part(&source, "word/footer2.xml"));
    assert_eq!(words_of(&setup(&saved).headers), "Picture School|Centre|Page 7");
    assert_eq!(main_of(&saved), main_of(&source));
    // Wider paper moves the middle and the right.
    let wide = with(&source, |p| (p.width, p.height) = (16838, 11906));
    assert!(part(&wide, "word/header1.xml").contains("<w:tab w:val=\"right\" w:pos=\"13958\"/>"));
    assert_eq!(words_of(&setup(&wide).headers), "Picture School|Middle|Page 7");
}

#[test]
fn a_word_that_changes_in_a_header_leaves_everything_around_it_alone() {
    let end = r#"<w:sectPr><w:headerReference w:type="default" r:id="rId1"/></w:sectPr>"#;
    let t = |text: &str| format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#);
    let tab = r#"<w:r><w:rPr><w:u w:val="single"/></w:rPr><w:tab/></w:r>"#;
    let page = r#"<w:fldSimple w:instr=" PAGE "><w:r><w:t>1</w:t></w:r></w:fldSimple>"#;
    let stops = |all: &[(&str, i32)]| -> String {
        let one = |(k, at): &(&str, i32)| format!(r#"<w:tab w:val="{k}" w:pos="{at}"/>"#);
        format!("<w:tabs>{}</w:tabs>", all.iter().map(one).collect::<String>())
    };
    let own = stops(&[("left", 2400)]);
    let word = stops(&[("center", 4000), ("right", 8000)]);
    let mark = r#"<w:bookmarkStart w:id="4" w:name="Here"/>"#;
    let close = r#"<w:bookmarkEnd w:id="4"/>"#;
    let one = |props: &str, inside: &str| format!("<w:p><w:pPr>{props}</w:pPr>{inside}</w:p>");
    let cases = [
        // Its own stop, two tabs in a row, a tab before a number, and tabs behind the words.
        one(&own, &format!("{}{tab}{}", t("Name"), t("Value"))),
        one(&word, &format!("{}{tab}{tab}{}", t("Name"), t("Value"))),
        one(&own, &format!("{}{tab}{page}{tab}", t("Value"))),
        one(&own, &format!("{}{tab}{tab}{tab}{}", t("Name"), t("Value"))),
        one(r#"<w:jc w:val="both"/>"#, &t("Value")),
        one(
            &(own.clone() + r#"<w:jc w:val="center"/>"#),
            &format!("{tab}{}", t("Value")),
        ),
        // Places in the text, in the line and around it.
        one("", &format!("{mark}{}{close}", t("Value"))),
        mark.to_owned() + &one("", &t("Value")) + close + &one("", &t("Other")),
        // A line of its own kind below the last one.
        one(
            r#"<w:pBdr><w:bottom w:val="double" w:sz="24" w:color="1F4E79"/></w:pBdr>"#,
            &t("Value"),
        ),
        one("", "<w:r><w:t>Firm</w:t><w:br/><w:t>Value</w:t></w:r>"),
    ];
    for raw in cases {
        let source = file(&(p("Text") + end), &[("header", &raw)]);
        let old = part(&source, "word/header1.xml");
        let saved = with(&source, |p| {
            let edge = p.headers.usual.as_mut().unwrap();
            assert!(!edge.kept, "{raw}");
            let line = &mut edge.lines[0];
            let mut all = line.left.iter_mut().chain(&mut line.middle).chain(&mut line.right);
            let piece = all.find(|p| p.text.contains("Value")).unwrap();
            piece.text = piece.text.replace("Value", "Value2");
        });
        let plain = |s: &str| s.replace(r#" xml:space="preserve""#, "").replace("<w:t></w:t>", "");
        // Only a run with a tab before the word is put together again.
        let plain = |s: &str| {
            plain(s)
                .replace(r#"<w:rPr><w:u w:val="single"/></w:rPr>"#, "")
                .replace("<w:tab/></w:r><w:r>", "<w:tab/>")
        };
        assert_eq!(
            plain(&part(&saved, "word/header1.xml")),
            plain(&old.replace("Value", "Value2"))
        );
    }
    // A number that comes to the right of words with their own stop does not move them.
    let source = file(
        &(p("Text") + end),
        &[("header", &one(&own, &format!("{}{tab}{}", t("Name"), t("Value"))))],
    );
    let number = said("1", false).usual.unwrap().lines[0].left[0].clone();
    let saved = with(&source, |p| {
        p.headers.usual.as_mut().unwrap().lines[0].right = vec![number.clone()]
    });
    let raw = part(&saved, "word/header1.xml");
    let room = setup(&saved).room();
    assert!(raw.contains(&stops(&[("left", 2400), ("right", room)])), "{raw}");
    assert_eq!(raw.matches("<w:tab/>").count(), 2);
    assert_eq!(words_of(&setup(&saved).headers), "Name\tValue||1");
    let saved = with(&saved, |p| p.headers.usual.as_mut().unwrap().lines[0].right.clear());
    assert!(part(&saved, "word/header1.xml").contains(&stops(&[("left", 2400)])));
    // A line of text above another one takes neither its look nor its border.
    let border = r#"<w:pBdr><w:bottom w:val="double" w:sz="24" w:color="1F4E79"/></w:pBdr>"#;
    let lines = one(r#"<w:jc w:val="right"/>"#, &t("First")) + &one(border, &t("Second"));
    let source = file(&(p("Text") + end), &[("header", &lines)]);
    let line = said("New", false).usual.unwrap().lines[0].clone();
    let saved = with(&source, |p| p.headers.usual.as_mut().unwrap().lines.push(line.clone()));
    let raw = part(&saved, "word/header1.xml");
    assert!(raw.contains(&one(r#"<w:jc w:val="right"/>"#, &t("First"))));
    assert_eq!(raw.matches(border).count(), 1);
    assert!(raw.find("Second") < raw.find(border));
    let saved = with(&source, |p| drop(p.headers.usual.as_mut().unwrap().lines.remove(0)));
    assert!(part(&saved, "word/header1.xml").contains(&one(border, &t("Second"))));
}

#[test]
fn a_logo_that_was_taken_out_of_a_header_leaves_the_file() {
    let end = r#"<w:sectPr><w:headerReference w:type="default" r:id="rId1"/></w:sectPr>"#;
    let logo = |id: &str| format!(r#"<w:r><w:drawing><a:x xmlns:a="urn:a" r:embed="{id}"/></w:drawing></w:r>"#);
    let raw = format!(
        "<w:p>{}{}<w:r><w:t>Club</w:t></w:r></w:p>",
        logo("rHeaderPicture1"),
        logo("rTwo")
    );
    let source = file(&(p("Text") + end), &[("header", &raw)]);
    let mut parts = unpack(&source).unwrap();
    let link = |id: &str, m: &str| format!(r#"<Relationship Id="{id}" Type="{REL}/image" Target="media/{m}.png"/>"#);
    let links = link("rHeaderPicture1", "one") + &link("rTwo", "two") + &link("rFree", "free");
    let links = format!(r#"{HEAD}<Relationships xmlns="{PARAGRAPH}">{links}</Relationships>"#);
    set(&mut parts, "word/_rels/header1.xml.rels", links);
    for m in ["one", "two", "free"] {
        parts.push((format!("word/media/{m}.png"), vec![1, 2, 3]));
    }
    let source = package(&parts).unwrap();
    let saved = with(&source, |p| {
        drop(p.headers.usual.as_mut().unwrap().lines[0].left.remove(0))
    });
    let parts = unpack(&saved).unwrap();
    assert!(
        !has(&parts, "word/media/one.png") && has(&parts, "word/media/two.png") && has(&parts, "word/media/free.png")
    );
    let rels = part(&saved, "word/_rels/header1.xml.rels");
    assert!(!rels.contains("one.png") && rels.contains("two.png") && rels.contains("free.png"));
    // A new one gets a name that no picture of the file has.
    let mut png = std::io::Cursor::new(Vec::new());
    let image = image::RgbaImage::from_pixel(6, 3, image::Rgba([200, 20, 20, 255]));
    image.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let new = rich::Piece {
        text: "Picture".into(),
        field: Some("picture".into()),
        picture: Some(picture::prepare(png.get_ref()).unwrap()),
        ..Default::default()
    };
    let saved = with(&source, |p| {
        p.headers.usual.as_mut().unwrap().lines[0].right = vec![new.clone()]
    });
    assert!(part(&saved, "word/_rels/header1.xml.rels").contains("rHeaderPicture2"));
}

#[test]
fn a_header_of_a_section_in_a_box_does_not_change_with_another_section() {
    let end = r#"<w:sectPr><w:headerReference w:type="default" r:id="rId1"/></w:sectPr>"#;
    let cover = format!("<w:sdt><w:sdtContent><w:p><w:pPr>{end}</w:pPr></w:p></w:sdtContent></w:sdt>");
    let source = file(&(cover + &p("Text") + end), &[("header", &p("Old"))]);
    let saved = with(&source, |p| {
        p.headers.usual.as_mut().unwrap().lines[0].left[0].text = "New".into()
    });
    assert_eq!(part(&saved, "word/header1.xml"), part(&source, "word/header1.xml"));
    assert_eq!(words_of(&setup(&saved).headers), "New||");
}

#[test]
fn a_section_that_ends_after_a_cover_page_can_be_saved() {
    let cover = r#"<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val="Cover Pages"/><w:docPartUnique/></w:docPartObj></w:sdtPr><w:sdtContent><w:p><w:r><w:t>Cover</w:t></w:r></w:p><w:p><w:r><w:br w:type="page"/></w:r></w:p></w:sdtContent></w:sdt>"#;
    let nested = "<w:tbl><w:tr><w:tc><w:tbl><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl><w:p/></w:tc></w:tr></w:tbl>";
    let source = file(&(cover.to_owned() + &p("One") + nested + &p("Two")), &[]);
    let state = read(Some(&source)).unwrap();
    // The page is told which parts are no paragraphs, so that it puts an empty one behind them.
    let looks = serde_json::to_value(state.styles.as_ref().unwrap()).unwrap();
    let apart: Vec<_> = (0..4).map(|i| looks["blocks"][i]["apart"] == true).collect();
    assert_eq!(apart, [true, false, true, false]);
    for at in [1, 3] {
        // Neither the box nor the table can hold the end itself.
        let mut state = read(Some(&source)).unwrap();
        state.blocks[at - 1].ends.clone_from(&state.setup);
        assert!(write(Some(&source), &state, true).is_err());
        let mut state = read(Some(&source)).unwrap();
        let ends = Block {
            ends: state.setup.clone(),
            ..Default::default()
        };
        state.blocks.insert(at, ends);
        let saved = write(Some(&source), &state, true).unwrap();
        let main = main_of(&saved);
        assert!(main.contains(cover) && main.contains(nested));
        let again = read(Some(&saved)).unwrap();
        assert_eq!(again.blocks.iter().position(|b| b.ends.is_some()), Some(at));
    }
}

#[test]
fn a_header_that_changes_keeps_its_content_controls() {
    let r = |text: &str| format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#);
    let sdt = |props: &str, inside: &str| {
        format!("<w:sdt><w:sdtPr>{props}</w:sdtPr><w:sdtContent>{inside}</w:sdtContent></w:sdt>")
    };
    let day =
        r#"<w:tag w:val="day"/><w:date w:fullDate="2026-01-02T00:00:00Z"><w:dateFormat w:val="M/d/yyyy"/></w:date>"#;
    let hint = r#"<w:tag w:val="who"/><w:showingPlcHdr/><w:text/>"#;
    let empty = sdt(r#"<w:tag w:val="empty"/>"#, "<w:r><w:t/></w:r>");
    let first = format!(
        "<w:p>{}{}{}{}{empty}</w:p>",
        r("Of "),
        sdt(day, &r("1/2/2026")),
        r(" by "),
        sdt(hint, &r("Your name"))
    );
    let outer = |inside: &str| sdt(r#"<w:tag w:val="outer"/>"#, inside);
    let box_ = r#"<w:tag w:val="both"/>"#;
    let head = first.clone() + &outer(&sdt(box_, &(p("Second") + &p("Third")))) + &format!("<w:p>{}</w:p>", r("Last"));
    let end = r#"<w:sectPr><w:headerReference w:type="default" r:id="rId1"/></w:sectPr>"#;
    let source = file(&(p("Text") + end), &[("header", &head)]);
    assert_eq!(setup(&source).headers.usual.unwrap().lines.len(), 4);
    let saved = |change: &dyn Fn(&mut Vec<edges::Line>)| {
        let file = with(&source, |p| change(&mut p.headers.usual.as_mut().unwrap().lines));
        let words = words_of(&setup(&file).headers);
        (part(&file, "word/header1.xml"), words)
    };
    // Another line changes: everything else keeps its bytes.
    let (xml, _) = saved(&|l| l[3].left[0].text = "End".into());
    assert!(xml.contains(&head.replace("Last", "End")), "{xml}");
    // Words beside a control stay beside it.
    let (xml, words) = saved(&|l| l[0].left[2].text = " from ".into());
    assert!(xml.contains(&head.replace(" by ", " from ")), "{xml}");
    assert!(words.starts_with("Of 1/2/2026 from Your name|"), "{words}");
    // A bold date is still the same date.
    let bold = format::Appearance {
        bold: Some(true),
        ..Default::default()
    };
    let (xml, _) = saved(&|l| l[0].left[1].format = Some(bold.clone()));
    let at = xml.find(&format!("<w:sdtPr>{day}</w:sdtPr>")).expect(&xml);
    assert!(xml[at..].split("</w:sdt>").next().unwrap().contains("<w:b"));
    // With other words it is no hint any more, and not the day that was chosen.
    let (xml, _) = saved(&|l| {
        l[0].left[1].text = "Soon".into();
        l[0].left[3].text = "Ann".into();
    });
    assert!(!xml.contains("fullDate") && !xml.contains("showingPlcHdr"), "{xml}");
    assert!(xml.contains("M/d/yyyy") && xml.contains("<w:text/>") && xml.contains(&empty));
    // A new line in a box is in it, and one that is gone leaves the others there.
    let (xml, words) = saved(&|l| {
        let mut new = edges::Line::default();
        new.left.push(rich::Piece {
            text: "New".into(),
            ..Default::default()
        });
        l.insert(2, new);
    });
    assert!(
        xml.contains(&(first.clone() + "<w:sdt><w:sdtPr><w:tag w:val=\"outer\"/>")),
        "{xml}"
    );
    let inside = xml.split(box_).nth(1).unwrap().split("</w:sdt>").next().unwrap();
    assert!(
        inside.contains("Second") && inside.contains("New") && inside.contains("Third"),
        "{xml}"
    );
    assert!(words.contains("New"));
    let (xml, _) = saved(&|l| drop(l.remove(1)));
    assert!(xml.contains(&outer(&sdt(box_, &p("Third")))), "{xml}");
}

#[test]
fn a_control_around_a_watermark_or_around_two_parts_of_a_line_stays() {
    let end = r#"<w:sectPr><w:headerReference w:type="default" r:id="rId1"/></w:sectPr>"#;
    let t = |text: &str| format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#);
    let sdt = |tag: &str, inside: &str| {
        format!(r#"<w:sdt><w:sdtPr><w:tag w:val="{tag}"/></w:sdtPr><w:sdtContent>{inside}</w:sdtContent></w:sdt>"#)
    };
    let mark = r#"<w:r><w:pict><v:shape xmlns:v="urn:schemas-microsoft-com:vml"><v:textpath string="DRAFT"/></v:shape></w:pict></w:r>"#;
    let (mark, tab) = (sdt("mark", mark), "<w:r><w:tab/></w:r>");
    let stops =
        r#"<w:pPr><w:tabs><w:tab w:val="center" w:pos="4513"/><w:tab w:val="right" w:pos="9026"/></w:tabs></w:pPr>"#;
    let both = sdt("both", &(t("Left") + tab + &t("Middle")));
    let head = format!("<w:p>{stops}{mark}{both}{tab}{}</w:p>", t("Right"));
    let source = file(&(p("Text") + end), &[("header", &head)]);
    let edge = setup(&source).headers.usual.unwrap();
    assert_eq!(edge.watermark.as_deref(), Some("DRAFT"));
    let saved = with(&source, |p| {
        p.headers.usual.as_mut().unwrap().lines[0].right[0].text = "End".into()
    });
    let xml = part(&saved, "word/header1.xml");
    assert!(xml.contains(&head.replace("Right", "End")), "{xml}");
    // Another watermark is one of its own. The words keep their control.
    let saved = with(&source, |p| {
        p.headers.usual.as_mut().unwrap().watermark = Some("Copy".into())
    });
    let xml = part(&saved, "word/header1.xml");
    assert!(
        xml.contains(&both) && xml.contains("\"Copy\"") && !xml.contains("DRAFT"),
        "{xml}"
    );
}

#[test]
fn nested_controls_of_a_header_are_never_written_twice() {
    let end = r#"<w:sectPr><w:headerReference w:type="default" r:id="rId1"/></w:sectPr>"#;
    let t = |text: &str| format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#);
    let sdt = |props: &str, inside: &str| {
        format!("<w:sdt><w:sdtPr>{props}</w:sdtPr><w:sdtContent>{inside}</w:sdtContent></w:sdt>")
    };
    let nested = |inside: &str| sdt(r#"<w:tag w:val="o"/>"#, &sdt(r#"<w:tag w:val="i"/>"#, inside));
    let mark = r#"<w:r><w:pict><v:shape xmlns:v="urn:schemas-microsoft-com:vml"><v:textpath string="DRAFT"/></v:shape></w:pict></w:r>"#;
    let place = r#"<w:bookmarkStart w:id="7" w:name="here"/>"#;
    let changed = |head: &str, times: usize| {
        let mut source = file(&(p("Text") + end), &[("header", &format!("<w:p>{head}</w:p>"))]);
        for i in 0..times {
            source = with(&source, |p| {
                let line = &mut p.headers.usual.as_mut().unwrap().lines[0];
                line.left.last_mut().unwrap().text = format!("End {i}");
            });
        }
        (part(&source, "word/header1.xml"), words_of(&setup(&source).headers))
    };
    let once = |xml: &str| {
        for tag in ["\"o\"", "\"i\""] {
            assert!(xml.matches(tag).count() <= 1, "{xml}");
        }
    };
    // Around a watermark and words, around a watermark and a place, and around nothing.
    let (xml, words) = changed(&(nested(&(mark.to_owned() + &t("Inner"))) + &t(" Tail")), 2);
    once(&xml);
    assert_eq!(
        (xml.matches("Inner").count(), xml.matches("DRAFT").count()),
        (1, 1),
        "{xml}"
    );
    assert!(words.contains("InnerEnd 1"), "{words}");
    let marked = format!(r#"{place}{mark}<w:bookmarkEnd w:id="7"/>"#);
    let (xml, _) = changed(&(nested(&marked) + &t("Tail")), 2);
    once(&xml);
    assert_eq!(
        (xml.matches(place).count(), xml.matches("DRAFT").count()),
        (1, 1),
        "{xml}"
    );
    let (xml, _) = changed(&(t("Word") + &nested("<w:r><w:t/></w:r>")), 3);
    once(&xml);
    assert!(xml.contains(&nested("<w:r><w:t/></w:r>")), "{xml}");
}

#[test]
fn a_hint_in_a_header_takes_in_no_tab_and_ends_with_new_words() {
    let end = r#"<w:sectPr><w:headerReference w:type="default" r:id="rId1"/></w:sectPr>"#;
    let t = |text: &str| format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#);
    let sdt = |props: &str, inside: &str| {
        format!("<w:sdt><w:sdtPr>{props}</w:sdtPr><w:sdtContent>{inside}</w:sdtContent></w:sdt>")
    };
    let hint = sdt("<w:showingPlcHdr/><w:text/>", &t("Your name"));
    let head = format!("<w:p>{}<w:r><w:tab/></w:r>{hint}</w:p>", t("Name:"));
    let source = file(&(p("Text") + end), &[("header", &head)]);
    let saved = with(&source, |p| {
        p.headers.usual.as_mut().unwrap().lines[0].left[0].text = "Who:".into()
    });
    let xml = part(&saved, "word/header1.xml");
    let before = xml.split(&hint).next().filter(|b| *b != xml).expect(&xml);
    assert!(before.contains("<w:tab/>") && before.contains("Who:"), "{xml}");
    assert_eq!(xml.matches("<w:tab/>").count(), 1);
    // A page number in the middle of a day, and a line in the middle of a hint, are words of the person.
    let day = sdt(r#"<w:date w:fullDate="2026-01-02T00:00:00Z"/>"#, &t("1/2/2026"));
    let source = file(&(p("Text") + end), &[("header", &format!("<w:p>{day}</w:p>"))]);
    let saved = with(&source, |p| {
        let left = &mut p.headers.usual.as_mut().unwrap().lines[0].left;
        let mut rest = left[0].clone();
        left[0].text = "1/2/".into();
        rest.text = "2026".into();
        left.push(rich::Piece {
            text: "1".into(),
            field: Some("page".into()),
            ..Default::default()
        });
        left.push(rest);
    });
    let xml = part(&saved, "word/header1.xml");
    assert!(xml.contains("PAGE") && !xml.contains("fullDate"), "{xml}");
    let both = sdt("<w:showingPlcHdr/>", &(p("One") + &p("Two")));
    let source = file(&(p("Text") + end), &[("header", &both)]);
    let saved = with(&source, |p| {
        let lines = &mut p.headers.usual.as_mut().unwrap().lines;
        lines.insert(1, edges::Line::default());
    });
    let xml = part(&saved, "word/header1.xml");
    assert!(xml.contains("One") && !xml.contains("showingPlcHdr"), "{xml}");
    // A line above it changes nothing in it, also when it has a line without words.
    let three = sdt("<w:showingPlcHdr/>", &(p("One") + "<w:p/>" + &p("Two")));
    let source = file(&(p("Text") + end), &[("header", &(p("Top") + &three))]);
    let saved = with(&source, |p| {
        let lines = &mut p.headers.usual.as_mut().unwrap().lines;
        let mut new = edges::Line::default();
        new.left.push(rich::Piece {
            text: "New".into(),
            ..Default::default()
        });
        lines.insert(1, new);
    });
    let xml = part(&saved, "word/header1.xml");
    assert!(xml.contains("New") && xml.contains("showingPlcHdr"), "{xml}");
}

#[test]
fn a_date_whose_form_comes_from_another_field_gets_no_broken_code() {
    let sign = |kind: &str| format!(r#"<w:r><w:fldChar w:fldCharType="{kind}"/></w:r>"#);
    let code = |text: &str| format!(r#"<w:r><w:instrText xml:space="preserve">{text}</w:instrText></w:r>"#);
    let field = [
        sign("begin"),
        code(r#" DATE \@ ""#),
        sign("begin"),
        code(" DOCPROPERTY Form "),
        sign("end"),
        code(r#"" "#),
        sign("separate"),
        "<w:r><w:t>1/2/2026</w:t></w:r>".into(),
        sign("end"),
    ]
    .concat();
    let end = r#"<w:sectPr><w:headerReference w:type="default" r:id="rId1"/></w:sectPr>"#;
    let source = file(&(p("Text") + end), &[("header", &format!("<w:p>{field}</w:p>"))]);
    let saved = with(&source, |p| {
        p.headers.usual.as_mut().unwrap().lines[0].left[0].format = Some(format::Appearance {
            bold: Some(true),
            ..Default::default()
        })
    });
    let xml = part(&saved, "word/header1.xml");
    assert!(xml.contains("DATE") && !xml.contains("DOCPROPERTY Form ?"), "{xml}");
}

#[test]
fn a_date_in_a_header_keeps_its_form_when_it_gets_another_look() {
    let code = r#" DATE \@ "M/d/yyyy" "#;
    let long = format!(
        r#"<w:r><w:fldChar w:fldCharType="begin" w:fldLock="1"/></w:r><w:r><w:instrText xml:space="preserve">{code}</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>1/2/2026</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#
    );
    let quoted = code.replace('"', "&quot;");
    let short = format!(r#"<w:fldSimple w:instr="{quoted}"><w:r><w:t>1/2/2026</w:t></w:r></w:fldSimple>"#);
    let end = r#"<w:sectPr><w:headerReference w:type="default" r:id="rId1"/></w:sectPr>"#;
    for (field, lock) in [(long, " w:fldLock=\"1\""), (short, "")] {
        let source = file(&(p("Text") + end), &[("header", &format!("<w:p>{field}</w:p>"))]);
        let saved = with(&source, |p| {
            let piece = &mut p.headers.usual.as_mut().unwrap().lines[0].left[0];
            assert_eq!(
                (piece.field.as_deref(), piece.text.as_str()),
                (Some("date"), "1/2/2026")
            );
            piece.format = Some(format::Appearance {
                italic: Some(true),
                ..Default::default()
            });
        });
        let xml = part(&saved, "word/header1.xml");
        assert!(
            xml.contains(&format!("<w:fldSimple w:instr=\"{quoted}\"{lock}>")),
            "{xml}"
        );
        assert!(xml.contains("<w:i") && xml.contains("1/2/2026"), "{xml}");
    }
}

#[test]
fn columns_of_different_widths_keep_them_when_only_the_line_between_changes() {
    let cols = r#"<w:cols w:num="2" w:space="700" w:equalWidth="0"><w:col w:w="3000" w:space="700"/><w:col w:w="5000"/></w:cols>"#;
    let source = file(&(p("Text") + &format!("<w:sectPr>{cols}</w:sectPr>")), &[]);
    let saved = main_of(&with(&source, |p| p.divided = true));
    let wanted = cols.replace("w:equalWidth=\"0\"", "w:equalWidth=\"0\" w:sep=\"1\"");
    assert!(saved.contains(&wanted), "{saved}");
}

#[test]
fn what_is_not_understood_in_a_header_stays_and_can_only_be_replaced() {
    let table = r#"<w:tbl><w:tr><w:tc><w:p><w:r><w:t>In a table</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p/>"#;
    let hidden = r#"<w:p><w:r><w:rPr><w:vanish/></w:rPr><w:t>Secret</w:t></w:r></w:p>"#;
    let tracked = r#"<w:p><w:ins w:id="1" w:author="A"><w:r><w:t>New</w:t></w:r></w:ins></w:p>"#;
    let end = r#"<w:sectPr><w:headerReference w:type="default" r:id="rId1"/></w:sectPr>"#;
    for (raw, shown) in [(table, "In a table"), (hidden, ""), (tracked, "New")] {
        let source = file(&(p("Text") + end), &[("header", raw)]);
        let edge = setup(&source).headers.usual.unwrap();
        assert!(edge.kept);
        assert_eq!(edge.shown, shown);
        let mut state = read(Some(&source)).unwrap();
        let mut paper = state.setup.clone().unwrap();
        paper.headers.usual.as_mut().unwrap().lines = said("Mine", false).usual.unwrap().lines;
        state.blocks[0].paper = Some(paper);
        assert!(write(Some(&source), &state, true).is_err());
        // Margins and a watermark leave it alone.
        let saved = with(&source, |p| {
            p.left = 2000;
            p.headers.usual.as_mut().unwrap().watermark = Some("Draft".into());
        });
        assert!(part(&saved, "word/header1.xml").contains(raw));
        assert_eq!(setup(&saved).headers.usual.unwrap().watermark.as_deref(), Some("Draft"));
        // A new one takes its place, and the old words do not stay behind in the file.
        let saved = with(&source, |p| p.headers = said("Mine", false));
        let parts = unpack(&saved).unwrap();
        assert!(!parts
            .iter()
            .any(|p| p.0 == "word/header1.xml" && String::from_utf8_lossy(&p.1).contains(raw)));
        assert!(!has(&parts, "word/header1.xml") && !xml(&parts, TYPES).unwrap().contains("header1.xml"));
        assert_eq!(words_of(&setup(&saved).headers), "Mine||");
    }
}

#[test]
fn a_header_can_be_removed_with_its_picture_but_not_a_picture_of_the_text() {
    let end = r#"<w:sectPr><w:headerReference w:type="default" r:id="rId1"/><w:headerReference w:type="first" r:id="rId2"/><w:titlePg/></w:sectPr>"#;
    let source = file(&(p("Text") + end), &[("header", &p("Usual")), ("header", &p("First"))]);
    let mut parts = unpack(&source).unwrap();
    let link = |m: &str| {
        format!(
            r#"{HEAD}<Relationships xmlns="{PARAGRAPH}"><Relationship Id="rPic" Type="{REL}/image" Target="media/{m}"/><Relationship Id="rTwo" Type="{REL}/image" Target="media/both.png"/></Relationships>"#
        )
    };
    set(&mut parts, "word/_rels/header1.xml.rels", link("logo.png"));
    set(&mut parts, "word/_rels/header2.xml.rels", link("other.png"));
    for m in ["logo", "other", "both"] {
        parts.push((format!("word/media/{m}.png"), vec![1, 2, 3]));
    }
    let source = package(&parts).unwrap();
    let saved = unpack(&with(&source, |p| p.headers.usual = None)).unwrap();
    for gone in ["word/header1.xml", "word/_rels/header1.xml.rels", "word/media/logo.png"] {
        assert!(!has(&saved, gone), "{gone}");
    }
    for stays in ["word/header2.xml", "word/media/other.png", "word/media/both.png"] {
        assert!(has(&saved, stays), "{stays}");
    }
    assert!(!xml(&saved, RELS).unwrap().contains("rId1\""));
}

#[test]
fn new_headers_have_places_fields_a_line_and_a_watermark() {
    let mut state = read(None).unwrap();
    state.blocks[0].text = "Text".into();
    let piece = |text: &str, field: Option<&str>| rich::Piece {
        text: text.into(),
        field: field.map(Into::into),
        ..Default::default()
    };
    let mut head = said("Left & more", false).usual.unwrap();
    head.rule = true;
    head.watermark = Some("Confidential <1>".into());
    head.lines[0].left[0].format = Some(format::Appearance {
        bold: Some(true),
        size: Some(9.0),
        ..Default::default()
    });
    head.lines[0].right = vec![
        piece("Page ", None),
        piece("1", Some("page")),
        piece(" of ", None),
        piece("5", Some("pages")),
    ];
    let mut paper = page::Paper {
        first_page: true,
        ..Default::default()
    };
    paper.headers.usual = Some(head);
    paper.headers.even = said("Even", false).usual;
    paper.headers.first = Some(edges::Edge::default());
    state.blocks[0].paper = Some(paper);
    state.blocks[0].book = Some(book::Book {
        color: Some("FFF8E7".into()),
        mirrored: true,
        even_pages: true,
    });
    let saved = write(None, &state, true).unwrap();
    let raw = part(&saved, "word/header1.xml");
    assert!(raw.contains("PowerPlusWaterMarkObject") && raw.contains("string=\"Confidential &lt;1&gt;\""));
    assert!(raw.contains("<w:pBdr><w:bottom") && raw.contains("w:instr=\" NUMPAGES \""));
    let settings = part(&saved, "word/settings.xml");
    let order: Vec<_> = ["displayBackgroundShape", "mirrorMargins", "evenAndOddHeaders"]
        .map(|n| settings.find(n).unwrap())
        .into();
    assert!(order.is_sorted());
    assert!(main_of(&saved).contains("<w:background w:color=\"FFF8E7\"/><w:body>"));
    let again = read(Some(&saved)).unwrap();
    assert_eq!(again.book, state.blocks[0].book.clone().unwrap());
    let mut now = again.setup.unwrap();
    assert!(now.first_page && now.headers.first.as_ref().unwrap().lines.is_empty());
    assert_eq!(words_of(&now.headers), "Left & more||Page 1 of 5");
    let edge = now.headers.usual.as_mut().unwrap();
    assert!(edge.rule);
    assert_eq!(edge.watermark.as_deref(), Some("Confidential <1>"));
    // The watermark and the line go without the words.
    (edge.watermark, edge.rule) = (None, false);
    let mut state = read(Some(&saved)).unwrap();
    state.blocks[0].paper = Some(now);
    state.blocks[0].book = Some(book::Book::default());
    let saved = write(Some(&saved), &state, true).unwrap();
    let raw = part(&saved, "word/header1.xml");
    assert!(!raw.contains("PowerPlus") && !raw.contains("pBdr") && raw.contains("Left &amp; more"));
    assert!(!main_of(&saved).contains("w:background"));
    assert_eq!(read(Some(&saved)).unwrap().book, book::Book::default());
}

#[test]
fn a_header_gets_a_picture_that_is_seen_again_and_keeps_its_bytes() {
    let mut png = std::io::Cursor::new(Vec::new());
    let image = image::RgbaImage::from_pixel(60, 30, image::Rgba([200, 20, 20, 255]));
    image.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let logo = |width: u32| rich::Piece {
        text: "Picture".into(),
        field: Some("picture".into()),
        picture: Some(picture::Picture {
            width,
            description: "Our <logo>".into(),
            ..picture::prepare(png.get_ref()).unwrap()
        }),
        ..Default::default()
    };
    let mut state = read(None).unwrap();
    state.blocks[0].text = "Text".into();
    let mut paper = page::Paper::default();
    paper.headers.usual = said("Club", false).usual;
    paper.headers.usual.as_mut().unwrap().lines[0].right = vec![logo(60)];
    paper.footers.usual = said("", false).usual;
    paper.footers.usual.as_mut().unwrap().lines[0].middle = vec![logo(120), logo(48)];
    state.blocks[0].paper = Some(paper);
    let saved = write(None, &state, true).unwrap();
    assert!(part(&saved, "word/header1.xml").contains("r:embed=\"rHeaderPicture1\""));
    assert!(part(&saved, "word/_rels/header1.xml.rels").contains("Target=\"media/header1.png\""));
    assert!(part(&saved, "word/_rels/footer1.xml.rels").contains("Target=\"media/header3.png\""));

    let mut state = read(Some(&saved)).unwrap();
    let mut now = state.setup.clone().unwrap();
    let edge = now.headers.usual.as_mut().unwrap();
    let shown = edge.lines[0].right[0].picture.as_ref().unwrap();
    assert_eq!((shown.width, shown.description.as_str()), (60, "Our <logo>"));
    // Words change next to it, and a second picture comes. The first one keeps its bytes.
    let bytes = |data: &[u8], text: &str| {
        let raw = part(data, "word/header1.xml");
        let from = raw.find(text).unwrap();
        let end = from + raw[from..].find("</w:drawing>").unwrap();
        raw[from..end].to_owned()
    };
    let before = bytes(&saved, "<w:drawing>");
    edge.lines[0].left[0].text = "Rowing club".into();
    edge.lines[0].middle = vec![logo(48)];
    state.blocks[0].paper = Some(now);
    let again = write(Some(&saved), &state, true).unwrap();
    let raw = part(&again, "word/header1.xml");
    assert!(raw.contains("Rowing club") && raw.contains(&before) && raw.contains("rHeaderPicture4"));
    let mut state = read(Some(&again)).unwrap();
    let mut now = state.setup.clone().unwrap();
    // One that is too high for a header is refused, and removing the header takes its pictures along.
    let high = rich::Piece {
        picture: logo(600).picture,
        ..logo(600)
    };
    now.headers.usual.as_mut().unwrap().lines[0].left = vec![high];
    state.blocks[0].paper = Some(now.clone());
    assert!(write(Some(&again), &state, true).is_err());
    now.headers.usual = None;
    state.blocks[0].paper = Some(now);
    let last = write(Some(&again), &state, true).unwrap();
    let names: Vec<String> = unpack(&last).unwrap().into_iter().map(|p| p.0).collect();
    assert!(
        !names
            .iter()
            .any(|n| n.ends_with("header1.png") || n.ends_with("header4.png")),
        "{names:?}"
    );
    assert!(names.iter().any(|n| n.ends_with("header3.png")));
}

#[test]
fn settings_of_a_file_keep_everything_else_and_their_order() {
    let source = file(&(p("Text") + "<w:sectPr/>"), &[]);
    let mut parts = unpack(&source).unwrap();
    let inside =
        r#"<w:zoom w:percent="90"/><w:defaultTabStop w:val="720"/><w:summaryLength w:val="1"/><w:compat/><w:rsids/>"#;
    set(
        &mut parts,
        "word/settings.xml",
        format!(r#"{HEAD}<w:settings xmlns:w="{W}">{inside}</w:settings>"#),
    );
    let source = package(&parts).unwrap();
    let mut state = read(Some(&source)).unwrap();
    state.blocks[0].book = Some(book::Book {
        mirrored: true,
        even_pages: true,
        ..Default::default()
    });
    let saved = write(Some(&source), &state, true).unwrap();
    let wanted = r#"<w:zoom w:percent="90"/><w:mirrorMargins/><w:defaultTabStop w:val="720"/><w:summaryLength w:val="1"/><w:evenAndOddHeaders/><w:compat/><w:rsids/>"#;
    assert!(part(&saved, "word/settings.xml").contains(wanted));
    // Settings that are the same leave the file as it is.
    let mut state = read(Some(&saved)).unwrap();
    state.blocks[0].book = Some(state.book.clone());
    assert_eq!(write(Some(&saved), &state, true).unwrap(), saved);
}

#[test]
fn values_nobody_can_choose_are_refused() {
    let source = file(&(p("Text") + "<w:sectPr/>"), &[]);
    let state = read(Some(&source)).unwrap();
    let paper = state.setup.clone().unwrap();
    let mut field = said("x", true);
    field.usual.as_mut().unwrap().lines[0].left[1].field = Some("INCLUDETEXT".into());
    let mut stranger = said("x", false);
    stranger.usual.as_mut().unwrap().part = Some("rId99".into());
    let mut kept = said("x", false);
    kept.usual.as_mut().unwrap().lines[0].left[0].field = Some("kept".into());
    for change in [
        page::Paper {
            vertical: Some("\"/><w:x".into()),
            ..paper.clone()
        },
        page::Paper {
            number_format: Some("evil".into()),
            ..paper.clone()
        },
        page::Paper {
            width: 40000,
            ..paper.clone()
        },
        page::Paper {
            binding: -5,
            ..paper.clone()
        },
        page::Paper {
            origin: Some(4),
            ..paper.clone()
        },
        page::Paper {
            border: Some(page::Border {
                style: "single".into(),
                width: 4,
                color: "red".into(),
            }),
            ..paper.clone()
        },
        page::Paper {
            headers: field,
            ..paper.clone()
        },
        page::Paper {
            headers: stranger,
            ..paper.clone()
        },
        page::Paper {
            headers: kept,
            ..paper.clone()
        },
        page::Paper {
            headers: said(&"x".repeat(2001), false),
            ..paper.clone()
        },
    ] {
        let mut state = read(Some(&source)).unwrap();
        state.blocks[0].paper = Some(change.clone());
        assert!(write(Some(&source), &state, true).is_err(), "{change:?}");
    }
    let mut state = state;
    state.blocks[0].book = Some(book::Book {
        color: Some("red".into()),
        ..Default::default()
    });
    assert!(write(Some(&source), &state, true).is_err());
}
