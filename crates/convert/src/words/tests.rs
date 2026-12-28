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
fn line_through_raised_words_and_indents_keep_the_rest_in_the_order_of_word() {
    let file = with_body(
        r#"<w:p><w:pPr><w:keepNext/><w:spacing w:before="120" w:line="300" w:lineRule="exact"/><w:ind w:left="720" w:hanging="360"/><w:contextualSpacing/><w:jc w:val="both"/></w:pPr><w:r><w:rPr><w:rtl/><w:lang w:val="ar-SA"/></w:rPr><w:t>x2</w:t></w:r></w:p><w:p><w:r><w:rPr><w:spacing w:val="240"/><w:vertAlign w:val="subscript"/></w:rPr><w:t>wide</w:t></w:r></w:p><w:sectPr/>"#,
    );
    let mut state = read(Some(&file)).unwrap();
    assert_eq!(write(Some(&file), &state, true).unwrap(), file);
    let wide = state.blocks[1].format.clone().unwrap();
    assert_eq!((wide.spacing, wide.position.as_deref()), (None, Some("subscript")));
    let look = state.blocks[0].format.as_mut().unwrap();
    assert_eq!((look.indent, look.before, look.after), (Some(720), Some(120), None));
    (look.strike, look.position, look.indent) = (Some(true), Some("superscript".into()), Some(1080));
    (look.after, look.bold) = (Some(0), Some(true));
    let wanted = state.blocks[0].format.clone();
    let saved = write(Some(&file), &state, true).unwrap();
    let parts = unpack(&saved).unwrap();
    let main = xml(&parts, MAIN).unwrap();
    let at = |t: &str| main.find(t).unwrap_or_else(|| panic!("{t} in {main}"));
    let order = [
        "<w:keepNext/>",
        "w:before=\"120\" w:line=\"300\" w:lineRule=\"exact\" w:after=\"0\"",
        "<w:ind w:hanging=\"360\" w:left=\"1080\"/>",
        "<w:contextualSpacing/>",
        "<w:jc ",
        "<w:b w:val=\"1\"/>",
        "<w:strike w:val=\"1\"/>",
        "<w:vertAlign w:val=\"superscript\"/>",
        "<w:rtl/>",
        "<w:lang ",
    ];
    assert!(order.windows(2).all(|p| at(p[0]) < at(p[1])), "{main}");
    assert_eq!(read(Some(&saved)).unwrap().blocks[0].format, wanted);
    for bad in [
        serde_json::json!({"position":"\"/>"}),
        serde_json::json!({"indent":60000}),
        serde_json::json!({"after":2000}),
    ] {
        state.blocks[0].format = Some(serde_json::from_value(bad).unwrap());
        assert!(write(Some(&file), &state, true).is_err());
    }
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

fn with_body(body: &str) -> Vec<u8> {
    let mut parts = blank();
    set(
        &mut parts,
        MAIN,
        format!("{HEAD}<w:document xmlns:w=\"{W}\"><w:body>{body}</w:body></w:document>"),
    );
    package(&parts).unwrap()
}

#[test]
fn editing_one_run_preserves_its_language_and_untouched_paragraphs() {
    let untouched = r#"<w:p w:rsidR="76543210"><w:r><w:t>Never  rewrite me</w:t></w:r></w:p>"#;
    let file = with_body(&format!(
        r#"<w:p><w:r><w:t>Hello </w:t></w:r><w:r><w:rPr><w:b/><w:lang w:val="bn-BD"/></w:rPr><w:t>বাংলা</w:t></w:r><w:r><w:t> !</w:t></w:r></w:p>{untouched}<w:sectPr/>"#
    ));
    let mut state = read(Some(&file)).unwrap();
    let b = &mut state.blocks[0];
    assert!(!b.locked);
    assert_eq!(b.runs.len(), 3);
    b.runs[1].text.push_str(" العربية");
    b.runs[1].format.as_mut().unwrap().italic = Some(true);
    b.text = "Hello বাংলা العربية !".into();
    state.blocks.insert(
        1,
        Block {
            text: "Between".into(),
            ..Default::default()
        },
    );
    let saved = write(Some(&file), &state, true).unwrap();
    let parts = unpack(&saved).unwrap();
    let main = xml(&parts, MAIN).unwrap();
    assert!(main.contains(untouched) && main.contains("bn-BD"));
    let reopened = read(Some(&saved)).unwrap();
    assert_eq!(reopened.blocks[0].text, state.blocks[0].text);
    let look = reopened.blocks[0].runs[1].format.as_ref().unwrap();
    assert_eq!((look.bold, look.italic), (Some(true), Some(true)));
    assert_eq!(reopened.blocks[1].text, "Between");
}

#[test]
fn removing_a_protected_object_or_forging_run_text_is_refused() {
    let file = fixture();
    let mut state = read(Some(&file)).unwrap();
    state.blocks.pop();
    assert!(write(Some(&file), &state, true).is_err());
    let mut state = read(None).unwrap();
    state.blocks[0]
        .runs
        .push(serde_json::from_value(serde_json::json!({"text":"different"})).unwrap());
    assert!(write(None, &state, true).is_err());
}

#[test]
fn existing_table_text_edits_keep_borders_and_unmodified_cells() {
    let cell = r#"<w:tc><w:p><w:r><w:t>One</w:t></w:r></w:p></w:tc>"#;
    let file = with_body(&format!(
        r#"<w:tbl><w:tblPr><w:tblStyle w:val="Custom"/></w:tblPr><w:tblGrid><w:gridCol w:w="4234"/><w:gridCol w:w="4234"/></w:tblGrid><w:tr>{cell}<w:tc><w:p><w:r><w:rPr><w:b/></w:rPr><w:t>Two</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#
    ));
    let mut state = read(Some(&file)).unwrap();
    let b = &mut state.blocks[0];
    assert!(!b.locked);
    b.table.as_mut().unwrap().rows[0][1] = "0009 & friends".into();
    b.text = "One\t0009 & friends".into();
    let saved = unpack(&write(Some(&file), &state, true).unwrap()).unwrap();
    let main = xml(&saved, MAIN).unwrap();
    assert!(
        main.contains("Custom")
            && main.contains(cell)
            && main.contains("<w:b/>")
            && main.contains("0009 &amp; friends")
    );
}

#[test]
fn sections_lists_links_and_footnotes_roundtrip_without_replacing_the_body() {
    let file = with_body(r#"<w:p><w:r><w:t>First</w:t></w:r></w:p><w:sectPr><w:cols w:num="2"/></w:sectPr>"#);
    let mut state = read(Some(&file)).unwrap();
    state.blocks[0].section = Some(page::Paper {
        size: "Letter".into(),
        landscape: false,
        margin: 20,
        header: "Campus".into(),
        footer: "Visit".into(),
        numbers: true,
    });
    state.blocks.push(serde_json::from_value(serde_json::json!({"text":"Read more","list":{"kind":"number","level":2},"runs":[{"text":"Read "},{"text":"more","link":"https://example.org/a?b=1&c=2","footnote":"See the index"}]})).unwrap());
    let file = write(Some(&file), &state, true).unwrap();
    let parts = unpack(&file).unwrap();
    let main = xml(&parts, MAIN).unwrap();
    assert!(
        main.contains("<w:cols")
            && main.contains("w:numPr")
            && main.contains("w:hyperlink")
            && main.contains("w:footnoteReference")
    );
    assert!(xml(&parts, "word/footnotes.xml").unwrap().contains("See the index"));
    assert!(xml(&parts, "word/numbering.xml").unwrap().contains("decimal"));
    let state = read(Some(&file)).unwrap();
    assert_eq!(state.setup.unwrap().header, "Campus");
    assert_eq!(state.blocks[1].list.as_ref().unwrap().level, 2);
    assert!(!state.blocks[1].locked);
    assert_eq!(state.blocks[1].runs[1].footnote.as_deref(), Some("See the index"));
    assert_eq!(
        state.blocks[1].runs[1].link.as_deref(),
        Some("https://example.org/a?b=1&c=2")
    );
}

#[test]
fn unsafe_links_are_never_written_to_a_relationship_part() {
    for link in [
        "file:///tmp/x",
        "javascript:alert(1)",
        "https://user:pass@example.org",
        "//example.org",
    ] {
        let mut state = read(None).unwrap();
        state.blocks[0] =
            serde_json::from_value(serde_json::json!({"text":"Link","runs":[{"text":"Link","link":link}]})).unwrap();
        assert!(write(None, &state, true).is_err());
    }
}

#[test]
fn changing_only_the_header_on_an_existing_copy_updates_the_part() {
    let mut state = read(None).unwrap();
    let mut paper = page::Paper {
        size: "A4".into(),
        landscape: false,
        margin: 20,
        header: "Before".into(),
        footer: String::new(),
        numbers: false,
    };
    state.blocks[0].paper = Some(paper.clone());
    let saved = write(None, &state, true).unwrap();
    let mut state = read(Some(&saved)).unwrap();
    paper.header = "After".into();
    state.blocks[0].section = Some(paper);
    let revised = write(Some(&saved), &state, true).unwrap();
    assert_eq!(read(Some(&revised)).unwrap().setup.unwrap().header, "After");
    assert_eq!(
        xml(&unpack(&saved).unwrap(), MAIN).unwrap(),
        xml(&unpack(&revised).unwrap(), MAIN).unwrap()
    );
}

#[test]
fn editing_a_link_label_preserves_the_original_note_and_relationship_parts() {
    let mut state = read(None).unwrap();
    state.blocks[0]=serde_json::from_value(serde_json::json!({"text":"First","runs":[{"text":"First","link":"https://example.org/a","footnote":"Details"}]})).unwrap();
    let file = write(None, &state, true).unwrap();
    let mut state = read(Some(&file)).unwrap();
    state.blocks[0].text = "Second".to_owned();
    state.blocks[0].runs[0].text = "Second".to_owned();
    let copy = write(Some(&file), &state, true).unwrap();
    let original = unpack(&file).unwrap();
    let edited = unpack(&copy).unwrap();
    for name in [RELS, "word/footnotes.xml"] {
        assert_eq!(xml(&original, name).unwrap(), xml(&edited, name).unwrap());
    }
    let edited = read(Some(&copy)).unwrap();
    assert_eq!(edited.blocks[0].runs[0].footnote.as_deref(), Some("Details"));
}

#[test]
fn a_repeated_large_target_is_bounded_before_cloning_each_piece() {
    let mut parts = blank();
    set(
        &mut parts,
        MAIN,
        format!(
            r#"{HEAD}<w:document xmlns:w="{W}" xmlns:r="{REL}"><w:body><w:p><w:hyperlink r:id="url">{}</w:hyperlink></w:p></w:body></w:document>"#,
            "<w:r><w:t>x</w:t></w:r>".repeat(3000)
        ),
    );
    set(
        &mut parts,
        RELS,
        format!(
            r#"{HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="url" Type="{REL}/hyperlink" Target="https://example.org/{}" TargetMode="External"/></Relationships>"#,
            "a".repeat(1900)
        ),
    );
    let file = package(&parts).unwrap();
    assert!(read(Some(&file)).is_err());
}

#[test]
fn rich_document_fidelity_keeps_untouched_paragraphs_header_footer_table_and_picture_exact() {
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(4, 3, image::Rgb([30, 90, 160]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let png_bytes = png.into_inner();

    let heading_xml = r#"<w:p w:rsidR="00112233"><w:pPr><w:pStyle w:val="Heading1"/><w:spacing w:before="240" w:after="120"/></w:pPr><w:r><w:t>Project Summary</w:t></w:r></w:p>"#;
    let mixed_xml = r#"<w:p w:rsidR="00223344"><w:pPr><w:jc w:val="both"/><w:spacing w:after="160" w:line="300" w:lineRule="auto"/><w:ind w:left="360" w:firstLine="180"/></w:pPr><w:r><w:rPr><w:rFonts w:ascii="Calibri"/><w:sz w:val="22"/></w:rPr><w:t xml:space="preserve">Plain </w:t></w:r><w:r><w:rPr><w:b/><w:color w:val="1F4E79"/><w:sz w:val="28"/></w:rPr><w:t>bold blue</w:t></w:r><w:r><w:rPr><w:i/><w:u w:val="single"/><w:highlight w:val="yellow"/></w:rPr><w:t xml:space="preserve"> noted</w:t></w:r></w:p>"#;
    let list_l0 = r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>Top bullet</w:t></w:r></w:p>"#;
    let list_l1 = r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="1"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>Nested bullet</w:t></w:r></w:p>"#;
    let list_l2 = r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="2"/><w:numId w:val="2"/></w:numPr></w:pPr><w:r><w:t>Deep numbered</w:t></w:r></w:p>"#;
    let table_xml = r#"<w:tbl><w:tblPr><w:tblBorders><w:top w:val="single" w:sz="6" w:color="4472C4"/><w:bottom w:val="single" w:sz="6" w:color="4472C4"/><w:insideH w:val="single" w:sz="4" w:color="BFCBD6"/></w:tblBorders></w:tblPr><w:tblGrid><w:gridCol w:w="3000"/><w:gridCol w:w="6000"/></w:tblGrid><w:tr><w:trPr><w:tblHeader/></w:trPr><w:tc><w:tcPr><w:shd w:val="clear" w:fill="E8EFFF"/></w:tcPr><w:p><w:r><w:rPr><w:b/><w:color w:val="1F4E79"/></w:rPr><w:t>Item</w:t></w:r></w:p></w:tc><w:tc><w:tcPr><w:shd w:val="clear" w:fill="E8EFFF"/></w:tcPr><w:p><w:r><w:rPr><w:b/></w:rPr><w:t>Notes</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:tc><w:tcPr><w:shd w:val="clear" w:fill="F5F7FA"/></w:tcPr><w:p><w:r><w:t>Alpha</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Beta</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#;
    let link_xml = r#"<w:p><w:r><w:t xml:space="preserve">Visit </w:t></w:r><w:hyperlink r:id="rLink1"><w:r><w:rPr><w:color w:val="0563C1"/><w:u w:val="single"/></w:rPr><w:t>QuireHut</w:t></w:r></w:hyperlink></w:p>"#;
    let pic_xml = r#"<w:p><w:r><w:drawing><wp:inline xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><wp:extent cx="952500" cy="714375"/><wp:docPr id="1" name="Pic" descr="Sample figure"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="1" name="Pic"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rPic1"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr/></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#;
    let edit_xml = r#"<w:p w:rsidR="00998877"><w:r><w:t>Change only this line</w:t></w:r></w:p>"#;
    let untouched_xml = r#"<w:p w:rsidR="ABCD1234"><w:r><w:rPr><w:rFonts w:ascii="Georgia"/><w:color w:val="333333"/></w:rPr><w:t xml:space="preserve">Keep  exact  bytes</w:t></w:r></w:p>"#;
    let sect_xml = r#"<w:sectPr><w:headerReference w:type="default" r:id="rHdr1"/><w:footerReference w:type="default" r:id="rFtr1"/><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1080" w:bottom="1440" w:left="1080"/></w:sectPr>"#;

    let mut parts = blank();
    set(
        &mut parts,
        TYPES,
        format!(
            r#"{HEAD}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/><Override PartName="/word/header1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml"/><Override PartName="/word/footer1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"/><Override PartName="/word/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/></Types>"#
        ),
    );
    set(
        &mut parts,
        RELS,
        format!(
            r#"{HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rLink1" Type="{REL}/hyperlink" Target="https://example.org/docs" TargetMode="External"/><Relationship Id="rPic1" Type="{REL}/image" Target="media/pic1.png"/><Relationship Id="rHdr1" Type="{REL}/header" Target="header1.xml"/><Relationship Id="rFtr1" Type="{REL}/footer" Target="footer1.xml"/><Relationship Id="rNum1" Type="{REL}/numbering" Target="numbering.xml"/><Relationship Id="rSty1" Type="{REL}/styles" Target="styles.xml"/><Relationship Id="rThm1" Type="{REL}/theme" Target="theme/theme1.xml"/></Relationships>"#
        ),
    );
    set(
        &mut parts,
        "word/theme/theme1.xml",
        format!(
            r#"{HEAD}<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Office"><a:themeElements><a:clrScheme name="Custom"><a:dk1><a:srgbClr val="112233"/></a:dk1><a:lt1><a:srgbClr val="FFFFFF"/></a:lt1><a:accent1><a:srgbClr val="2E75B6"/></a:accent1></a:clrScheme><a:fontScheme name="Custom"><a:majorFont><a:latin typeface="Georgia"/></a:majorFont><a:minorFont><a:latin typeface="Calibri"/></a:minorFont></a:fontScheme></a:themeElements></a:theme>"#
        ),
    );
    set(
        &mut parts,
        "word/styles.xml",
        format!(
            r#"{HEAD}<w:styles xmlns:w="{W}"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:asciiTheme="minorHAnsi"/><w:sz w:val="22"/><w:color w:themeColor="text1"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="276" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:basedOn w:val="Normal"/><w:rPr><w:rFonts w:asciiTheme="majorHAnsi"/><w:b/><w:sz w:val="36"/><w:color w:themeColor="accent1"/></w:rPr></w:style></w:styles>"#
        ),
    );
    set(
        &mut parts,
        "word/numbering.xml",
        format!(
            r#"{HEAD}<w:numbering xmlns:w="{W}"><w:abstractNum w:abstractNumId="1"><w:lvl w:ilvl="0"><w:numFmt w:val="bullet"/><w:lvlText w:val="•"/></w:lvl><w:lvl w:ilvl="1"><w:numFmt w:val="bullet"/><w:lvlText w:val="◦"/></w:lvl></w:abstractNum><w:abstractNum w:abstractNumId="2"><w:lvl w:ilvl="2"><w:numFmt w:val="decimal"/><w:lvlText w:val="%3."/></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="1"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="2"/></w:num></w:numbering>"#
        ),
    );
    let header_xml = format!(r#"{HEAD}<w:hdr xmlns:w="{W}"><w:p><w:r><w:t>Annual Report</w:t></w:r></w:p></w:hdr>"#);
    let footer_xml = format!(
        r#"{HEAD}<w:ftr xmlns:w="{W}"><w:p><w:r><w:t xml:space="preserve">Draft  </w:t></w:r><w:fldSimple w:instr=" PAGE "><w:r><w:t>1</w:t></w:r></w:fldSimple></w:p></w:ftr>"#
    );
    set(&mut parts, "word/header1.xml", header_xml.clone());
    set(&mut parts, "word/footer1.xml", footer_xml.clone());
    parts.push(("word/media/pic1.png".into(), png_bytes.clone()));
    set(
        &mut parts,
        MAIN,
        format!(
            r#"{HEAD}<w:document xmlns:w="{W}" xmlns:r="{REL}"><w:body>{heading_xml}{mixed_xml}{list_l0}{list_l1}{list_l2}{table_xml}{link_xml}{pic_xml}{edit_xml}{untouched_xml}{sect_xml}</w:body></w:document>"#
        ),
    );
    let original = package(&parts).unwrap();

    let mut state = read(Some(&original)).unwrap();
    // Header, footer, page number and page geometry resolved.
    let setup = state.setup.as_ref().unwrap();
    assert_eq!(setup.size, "Letter");
    assert_eq!(setup.header, "Annual Report");
    assert_eq!(setup.footer, "Draft");
    assert!(setup.numbers);

    // Visual styles resolved from theme + styles + direct properties.
    let styles = state.styles.as_ref().unwrap();
    let page = styles.page.as_ref().unwrap();
    assert_eq!((page.width_pt, page.height_pt), (612.0, 792.0));
    assert_eq!(page.margin_pt, [72.0, 54.0, 72.0, 54.0]);
    let normal = styles.normal.as_ref().unwrap();
    assert_eq!(normal.font.as_deref(), Some("Calibri"));
    assert_eq!(normal.size_pt, Some(11.0));
    assert_eq!(normal.color.as_deref(), Some("112233"));

    let h1_look = styles.blocks[0].as_ref().unwrap().para.as_ref().unwrap();
    assert_eq!(h1_look.font.as_deref(), Some("Georgia"));
    assert_eq!(h1_look.size_pt, Some(18.0));
    assert_eq!(h1_look.bold, Some(true));
    assert_eq!(h1_look.color.as_deref(), Some("2E75B6"));
    assert_eq!(h1_look.space_before_pt, Some(12.0));
    assert_eq!(h1_look.space_after_pt, Some(6.0));

    // Mixed bold/italic/underline/color/size/highlight paragraph.
    let mixed_block = &state.blocks[1];
    assert_eq!(mixed_block.runs.len(), 3);
    let mixed_look = styles.blocks[1].as_ref().unwrap();
    assert_eq!(mixed_look.para.as_ref().unwrap().align.as_deref(), Some("both"));
    assert_eq!(mixed_look.para.as_ref().unwrap().indent_left_pt, Some(18.0));
    assert_eq!(mixed_look.para.as_ref().unwrap().indent_first_pt, Some(9.0));
    let bold_run = mixed_look.runs.get(&mixed_block.runs[1].origin.unwrap()).unwrap();
    assert_eq!(bold_run.bold, Some(true));
    assert_eq!(bold_run.color.as_deref(), Some("1F4E79"));
    assert_eq!(bold_run.size_pt, Some(14.0));
    let highlight_run = mixed_look.runs.get(&mixed_block.runs[2].origin.unwrap()).unwrap();
    assert_eq!(highlight_run.italic, Some(true));
    assert_eq!(highlight_run.underline, Some(true));
    assert_eq!(highlight_run.highlight.as_deref(), Some("FFFF00"));

    // Nested list levels preserved.
    assert_eq!(state.blocks[2].list.as_ref().unwrap().kind, "bullet");
    assert_eq!(state.blocks[2].list.as_ref().unwrap().level, 0);
    assert_eq!(state.blocks[3].list.as_ref().unwrap().kind, "bullet");
    assert_eq!(state.blocks[3].list.as_ref().unwrap().level, 1);
    assert_eq!(state.blocks[4].list.as_ref().unwrap().kind, "number");
    assert_eq!(state.blocks[4].list.as_ref().unwrap().level, 2);

    // Table borders, shading, widths and cell text formatting resolved.
    let tbl_look = styles.blocks[5].as_ref().unwrap().table.as_ref().unwrap();
    assert_eq!(tbl_look.cells.len(), 2);
    assert_eq!(tbl_look.cells[0][0].shading.as_deref(), Some("E8EFFF"));
    assert_eq!(tbl_look.cells[0][0].border_top.as_ref().unwrap().color, "4472C4");
    assert_eq!(tbl_look.cells[0][0].text.as_ref().unwrap().bold, Some(true));
    assert_eq!(tbl_look.cells[1][0].shading.as_deref(), Some("F5F7FA"));
    assert_eq!(tbl_look.widths[0], 33.3);

    // Link preserved.
    assert_eq!(
        state.blocks[6].runs[1].link.as_deref(),
        Some("https://example.org/docs")
    );

    // Picture block stays locked and protected.
    assert!(state.blocks[7].locked);

    // Edit ONLY paragraph 8 and save a copy.
    state.blocks[8].text = "Updated paragraph text".into();
    let saved = write(Some(&original), &state, true).unwrap();
    let out_parts = unpack(&saved).unwrap();
    let out_main = xml(&out_parts, MAIN).unwrap();
    assert!(out_main.contains("Updated paragraph text"));
    // Every untouched paragraph and section stays byte-for-byte identical.
    for untouched in [
        heading_xml,
        mixed_xml,
        list_l0,
        list_l1,
        list_l2,
        table_xml,
        link_xml,
        pic_xml,
        untouched_xml,
        sect_xml,
    ] {
        assert!(out_main.contains(untouched), "missing untouched XML: {untouched}");
    }
    assert_eq!(xml(&out_parts, "word/header1.xml").unwrap(), header_xml.as_str());
    assert_eq!(xml(&out_parts, "word/footer1.xml").unwrap(), footer_xml.as_str());
    assert_eq!(
        out_parts.iter().find(|p| p.0 == "word/media/pic1.png").unwrap().1,
        png_bytes
    );

    // Reopen and confirm the edit persisted alongside intact rich content.
    let reopened = read(Some(&saved)).unwrap();
    assert_eq!(reopened.blocks[8].text, "Updated paragraph text");
    assert_eq!(reopened.blocks[9].text, "Keep  exact  bytes");
    assert_eq!(
        reopened.blocks[6].runs[1].link.as_deref(),
        Some("https://example.org/docs")
    );
    assert_eq!(reopened.blocks[3].list.as_ref().unwrap().level, 1);
    assert_eq!(reopened.setup.unwrap().header, "Annual Report");
}

fn plain(text: &str) -> Block {
    Block {
        text: text.into(),
        ..Default::default()
    }
}
fn titled(text: &str, level: u8) -> Block {
    Block {
        heading: Some(level),
        ..plain(text)
    }
}
#[test]
fn a_contents_list_follows_the_headings_and_leaves_paragraphs_alone() {
    let own = r#"<w:p w:rsidR="76543210"><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>First &amp; last</w:t></w:r></w:p>"#;
    let foreign = r#"<w:bookmarkStart w:id="4" w:name="mine"/><w:bookmarkEnd w:id="4"/>"#;
    let file = with_body(&format!(
        "{foreign}{own}<w:p><w:r><w:t>Text</w:t></w:r></w:p><w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1000\" w:right=\"1000\" w:bottom=\"1000\" w:left=\"1000\"/></w:sectPr>"
    ));
    let mut state = read(Some(&file)).unwrap();
    assert_eq!(state.blocks.len(), 2);
    assert_eq!(write(Some(&file), &state, true).unwrap(), file);
    let list = contents::Contents {
        title: "Contents".into(),
        levels: 2,
    };
    state.blocks.insert(
        0,
        Block {
            contents: Some(list.clone()),
            ..Default::default()
        },
    );
    let mut second = titled("Second part", 2);
    second.format = Some(serde_json::from_value(serde_json::json!({"pageBreak":true})).unwrap());
    state.blocks.push(second);
    state.blocks.push(titled("Too deep", 3));
    let saved = write(Some(&file), &state, true).unwrap();
    let parts = unpack(&saved).unwrap();
    let main = xml(&parts, MAIN).unwrap();
    assert!(main.contains(own) && main.contains(foreign), "{main}");
    assert!(main.contains("w:pos=\"9906\"") && !main.contains("w:dirty"), "{main}");
    let mut again = read(Some(&saved)).unwrap();
    assert_eq!(again.blocks[0].contents, Some(list));
    assert_eq!(again.blocks.len(), 5);
    let doc = tree(main).unwrap();
    let sdt = doc.descendants().find(|n| n.has_tag_name((W, "sdt"))).unwrap();
    assert_eq!(
        contents::shown(sdt),
        [(1, "First & last".to_owned()), (2, "Second part".to_owned())]
    );
    let numbers: Vec<_> = sdt
        .descendants()
        .filter(|n| n.has_tag_name((W, "t")))
        .filter_map(|n| n.text()?.parse::<usize>().ok())
        .collect();
    assert_eq!(numbers, [1, 2]);
    // Nothing changed, so nothing is written again, even with a page number Word gave.
    assert_eq!(write(Some(&saved), &again, true).unwrap(), saved);
    again.blocks[1].text = "Beginning".into();
    let third = write(Some(&saved), &again, true).unwrap();
    let parts = unpack(&third).unwrap();
    let main = xml(&parts, MAIN).unwrap();
    assert_eq!(main.matches("Beginning").count(), 2);
    assert!(!main.contains("First &amp; last") && main.contains(foreign));
    assert_eq!(main.matches("<w:bookmarkStart").count(), 3);
    let mut without = read(Some(&third)).unwrap();
    without.blocks.remove(0);
    let last = write(Some(&third), &without, true).unwrap();
    let parts = unpack(&last).unwrap();
    assert_eq!(xml(&parts, MAIN).unwrap().matches("<w:bookmarkStart").count(), 1);
    let twice = again.blocks[0].clone();
    again.blocks.push(Block { source: None, ..twice });
    assert!(write(Some(&saved), &again, true).is_err());
}
#[test]
fn the_pdf_of_a_contents_list_names_the_right_pages() {
    let mut state = read(None).unwrap();
    state.blocks = vec![
        Block {
            contents: Some(contents::Contents {
                title: "Contents".into(),
                levels: 3,
            }),
            ..Default::default()
        },
        titled("Early", 1),
        titled("Late", 1),
    ];
    state.blocks[2].format = Some(serde_json::from_value(serde_json::json!({"pageBreak":true})).unwrap());
    let copy = write(None, &state, false).unwrap();
    let pages = crate::builtin::places(&copy).unwrap();
    assert_eq!((pages["_TocQuire0"], pages["_TocQuire1"]), (1, 2));
}
#[test]
fn exports_keep_lists_links_and_the_looks_of_words() {
    let mut state = read(None).unwrap();
    let item = |text: &str, kind: &str, level: u8| Block {
        list: Some(lists::List {
            kind: kind.into(),
            level,
        }),
        ..plain(text)
    };
    let mut rich = plain("See this now");
    rich.runs = serde_json::from_value(serde_json::json!([
        {"text":"See "},
        {"text":"this ","link":"https://example.com/a?b=1&c=2","format":{"bold":true}},
        {"text":"now","format":{"strike":true}}
    ]))
    .unwrap();
    state.blocks = vec![
        titled("A <b>", 2),
        rich,
        item("One", "bullet", 0),
        item("Inside", "number", 1),
        item("Two", "bullet", 0),
        item("First", "number", 0),
        plain("End"),
    ];
    let page = text(&state, "html").unwrap();
    for part in [
        "<h2>A &lt;b&gt;</h2>",
        "See <a href=\"https://example.com/a?b=1&amp;c=2\"><strong>this</strong></a> <s>now</s>",
        "<ul><li>One<ol><li>Inside</li></ol>\n</li>\n<li>Two</li></ul>\n<ol><li>First</li></ol>\n<p>End</p>",
    ] {
        assert!(page.contains(part), "{part} in {page}");
    }
    let md = text(&state, "md").unwrap();
    assert!(
        md.contains("See [**this**](<https://example.com/a?b=1&c=2>) ~~now~~"),
        "{md}"
    );
    assert!(md.contains("- One\n    1. Inside\n- Two\n1. First\n\nEnd"), "{md}");
}
