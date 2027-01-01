use super::*;

fn make(rows: usize) -> Vec<u8> {
    let mut list = String::from("Name,Code,Extra\n");
    for i in 1..=rows {
        list.push_str(&format!("Jane {i},{i:05},\n"));
    }
    list.into_bytes()
}
fn template() -> Review {
    let mut doc = read(None).unwrap();
    doc.blocks[0].text = "Dear {{Name}}, your code is {{Code}}.".into();
    doc.blocks.push(Block {
        text: "Optional {{Extra}}".into(),
        ..Default::default()
    });
    doc
}
fn choices(data: &[u8]) -> letters::Options {
    letters::Options {
        sheet: None,
        source_rows: crate::data::import_bytes(data, "list.csv", &Default::default())
            .unwrap()
            .rows
            .iter()
            .map(|r| r.source_row)
            .collect(),
        list_revision: identify(Some(data)),
        layout: "combined".into(),
        format: "docx".into(),
        field: Some("Name".into()),
        omit: true,
    }
}

fn letterhead() -> Review {
    let mut image = Cursor::new(Vec::new());
    image::RgbImage::from_pixel(384, 96, image::Rgb([0, 120, 70]))
        .write_to(&mut image, image::ImageFormat::Png)
        .unwrap();
    let logo = picture::Picture {
        description: "Club logo".into(),
        width: 96,
        ..picture::prepare(image.get_ref()).unwrap()
    };
    let mut paper = page::Paper {
        width: 13320,
        height: 9720,
        left: 900,
        ..Default::default()
    };
    paper.headers.usual = Some(edges::Edge {
        lines: vec![edges::Line {
            left: vec![rich::Piece {
                text: "Picture".into(),
                field: Some("picture".into()),
                picture: Some(logo.clone()),
                ..Default::default()
            }],
            right: vec![rich::Piece {
                text: "1".into(),
                field: Some("page".into()),
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    });
    let mut doc = template();
    let greet = &mut doc.blocks[0];
    greet.heading = Some(2);
    greet.format = Some(format::Appearance {
        align: Some("center".into()),
        ..Default::default()
    });
    greet.runs = vec![
        rich::Piece {
            text: "Dear ".into(),
            ..Default::default()
        },
        rich::Piece {
            text: "{{Na".into(),
            format: Some(format::Appearance {
                color: Some("116633".into()),
                bold: Some(true),
                ..Default::default()
            }),
            ..Default::default()
        },
        rich::Piece {
            text: "me}}, your code is {{Code}}.".into(),
            format: Some(format::Appearance {
                italic: Some(true),
                ..Default::default()
            }),
            ..Default::default()
        },
    ];
    doc.blocks.insert(
        0,
        Block {
            picture: Some(logo),
            paper: Some(paper),
            ..Default::default()
        },
    );
    doc
}

#[test]
fn letters_keep_the_paper_pictures_page_field_and_styles_across_a_split_placeholder() {
    let data = b"Name,Code,Extra\nRen & <Co>,0007,\nKai,0008,\n";
    let doc = letterhead();
    let mut opts = choices(data);
    let plan = letters::prepare(data, "list.csv", &opts, &doc).unwrap();
    let (bytes, _, _) = letters::produce(&opts, &plan, &doc, None, None).unwrap();
    let parts = unpack(&bytes).unwrap();
    let logos: Vec<_> = parts
        .iter()
        .filter(|(name, _)| name.starts_with("word/media/"))
        .collect();
    assert_eq!(logos.len(), 2);
    for (_, png) in logos {
        assert_eq!(image::load_from_memory(png).unwrap().width(), 384);
    }
    let saved = read(Some(&bytes)).unwrap();
    let paper = saved.setup.unwrap();
    assert_eq!((paper.width, paper.height, paper.left), (13320, 9720, 900));
    let header = &paper.headers.usual.unwrap().lines[0];
    assert!(header.left[0].picture.is_some());
    assert_eq!(header.right[0].field.as_deref(), Some("page"));
    assert_eq!(saved.blocks.len(), 4);
    for (pair, draft) in saved.blocks.as_chunks::<2>().0.iter().zip(&plan) {
        assert!(pair[0].picture.as_ref().is_some_and(|p| p.original));
        assert_eq!(pair[1].heading, Some(2));
        assert_eq!(pair[1].format.as_ref().unwrap().align.as_deref(), Some("center"));
        assert_eq!(pair[1].text, draft.lines[0]);
        let runs = &pair[1].runs;
        assert_eq!(runs[1].format.as_ref().unwrap().color.as_deref(), Some("116633"));
        assert_eq!(runs[2].format.as_ref().unwrap().italic, Some(true));
    }
    assert_eq!(saved.blocks[1].runs[1].text, "Ren & <Co>");
    opts.format = "pdf".into();
    let (bytes, _, _) = letters::produce(&opts, &plan, &doc, None, None).unwrap();
    let pdf = ff_pdf::Pdfium::get().unwrap().open(bytes, None).unwrap();
    assert_eq!(pdf.pages, 2);
    for (i, code) in ["0007", "0008"].iter().enumerate() {
        assert_eq!(pdf.size(i).unwrap(), (666.0, 486.0));
        assert!(pdf.text(i).unwrap().plain().contains(code));
    }
}

#[test]
fn cropped_logos_are_left_out_instead_of_revealing_the_rest_of_the_image() {
    let mut parts = unpack(&write(None, &letterhead(), true).unwrap()).unwrap();
    for (name, data) in &mut parts {
        if name.ends_with(".xml") {
            *data = std::str::from_utf8(data)
                .unwrap()
                .replace("<a:stretch>", r#"<a:srcRect l="50000"/><a:stretch>"#)
                .into_bytes();
        }
    }
    let source = package(&parts).unwrap();
    let doc = read(Some(&source)).unwrap();
    let data = make(1);
    let opts = choices(&data);
    let plan = letters::prepare(&data, "list.csv", &opts, &doc).unwrap();
    let (bytes, warnings, _) = letters::produce(&opts, &plan, &doc, Some(&source), None).unwrap();
    assert!(!warnings.is_empty());
    assert!(!unpack(&bytes)
        .unwrap()
        .iter()
        .any(|(name, _)| name.starts_with("word/media/")));
    assert_eq!(read(Some(&bytes)).unwrap().blocks[0].text, plan[0].lines[0]);
}

#[test]
fn each_word_copy_uses_the_edited_template_without_passing_on_private_parts() {
    let mut parts = unpack(&write(None, &letterhead(), true).unwrap()).unwrap();
    let main = xml(&parts, MAIN).unwrap().replace("Heading2", "Greeting").replace(
        "<w:sectPr>",
        r#"<w:p><w:r><w:rPr><w:vanish/></w:rPr><w:t>PRIVATE hidden</w:t></w:r></w:p><w:sectPr>"#,
    );
    set(&mut parts, MAIN, main);
    append(
        &mut parts,
        "word/styles.xml",
        "w:styles",
        r#"<w:style w:type="paragraph" w:styleId="Greeting"><w:name w:val="Greeting"/><w:basedOn w:val="Heading2"/><w:rPr><w:sz w:val="34"/></w:rPr></w:style>
        <w:style w:type="paragraph" w:styleId="Unused"><w:name w:val="PRIVATE unused style"/></w:style>"#,
    )
    .unwrap();
    set(
        &mut parts,
        "docProps/core.xml",
        "<author>PRIVATE author</author>".into(),
    );
    set(&mut parts, "word/media/spare.png", "PRIVATE image".into());
    let source = package(&parts).unwrap();
    let mut doc = read(Some(&source)).unwrap();
    assert!(doc.blocks.last().unwrap().hidden);
    doc.blocks[2].text = "{{#if {Code}=12}}Details {{Extra}}".into();
    doc.blocks[2].comment = Some("PRIVATE note".into());
    doc.blocks[2].before = Some("PRIVATE earlier".into());
    let data = b"Name,Code,Extra\nAnn,12,{{Name}}\nBob,13,Omit\n";
    let mut opts = choices(data);
    opts.layout = "separate".into();
    let plan = letters::prepare(data, "list.csv", &opts, &doc).unwrap();
    let (bytes, warnings, _) = letters::produce(&opts, &plan, &doc, Some(&source), None).unwrap();
    assert!(!warnings.is_empty());
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    for (i, draft) in plan.iter().enumerate() {
        let mut bytes = vec![];
        archive.by_index(i).unwrap().read_to_end(&mut bytes).unwrap();
        let parts = unpack(&bytes).unwrap();
        assert!(parts
            .iter()
            .all(|(_, data)| !String::from_utf8_lossy(data).contains("PRIVATE")));
        assert!(xml(&parts, MAIN).unwrap().contains("w:pStyle w:val=\"Greeting\""));
        let saved = read(Some(&bytes)).unwrap();
        assert_eq!(saved.setup.as_ref().unwrap().width, 13320);
        assert!(saved.setup.unwrap().headers.usual.unwrap().lines[0].left[0]
            .picture
            .is_some());
        assert_eq!(
            saved.styles.unwrap().blocks[1]
                .as_ref()
                .unwrap()
                .para
                .as_ref()
                .unwrap()
                .size_pt,
            Some(17.0)
        );
        assert!(saved.blocks.iter().skip(1).map(|b| &b.text).eq(&draft.lines));
    }
}

#[test]
fn first_page_letterhead_restarts_for_every_recipient_even_after_a_conditional_omission() {
    let data = b"Name,Code,Extra\nAnn,12,First\nBob,13,\n";
    let mut doc = template();
    let mut paper = page::Paper {
        first_page: true,
        ..Default::default()
    };
    paper.headers.first = super::tests::said("First page", false).usual;
    doc.blocks[0].paper = Some(paper);
    doc.blocks[1].text = "{{#if {Code}=12}}Only {{Extra}}".into();
    let opts = choices(data);
    let plan = letters::prepare(data, "list.csv", &opts, &doc).unwrap();
    let (bytes, _, _) = letters::produce(&opts, &plan, &doc, None, None).unwrap();
    let saved = read(Some(&bytes)).unwrap();
    assert!(saved.blocks[1].ends.as_ref().unwrap().first_page);
    let (pdf, _) = crate::office::built_in(&bytes, "docx", &Default::default()).unwrap();
    let pdf = ff_pdf::Pdfium::get().unwrap().open(pdf, None).unwrap();
    assert_eq!(pdf.pages, 2);
    for (i, name) in ["Ann", "Bob"].iter().enumerate() {
        let text = pdf.text(i).unwrap().plain();
        assert!(text.contains("First page") && text.contains(name), "{text}");
        assert_eq!(text.contains("Only First"), i == 0);
    }
}

#[test]
fn gives_each_letter_the_right_name_and_zero_padded_code() {
    let data = make(200);
    let opts = choices(&data);
    let plan = letters::prepare(&data, "students.csv", &opts, &template()).unwrap();
    assert_eq!(plan.len(), 200);
    assert_eq!(plan[199].missing, vec!["Extra"]);
    let (docx, _, _) = letters::produce(&opts, &plan, &template(), None, None).unwrap();
    let result = read(Some(&docx)).unwrap();
    assert_eq!(result.blocks.len(), 200);
    for (i, p) in result.blocks.iter().enumerate() {
        let n = i + 1;
        assert_eq!(p.text, format!("Dear Jane {n}, your code is {n:05}."));
    }
    let parts = unpack(&docx).unwrap();
    assert_eq!(xml(&parts, MAIN).unwrap().matches("<w:pageBreakBefore/>").count(), 199);
}
#[test]
fn missing_values_and_file_names_are_checked_before_writing() {
    let data = b"Name,Code,Extra\n../../A,001,A\n../../A,002,B\n";
    let mut opts = choices(data);
    opts.layout = "separate".into();
    let plan = letters::prepare(data, "list.csv", &opts, &template()).unwrap();
    assert_ne!(plan[0].name, plan[1].name);
    assert!(!plan[0].name.contains('/'));
    let (bytes, _, _) = letters::produce(&opts, &plan, &template(), None, None).unwrap();
    let zip = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
    assert_eq!(zip.len(), 2);
    assert!(zip.index_for_name(&plan[0].name).is_some());
    assert!(letters::prepare(&make(3), "list.csv", &opts, &template()).is_err());
    let mut typo = template();
    typo.blocks[0].text = "Hello {{Nme}}".into();
    assert!(letters::prepare(data, "list.csv", &opts, &typo).is_err());
}
#[test]
fn previews_a_thousand_and_never_treats_data_as_template_markup() {
    let data = make(1000);
    let plan = letters::prepare(&data, "list.csv", &choices(&data), &template()).unwrap();
    assert_eq!(plan.len(), 1000);
    assert!(plan[999].lines[0].contains("01000"));
    let data = b"Name,Code,Extra\n{{Code}} <John>,0002,Yes\n";
    let mut opts = choices(data);
    opts.layout = "labels".into();
    let plan = letters::prepare(data, "list.csv", &opts, &template()).unwrap();
    let (bytes, _, _) = letters::produce(&opts, &plan, &template(), None, None).unwrap();
    let parts = unpack(&bytes).unwrap();
    let doc = xml(&parts, MAIN).unwrap();
    assert!(doc.contains("<w:tbl>") && doc.contains("{{Code}} &lt;John&gt;"));
    // Every line stands close to the next one, so a row keeps the height of its label.
    let close = r#"<w:spacing w:before="0" w:after="0" w:line="240" w:lineRule="auto"/>"#;
    assert_eq!(doc.matches("<w:p>").count(), doc.matches(close).count());
}

#[test]
fn the_saved_archive_contains_only_the_reviewed_recipients_in_preview_order() {
    let mut csv = String::from("Name,Code,Extra\n");
    for id in 1..=30 {
        let extra = if matches!(id, 4 | 17 | 22) { "" } else { "Address" };
        csv.push_str(&format!("Student {id},{id:04},{extra}\n"));
    }
    let bytes = csv.as_bytes();
    let mut opts = choices(bytes);
    opts.source_rows = vec![23, 18, 5, 24, 21, 17, 16, 14, 12, 11, 9, 8, 6, 4, 3, 2];
    opts.layout = "separate".into();
    opts.format = "pdf".into();
    opts.field = Some("Code".into());
    let preview = letters::prepare(bytes, "list.csv", &opts, &template()).unwrap();
    assert_eq!(preview.len(), 16);
    for draft in &preview[..3] {
        assert_eq!(draft.omitted, [2]);
        assert_eq!(draft.missing, ["Extra"]);
    }
    opts.source_rows.retain(|r| !matches!(*r, 5 | 18 | 23));
    assert!(letters::produce(&opts, &preview, &template(), None, None).is_err());
    let reviewed = letters::prepare(bytes, "list.csv", &opts, &template()).unwrap();
    assert!(reviewed.iter().all(|d| d.missing.is_empty()));
    let (zip, _, _) = letters::produce(&opts, &reviewed, &template(), None, None).unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(zip)).unwrap();
    assert_eq!(zip.len(), 13);
    for (i, id) in [23, 20, 16, 15, 13, 11, 10, 8, 7, 5, 3, 2, 1].iter().enumerate() {
        let mut entry = zip.by_index(i).unwrap();
        assert_eq!(entry.name().unwrap(), preview[i + 3].name);
        let mut pdf = vec![];
        entry.read_to_end(&mut pdf).unwrap();
        let view = ff_pdf::Pdfium::get().unwrap().open(pdf, None).unwrap();
        assert_eq!(view.pages, 1);
        let text = view.text(0).unwrap().plain();
        assert!(
            text.contains(&format!("Dear Student {id}, your code is {id:04}.")),
            "{text}"
        );
    }
    assert!(letters::prepare(&make(30), "list.csv", &opts, &template()).is_err());
}

#[test]
fn blank_lines_are_not_recipients_and_an_invalid_scope_never_means_every_row() {
    let data = b"Name,Code,Extra\nRae,001,A\n\nRae,001,A\n";
    let mut opts = choices(data);
    let preview = letters::prepare(data, "list.csv", &opts, &template()).unwrap();
    assert_eq!(preview.len(), 2);
    assert_eq!(preview[1].source_row, 4);
    for rows in [vec![], vec![2, 2], vec![1], vec![2, 3]] {
        opts.source_rows = rows;
        assert!(letters::prepare(data, "list.csv", &opts, &template()).is_err());
    }
}

#[test]
fn each_recipient_gets_only_the_matching_paragraphs_in_preview_and_the_saved_document() {
    let data = b"Name,Code,Extra\nRae,001,{{Code}}\nKai,1,\n";
    let opts = choices(data);
    let mut doc = template();
    doc.blocks[1].text = "{{#if {Code}=001}}Offer: {{Extra}}".into();
    for text in [
        "{{#unless {Code}=001}}Standard",
        "{{#if {Extra}=}}Send details",
        "{{#unless {Extra}=}}Thanks",
    ] {
        doc.blocks.push(Block {
            text: text.into(),
            ..Default::default()
        });
    }
    let drafts = letters::prepare(data, "list.csv", &opts, &doc).unwrap();
    assert_eq!(
        drafts[0].lines,
        ["Dear Rae, your code is 001.", "Offer: {{Code}}", "Thanks"]
    );
    assert_eq!(drafts[0].omitted, [3, 4]);
    assert_eq!(
        drafts[1].lines,
        ["Dear Kai, your code is 1.", "Standard", "Send details"]
    );
    assert!(drafts[1].missing.is_empty());
    assert_eq!(drafts[1].omitted, [2, 5]);
    let (bytes, _, _) = letters::produce(&opts, &drafts, &doc, None, None).unwrap();
    let saved = read(Some(&bytes)).unwrap();
    assert!(saved
        .blocks
        .iter()
        .map(|b| &b.text)
        .eq(drafts.iter().flat_map(|d| &d.lines)));
}

#[test]
fn conditions_are_bounded_literal_tests_not_expressions_or_nested_templates() {
    let data = make(1);
    let opts = choices(&data);
    let mut doc = template();
    for text in [
        "{{#if {Unknown}=x}}No",
        "{{#if {Code}=001}}{{#if {Name}=Jane}}No",
        "{{#if {Code}=001}}Bad {{Unknown}}",
        "{{#if {Name}={{Code}}}}No",
        "{{#if {Name}!=Jane}}No",
        "Text {{#if {Code}=001}}No",
        &format!("{{{{#if {{Code}}={}}}}}No", "a".repeat(129)),
    ] {
        doc.blocks[1].text = text.into();
        assert!(letters::prepare(&data, "list.csv", &opts, &doc).is_err(), "{text}");
    }
    doc.blocks[1].text = "{{#if {Name}=Jane 1 || true}}No".into();
    let drafts = letters::prepare(&data, "list.csv", &opts, &doc).unwrap();
    assert_eq!(drafts[0].omitted, [2]);
}

#[test]
fn the_list_identifies_hidden_rows_and_columns_by_file_coordinates() {
    let table = crate::data::import_bytes(&make(3), "list.csv", &Default::default()).unwrap();
    let bytes = crate::data::export_table_xlsx(&table).unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut parts = vec![];
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).unwrap();
        let mut xml = String::new();
        file.read_to_string(&mut xml).unwrap();
        if file.name().unwrap() == "xl/worksheets/sheet1.xml" {
            xml = xml
                .replace(r#"<row r="3""#, r#"<row r="3" hidden="1""#)
                .replace(r#"<col min="3""#, r#"<col min="3" hidden="1""#);
        }
        parts.push((file.name().unwrap().into_owned(), xml.into_bytes()));
    }
    let data = package(&parts).unwrap();
    let list = serde_json::to_value(letters::list(&data, "list.xlsx", None).unwrap()).unwrap();
    assert_eq!(list["hiddenColumns"], serde_json::json!(["Extra"]));
    assert_eq!(list["recipients"][0]["hidden"], false);
    assert_eq!(list["recipients"][1]["sourceRow"], 3);
    assert_eq!(list["recipients"][1]["hidden"], true);
    assert_eq!(list["recipients"][1]["id"], "00002");
    let mut opts: letters::Options = serde_json::from_value(serde_json::json!({
        "sheet": list["sheet"], "listRevision": list["listRevision"], "sourceRows": [2, 4],
        "format": "docx", "layout": "combined", "omit": true,
    }))
    .unwrap();
    let drafts = letters::prepare(&data, "list.xlsx", &opts, &template()).unwrap();
    assert_eq!(drafts.len(), 2);
    assert_eq!(drafts[1].source_row, 4);
    opts.sheet = Some("Other".into());
    assert!(matches!(
        letters::prepare(&data, "list.xlsx", &opts, &template()),
        Err(FfError::InputChanged)
    ));
}

#[test]
fn an_earlier_zip_gets_only_the_missing_letters_and_never_a_second_one() {
    let data = make(3);
    let mut opts = choices(&data);
    opts.layout = "separate".into();
    let every = opts.source_rows.clone();
    let doc = template();
    let zip = |opts: &letters::Options, before: Option<&[u8]>| {
        let plan = letters::prepare(&data, "list.csv", opts, &doc).unwrap();
        letters::produce(opts, &plan, &doc, None, before)
    };
    opts.source_rows = every[..2].to_vec();
    let (first, _, _) = zip(&opts, None).unwrap();
    opts.source_rows = every.clone();
    let (second, _, results) = zip(&opts, Some(&first)).unwrap();
    let states: Vec<_> = results.iter().map(|r| r.state).collect();
    assert_eq!(states, ["kept", "kept", "saved"]);
    let files = |bytes: &[u8]| {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes.to_vec())).unwrap();
        (0..zip.len())
            .map(|i| {
                let mut f = zip.by_index(i).unwrap();
                let mut data = vec![];
                let name = f.name().unwrap().to_string();
                f.read_to_end(&mut data).unwrap();
                (name, data)
            })
            .collect::<Vec<_>>()
    };
    let (old, new) = (files(&first), files(&second));
    assert_eq!((old.len(), new.len()), (2, 3));
    assert_eq!(old[..], new[..2]);
    // With all of them there, nothing is saved again. Other names or another ZIP are refused.
    assert!(zip(&opts, Some(&second)).is_err());
    opts.field = Some("Code".into());
    assert!(zip(&opts, Some(&first)).unwrap_err().to_string().contains("Row"));
    assert!(zip(&opts, Some(&package(&blank()).unwrap())).is_err());
}

#[test]
fn a_letter_that_fails_does_not_take_the_others_with_it() {
    let data = b"Name,Code,Extra\nAnn,1,x\n,2,\nCid,3,x\n";
    let mut doc = template();
    doc.blocks.truncate(1);
    doc.blocks[0].text = "{{Name}}".into();
    let mut opts = choices(data);
    opts.layout = "separate".into();
    let plan = letters::prepare(data, "list.csv", &opts, &doc).unwrap();
    let (bytes, _, results) = letters::produce(&opts, &plan, &doc, None, None).unwrap();
    assert_eq!(zip::ZipArchive::new(Cursor::new(bytes)).unwrap().len(), 2);
    let failed: Vec<_> = results
        .iter()
        .filter(|r| r.state == "failed")
        .map(|r| r.source_row)
        .collect();
    assert_eq!(failed, [plan[1].source_row]);
    assert!(results[1].problem.as_ref().unwrap().contains("empty"));
}

fn entries(zip: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut zip = zip::ZipArchive::new(Cursor::new(zip)).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut file = zip.by_index(i).unwrap();
            let mut data = vec![];
            let name = file.name().unwrap().into_owned();
            file.read_to_end(&mut data).unwrap();
            (name, data)
        })
        .collect()
}
/// The name of a letter is its place in the list and one column, so a corrected list gives it to somebody else.
#[test]
fn a_letter_of_somebody_else_or_an_unreadable_file_in_a_zip_never_counts_as_kept() {
    let old = b"Title,Name\nMr,Adam\nMs,Berta\nMs,Carla\n";
    let new = b"Title,Name\nMs,Berta\nMs,Carla\nMr,Dan\n";
    let mut doc = read(None).unwrap();
    doc.blocks[0].text = "Dear {{Title}} {{Name}}".into();
    for format in ["docx", "pdf"] {
        let make = |data: &[u8], before: Option<&[u8]>| {
            let mut opts = choices(data);
            (opts.layout, opts.format) = ("separate".into(), format.into());
            opts.field = Some("Title".into());
            let plan = letters::prepare(data, "list.csv", &opts, &doc).unwrap();
            letters::produce(&opts, &plan, &doc, None, before)
        };
        let states = |all: &[letters::Outcome]| all.iter().map(|r| r.state).collect::<Vec<_>>();
        let (all, _, _) = make(old, None).unwrap();
        let berta = entries(&all).remove(1);
        assert_eq!(berta.0, format!("0002-Ms.{format}"));
        let (next, _, results) = make(new, Some(&package(std::slice::from_ref(&berta)).unwrap())).unwrap();
        assert_eq!(states(&results), ["saved", "conflict", "saved"]);
        assert!(results[1].problem.as_ref().unwrap().contains("Another letter"));
        assert_eq!(entries(&next)[1], berta, "the other letter stays as it is");
        // The rest of the same list is still kept.
        let (_, _, results) = make(old, Some(&package(&[berta]).unwrap())).unwrap();
        assert_eq!(states(&results), ["saved", "kept", "saved"]);
        let junk = [("0001-Mr", vec![]), ("0002-Ms", b"not a letter".to_vec())]
            .map(|(name, data)| (format!("{name}.{format}"), data));
        let (_, _, results) = make(old, Some(&package(&junk).unwrap())).unwrap();
        assert_eq!(states(&results), ["conflict", "conflict", "saved"]);
        // With nothing left to make, nothing is saved, and the reason is not that all of them are there.
        let (all, _, _) = make(new, None).unwrap();
        let others = package(&entries(&all)).unwrap();
        let said = make(old, Some(&others)).unwrap_err().to_string();
        assert!(!said.contains("already"), "{said}");
    }
}

