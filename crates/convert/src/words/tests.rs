use super::*;

fn fixture() -> Vec<u8> {
    let mut parts = blank();
    set(&mut parts, MAIN, format!("{HEAD}<w:document xmlns:w=\"{W}\"><w:body><w:p w:rsidR=\"12345678\"><w:r><w:rPr><w:b/></w:rPr><w:t>Original</w:t></w:r></w:p><w:tbl><w:tr><w:tc><w:p><w:r><w:t>Protected</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:sectPr/></w:body></w:document>"));
    parts.push(("word/media/picture.png".into(), vec![1, 2, 3]));
    package(&parts).unwrap()
}

#[test]
fn unchanged_roundtrip_is_exact_and_edits_keep_unknown_parts() {
    let file = fixture();
    let mut state = read(Some(&file)).unwrap();
    assert_eq!(state.blocks.len(), 2);
    assert!(state.blocks[1].locked);
    assert_eq!(write(Some(&file), &state, true).unwrap(), file);
    state.blocks[0].text = "New & safer\nSecond".into();
    let copy = write(Some(&file), &state, true).unwrap();
    assert_eq!(read(Some(&copy)).unwrap().blocks[0].text, "New & safer\nSecond");
    let parts = unpack(&copy).unwrap();
    let xml = xml(&parts, MAIN).unwrap();
    assert!(xml.contains("<w:rPr><w:b/></w:rPr>"));
    assert!(
        xml.contains("<w:tbl><w:tr><w:tc><w:p><w:r><w:t>Protected</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:sectPr/>")
    );
    assert_eq!(parts.iter().find(|p| p.0.ends_with("png")).unwrap().1, [1, 2, 3]);
    assert!(write(Some(&copy), &state, true).is_err());
    state.blocks[1].text.clear();
    assert!(write(Some(&file), &state, true).is_err());
}

#[test]
fn suggestions_and_comments_use_word_markup_but_clean_exports_omit_them() {
    let mut state = read(None).unwrap();
    let b = &mut state.blocks[0];
    b.text = "Tomorrow".into();
    b.before = Some("Today".into());
    b.comment = Some("Why <now>?".into());
    b.date = Some("2026-03-01T10:20:30Z".into());
    let saved = write(None, &state, true).unwrap();
    let parts = unpack(&saved).unwrap();
    let body = xml(&parts, MAIN).unwrap();
    for tag in ["<w:ins ", "<w:del ", "<w:commentReference ", "Today", "Tomorrow"] {
        assert!(body.contains(tag));
    }
    assert!(xml(&parts, COMMENTS).unwrap().contains("Why &lt;now&gt;?"));
    assert!(xml(&parts, RELS).unwrap().contains("comments.xml"));
    let clean = unpack(&write(None, &state, false).unwrap()).unwrap();
    let body = xml(&clean, MAIN).unwrap();
    assert!(body.contains("Tomorrow") && !body.contains("Today") && !body.contains("commentReference"));
    assert!(xml(&clean, COMMENTS).is_err());
}

#[test]
fn existing_word_suggestions_can_be_resolved_without_losing_comments() {
    let mut state = read(None).unwrap();
    let b = &mut state.blocks[0];
    b.text = "Tomorrow".into();
    b.before = Some("Now".into());
    b.author = Some("Review & team".into());
    b.comment = Some("Check the date".into());
    let file = write(None, &state, true).unwrap();
    let mut reread = read(Some(&file)).unwrap();
    assert_eq!(reread.notes[0].text, "Check the date");
    assert_eq!(reread.notes[0].index, Some(0));
    assert_eq!(reread.blocks[0].before.as_deref(), Some("Now"));
    assert_eq!(reread.blocks[0].author.as_deref(), Some("Review & team"));
    assert_eq!(write(Some(&file), &reread, true).unwrap(), file);
    reread.blocks[0].before = None;
    for chosen in ["Tomorrow", "Now"] {
        reread.blocks[0].text = chosen.into();
        let result = write(Some(&file), &reread, true).unwrap();
        let parts = unpack(&result).unwrap();
        let body = xml(&parts, MAIN).unwrap();
        assert!(body.contains("commentRangeStart") && !body.contains("<w:ins") && !body.contains("<w:del"));
        let check = read(Some(&result)).unwrap();
        assert_eq!(check.blocks[0].text, chosen);
        assert_eq!(check.notes[0].text, "Check the date");
    }
    reread.blocks[0].text = "Unapproved".into();
    assert!(write(Some(&file), &reread, true).is_err());
}

#[test]
fn tracks_inside_a_sentence_keep_the_other_runs_and_their_style() {
    let mut parts = blank();
    set(&mut parts, MAIN, format!("{HEAD}<w:document xmlns:w=\"{W}\"><w:body><w:p><w:r><w:t>Hello </w:t></w:r><w:del w:author=\"Sam\" w:id=\"4\"><w:r><w:rPr><w:b/></w:rPr><w:delText>Tom</w:delText></w:r></w:del><w:ins w:author=\"Sam\" w:id=\"5\"><w:r><w:t>Alex</w:t></w:r></w:ins><w:r><w:t>!</w:t></w:r></w:p></w:body></w:document>"));
    let file = package(&parts).unwrap();
    let mut review = read(Some(&file)).unwrap();
    let b = &mut review.blocks[0];
    assert_eq!(b.text, "Hello Alex!");
    assert_eq!(b.before.as_deref(), Some("Hello Tom!"));
    b.text = b.before.take().unwrap();
    let result = unpack(&write(Some(&file), &review, true).unwrap()).unwrap();
    let body = xml(&result, MAIN).unwrap();
    assert!(body.contains("<w:rPr><w:b/></w:rPr><w:t>Tom</w:t>"));
}

