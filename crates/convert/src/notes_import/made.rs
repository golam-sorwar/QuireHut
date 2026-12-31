//! Files made up here, so that every sign in them is known.
use super::{tests::archive, Batch, Draft};
use std::fmt::Write as _;

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const S: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
const HOSTILE: &str = "[x](http://a.example) ![y](http://b.example/p.png) <img src=x> www.c.example `z` $1$ [[Other]]";
/// The same words with nothing left that a note would act on.
const CALM: &str =
    r"\[x\](http\://a.example) !\[y\](http\://b.example/p.png) \<img src=x\> www\.c.example \`z\` \$1\$ \[\[Other\]\]";

fn picture(format: image::ImageFormat) -> Vec<u8> {
    let mut out = std::io::Cursor::new(vec![]);
    let image = image::RgbaImage::from_pixel(8, 4, image::Rgba([10, 20, 30, 255]));
    image.write_to(&mut out, format).unwrap();
    out.into_inner()
}
fn escaped(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;")
}
/// Reads one file and gives its note with what was said about it.
fn read(name: &str, bytes: &[u8]) -> (Option<Draft>, String) {
    let mut b = Batch::default();
    b.add(name, bytes, 7).unwrap();
    assert!(b.notes.len() < 2);
    (b.notes.pop(), b.skipped.join("\n"))
}
fn text(name: &str, bytes: &[u8]) -> String {
    let (note, said) = read(name, bytes);
    note.expect(&said).text
}
/// Each marker stands where the note says, inside a picture.
fn placed(d: &Draft) {
    assert_eq!(d.pictures.len(), d.picture_offsets.len());
    for (i, at) in d.picture_offsets.iter().enumerate() {
        assert!(d.text[..*at].ends_with("]("));
        assert!(d.text[*at..].starts_with(&format!("import-picture-{i})")));
    }
}

fn rel(id: &str, kind: &str, target: &str) -> String {
    let mode = if target.contains("://") {
        " TargetMode=\"External\""
    } else {
        ""
    };
    format!(
        "<Relationship Id=\"{id}\" Type=\"{R}/{kind}\" Target=\"{}\"{mode}/>",
        escaped(target)
    )
}
fn rels(all: &str) -> String {
    format!(
        "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{all}</Relationships>"
    )
}
fn docx(body: &str, links: &str, more: &[(&str, &[u8])]) -> Vec<u8> {
    let main = rels(&rel("m", "officeDocument", "word/document.xml"));
    let own = rels(&(rel("s", "styles", "styles.xml") + &rel("n", "numbering", "numbering.xml") + links));
    let doc = format!("<w:document xmlns:w=\"{W}\" xmlns:r=\"{R}\" xmlns:a=\"{A}\" xmlns:wp=\"urn:wp\" xmlns:mc=\"urn:mc\"><w:body>{body}</w:body></w:document>");
    let styles = format!("<w:styles xmlns:w=\"{W}\"><w:style w:type=\"paragraph\" w:styleId=\"Kop1\"><w:name w:val=\"heading 1\"/></w:style><w:style w:type=\"paragraph\" w:styleId=\"Eigen\"><w:name w:val=\"Mine\"/><w:basedOn w:val=\"Kop1\"/></w:style></w:styles>");
    let level = |n: u8, kind: &str| {
        format!("<w:abstractNum w:abstractNumId=\"{n}\"><w:lvl w:ilvl=\"0\"><w:numFmt w:val=\"{kind}\"/></w:lvl><w:lvl w:ilvl=\"1\"><w:numFmt w:val=\"{kind}\"/></w:lvl></w:abstractNum>")
    };
    let numbers = format!(
        "<w:numbering xmlns:w=\"{W}\">{}{}<w:num w:numId=\"1\"><w:abstractNumId w:val=\"1\"/></w:num><w:num w:numId=\"2\"><w:abstractNumId w:val=\"2\"/></w:num></w:numbering>",
        level(1, "bullet"),
        level(2, "decimal")
    );
    let mut files: Vec<(&str, &[u8])> = vec![
        ("_rels/.rels", main.as_bytes()),
        ("word/document.xml", doc.as_bytes()),
        ("word/_rels/document.xml.rels", own.as_bytes()),
        ("word/styles.xml", styles.as_bytes()),
        ("word/numbering.xml", numbers.as_bytes()),
    ];
    files.extend(more);
    archive(&files)
}
fn para(style: &str, words: &str) -> String {
    format!(
        "<w:p><w:pPr>{style}</w:pPr><w:r><w:t>{}</w:t></w:r></w:p>",
        escaped(words)
    )
}
fn item(list: u8, level: u8, words: &str) -> String {
    let numbered = format!("<w:numPr><w:ilvl w:val=\"{level}\"/><w:numId w:val=\"{list}\"/></w:numPr>");
    para(&numbered, words)
}

