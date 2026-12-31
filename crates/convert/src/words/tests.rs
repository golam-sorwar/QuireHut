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
        source_rows: vec![2],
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
    assert_eq!(look.spacing, None);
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
    // The same number means 15 pt in the file, but 1.25 lines when chosen as a multiple.
    state.blocks[0].format.as_mut().unwrap().spacing = Some(300);
    let changed = write(Some(&file), &state, true).unwrap();
    assert!(main_of(&changed).contains(r#"w:line="300" w:lineRule="auto""#));
    for bad in [
        serde_json::json!({"position":"\"/>"}),
        serde_json::json!({"indent":60000}),
        serde_json::json!({"right":60000}),
        serde_json::json!({"first":-6000}),
        serde_json::json!({"after":2000}),
    ] {
        state.blocks[0].format = Some(serde_json::from_value(bad).unwrap());
        assert!(write(Some(&file), &state, true).is_err());
    }
}
#[test]
fn the_room_between_letters_is_read_from_the_file() {
    let file = with_body(
        r#"<w:p><w:r><w:rPr><w:spacing w:val="30"/><w:kern w:val="28"/><w:sz w:val="28"/></w:rPr><w:t>One</w:t></w:r><w:r><w:rPr><w:kern w:val="NaN"/><w:spacing w:val="9999999"/></w:rPr><w:t> two</w:t></w:r></w:p><w:sectPr/>"#,
    );
    let state = read(Some(&file)).unwrap();
    let styles = state.styles.as_ref().unwrap();
    let runs = &styles.blocks[0].as_ref().unwrap().runs;
    let look = |n: usize| &runs[&state.blocks[0].runs[n].origin.unwrap()];
    assert_eq!((look(0).kern_pt, look(0).spacing_pt), (Some(14.0), Some(1.5)));
    assert_eq!((look(1).kern_pt, look(1).spacing_pt), (Some(0.0), None));
}
#[test]
fn each_indent_of_a_paragraph_changes_by_itself() {
    let file = with_body(
        r#"<w:p><w:pPr><w:ind w:start="720" w:end="300" w:hanging="360"/></w:pPr><w:r><w:t>One</w:t></w:r></w:p><w:sectPr/>"#,
    );
    let state = read(Some(&file)).unwrap();
    let look = state.blocks[0].format.clone().unwrap();
    assert_eq!(
        (look.indent, look.right, look.first),
        (Some(720), Some(300), Some(-360))
    );
    for (indent, right, first, wanted) in [
        (
            Some(720),
            Some(600),
            Some(-360),
            r#"<w:ind w:start="720" w:hanging="360" w:right="600"/>"#,
        ),
        (
            Some(720),
            Some(300),
            Some(240),
            r#"<w:ind w:start="720" w:end="300" w:firstLine="240"/>"#,
        ),
        (None, Some(300), None, r#"<w:ind w:end="300"/>"#),
        (None, None, None, "<w:p><w:r>"),
    ] {
        let mut now = read(Some(&file)).unwrap();
        let look = now.blocks[0].format.get_or_insert_with(Default::default);
        (look.indent, look.right, look.first) = (indent, right, first);
        let saved = write(Some(&file), &now, true).unwrap();
        assert!(main_of(&saved).contains(wanted), "{}", main_of(&saved));
        let look = read(Some(&saved)).unwrap().blocks[0].format.clone().unwrap_or_default();
        assert_eq!((look.indent, look.right, look.first), (indent, right, first));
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
            ..Default::default()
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
        width: 16838,
        height: 11906,
        top: 1020,
        headers: said("Library & Museum", false),
        footers: said("<Draft>", true),
        ..Default::default()
    };
    state.blocks[0].paper = Some(options);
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
    // The same pages again, as if they were set by hand, write the same document.
    reopened.blocks[0].paper = reopened.setup.clone();
    let again = unpack(&write(Some(&file), &reopened, true).unwrap()).unwrap();
    assert_eq!(xml(&again, MAIN).unwrap(), xml(&changed, MAIN).unwrap());
    state.blocks[0].paper.as_mut().unwrap().left = 16000;
    assert!(write(None, &state, true).is_err());
}

/// A header or footer of one line, with the number of the page behind it.
pub(super) fn said(text: &str, number: bool) -> edges::Edges {
    let piece = |text: &str, field: Option<&str>| rich::Piece {
        text: text.into(),
        field: field.map(Into::into),
        ..Default::default()
    };
    let mut left = vec![piece(text, None)];
    if number {
        left.push(piece("1", Some("page")));
    }
    edges::Edges {
        usual: Some(edges::Edge {
            lines: vec![edges::Line {
                left,
                ..Default::default()
            }],
            ..Default::default()
        }),
        ..Default::default()
    }
}
pub(super) fn words_of(e: &edges::Edges) -> String {
    let line = |l: &edges::Line| {
        [&l.left, &l.middle, &l.right]
            .map(|z| z.iter().map(|p| p.text.as_str()).collect::<String>())
            .join("|")
    };
    e.usual
        .iter()
        .flat_map(|e| &e.lines)
        .map(line)
        .collect::<Vec<_>>()
        .join("/")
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
    state.blocks[0].table.as_mut().unwrap().original = false;
    assert!(write(Some(&file), &state, true).is_err());
}

#[test]
fn sections_lists_links_and_footnotes_roundtrip_without_replacing_the_body() {
    let file = with_body(r#"<w:p><w:r><w:t>First</w:t></w:r></w:p><w:sectPr><w:cols w:num="2"/></w:sectPr>"#);
    let mut state = read(Some(&file)).unwrap();
    state.blocks[0].paper = Some(page::Paper {
        width: 11906,
        height: 16838,
        headers: said("Campus", false),
        footers: said("Visit", true),
        ..state.setup.clone().unwrap()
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
    assert_eq!(words_of(&state.setup.unwrap().headers), "Campus||");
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
    state.blocks[0].paper = Some(page::Paper {
        headers: said("Before", false),
        ..Default::default()
    });
    let saved = write(None, &state, true).unwrap();
    let mut state = read(Some(&saved)).unwrap();
    let mut paper = state.setup.clone().unwrap();
    paper.headers.usual.as_mut().unwrap().lines[0].left[0].text = "After".into();
    state.blocks[0].paper = Some(paper);
    let revised = write(Some(&saved), &state, true).unwrap();
    assert_eq!(
        words_of(&read(Some(&revised)).unwrap().setup.unwrap().headers),
        "After||"
    );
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

fn both_notes() -> Vec<u8> {
    let mut state = read(None).unwrap();
    state.blocks[0] = serde_json::from_value(serde_json::json!({"text":"One two three", "runs":[
        {"text":"One", "footnote":"Page detail"}, {"text":" two", "endnote":"Final detail"},
        {"text":" three", "footnote":"Another detail"}
    ]}))
    .unwrap();
    state.blocks.push(Block {
        text: "Second page".into(),
        format: Some(format::Appearance {
            page_break: Some(true),
            ..Default::default()
        }),
        ..Default::default()
    });
    write(None, &state, true).unwrap()
}

#[test]
fn the_docx_places_footnotes_below_their_page_and_endnotes_after_the_last_paragraph() {
    let (pdf, _) = crate::office::built_in(&both_notes(), "docx", &Default::default()).unwrap();
    let pdf = ff_pdf::Pdfium::get().unwrap().open(pdf, None).unwrap();
    let first = pdf.text(0).unwrap();
    assert!(first.plain().contains("One") && !first.plain().contains("Final"));
    let height = pdf.size(0).unwrap().1;
    for name in ["Page", "Another"] {
        let word = first.words().into_iter().find(|w| w.text.contains(name)).unwrap();
        assert!(word.area.y > height * 0.75);
    }
    let rest: String = (1..pdf.pages).map(|i| pdf.text(i).unwrap().plain()).collect();
    assert!(rest.find("Second").unwrap() < rest.find("Final").unwrap());
}

#[test]
fn notes_keep_their_kind_anchor_and_number_when_edited_or_removed() {
    let mut parts = unpack(&both_notes()).unwrap();
    // Another writer can spell the same runs differently or carry its own placement preferences.
    let main = xml(&parts, MAIN).unwrap()
        .replace("<w:t xml:space=\"preserve\">One", "<w:t>One")
        .replace("<w:sectPr>", "<w:sectPr><w:footnotePr><w:pos w:val=\"pageBottom\"/></w:footnotePr><w:endnotePr><w:pos w:val=\"docEnd\"/></w:endnotePr>");
    set(&mut parts, MAIN, main);
    let file = package(&parts).unwrap();
    let main = xml(&parts, MAIN).unwrap();
    assert!(main.contains("docEnd"));
    let doc = tree(main).unwrap();
    let anchors: Vec<_> = doc
        .descendants()
        .filter(|n| n.tag_name().name().ends_with("noteReference"))
        .map(|n| {
            let prior = n.parent().unwrap().prev_sibling_element().unwrap();
            (
                prior.last_element_child().unwrap().text().unwrap(),
                n.tag_name().name(),
                n.attribute((W, "id")).unwrap(),
            )
        })
        .collect();
    assert_eq!(
        anchors,
        [
            ("One", "footnoteReference", "1"),
            (" two", "endnoteReference", "1"),
            (" three", "footnoteReference", "2")
        ]
    );
    for kind in ["footnote", "endnote"] {
        let raw = xml(&parts, &format!("word/{kind}s.xml")).unwrap();
        assert!(raw.contains(&format!("<w:{kind}Ref/>")) && raw.contains("continuationSeparator"));
        assert_eq!(xml(&parts, RELS).unwrap().matches(&format!("{REL}/{kind}s")).count(), 1);
        assert_eq!(
            xml(&parts, TYPES)
                .unwrap()
                .matches(&format!("wordprocessingml.{kind}s+xml"))
                .count(),
            1
        );
    }
    let mut state = read(Some(&file)).unwrap();
    assert_eq!(write(Some(&file), &state, true).unwrap(), file);
    assert!(text(&state, "txt").unwrap().contains("One[1] two[2] three[3]"));
    let edited = &mut state.blocks[0].runs[1];
    assert_eq!(edited.endnote.as_deref(), Some("Final detail"));
    edited.endnote = Some("Updated & <checked>".into());
    let copy = write(Some(&file), &state, true).unwrap();
    let after = unpack(&copy).unwrap();
    for part in parts.iter().filter(|(name, _)| name != "word/endnotes.xml") {
        assert!(after.contains(part), "{} changed", part.0);
    }
    assert_eq!(
        xml(&after, "word/endnotes.xml").unwrap(),
        xml(&parts, "word/endnotes.xml")
            .unwrap()
            .replace("Final detail", "Updated &amp; &lt;checked&gt;")
    );
    let mut state = read(Some(&copy)).unwrap();
    state.blocks[0].runs[0].footnote = None;
    let removed = unpack(&write(Some(&copy), &state, true).unwrap()).unwrap();
    let foot = xml(&removed, "word/footnotes.xml").unwrap();
    assert!(!foot.contains("Page detail") && foot.contains("Another detail"));
    assert!(xml(&removed, MAIN).unwrap().contains("<w:footnoteReference w:id=\"2\""));
    assert_eq!(
        xml(&removed, "word/endnotes.xml").unwrap(),
        xml(&after, "word/endnotes.xml").unwrap()
    );
}

#[test]
fn inserting_an_earlier_endnote_does_not_take_the_original_reference() {
    let file = both_notes();
    let mut state = read(Some(&file)).unwrap();
    let runs = &mut state.blocks[0].runs;
    let mut inserted = runs[1].clone();
    inserted.text = " t".into();
    inserted.endnote = Some("Earlier".into());
    runs[1].text = "wo".into();
    runs.insert(1, inserted);
    let copy = unpack(&write(Some(&file), &state, true).unwrap()).unwrap();
    let main = xml(&copy, MAIN).unwrap();
    assert!(
        main.find("<w:endnoteReference w:id=\"2\"").unwrap() < main.find("<w:endnoteReference w:id=\"1\"").unwrap()
    );
    let original = unpack(&file).unwrap();
    let raw = xml(&original, "word/endnotes.xml").unwrap();
    assert!(xml(&copy, "word/endnotes.xml")
        .unwrap()
        .starts_with(raw.strip_suffix("</w:endnotes>").unwrap()));
    assert_eq!(xml(&copy, RELS).unwrap(), xml(&original, RELS).unwrap());
}

#[test]
fn unfamiliar_notes_and_ambiguous_references_are_never_flattened_or_reassigned() {
    let original = unpack(&both_notes()).unwrap();
    let end = "word/endnotes.xml";
    for (part, old, replacement) in [
        (end, "<w:endnoteRef/>", "<w:footnoteRef/>"),
        (end, "<w:endnoteRef/>", "<w:endnoteRef/><w:fldChar/>"),
        (end, "</w:p></w:endnote>", "</w:p><w:p/></w:endnote>"),
        (end, "<w:r><w:t", "<w:r><w:rPr><w:vanish/></w:rPr><w:t"),
        (end, "w:id=\"1\"", "w:id=\"0\""),
        (
            MAIN,
            "<w:endnoteReference ",
            "<w:endnoteReference w:customMarkFollows=\"1\" ",
        ),
        (
            MAIN,
            "<w:endnoteReference w:id=\"1\"/>",
            "<w:endnoteReference w:id=\"2\"/>",
        ),
        (
            MAIN,
            "<w:endnoteReference w:id=\"1\"/>",
            "<w:endnoteReference w:id=\"1\"/><w:endnoteReference w:id=\"1\"/>",
        ),
        (
            RELS,
            "Target=\"endnotes.xml\"",
            "Target=\"endnotes.xml\" TargetMode=\"External\"",
        ),
        (TYPES, "wordprocessingml.endnotes+xml", "other+xml"),
    ] {
        let mut parts = original.clone();
        let raw = xml(&parts, part).unwrap();
        assert!(raw.contains(old));
        let changed = raw.replace(old, replacement);
        set(&mut parts, part, changed);
        let file = package(&parts).unwrap();
        let mut state = read(Some(&file)).unwrap();
        assert!(
            state.blocks[0].locked && state.blocks[0].runs.is_empty(),
            "{replacement}"
        );
        state.blocks[1].text = "Elsewhere".into();
        let saved = unpack(&write(Some(&file), &state, true).unwrap()).unwrap();
        for name in [end, "word/footnotes.xml", RELS, TYPES] {
            assert_eq!(xml(&saved, name).unwrap(), xml(&parts, name).unwrap());
        }
        state.blocks[0].locked = false;
        assert!(write(Some(&file), &state, true).is_err());
    }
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
    assert_eq!((setup.width, setup.height), (12240, 15840));
    assert_eq!(
        [setup.top, setup.right, setup.bottom, setup.left],
        [1440, 1080, 1440, 1080]
    );
    assert_eq!(words_of(&setup.headers), "Annual Report||");
    assert_eq!(words_of(&setup.footers), "Draft  1||");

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

    // The picture can be changed, and keeps its bytes until someone does.
    assert!(state.blocks[7].picture.as_ref().unwrap().original);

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
    assert_eq!(words_of(&reopened.setup.unwrap().headers), "Annual Report||");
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
    let lines = contents::shown(sdt);
    assert_eq!(
        lines
            .iter()
            .map(|l| (l.level, l.text.as_str(), l.page.as_str()))
            .collect::<Vec<_>>(),
        [(1, "First & last", "1"), (2, "Second part", "2")]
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
            id: None,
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

#[test]
fn a_list_of_a_style_stays_when_the_line_becomes_a_heading() {
    let body = r#"<w:p><w:pPr><w:pStyle w:val="ListBullet"/></w:pPr><w:r><w:t>Tools</w:t></w:r></w:p><w:p><w:pPr><w:pStyle w:val="ListBullet"/></w:pPr><w:r><w:t>Seeds</w:t></w:r></w:p>"#;
    let source = with_body(body);
    let mut state = read(Some(&source)).unwrap();
    assert_eq!(state.blocks[0].list.as_ref().unwrap().kind, "bullet");
    state.blocks[0].heading = Some(2);
    state.blocks[1].heading = Some(2);
    state.blocks[1].list = None;
    let copy = write(Some(&source), &state, true).unwrap();
    let again = read(Some(&copy)).unwrap();
    assert_eq!(again.blocks[0].heading, Some(2));
    let kept = again.blocks[0].list.as_ref().map(|l| (l.kind.as_str(), l.level));
    assert_eq!(kept, Some(("bullet", 0)));
    assert_eq!(again.blocks[1].list, None);
}

fn main_of(file: &[u8]) -> String {
    xml(&unpack(file).unwrap(), MAIN).unwrap().to_owned()
}
fn breaks(text: &str) -> Block {
    Block {
        format: Some(serde_json::from_value(serde_json::json!({"pageBreak":true})).unwrap()),
        ..plain(text)
    }
}
#[test]
fn the_page_numbers_of_a_contents_list_follow_text_that_was_added() {
    let mut state = read(None).unwrap();
    let list = contents::Contents {
        title: "Contents".into(),
        levels: 3,
    };
    state.blocks = vec![
        Block {
            contents: Some(list.clone()),
            ..Default::default()
        },
        titled("Early", 1),
        titled("Late", 1),
    ];
    let first = write(None, &state, true).unwrap();
    let mut again = read(Some(&first)).unwrap();
    assert_eq!(again.blocks[0].contents, Some(list));
    again.blocks.insert(2, breaks("A new page"));
    let second = write(Some(&first), &again, true).unwrap();
    let main = main_of(&second);
    let doc = tree(&main).unwrap();
    let sdt = doc.descendants().find(|n| n.has_tag_name((W, "sdt"))).unwrap();
    let pages: Vec<_> = contents::shown(sdt).into_iter().map(|l| l.page).collect();
    assert_eq!(pages, ["1", "2"]);
    assert_eq!(main.matches("<w:bookmarkStart").count(), 2);
}
#[test]
fn a_contents_list_that_somebody_wrote_in_is_kept_and_other_marks_too() {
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
    ];
    let file = write(None, &state, true).unwrap();
    let change = |from: &str, to: &str| {
        let mut parts = unpack(&file).unwrap();
        let main = xml(&parts, MAIN).unwrap();
        assert!(main.contains(from), "{from} in {main}");
        let main = main.replacen(from, to, 1);
        set(&mut parts, MAIN, main);
        package(&parts).unwrap()
    };
    let own = change(
        "</w:sdtContent>",
        "<w:p><w:r><w:t>My own line</w:t></w:r></w:p></w:sdtContent>",
    );
    let mut state = read(Some(&own)).unwrap();
    assert!(state.blocks[0].locked && state.blocks[0].contents.is_none());
    state.blocks[1].text = "Later".into();
    let saved = main_of(&write(Some(&own), &state, true).unwrap());
    // Its lines still lead somewhere.
    assert!(
        saved.contains("My own line") && saved.contains("w:name=\"_TocQuire0\""),
        "{saved}"
    );
    // Word gives marks other numbers, and another program may use the ones this once used.
    let other = r#"<w:bookmarkStart w:id="1900000000" w:name="mine"/><w:bookmarkEnd w:id="1900000000"/>"#;
    let main = main_of(&file);
    let start = main.find("<w:bookmarkStart w:id=\"").unwrap() + 23;
    let id = &main[start..start + main[start..].find('"').unwrap()];
    let place = |id: &str| format!(r#"<w:bookmarkStart w:id="{id}" w:name="_TocQuire0"/><w:bookmarkEnd w:id="{id}"/>"#);
    let file = change(&place(id), &format!("{other}{}", place("7")));
    let mut state = read(Some(&file)).unwrap();
    state.blocks[1].text = "Later".into();
    let main = main_of(&write(Some(&file), &state, true).unwrap());
    assert!(main.contains(other), "{main}");
    assert_eq!(main.matches("w:name=\"_TocQuire0\"").count(), 1);
}
#[test]
fn every_list_starts_at_one_and_a_list_of_the_file_goes_on() {
    let number = |text: &str| Block {
        list: Some(lists::List {
            kind: "number".into(),
            level: 0,
            id: None,
        }),
        ..plain(text)
    };
    let mut state = read(None).unwrap();
    state.blocks = vec![number("One"), number("Two"), plain("Between"), number("One again")];
    assert!(text(&state, "md")
        .unwrap()
        .contains("1. One\n2. Two\n\nBetween\n\n1. One again"));
    let file = write(None, &state, true).unwrap();
    let mut state = read(Some(&file)).unwrap();
    let ids: Vec<_> = state
        .blocks
        .iter()
        .map(|b| b.list.as_ref().and_then(|l| l.id))
        .collect();
    assert!(
        ids[0].is_some() && ids[0] == ids[1] && ids[3].is_some() && ids[3] != ids[0],
        "{ids:?}"
    );
    // A line split off the first list belongs to it, wherever it stands.
    let mut third = number("Three");
    third.list = state.blocks[1].list.clone();
    third.like = Some(1);
    state.blocks.insert(3, third);
    state.blocks.push(number("Two again"));
    assert!(text(&state, "html")
        .unwrap()
        .contains("<p>Between</p>\n<ol start=\"3\"><li>Three</li>"));
    let again = read(Some(&write(Some(&file), &state, true).unwrap())).unwrap();
    let after: Vec<_> = again
        .blocks
        .iter()
        .map(|b| b.list.as_ref().and_then(|l| l.id))
        .collect();
    assert_eq!(after, [ids[0], ids[0], None, ids[0], ids[3], ids[3]]);
}
#[test]
fn a_paragraph_split_off_keeps_the_settings_of_the_one_it_came_from() {
    let look = r#"<w:pStyle w:val="Quote"/><w:shd w:val="clear" w:fill="EEEEEE"/><w:tabs><w:tab w:val="left" w:pos="900"/></w:tabs><w:bidi/><w:spacing w:line="300" w:lineRule="exact"/>"#;
    let file = with_body(&format!(
        "<w:p><w:pPr>{look}</w:pPr><w:r><w:t>One two</w:t></w:r></w:p>"
    ));
    let mut state = read(Some(&file)).unwrap();
    // A place where tabs stop is not a tab.
    assert_eq!(state.blocks[0].text, "One two");
    state.blocks[0].text = "One".into();
    let half = Block {
        format: state.blocks[0].format.clone(),
        like: Some(0),
        origin: state.blocks[0].origin,
        ..plain("two")
    };
    state.blocks.push(half);
    let main = main_of(&write(Some(&file), &state, true).unwrap());
    assert_eq!(main.matches(look).count(), 2, "{main}");
    state.blocks[1].like = Some(9);
    assert!(write(Some(&file), &state, true).is_err());
}
#[test]
fn copies_without_pages_keep_line_breaks_notes_and_plain_signs() {
    let mut state = read(None).unwrap();
    let mut noted = plain("Half a word");
    noted.runs = serde_json::from_value(serde_json::json!([
        {"text":"Ha","format":{"bold":true},"origin":1},
        {"text":"lf","format":{"bold":true},"origin":2,"footnote":"See <there>"},
        {"text":" a w"},
        {"text":"or","format":{"italic":true}},
        {"text":"d"}
    ]))
    .unwrap();
    let cells = vec![vec!["a\nb".to_owned()]];
    state.blocks = vec![
        titled("Learn C #", 2),
        Block {
            list: Some(lists::List {
                kind: "bullet".into(),
                level: 0,
                id: None,
            }),
            ..plain("    set in")
        },
        plain("# no heading\n- no list\n12. no number\n&amp; ~~no~~"),
        noted,
        Block {
            text: table::plain(&cells),
            table: Some(serde_json::from_value(serde_json::json!({"rows":cells,"header":false})).unwrap()),
            ..Default::default()
        },
    ];
    let page = text(&state, "html").unwrap();
    for part in [
        "<p># no heading<br>- no list<br>12. no number<br>&amp;amp; ~~no~~</p>",
        "<strong>Half</strong><sup><a id=\"from1\" href=\"#note1\">1</a></sup> a w<em>or</em>d",
        "<td>a<br>b</td>",
        "<li id=\"note1\">See &lt;there&gt; ",
    ] {
        assert!(page.contains(part), "{part} in {page}");
    }
    let md = text(&state, "md").unwrap();
    for part in [
        "\\# no heading  \n\\- no list  \n12\\. no number  \n\\&amp; \\~\\~no\\~\\~",
        "[^1] a w<em>or</em>d",
        "[^1]: See \\<there\\>",
        "## Learn C \\#\n",
        "- set in\n",
    ] {
        assert!(md.contains(part), "{part} in {md}");
    }
    assert!(md.contains("Half") && !md.contains("****"), "{md}");
    assert!(text(&state, "txt").unwrap().ends_with("[1] See <there>\n"));
}
#[test]
fn a_new_picture_is_in_a_web_page_and_named_in_the_others() {
    let mut png = Cursor::new(vec![]);
    image::DynamicImage::new_rgb8(4, 4)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let mut state = read(None).unwrap();
    state.blocks.push(Block {
        picture: Some(picture::Picture {
            description: "A \"red\" roof".into(),
            ..picture::prepare(png.get_ref()).unwrap()
        }),
        ..Default::default()
    });
    let page = text(&state, "html").unwrap();
    assert!(
        page.contains("<img src=\"data:image/png;base64,") && page.contains("A &quot;red&quot; roof"),
        "{page}"
    );
    assert!(left_out(&state, "html").is_empty());
    assert!(text(&state, "md").unwrap().contains("(Picture: A \"red\" roof)"));
    assert_eq!(left_out(&state, "md").len(), 1);
}
#[test]
fn a_refused_suggestion_brings_looks_links_and_notes_back() {
    let link = r#"<w:hyperlink r:id="rL" w:anchor="part" w:tooltip="Go there"><w:r><w:rPr><w:b/></w:rPr><w:t>there</w:t></w:r></w:hyperlink>"#;
    let raw = format!(
        r#"<w:p><w:r><w:t xml:space="preserve">Look </w:t></w:r>{link}<w:r><w:rPr><w:i/></w:rPr><w:t xml:space="preserve"> now</w:t></w:r></w:p>"#
    );
    let mut parts = unpack(&with_body(&raw)).unwrap();
    set(&mut parts, RELS, rels(&[("rL", "hyperlink", "https://example.com/a")]));
    let main = xml(&parts, MAIN)
        .unwrap()
        .replace("<w:document ", &format!("<w:document xmlns:r=\"{REL}\" "));
    let main = if main.matches("xmlns:r=").count() > 1 {
        xml(&parts, MAIN).unwrap().to_owned()
    } else {
        main
    };
    set(&mut parts, MAIN, main);
    let file = package(&parts).unwrap();
    let mut state = read(Some(&file)).unwrap();
    assert_eq!(state.blocks[0].runs.len(), 3);
    let old = state.blocks[0].text.clone();
    state.blocks[0].runs[2].text = " later".into();
    state.blocks[0].text = "Look there later".into();
    // The place inside the page and the tip of a link stay when the words around it change.
    let plain_edit = main_of(&write(Some(&file), &state, true).unwrap());
    assert!(
        plain_edit.contains("w:anchor=\"part\" w:tooltip=\"Go there\""),
        "{plain_edit}"
    );
    state.blocks[0].before = Some(old.clone());
    let suggested = write(Some(&file), &state, true).unwrap();
    let mut again = read(Some(&suggested)).unwrap();
    assert_eq!(again.blocks[0].before.as_ref(), Some(&old));
    assert_eq!(again.blocks[0].text, "Look there later");
    again.blocks[0].text = old.clone();
    again.blocks[0].before = None;
    let refused = read(Some(&write(Some(&suggested), &again, true).unwrap())).unwrap();
    assert_eq!(refused.blocks[0].text, old);
    let looks = |b: &Block| -> Vec<_> {
        let runs = b.runs.iter().filter(|r| !r.text.is_empty());
        runs.map(|r| (r.text.clone(), r.format.clone(), r.link.clone()))
            .collect()
    };
    let first = read(Some(&file)).unwrap();
    assert_eq!(looks(&refused.blocks[0]), looks(&first.blocks[0]));
}
#[test]
fn a_new_document_says_how_it_looks_and_which_way_it_runs() {
    let mut state = read(None).unwrap();
    let styles = state.styles.as_ref().unwrap();
    assert_eq!(styles.normal.as_ref().unwrap().font.as_deref(), Some("Calibri"));
    assert_eq!(styles.headings[&1].size_pt, Some(20.0));
    assert_eq!(styles.headings.len(), 6);
    state.blocks = vec![titled("Title", 1), plain("שלום world"), plain("world שלום")];
    let file = write(None, &state, true).unwrap();
    let main = main_of(&file);
    assert_eq!(main.matches("<w:bidi/>").count(), 1);
    assert_eq!(main.matches("<w:rtl/>").count(), 1);
    let looks = read(Some(&file)).unwrap().styles.unwrap().blocks;
    let rtl: Vec<_> = looks
        .iter()
        .map(|b| b.as_ref().unwrap().para.as_ref().unwrap().rtl)
        .collect();
    assert_eq!(rtl, [None, Some(true), None]);
}
#[test]
fn a_style_named_like_a_heading_beyond_the_ninth_is_kept() {
    let file = with_body(r#"<w:p><w:pPr><w:pStyle w:val="Heading10"/></w:pPr><w:r><w:t>Deep</w:t></w:r></w:p>"#);
    let mut state = read(Some(&file)).unwrap();
    assert_eq!(state.blocks[0].heading, None);
    state.blocks[0].text = "Deeper".into();
    assert!(main_of(&write(Some(&file), &state, true).unwrap()).contains("Heading10"));
}
#[test]
fn lists_that_share_a_definition_are_counted_together_unless_one_starts_anew() {
    let item = |id: u32, text: &str| {
        format!(
            r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="{id}"/></w:numPr></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"#
        )
    };
    let body = format!(
        "{}{}<w:p><w:r><w:t>Between</w:t></w:r></w:p>{}{}",
        item(1, "A"),
        item(1, "B"),
        item(2, "C"),
        item(3, "D")
    );
    let mut parts = unpack(&with_body(&body)).unwrap();
    let numbering = format!(
        r#"{HEAD}<w:numbering xmlns:w="{W}"><w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="3"><w:abstractNumId w:val="0"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="1"/></w:lvlOverride></w:num></w:numbering>"#
    );
    set(&mut parts, "word/numbering.xml", numbering);
    let file = package(&parts).unwrap();
    let mut state = read(Some(&file)).unwrap();
    assert_eq!(lists::numbers(&state.blocks), [1, 2, 1, 3, 1]);
    // Words that change keep the list the file has.
    state.blocks[3].text = "Changed".into();
    state.blocks[3].runs.clear();
    let main = main_of(&write(Some(&file), &state, true).unwrap());
    assert!(main.contains("<w:numId w:val=\"2\"/>"), "{main}");
}
#[test]
fn words_from_the_right_turn_a_paragraph_that_held_none() {
    let file = with_body("<w:p/><w:p><w:r><w:t>English</w:t></w:r></w:p><w:p><w:r><w:t>שלום</w:t></w:r></w:p>");
    let mut state = read(Some(&file)).unwrap();
    state.blocks[0].text = "שלום".into();
    state.blocks[2].text = "שלום לך".into();
    state.blocks[2].runs.clear();
    let mut next = plain("שלום");
    next.like = Some(1);
    state.blocks.insert(2, next);
    let saved = write(Some(&file), &state, true).unwrap();
    assert_eq!(main_of(&saved).matches("<w:bidi/>").count(), 2);
    let looks = read(Some(&saved)).unwrap().styles.unwrap().blocks;
    let rtl: Vec<_> = looks
        .iter()
        .map(|b| b.as_ref().and_then(|b| b.para.as_ref()?.rtl) == Some(true))
        .collect();
    // The last one runs from the left in the file, and somebody may want it that way.
    assert_eq!(rtl, [true, false, true, false]);
}
#[test]
fn a_link_goes_with_the_last_of_its_words() {
    let who = r#"w:id="1" w:author="Kim""#;
    let link = format!(
        r#"<w:hyperlink w:anchor="a"><w:del {who}><w:r><w:delText>gone</w:delText></w:r></w:del></w:hyperlink><w:hyperlink w:anchor="b"><w:ins {who}><w:r><w:t>new</w:t></w:r></w:ins></w:hyperlink>"#
    );
    let raw = format!(r#"<w:p><w:r><w:t xml:space="preserve">Look </w:t></w:r>{link}</w:p>"#);
    let file = with_body(&raw);
    for (words, stays, goes) in [("Look new", "\"b\"", "\"a\""), ("Look gone", "\"a\"", "\"b\"")] {
        let mut state = read(Some(&file)).unwrap();
        state.blocks[0].text = words.into();
        state.blocks[0].before = None;
        let main = main_of(&write(Some(&file), &state, true).unwrap());
        assert!(main.contains(stays) && !main.contains(goes), "{main}");
        assert_eq!(
            read(Some(&write(Some(&file), &state, true).unwrap())).unwrap().blocks[0].text,
            words
        );
    }
}
#[test]
fn a_page_break_of_its_own_can_go_and_one_beside_other_things_stays() {
    let turn = r#"<w:r><w:br w:type="page"/></w:r>"#;
    let words = |s: &str| format!("<w:p><w:r><w:t>{s}</w:t></w:r></w:p>");
    let middle = |inner: &str| with_body(&format!("{}<w:p>{inner}</w:p>{}", words("One"), words("Two")));
    let look = |file: &[u8]| {
        let looks = read(Some(file)).unwrap().styles.unwrap().blocks;
        looks[1].as_ref().map(|b| (b.turns, b.alone))
    };
    let file = middle(&format!("<w:pPr><w:keepNext/></w:pPr>{turn}"));
    assert_eq!(look(&file), Some((true, true)));
    let mut state = read(Some(&file)).unwrap();
    state.blocks.remove(1);
    let saved = write(Some(&file), &state, true).unwrap();
    assert!(!main_of(&saved).contains("w:br"));
    let texts: Vec<_> = read(Some(&saved)).unwrap().blocks.into_iter().map(|b| b.text).collect();
    assert_eq!(texts, ["One", "Two"]);

    let mark = r#"<w:bookmarkStart w:id="3" w:name="here"/><w:bookmarkEnd w:id="3"/>"#;
    let sign = r#"<w:r><w:sym w:font="Wingdings" w:char="F04A"/></w:r>"#;
    let section = "<w:pPr><w:sectPr/></w:pPr>";
    for more in ["<w:r><w:t>Words</w:t></w:r>", mark, sign, section] {
        let file = middle(&format!("{more}{turn}"));
        assert_eq!(look(&file), Some((true, false)), "{more}");
        let mut state = read(Some(&file)).unwrap();
        state.blocks.remove(1);
        assert!(write(Some(&file), &state, true).is_err(), "{more}");
    }
}
#[test]
fn the_rules_for_page_ends_are_read_from_the_file() {
    let rules = r#"<w:keepNext/><w:keepLines/><w:widowControl w:val="0"/><w:spacing w:line="300" w:lineRule="atLeast"/><w:contextualSpacing/>"#;
    let file = with_body(&format!(
        "<w:p><w:pPr>{rules}</w:pPr><w:r><w:t>One</w:t></w:r></w:p><w:p><w:r><w:t>Two</w:t></w:r></w:p>"
    ));
    let styles = read(Some(&file)).unwrap().styles.unwrap();
    assert!(!styles.added);
    let look = styles.blocks[0].as_ref().unwrap().para.clone().unwrap();
    assert_eq!(
        (
            look.keep_next,
            look.keep_lines,
            look.widow,
            look.line_least,
            look.contextual
        ),
        (Some(true), Some(true), Some(false), Some(true), Some(true))
    );
    let mut parts = unpack(&file).unwrap();
    let rule = "<w:compat><w:doNotUseHTMLParagraphAutoSpacing/></w:compat>";
    set(
        &mut parts,
        "word/settings.xml",
        format!("{HEAD}<w:settings xmlns:w=\"{W}\">{rule}</w:settings>"),
    );
    assert!(read(Some(&package(&parts).unwrap())).unwrap().styles.unwrap().added);
}
#[test]
fn a_table_style_stands_below_the_styles_of_its_paragraphs() {
    let room =
        |after: u32| format!("<w:pPr><w:spacing w:after=\"{after}\" w:line=\"240\" w:lineRule=\"auto\"/></w:pPr>");
    let cell = |ppr: &str| format!("<w:tr><w:tc><w:p>{ppr}<w:r><w:t>Cell</w:t></w:r></w:p></w:tc></w:tr>");
    let body = format!(
        "<w:tbl><w:tblPr><w:tblStyle w:val=\"G\"/></w:tblPr>{}{}</w:tbl>",
        cell(""),
        cell("<w:pPr><w:pStyle w:val=\"Own\"/></w:pPr>")
    );
    let after = |usual: &str| {
        let mut parts = unpack(&with_body(&body)).unwrap();
        let styles = format!(
            "{HEAD}<w:styles xmlns:w=\"{W}\"><w:docDefaults><w:pPrDefault>{}</w:pPrDefault></w:docDefaults><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"N\">{usual}</w:style><w:style w:type=\"paragraph\" w:styleId=\"Own\">{}</w:style><w:style w:type=\"table\" w:styleId=\"G\">{}</w:style></w:styles>",
            room(400),
            room(400),
            room(0)
        );
        set(&mut parts, "word/styles.xml", styles);
        let looks = read(Some(&package(&parts).unwrap())).unwrap().styles.unwrap().blocks;
        let table = looks[0].as_ref().unwrap().table.as_ref().unwrap();
        let of = |i: usize| table.cells[i][0].text.as_ref().and_then(|l| l.space_after_pt);
        assert_eq!(table.cells[0][0].padding_pt, Some([0.0, 5.4, 0.0, 5.4]));
        (of(0), of(1))
    };
    assert_eq!(after(""), (Some(0.0), Some(20.0)));
    assert_eq!(after(&room(400)), (Some(0.0), Some(20.0)));
    assert_eq!(after(&room(200)), (Some(10.0), Some(20.0)));
}