#[test]
fn private_text_never_enters_review_exports_or_recipient_letters() {
    let mut parts = blank();
    let raw = format!(
        r#"{HEAD}<w:document xmlns:w="{W}"><w:body>
    <w:p><w:r><w:t>Dear {{{{Name}}}}</w:t></w:r></w:p>
    <w:p><w:r><w:t>Visible</w:t></w:r><w:r><w:rPr><w:vanish/></w:rPr><w:t>SECRET salary</w:t></w:r></w:p>
    <w:p><w:ins w:id="7" w:author="Sam"><w:r><w:rPr><w:webHidden/></w:rPr><w:t>SECRET budget</w:t></w:r></w:ins></w:p>
    <w:p><w:r><w:rPr><w:specVanish/></w:rPr><w:t>SECRET date</w:t></w:r></w:p>
    <w:p><w:pPr><w:pStyle w:val="Child"/></w:pPr><w:r><w:t>SECRET inheritance</w:t></w:r></w:p>
    <w:p><w:r><w:rPr><w:vanish w:val="false"/></w:rPr><w:t>Public</w:t></w:r></w:p>
    </w:body></w:document>"#
    );
    set(&mut parts, MAIN, raw.clone());
    set(
        &mut parts,
        "word/styles.xml",
        format!(
            r#"<w:styles xmlns:w="{W}"><w:style w:styleId="Child"><w:basedOn w:val="Base"/></w:style><w:style w:styleId="Base"><w:rPr><w:vanish/></w:rPr></w:style></w:styles>"#
        ),
    );
    set(
        &mut parts,
        COMMENTS,
        format!(
            r#"<w:comments xmlns:w="{W}"><w:comment w:id="1"><w:p><w:r><w:rPr><w:vanish/></w:rPr><w:t>SECRET comment</w:t></w:r></w:p></w:comment></w:comments>"#
        ),
    );
    set(
        &mut parts,
        "word/header1.xml",
        format!(
            r#"<w:hdr xmlns:w="{W}"><w:p><w:r><w:rPr><w:specVanish/></w:rPr><w:t>SECRET header</w:t></w:r></w:p></w:hdr>"#
        ),
    );
    let bytes = package(&parts).unwrap();
    let mut state = read(Some(&bytes)).unwrap();
    assert!(state.blocks[1..5].iter().all(|block| block.locked && block.hidden));
    assert_eq!(state.blocks[1].text, "Visible");
    assert_eq!(state.blocks[5].text, "Public");
    assert!(!state.blocks[5].locked);
    assert!(!serde_json::to_string(&state).unwrap().contains("SECRET"));
    for format in ["txt", "html", "md"] {
        assert!(!text(&state, format).unwrap().contains("SECRET"));
    }
    let csv = b"Name\nRae\n";
    let opts = letters::Options {
        sheet: None,
        list_revision: identify(Some(csv)),
        layout: "combined".into(),
        format: "docx".into(),
        field: None,
        omit: true,
    };
    let drafts = letters::prepare(csv, "list.csv", &opts, &state).unwrap();
    assert_eq!(drafts[0].lines, vec!["Dear Rae", "Public"]);
    assert_eq!(write(Some(&bytes), &state, true).unwrap(), bytes);
    state.blocks[0].text = "Changed".into();
    let word = unpack(&write(Some(&bytes), &state, true).unwrap()).unwrap();
    assert!(xml(&word, MAIN).unwrap().contains("SECRET salary"));
    let clean = unpack(&write(Some(&bytes), &state, false).unwrap()).unwrap();
    for part in [MAIN, COMMENTS, "word/header1.xml"] {
        assert!(!xml(&clean, part).unwrap().contains("SECRET"));
    }
    assert!(xml(&clean, MAIN).unwrap().contains("Visible"));
    state.blocks[1].text = "Lost".into();
    assert!(write(Some(&bytes), &state, true).is_err());
}