#[test]
fn a_word_file_keeps_headings_lists_links_tables_and_pictures_in_their_place() {
    let png = picture(image::ImageFormat::Png);
    let gif = picture(image::ImageFormat::Gif);
    let drawing = |id: &str, says: &str| {
        format!("<w:r><w:drawing><wp:inline><wp:docPr id=\"1\" descr=\"{says}\"/><a:graphic><a:graphicData><a:blip r:embed=\"{id}\"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>")
    };
    let cell = |words: &str| format!("<w:tc>{}</w:tc>", para("", words));
    let body = [
        para("<w:pStyle w:val=\"Eigen\"/>", "Plan"),
        "<w:p><w:r><w:t xml:space=\"preserve\">One </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>strong</w:t></w:r><w:r><w:t xml:space=\"preserve\"> and </w:t></w:r><w:hyperlink r:id=\"l1\"><w:r><w:t>site</w:t></w:r></w:hyperlink><w:hyperlink r:id=\"l2\"><w:r><w:t xml:space=\"preserve\"> bad</w:t></w:r></w:hyperlink></w:p>".into(),
        item(1, 0, "First"),
        item(1, 1, "Deeper"),
        item(2, 0, "Count"),
        item(2, 0, "More"),
        format!("<w:p><w:r><w:t>Before</w:t></w:r>{}<w:r><w:t>after</w:t></w:r></w:p>", drawing("p1", "A [cat]")),
        format!("<w:tbl><w:tr>{}{}</w:tr><w:tr>{}<w:tc><w:p>{}</w:p></w:tc></w:tr></w:tbl>", cell("Name"), cell("Shot"), cell("a|b"), drawing("p2", "")),
        "<w:p><w:del><w:r><w:delText>gone</w:delText></w:r></w:del><w:ins><w:r><w:t>new</w:t></w:r></w:ins><w:r><w:rPr><w:vanish/></w:rPr><w:t>SECRET</w:t></w:r></w:p>".into(),
    ]
    .concat();
    let links = [
        rel("p1", "image", "media/a.png"),
        rel("p2", "image", "media/b.gif"),
        rel("l1", "hyperlink", "https://site.example/a"),
        rel("l2", "hyperlink", "file://server/share"),
    ]
    .concat();
    let file = docx(&body, &links, &[("word/media/a.png", &png), ("word/media/b.gif", &gif)]);
    let (note, said) = read("Trip plan.docx", &file);
    let note = note.expect(&said);
    assert_eq!((note.title.as_str(), note.modified), ("Trip plan", 7));
    assert_eq!(
        note.text,
        "# Plan\n\nOne **strong** and [site](<https://site.example/a>) bad\n\n- First\n    - Deeper\n1. Count\n2. More\n\nBefore![A \\[cat\\]](import-picture-0)after\n\n| Name | Shot |\n| --- | --- |\n| a\\|b | ![Picture](import-picture-1) |\n\nnew"
    );
    placed(&note);
    // A GIF becomes a PNG copy, because notes can't show it.
    assert!(note.pictures.iter().all(|p| p.starts_with("data:image/png;base64,")));
    assert_eq!(note.links, 1);
    assert_eq!(
        said,
        "Trip plan.docx: Left out words that a suggestion removes and hidden text."
    );
}
#[test]
fn a_footnote_that_is_too_long_ends_with_a_sign_and_is_named() {
    let note = |id: &str, letters: usize| {
        let words = "é".repeat(letters);
        format!("<w:footnote w:id=\"{id}\"><w:p><w:r><w:t>{words}</w:t></w:r></w:p></w:footnote>")
    };
    let feet = |all: &str| format!("<w:footnotes xmlns:w=\"{W}\">{all}</w:footnotes>");
    let one =
        |id: &str| format!("<w:p><w:r><w:t>Text</w:t></w:r><w:r><w:footnoteReference w:id=\"{id}\"/></w:r></w:p>");
    let link = rel("f", "footnotes", "footnotes.xml");
    let all = feet(&(note("1", 4_096) + &note("2", 4_097)));
    let long = |id: &str| docx(&one(id), &link, &[("word/footnotes.xml", all.as_bytes())]);
    // A note that fits is whole, and a long one that nothing points to is not missed.
    let (whole, said) = read("a.docx", &long("1"));
    assert!(whole.unwrap().text.ends_with(&"é".repeat(4_096)) && said.is_empty());
    let (cut, said) = read("a.docx", &long("2"));
    assert!(cut.unwrap().text.ends_with(&("é".repeat(4_096) + "…")));
    assert_eq!(said, "a.docx: Left out the end of notes with more than 4,096 letters.");
}
#[test]
fn a_moving_picture_that_stands_still_in_a_note_is_named() {
    let mut moving = vec![];
    let mut writer = image::codecs::gif::GifEncoder::new(&mut moving);
    for shade in [10, 200] {
        let image = image::RgbaImage::from_pixel(8, 4, image::Rgba([shade, 20, 30, 255]));
        writer.encode_frame(image::Frame::new(image)).unwrap();
    }
    drop(writer);
    let body = "<w:p><w:r><w:drawing><a:blip r:embed=\"p\"/></w:drawing></w:r></w:p>";
    let link = rel("p", "image", "media/wave.gif");
    for (data, told) in [
        (&moving, "a.docx: Left out the movement of wave.gif."),
        (&picture(image::ImageFormat::Gif), ""),
    ] {
        let (note, said) = read("a.docx", &docx(body, &link, &[("word/media/wave.gif", data)]));
        assert!(note.unwrap().pictures[0].starts_with("data:image/png;base64,"));
        assert_eq!(said, told);
    }
}
#[test]
fn words_of_a_file_never_become_a_link_a_picture_or_html() {
    let word = docx(&para("", HOSTILE), "", &[]);
    assert_eq!(text("a.docx", &word), CALM);
    assert_eq!(text("a.txt", HOSTILE.as_bytes()), CALM);
    assert_eq!(text("a.html", format!("<p>{}</p>", escaped(HOSTILE)).as_bytes()), CALM);
    let csv = format!("Name,Note\n1,\"{HOSTILE}\"\n");
    assert!(text("a.csv", csv.as_bytes()).contains(&format!("| 1 | {CALM} |")));
    for (line, safe) in [
        ("# No heading", "\\# No heading"),
        ("- no list", "\\- no list"),
        ("1. no list", "1\\. no list"),
        ("---", "\\---"),
        ("===", "\\=\\=\\="),
        ("==light==", "\\=\\=light\\=\\="),
        ("[^1]: note", "\\[\\^1\\]: note"),
        ("&lt;b&gt;", "\\&lt;b\\&gt;"),
        ("C:\\new", "C:\\\\new"),
        ("-3.5", "-3.5"),
        ("3.5 and 2) x", "3.5 and 2) x"),
        ("AT&T a = b, 3.5", "AT\\&T a = b, 3.5"),
    ] {
        assert_eq!(text("a.txt", line.as_bytes()), safe);
    }
}
/// What the notes themselves make of a text: its words, and the names of everything that is more than words.
fn seen(text: &str) -> (String, Vec<String>) {
    use ff_core::{MdBlockKind as Block, MdInlineKind as Kind};
    let doc = crate::markdown::Document::open(text.as_bytes(), Default::default()).unwrap();
    let (mut words, mut more) = (String::new(), vec![]);
    for b in &doc.tree().blocks {
        if !matches!(b.kind, Block::Paragraph) {
            more.push(format!("{:?}", b.kind));
        }
        for i in &b.inlines {
            match i.kind {
                Kind::Text => words.push_str(&i.text),
                Kind::HardBreak | Kind::SoftBreak => words.push('\n'),
                _ => more.push(format!("{:?}", i.kind)),
            }
        }
    }
    (words, more)
}
#[test]
fn whatever_signs_a_file_mixes_the_note_shows_them_and_nothing_else() {
    const PIECES: [&str; 45] = [
        "a",
        "1",
        " ",
        ".",
        ")",
        "#",
        "##",
        "-",
        "+",
        "*",
        "**",
        "_",
        "`",
        "```",
        "~~",
        "~",
        "$",
        "$$",
        "^",
        "=",
        "==",
        "[",
        "]",
        "(",
        "[[",
        "]]",
        "!",
        "![",
        "](",
        "<b>",
        "</b>",
        "<!--",
        "&amp;",
        "&",
        "http://a.example",
        "www.a.example",
        ":",
        "|",
        "{#x}",
        "\\",
        "@me",
        "7",
        "[^1]",
        "[x] ",
        ">",
    ];
    let mut bad = 0;
    let mut seed = 7u32;
    for _ in 0..20_000 {
        let mut line = String::new();
        for _ in 0..8 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            line += PIECES[(seed >> 16) as usize % PIECES.len()];
        }
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() {
            continue;
        }
        let safe = crate::text::quiet(&line);
        if seen(&safe) != (line.clone(), vec![]) {
            println!("TMP {line:?} {safe:?} {:?}", seen(&safe));
            bad += 1;
            continue;
        }
        let cell = crate::text::grid(&[vec!["H".into()], vec![safe.clone()]]);
        let (words, more) = seen(&cell);
        if (words.clone(), more.len()) != (format!("H{line}"), 5) {
            println!("TMC {cell:?} {words:?} {more:?}");
            bad += 1;
        }
    }
    assert_eq!(bad, 0);
}
#[test]
fn plain_text_keeps_its_lines_and_spaces() {
    let note = text("list.txt", b"\xEF\xBB\xBFMilk\r\n  two  litres\r\n\r\n\tEnd\r\n");
    assert_eq!(
        note,
        "Milk  \n\u{A0}\u{A0}two \u{A0}litres  \n\n\u{A0}\u{A0}\u{A0}\u{A0}End"
    );
    // An older encoding is read, and data that is no text is refused.
    assert_eq!(text("old.txt", b"Caf\xE9"), "Café");
    let (note, said) = read("data.txt", b"PK\0\0\x01");
    assert!(note.is_none());
    assert_eq!(said, "data.txt: This file has no readable text.");
}