#[test]
fn a_letter_that_another_program_saved_again_is_kept_until_its_words_change() {
    let data = b"Name,Code,Extra\nKai,0008,\nRen,0007,\n";
    let mut opts = choices(data);
    opts.layout = "separate".into();
    let doc = letterhead();
    let plan = letters::prepare(data, "list.csv", &opts, &doc).unwrap();
    let (zip, _, _) = letters::produce(&opts, &plan, &doc, None, None).unwrap();
    let (name, letter) = entries(&zip).remove(0);
    let state = |from: &str, to: &str| {
        let mut parts = unpack(&letter).unwrap();
        let mut hits = 0;
        for (name, bytes) in &mut parts {
            if name.ends_with(".xml") {
                let text = String::from_utf8(std::mem::take(bytes)).unwrap();
                hits += text.matches(from).count();
                *bytes = text.replace(from, to).into_bytes();
            }
        }
        assert!(hits > 0, "{from}");
        let zip = package(&[(name.clone(), package(&parts).unwrap())]).unwrap();
        letters::produce(&opts, &plan, &doc, None, Some(&zip)).unwrap().2[0].state
    };
    let text = "<w:t xml:space=\"preserve\">Dear </w:t>";
    let split = "<w:t>De</w:t><w:lastRenderedPageBreak/></w:r><w:proofErr w:type=\"spellStart\"/><w:r><w:t xml:space=\"preserve\">ar </w:t>";
    assert_eq!(state(text, split), "kept");
    assert_eq!(state(text, &text.replace("Dear", "Hello")), "conflict");
    // The number of the page belongs to the program that drew it, and the field itself to the letter.
    assert_eq!(state("PAGE", "NUMPAGES"), "conflict");
}