#[test]
fn format_changes_preserve_unknown_properties_and_roundtrip() {
    let source = fixture();
    let mut state = read(Some(&source)).unwrap();
    let p = &mut state.blocks[0];
    p.heading = Some(2);
    p.format = Some(
        serde_json::from_value(
            serde_json::json!({"bold":true,"italic":true,"size":18,"color":"123456","align":"right","pageBreak":true}),
        )
        .unwrap(),
    );
    let saved = write(Some(&source), &state, true).unwrap();
    let result = read(Some(&saved)).unwrap();
    assert_eq!(result.blocks[0].heading, Some(2));
    assert_eq!(result.blocks[0].format, state.blocks[0].format);
    let parts = unpack(&saved).unwrap();
    let body = xml(&parts, MAIN).unwrap();
    for token in [
        "Heading2",
        "pageBreakBefore",
        "w:sz w:val=\"36\"",
        "w:color w:val=\"123456\"",
        "w:rsidR=\"12345678\"",
        "<w:tbl>",
    ] {
        assert!(body.contains(token), "{token}");
    }
    assert_eq!(write(Some(&saved), &result, true).unwrap(), saved);
}
#[test]
fn table_values_are_literal_and_a_roundtrip_keeps_cells_editable() {
    let mut state = read(None).unwrap();
    let rows = vec![
        vec!["Person".into(), "Code".into()],
        vec!["<Ann & Co>".into(), "0004".into()],
    ];
    state.blocks.push(Block {
        text: table::plain(&rows),
        table: Some(table::Grid {
            rows,
            header: true,
            ..Default::default()
        }),
        ..Default::default()
    });
    let saved = write(None, &state, true).unwrap();
    let mut result = read(Some(&saved)).unwrap();
    let b = &mut result.blocks[1];
    let grid = b.table.as_mut().unwrap();
    assert_eq!(grid.rows[1][1], "0004");
    assert!(grid.header && !b.locked);
    grid.rows[1][1] = "0005".into();
    b.text = table::plain(&grid.rows);
    let second = write(Some(&saved), &result, true).unwrap();
    assert_eq!(
        read(Some(&second)).unwrap().blocks[1].table.as_ref().unwrap().rows[1][1],
        "0005"
    );
    assert!(text(&result, "html").unwrap().contains("&lt;Ann &amp; Co&gt;"));
}

#[test]
fn picture_and_caption_stay_in_the_package() {
    let mut image = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(4, 3)
        .write_to(&mut image, image::ImageFormat::Png)
        .unwrap();
    let mut review = read(None).unwrap();
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    review.blocks.push(Block {
        picture: Some(picture::Picture {
            data: STANDARD.encode(image.into_inner()),
            width: 320,
            description: "Sample & title".into(),
        }),
        ..Default::default()
    });
    let copy = write(None, &review, true).unwrap();
    let parts = unpack(&copy).unwrap();
    assert!(xml(&parts, RELS).unwrap().contains("/image"));
    assert!(xml(&parts, MAIN).unwrap().contains("Sample &amp; title"));
    assert!(parts.iter().any(|(path, _)| path.ends_with(".png")));
    assert_eq!(write(Some(&copy), &read(Some(&copy)).unwrap(), true).unwrap(), copy);
}

#[test]
fn preview_returns_the_selected_pdf_page() {
    if !ff_pdf::Pdfium::available() {
        return;
    }
    let mut review = read(None).unwrap();
    review.blocks[0].text = "First".into();
    review.blocks.push(Block {
        text: "Second".into(),
        format: Some(serde_json::from_value(serde_json::json!({"pageBreak":true})).unwrap()),
        ..Default::default()
    });
    let result = preview(None, &review, 2).unwrap();
    assert_eq!(result["page"], 2);
    assert_eq!(result["count"], 2);
    assert!(result["image"].as_str().unwrap().starts_with("iVBOR"));
}

#[test]
fn picture_picker_accepts_only_decodable_images_and_keeps_dimensions_bounded() {
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(2200, 800)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let p = picture::prepare(&png.into_inner()).unwrap();
    assert!(p.data.len() <= 1_398_104);
    assert!(p.width <= 480);
    assert!(picture::prepare(b"not a picture").is_err());
}

#[test]
fn page_setup_for_new_documents_is_local_escaped_and_preserved_on_reopen() {
    let mut state = read(None).unwrap();
    state.blocks[0].text = "First page".into();
    let options = page::Paper {
        size: "A4".into(),
        landscape: true,
        margin: 18,
        header: "Library & Museum".into(),
        footer: "<Draft>".into(),
        numbers: true,
    };
    state.blocks[0].paper = Some(options.clone());
    let file = write(None, &state, true).unwrap();
    let parts = unpack(&file).unwrap();
    let source = xml(&parts, MAIN).unwrap();
    assert!(source.contains("w:w=\"16838\" w:h=\"11906\" w:orient=\"landscape\""));
    assert!(source.contains("w:top=\"1020\""));
    assert!(xml(&parts, "word/header1.xml")
        .unwrap()
        .contains("Library &amp; Museum"));
    let footer = xml(&parts, "word/footer1.xml").unwrap();
    assert!(footer.contains("&lt;Draft&gt;") && footer.contains(" PAGE "));
    let mut reopened = read(Some(&file)).unwrap();
    reopened.blocks[0].text = "Second version".into();
    let changed = unpack(&write(Some(&file), &reopened, true).unwrap()).unwrap();
    assert_eq!(xml(&changed, "word/footer1.xml").unwrap(), footer);
    reopened.blocks[0].paper = Some(options);
    assert!(write(Some(&file), &reopened, true).is_err());
    state.blocks[0].paper.as_mut().unwrap().margin = 80;
    assert!(write(None, &state, true).is_err());
}