fn xlsx() -> Vec<u8> {
    let main = rels(&rel("m", "officeDocument", "xl/workbook.xml"));
    let book = format!("<workbook xmlns=\"{S}\" xmlns:r=\"{R}\"><sheets><sheet name=\"Costs *\" sheetId=\"1\" r:id=\"a\"/><sheet name=\"Private\" sheetId=\"2\" state=\"hidden\" r:id=\"b\"/><sheet name=\"Second\" sheetId=\"3\" r:id=\"c\"/></sheets></workbook>");
    let own = rels(
        &[
            rel("a", "worksheet", "worksheets/sheet1.xml"),
            rel("b", "worksheet", "worksheets/sheet2.xml"),
            rel("c", "worksheet", "worksheets/sheet3.xml"),
            rel("s", "styles", "styles.xml"),
        ]
        .concat(),
    );
    let styles = format!("<styleSheet xmlns=\"{S}\"><fonts count=\"1\"><font/></fonts><fills count=\"1\"><fill/></fills><borders count=\"1\"><border/></borders><cellStyleXfs count=\"1\"><xf/></cellStyleXfs><cellXfs count=\"2\"><xf numFmtId=\"0\"/><xf numFmtId=\"9\" applyNumberFormat=\"1\"/></cellXfs></styleSheet>");
    let word = |at: &str, words: &str| format!("<c r=\"{at}\" t=\"inlineStr\"><is><t>{}</t></is></c>", escaped(words));
    let first = format!(
        "<worksheet xmlns=\"{S}\"><cols><col min=\"2\" max=\"2\" hidden=\"1\"/></cols><sheetData><row r=\"2\">{}{}{}</row><row r=\"3\">{}<c r=\"C3\" s=\"1\"><f>1/4</f><v>0.25</v></c></row><row r=\"4\" hidden=\"1\">{}</row></sheetData></worksheet>",
        word("A2", "What"),
        word("B2", "SECRET column"),
        word("C2", "Share"),
        word("A3", "[x](http://a.example)"),
        word("A4", "SECRET row"),
    );
    let one = |words: &str| {
        format!(
            "<worksheet xmlns=\"{S}\"><sheetData><row r=\"1\">{}</row></sheetData></worksheet>",
            word("A1", words)
        )
    };
    let types = "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"xml\" ContentType=\"application/xml\"/></Types>";
    archive(&[
        ("[Content_Types].xml", types.as_bytes()),
        ("_rels/.rels", main.as_bytes()),
        ("xl/workbook.xml", book.as_bytes()),
        ("xl/_rels/workbook.xml.rels", own.as_bytes()),
        ("xl/styles.xml", styles.as_bytes()),
        ("xl/worksheets/sheet1.xml", first.as_bytes()),
        ("xl/worksheets/sheet2.xml", one("SECRET sheet").as_bytes()),
        ("xl/worksheets/sheet3.xml", one("Only").as_bytes()),
    ])
}
#[test]
fn a_workbook_gives_its_visible_sheets_with_the_values_as_shown() {
    let (note, said) = read("Costs.xlsx", &xlsx());
    let note = note.expect(&said);
    assert_eq!(
        note.text,
        "## Costs \\*\n\n| What | Share |\n| --- | --- |\n| \\[x\\](http\\://a.example) | 25% |\n\n## Second\n\n| Only |\n| --- |"
    );
    for part in ["hidden columns", "hidden rows", "the hidden sheet “Private”"] {
        assert!(said.contains(part), "{said}");
    }
}
#[test]
fn formulas_without_any_result_are_named() {
    let main = rels(&rel("m", "officeDocument", "xl/workbook.xml"));
    let book = format!("<workbook xmlns=\"{S}\" xmlns:r=\"{R}\"><sheets><sheet name=\"A\" sheetId=\"1\" r:id=\"a\"/></sheets></workbook>");
    let own = rels(&rel("a", "worksheet", "worksheets/sheet1.xml"));
    let sheet = |formula: &str| {
        format!("<worksheet xmlns=\"{S}\"><sheetData><row r=\"1\"><c r=\"A1\"><v>-2.5</v></c><c r=\"B1\">{formula}</c></row></sheetData></worksheet>")
    };
    for (formula, shown, said) in [
        ("<f>A1*2</f><v>-5</v>", "-5", ""),
        ("<f>A1*2</f>", "-5", ""),
        (
            "<f>NOSUCHTHING(A1)</f>",
            "",
            "a.xlsx: Left out results of formulas, which the file does not hold.",
        ),
    ] {
        let file = archive(&[
            ("_rels/.rels", main.as_bytes()),
            ("xl/workbook.xml", book.as_bytes()),
            ("xl/_rels/workbook.xml.rels", own.as_bytes()),
            ("xl/worksheets/sheet1.xml", sheet(formula).as_bytes()),
        ]);
        let (note, why) = read("a.xlsx", &file);
        let first = note.expect(&why).text;
        assert!(first.starts_with("## A\n\n| -2.5 |"), "{first}");
        assert_eq!((first.contains("| -5 |"), why.as_str()), (!shown.is_empty(), said));
    }
}
#[test]
fn an_open_document_sheet_is_read_too() {
    let content = "<office:document-content xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\"><office:body><office:spreadsheet><table:table table:name=\"Bikes\"><table:table-row><table:table-cell office:value-type=\"string\"><text:p>Name</text:p></table:table-cell><table:table-cell office:value-type=\"string\"><text:p>Size</text:p></table:table-cell></table:table-row><table:table-row table:visibility=\"collapse\"><table:table-cell office:value-type=\"string\"><text:p>SECRET</text:p></table:table-cell></table:table-row><table:table-row><table:table-cell office:value-type=\"string\"><text:p>Red</text:p></table:table-cell><table:table-cell office:value-type=\"float\" office:value=\"54\"><text:p>54 cm</text:p></table:table-cell></table:table-row></table:table></office:spreadsheet></office:body></office:document-content>";
    let file = archive(&[
        ("mimetype", b"application/vnd.oasis.opendocument.spreadsheet"),
        ("content.xml", content.as_bytes()),
    ]);
    let (note, said) = read("b.ods", &file);
    assert_eq!(
        note.expect(&said).text,
        "## Bikes\n\n| Name | Size |\n| --- | --- |\n| Red | 54 cm |"
    );
    assert_eq!(said, "b.ods: Left out hidden rows.");
}
#[test]
fn a_long_table_stops_at_1000_rows_and_50_columns_and_says_so() {
    let mut csv = String::new();
    for r in 0..1_200 {
        for c in 0..60 {
            write!(csv, "{}r{r}c{c}", if c > 0 { "," } else { "" }).unwrap();
        }
        csv.push('\n');
    }
    let (note, said) = read("long.csv", csv.as_bytes());
    let text = note.expect(&said).text;
    assert_eq!(text.lines().count(), 1_001);
    assert!(text.lines().next().unwrap().ends_with("| r0c49 |"));
    assert!(text.ends_with("| r999c49 |"));
    assert_eq!(
        said,
        "long.csv: Left out table rows after row 1,000 and table columns after column 50."
    );
    assert_eq!(text_of_tsv(), "| A | B |\n| --- | --- |\n| 1 | x y |");
}
fn text_of_tsv() -> String {
    text("t.tsv", b"A\tB\n1\tx y\n")
}

fn pptx(slides: &[(String, String)], hidden: usize, media: &[u8]) -> Vec<u8> {
    let main = rels(&rel("m", "officeDocument", "ppt/presentation.xml"));
    let mut files = vec![
        ("_rels/.rels".to_owned(), main.into_bytes()),
        ("ppt/media/a.png".into(), media.to_vec()),
    ];
    let (mut ids, mut own) = (String::new(), String::new());
    for (i, (shapes, links)) in slides.iter().enumerate() {
        write!(ids, "<p:sldId id=\"{}\" r:id=\"s{i}\"/>", 256 + i).unwrap();
        own += &rel(&format!("s{i}"), "slide", &format!("slides/slide{i}.xml"));
        let show = if i == hidden { " show=\"0\"" } else { "" };
        files.push((
            format!("ppt/slides/slide{i}.xml"),
            format!("<p:sld xmlns:p=\"{P}\" xmlns:a=\"{A}\" xmlns:r=\"{R}\"{show}><p:cSld><p:spTree>{shapes}</p:spTree></p:cSld></p:sld>").into_bytes(),
        ));
        files.push((format!("ppt/slides/_rels/slide{i}.xml.rels"), rels(links).into_bytes()));
    }
    let list =
        format!("<p:presentation xmlns:p=\"{P}\" xmlns:r=\"{R}\"><p:sldIdLst>{ids}</p:sldIdLst></p:presentation>");
    files.push(("ppt/presentation.xml".into(), list.into_bytes()));
    files.push(("ppt/_rels/presentation.xml.rels".into(), rels(&own).into_bytes()));
    let files: Vec<(&str, &[u8])> = files.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
    archive(&files)
}
fn shape(place: &str, paragraphs: &str) -> String {
    format!("<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"x\"/><p:cNvSpPr/><p:nvPr>{place}</p:nvPr></p:nvSpPr><p:spPr/><p:txBody>{paragraphs}</p:txBody></p:sp>")
}
#[test]
fn slides_become_headings_with_bullets_and_their_pictures() {
    let title = shape("<p:ph type=\"title\"/>", "<a:p><a:r><a:t>Start</a:t></a:r></a:p>");
    let body = shape(
        "<p:ph idx=\"1\"/>",
        "<a:p><a:r><a:t>One</a:t></a:r></a:p><a:p><a:pPr lvl=\"1\"/><a:r><a:rPr><a:hlinkClick r:id=\"l\"/></a:rPr><a:t>Two</a:t></a:r></a:p>",
    );
    let shot = "<p:pic><p:nvPicPr><p:cNvPr id=\"3\" name=\"p\" descr=\"Bridge\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed=\"p\"/></p:blipFill></p:pic>";
    let links = rel("p", "image", "../media/a.png") + &rel("l", "hyperlink", "https://two.example");
    let secret = shape("", "<a:p><a:r><a:t>SECRET</a:t></a:r></a:p>");
    let loose = shape("", "<a:p><a:r><a:t># Loose</a:t></a:r></a:p>");
    let slides = [
        (title + &body + shot, links),
        (secret, String::new()),
        (loose, String::new()),
    ];
    let (note, said) = read("Talk.pptx", &pptx(&slides, 1, &picture(image::ImageFormat::Png)));
    let note = note.expect(&said);
    assert_eq!(
        note.text,
        "## Start\n\n- One\n    - [Two](<https://two.example>)\n\n![Bridge](import-picture-0)\n\n## Slide 3\n\n\\# Loose"
    );
    placed(&note);
    assert_eq!(said, "Talk.pptx: Left out hidden slides.");
}

#[test]
fn a_web_page_keeps_its_structure_and_loses_everything_that_acts() {
    let page = r#"<html><head><title>T</title><style>.gone{display:none} @import url(http://x.example/a.css);</style><script>alert(1)</script></head><body onload="x()">
      <h1>Bread <em>rolls</em></h1>
      <p>Mix   <b>well</b>, see <a href="https://a.example/x">this</a>, <a href="javascript:alert(1)">not this</a> and <a href="mailto:me@a.example">mail</a>. <a href="https://a.example/a b">Room</a></p>
      <ul><li>Flour<ul><li>White</li></ul></li><li><p>Water</p><p>warm</p></li></ul>
      <ol><li>Knead</li><li>Wait</li></ol>
      <blockquote>Slow is <i>good</i></blockquote>
      <pre><code>a | b
  ```c</code></pre>
      <p>Use <code>x | y</code></p>
      <table><tr><th>A</th><th>B</th></tr><tr><td colspan="2"><code>p|q</code></td></tr></table>
      <p class="gone">SECRET 1</p><p style="display: none">SECRET 2</p><p hidden>SECRET 3</p><template>SECRET 4</template>
      <img src="http://track.example/p.gif" alt="Loaf"><img src="file:///etc/passwd"><iframe src="http://x.example"></iframe>
      <img alt="Dot" src="data:image/png;base64,PNG"></body></html>"#;
    let png = crate::text::base64(&picture(image::ImageFormat::Png));
    let (note, said) = read("Bread.html", page.replace("PNG\"", &format!("{png}\"")).as_bytes());
    let note = note.expect(&said);
    assert_eq!(
        note.text,
        "# Bread *rolls*\n\nMix **well**, see [this](<https://a.example/x>), not this and [mail](<mailto:me@a.example>). [Room](<https://a.example/a%20b>)\n\n- Flour\n    - White\n- Water  \n    warm\n1. Knead\n2. Wait\n\n> Slow is *good*\n\n````\na | b\n  ```c\n````\n\nUse `x | y`\n\n| A | B |\n| --- | --- |\n| `p\\|q` |  |\n\n(Picture: Loaf) ![Dot](import-picture-0)"
    );
    placed(&note);
    assert_eq!(
        said,
        "Bread.html: Left out hidden parts, pictures that are not in the file and embedded media."
    );
}
#[test]
fn deep_and_endless_web_pages_come_to_an_end() {
    for tag in ["div", "blockquote", "ul><li", "table><tr><td", "b"] {
        let page = format!("<{tag}>").repeat(50_000) + "End";
        let (note, said) = read("deep.html", page.as_bytes());
        assert!(
            note.is_some_and(|n| n.text.contains("End")) || !said.is_empty(),
            "{tag}"
        );
    }
    // Cells that claim to cover a lot can't fill the memory.
    let wide = format!(
        "<table>{}</table>",
        "<tr><td colspan=1000000 rowspan=1000000>x<td>y".repeat(2_000)
    );
    assert!(text("wide.html", wide.as_bytes()).len() < 300_000);
}

fn pdf(content: &str) -> Vec<u8> {
    let objects = [
        "<</Type/Catalog/Pages 2 0 R>>".to_owned(),
        "<</Type/Pages/Count 1/Kids[3 0 R]>>".into(),
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Resources<</Font<</F 5 0 R>>>>/Contents 4 0 R>>".into(),
        format!("<</Length {}>>stream\n{content}\nendstream", content.len()),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>".into(),
    ];
    let (mut out, mut at) = ("%PDF-1.4\n".to_owned(), vec![]);
    for (i, o) in objects.iter().enumerate() {
        at.push(out.len());
        write!(out, "{} 0 obj\n{o}\nendobj\n", i + 1).unwrap();
    }
    let from = out.len();
    out += "xref\n0 6\n0000000000 65535 f \n";
    at.iter().for_each(|a| writeln!(out, "{a:010} 00000 n ").unwrap());
    write!(out, "trailer<</Size 6/Root 1 0 R>>\nstartxref\n{from}\n%%EOF").unwrap();
    out.into_bytes()
}
#[test]
fn a_pdf_gives_its_words_and_a_scan_or_a_locked_one_says_what_to_do() {
    let words = "BT /F 12 Tf 72 700 Td (See [x]\\(http://a.example\\) today) Tj ET";
    let note = text("a.pdf", &pdf(words));
    assert_eq!(note, "See \\[x\\](http\\://a.example) today");
    let (note, said) = read("scan.pdf", &pdf("0 0 100 100 re f"));
    assert!(note.is_none());
    assert_eq!(said, "scan.pdf: This PDF is a scan. Use Recognise text first.");
    let mut doc = ff_pdf::Doc::open(&pdf(words), None).unwrap();
    let locked = ff_pdf::protect::protect(&mut doc, "open-me", "boss", Default::default()).unwrap();
    let (note, said) = read("locked.pdf", &locked);
    assert!(note.is_none());
    assert_eq!(said, "locked.pdf: This PDF has a password. Use Remove password first.");
}

#[test]
fn broken_and_hostile_files_are_named_with_a_reason() {
    let whole = docx(&para("", "x"), "", &[]);
    let deep = docx(&("<w:p><w:r>".repeat(5_000) + &"</w:r></w:p>".repeat(5_000)), "", &[]);
    let locked = [&[0xD0, 0xCF, 0x11, 0xE0][..], &[0; 600]].concat();
    let entity = archive(&[("word/document.xml", b"<!DOCTYPE a [<!ENTITY b \"c\">]><a>&b;</a>")]);
    let mut b = Batch::default();
    for (name, data) in [
        ("cut.docx", &whole[..whole.len() / 2]),
        ("none.docx", b"Not a zip"),
        ("deep.docx", &deep),
        ("entity.docx", &entity),
        ("empty.xlsx", &archive(&[("a", b"")])),
        ("empty.pptx", &archive(&[("a", b"")])),
        ("empty.ods", &archive(&[("a", b"")])),
        ("none.pdf", b"%PDF-"),
        ("locked.docx", &locked),
        ("nothing.txt", b" \n"),
    ] {
        let before = b.skipped.len();
        b.add(name, data, 0).unwrap();
        assert_eq!(b.skipped.len(), before + 1, "{name}");
        assert!(b.skipped[before].starts_with(&format!("{name}: ")) && b.skipped[before].ends_with('.'));
    }
    assert!(b.notes.is_empty());
    assert_eq!(
        b.skipped[0],
        "cut.docx: This file is damaged or is not a real DOCX file."
    );
    assert!(b.skipped[8].contains("password"));
    assert_eq!(
        b.skipped[9],
        "nothing.txt: There is nothing in it that a note can hold."
    );
}
#[test]
fn a_small_file_that_unpacks_to_a_huge_one_is_refused() {
    let zeros = vec![b' '; 300 << 20];
    let file = archive(&[("word/document.xml", &zeros)]);
    drop(zeros);
    assert!(file.len() < 1 << 20);
    let (note, said) = read("bomb.docx", &file);
    assert!(note.is_none());
    assert_eq!(
        said,
        "bomb.docx: This file is too large when it is unpacked. Split it into smaller files first."
    );
}
#[test]
fn text_beyond_what_a_note_holds_is_refused_and_not_cut() {
    let long = "word ".repeat(600_000);
    for (name, data) in [
        ("a.txt", long.clone().into_bytes()),
        ("a.html", long.clone().into_bytes()),
        ("a.docx", docx(&para("", &long), "", &[])),
    ] {
        let (note, said) = read(name, &data);
        assert!(note.is_none());
        assert_eq!(
            said,
            format!("{name}: This file has more text than a note can hold. Split it into smaller files first.")
        );
    }
}
#[test]
fn a_zip_file_gives_one_note_for_each_file_and_pages_find_their_pictures_in_it() {
    let png = picture(image::ImageFormat::Png);
    let word = docx(&para("", "Word"), "", &[]);
    let file = archive(&[
        ("a/Letter.docx", &word),
        (
            "a/page.htm",
            b"<p>See <img src=\"img/x%20y.png\"><img src=\"../../../x.png\"></p>",
        ),
        ("a/img/x y.png", &png),
        ("Notes.txt", b"Plain"),
        ("Keep/Tea.json", br#"{"title":"Tea","textContent":"Green"}"#),
        ("Keep/Tea.html", b"<p>Green</p>"),
        ("Keep/archive_browser.html", b"<p>Browse</p>"),
        ("x.exe", b"MZ"),
    ]);
    let mut b = Batch::default();
    b.add("all.zip", &file, 0).unwrap();
    let titles: Vec<&str> = b.notes.iter().map(|n| n.title.as_str()).collect();
    assert_eq!(titles, ["Letter", "page", "Notes", "Tea"]);
    assert_eq!(b.notes[1].text, "See ![Picture](import-picture-0)");
    placed(&b.notes[1]);
    assert_eq!(
        b.skipped,
        ["x.exe", "page.htm: Left out pictures that are not in the file."]
    );
}
