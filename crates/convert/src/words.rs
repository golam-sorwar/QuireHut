//! Editing a copy. Patch only paragraphs whose structure we can reproduce, never
//! flatten a whole package into plain text to make a local change.
use crate::{
    builtin::pack::tree,
    ooxml::{package, rels, types, x, HEAD, REL},
};
use ff_core::{FfError, Result};
use roxmltree::Node;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    io::{Cursor, Read},
};

pub mod format;
#[cfg(test)]
mod letter_tests;
pub mod letters;
pub mod page;
pub mod picture;
mod privacy;
mod review;
pub mod table;
#[cfg(test)]
mod tests;

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const MAIN: &str = "word/document.xml";
const COMMENTS: &str = "word/comments.xml";
const RELS: &str = "word/_rels/document.xml.rels";
const TYPES: &str = "[Content_Types].xml";
type Parts = Vec<(String, Vec<u8>)>;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Block {
    pub text: String,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<format::Appearance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<table::Grid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<picture::Picture>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paper: Option<page::Paper>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct Review {
    pub revision: String,
    pub blocks: Vec<Block>,
    pub comments: bool,
    #[serde(skip_deserializing)]
    pub notes: Vec<review::Note>,
}
fn bad() -> FfError {
    FfError::invalid("This document cannot be edited safely here. Open the original preview instead.")
}
fn large() -> FfError {
    FfError::invalid("This document is too large for paragraph editing. Use the original preview instead.")
}
fn blank() -> Parts {
    vec![
        (
            TYPES.into(),
            types(&[("/word/document.xml".into(), "wordprocessingml.document.main")]).into_bytes(),
        ),
        (
            "_rels/.rels".into(),
            rels(&[("rId1", "officeDocument", MAIN)]).into_bytes(),
        ),
        (
            MAIN.into(),
            format!("{HEAD}<w:document xmlns:w=\"{W}\"><w:body><w:p/></w:body></w:document>").into_bytes(),
        ),
    ]
}
fn unpack(b: &[u8]) -> Result<Parts> {
    let mut z = zip::ZipArchive::new(Cursor::new(b)).map_err(|_| bad())?;
    if z.len() > 4096 || b.len() > 32 << 20 {
        return Err(large());
    }
    let mut names = HashSet::new();
    let mut parts = vec![];
    let mut budget = 64u64 << 20;
    for i in 0..z.len() {
        let f = z.by_index(i).map_err(|_| bad())?;
        let name = f.name().map_err(|_| bad())?.to_string();
        let lower = name.to_ascii_lowercase();
        if lower.contains("vbaproject")
            || lower.starts_with("_xmlsignatures/")
            || name.contains('\\')
            || name.starts_with('/')
            || name.split('/').any(|p| p == "..")
            || !names.insert(lower)
        {
            return Err(bad());
        }
        let mut bytes = Vec::new();
        if f.size() > budget {
            return Err(large());
        }
        f.take(budget + 1).read_to_end(&mut bytes)?;
        budget = budget.checked_sub(bytes.len() as u64).ok_or_else(large)?;
        parts.push((name, bytes));
    }
    let content = xml(&parts, TYPES)?;
    if !content.contains("wordprocessingml.document.main+xml") || content.contains("macroEnabled") {
        return Err(bad());
    }
    if has(&parts, "word/settings.xml")
        && tree(xml(&parts, "word/settings.xml")?)?
            .descendants()
            .any(|n| matches!(n.tag_name().name(), "documentProtection" | "writeProtection"))
    {
        return Err(bad());
    }
    Ok(parts)
}
fn xml<'a>(parts: &'a Parts, name: &str) -> Result<&'a str> {
    std::str::from_utf8(&parts.iter().find(|p| p.0 == name).ok_or_else(bad)?.1).map_err(|_| bad())
}
fn has(parts: &Parts, name: &str) -> bool {
    parts.iter().any(|p| p.0.eq_ignore_ascii_case(name))
}
fn set(parts: &mut Parts, name: &str, data: String) {
    if let Some(part) = parts.iter_mut().find(|p| p.0 == name) {
        part.1 = data.into_bytes()
    } else {
        parts.push((name.into(), data.into_bytes()))
    }
}

fn identify(src: Option<&[u8]>) -> String {
    src.map(|b| {
        use std::fmt::Write;
        let mut s = String::new();
        for byte in Sha256::digest(b) {
            let _ = write!(s, "{byte:02x}");
        }
        s
    })
    .unwrap_or_default()
}

fn scan(n: Node<'_, '_>, src: &str, hidden: &privacy::Hidden) -> Block {
    let mut b = Block {
        locked: !n.has_tag_name((W, "p")),
        ..Block::default()
    };
    let mut previous = None;
    for child in n.children().filter(Node::is_element) {
        if child.has_tag_name((W, "pPr")) {
            for p in child.children() {
                if p.has_tag_name((W, "pStyle")) {
                    b.heading = p
                        .attribute((W, "val"))
                        .and_then(|v| v.strip_prefix("Heading"))
                        .and_then(|v| v.parse().ok())
                        .filter(|v| (1..=9).contains(v));
                }
            }
        } else if child.has_tag_name((W, "r")) {
            let mut props = "";
            for t in child.children().filter(Node::is_element) {
                if t.has_tag_name((W, "rPr")) {
                    props = &src[t.range()]
                } else if !(t.has_tag_name((W, "t"))
                    || t.has_tag_name((W, "br")) && t.attributes().len() == 0
                    || t.has_tag_name((W, "tab")))
                {
                    b.locked = true
                }
            }
            if previous.replace(props).is_some_and(|last| last != props) {
                b.locked = true
            }
        } else {
            b.locked = true
        }
    }
    for t in n.descendants() {
        if hidden.contains(t) {
            b.locked = true;
            b.hidden = true;
            continue;
        }
        if t.has_tag_name((W, "t")) {
            b.text.push_str(t.text().unwrap_or_default());
        } else if t.has_tag_name((W, "br")) {
            b.text.push('\n');
        } else if t.has_tag_name((W, "tab")) || t.has_tag_name((W, "tc")) && !b.text.is_empty() {
            b.text.push('\t');
        } else if t.has_tag_name((W, "p")) && !b.text.is_empty() {
            b.text.push('\n');
        }
    }
    if n.lookup_namespace_uri(Some("w")) != Some(W) {
        b.locked = true
    }
    if !b.hidden {
        if let Some((table, editable)) = table::read(n, src) {
            b.text = table::plain(&table.rows);
            b.locked = !editable;
            b.table = Some(table);
        } else if !b.locked {
            b.format = format::read(n);
        }
        review::recognize(n, src, &mut b);
    }
    b
}

fn body<'a, 'b>(doc: &'a roxmltree::Document<'b>) -> Result<Node<'a, 'b>> {
    let root = doc.root_element();
    if root.lookup_namespace_uri(Some("w")) != Some(W) {
        return Err(bad());
    }
    root.children().find(|n| n.has_tag_name((W, "body"))).ok_or_else(bad)
}
fn paragraph(n: &Node<'_, '_>) -> bool {
    n.is_element() && !n.has_tag_name((W, "sectPr"))
}

pub fn read(source: Option<&[u8]>) -> Result<Review> {
    let parts = source.map(unpack).transpose()?.unwrap_or_else(blank);
    let src = xml(&parts, MAIN)?;
    if src.len() > 12 << 20 {
        return Err(large());
    }
    let doc = tree(src)?;
    let styles = privacy::Styles::read(&parts)?;
    let hidden = styles.hidden(doc.root_element());
    let blocks: Vec<_> = body(&doc)?
        .children()
        .filter(paragraph)
        .take(10001)
        .map(|p| scan(p, src, &hidden))
        .collect();
    if blocks.len() > 10000 || blocks.iter().map(|b| b.text.len()).sum::<usize>() > 2 << 20 {
        return Err(large());
    }
    Ok(Review {
        revision: identify(source),
        blocks,
        notes: review::notes(&parts, body(&doc)?, &styles)?,
        comments: !has(&parts, COMMENTS) && !src.contains("commentReference"),
    })
}
fn run(text: &str, style: &str, deleted: bool) -> String {
    let key = if deleted { "delText" } else { "t" };
    let txt = text
        .split('\n')
        .map(|line| {
            line.split('\t')
                .map(|s| format!("<w:{key} xml:space=\"preserve\">{}</w:{key}>", x(s)))
                .collect::<Vec<_>>()
                .join("<w:tab/>")
        })
        .collect::<Vec<_>>()
        .join("<w:br/>");
    format!("<w:r>{style}{txt}</w:r>")
}
fn render(
    b: &Block,
    original: Option<Node<'_, '_>>,
    src: &str,
    track: bool,
    id: u64,
    comments: &mut String,
) -> Result<String> {
    let mut out = String::from("<w:p>");
    if let Some(grid) = &b.table {
        if b.text != table::plain(&grid.rows)
            || b.heading.is_some()
            || b.before.is_some()
            || b.comment.is_some()
            || b.picture.is_some()
        {
            return Err(bad());
        }
        return grid.write();
    }
    if let Some(n) = original {
        let raw = &src[n.range()];
        let open = &raw[..raw.find('>').ok_or_else(bad)?];
        out = format!("{}>", open.trim_end_matches('/'));
    }
    let (paragraph, style) = format::properties(b, original, src)?;
    out.push_str(&paragraph);
    let style = style.as_str();
    let mut who = format!("w:author=\"{}\"", x(b.author.as_deref().unwrap_or("Reviewer")));
    if let Some(date) = &b.date {
        if date.len() > 32 || !date.bytes().all(|c| c.is_ascii_digit() || b"T-:.Z".contains(&c)) {
            return Err(bad());
        }
        who.push_str(&format!(" w:date=\"{date}\""));
    }
    if track && b.comment.is_some() {
        out.push_str(&format!("<w:commentRangeStart w:id=\"{id}\"/>"))
    }
    if let Some(before) = b.before.as_ref().filter(|_| track) {
        if !before.is_empty() {
            out.push_str(&format!(
                "<w:del w:id=\"{id}\" {who}>{}</w:del>",
                run(before, style, true)
            ))
        }
        if !b.text.is_empty() {
            out.push_str(&format!(
                "<w:ins w:id=\"{}\" {who}>{}</w:ins>",
                id + 1,
                run(&b.text, style, false)
            ))
        }
    } else {
        out.push_str(&run(&b.text, style, false))
    }
    if let Some(comment) = b.comment.as_ref().filter(|_| track) {
        out.push_str(&format!(
            "<w:commentRangeEnd w:id=\"{id}\"/><w:r><w:commentReference w:id=\"{id}\"/></w:r>"
        ));
        comments.push_str(&format!(
            "<w:comment w:id=\"{id}\" {who}><w:p>{}</w:p></w:comment>",
            run(comment, "", false)
        ));
    }
    out.push_str("</w:p>");
    Ok(out)
}
fn append(parts: &mut Parts, name: &str, tag: &str, content: &str) -> Result<()> {
    let src = xml(parts, name)?;
    let (a, b) = src.rsplit_once(&format!("</{tag}>")).ok_or_else(bad)?;
    let result = format!("{a}{content}</{tag}>{b}");
    tree(&result)?;
    set(parts, name, result);
    Ok(())
}
fn add_comments(parts: &mut Parts, notes: String) -> Result<()> {
    if has(parts, COMMENTS) || xml(parts, TYPES)?.contains("/word/comments.xml") {
        return Err(bad());
    }
    let data = format!("{HEAD}<w:comments xmlns:w=\"{W}\">{notes}</w:comments>");
    tree(&data)?;
    set(parts, COMMENTS, data);
    append(parts,TYPES,"Types","<Override PartName=\"/word/comments.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml\"/>")?;
    if !has(parts, RELS) {
        set(parts, RELS, rels(&[]))
    }
    if xml(parts, RELS)?.contains("rReviewNotes") || xml(parts, RELS)?.contains("/comments\"") {
        return Err(bad());
    }
    append(
        parts,
        RELS,
        "Relationships",
        &format!("<Relationship Id=\"rReviewNotes\" Type=\"{REL}/comments\" Target=\"comments.xml\"/>"),
    )
}

pub fn write(source: Option<&[u8]>, review: &Review, track: bool) -> Result<Vec<u8>> {
    if identify(source) != review.revision {
        return Err(FfError::invalid(
            "The original changed. Reopen it before making a copy.",
        ));
    }
    if review.blocks.len() > 10000
        || review
            .blocks
            .iter()
            .flat_map(|b| [Some(&b.text), b.before.as_ref(), b.comment.as_ref()])
            .flatten()
            .any(|t| t.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\t')))
    {
        return Err(bad());
    }
    let mut parts = source.map(unpack).transpose()?.unwrap_or_else(blank);
    let original_xml = xml(&parts, MAIN)?.to_owned();
    let src = original_xml.as_str();
    if src.len() > 12 << 20 {
        return Err(large());
    }
    let doc = tree(src)?;
    let body = body(&doc)?;
    let styles = privacy::Styles::read(&parts)?;
    let hidden = styles.hidden(doc.root_element());
    let mut id = doc
        .descendants()
        .filter_map(|n| {
            n.attribute((W, "id"))
                .or_else(|| n.attribute("id"))?
                .parse::<u64>()
                .ok()
        })
        .max()
        .unwrap_or(0);
    if id > 2_000_000_000 {
        return Err(bad());
    }
    let mut next = review.blocks.iter();
    let (mut output, mut comments) = (String::new(), String::new());
    let mut at = 0;
    for n in body.children().filter(paragraph) {
        let requested = next.next().ok_or_else(bad)?;
        let current = scan(n, src, &hidden);
        if current.locked && current.before.is_some() && (!track || &current != requested) {
            if (track && requested.before.is_some())
                || !requested.locked
                || requested.comment.is_some()
                || (requested.text != current.text && current.before.as_ref() != Some(&requested.text))
            {
                return Err(bad());
            }
            output.push_str(&src[at..n.range().start]);
            output.push_str(&review::resolve(n, src, requested.text == current.text)?);
            at = n.range().end;
            continue;
        }
        if &current == requested {
            continue;
        }
        if current.locked
            || requested.locked
            || requested.hidden
            || requested.picture.is_some()
            || current.table.is_some() != requested.table.is_some()
        {
            return Err(bad());
        }
        id += 2;
        output.push_str(&src[at..n.range().start]);
        output.push_str(&render(requested, Some(n), src, track, id, &mut comments)?);
        at = n.range().end;
    }
    let pos = body
        .children()
        .find(|n| n.has_tag_name((W, "sectPr")))
        .map(|n| n.range().start)
        .or_else(|| src[body.range()].rfind("</").map(|offset| body.range().start + offset))
        .ok_or_else(bad)?;
    output.push_str(src.get(at..pos).ok_or_else(bad)?);
    let mut picture_count = 0;
    for b in next {
        if b.locked || b.hidden {
            return Err(bad());
        }
        id += 2;
        if let Some(picture) = &b.picture {
            picture_count += 1;
            if picture_count > 8 || !b.text.is_empty() || b.table.is_some() || b.comment.is_some() || b.before.is_some()
            {
                return Err(bad());
            }
            output.push_str(&picture::add(&mut parts, picture, id)?);
        } else {
            output.push_str(&render(b, None, src, track, id, &mut comments)?);
        }
    }
    if review.blocks.iter().skip(1).any(|b| b.paper.is_some()) {
        return Err(bad());
    }
    if let Some(paper) = review.blocks.first().and_then(|b| b.paper.as_ref()) {
        if source.is_some() {
            return Err(bad());
        }
        output.push_str(&page::render(&mut parts, paper)?);
    }
    output.push_str(&src[pos..]);
    if let Some(original) = source.filter(|_| track && output == src) {
        return Ok(original.to_vec());
    }
    tree(&output)?;
    set(&mut parts, MAIN, output);
    if !comments.is_empty() {
        add_comments(&mut parts, comments)?
    }
    if !track {
        styles.for_pdf(&mut parts)?;
    }
    let copy = package(&parts)?;
    let reopened = read(Some(&copy))?;
    if reopened.blocks.len() != review.blocks.len()
        || reopened
            .blocks
            .iter()
            .zip(&review.blocks)
            .any(|(a, b)| a.text != b.text)
    {
        return Err(bad());
    }
    Ok(copy)
}

pub fn text(review: &Review, format: &str) -> Result<String> {
    let mut out = String::new();
    if format == "html" {
        out.push_str("<!doctype html><meta charset=\"utf-8\"><title>Document</title><article>")
    }
    for b in &review.blocks {
        if let Some(grid) = &b.table {
            if format == "html" {
                out.push_str("<table>");
                for (i, row) in grid.rows.iter().enumerate() {
                    let tag = if grid.header && i == 0 { "th" } else { "td" };
                    out.push_str("<tr>");
                    for cell in row {
                        out.push_str(&format!("<{tag}>{}</{tag}>", x(cell).replace('\n', "<br>")))
                    }
                    out.push_str("</tr>");
                }
                out.push_str("</table>");
                continue;
            }
            if format == "md" {
                for (i, row) in grid.rows.iter().enumerate() {
                    out.push_str("| ");
                    out.push_str(
                        &row.iter()
                            .map(|v| crate::text::md(&v.replace('\n', " ")))
                            .collect::<Vec<_>>()
                            .join(" | "),
                    );
                    out.push_str(" |\n");
                    if i == 0 {
                        out.push_str(&format!("|{}\n", " --- |".repeat(row.len())))
                    }
                }
                out.push('\n');
                continue;
            }
        }
        match format {
            "html" => {
                let tag = b.heading.map_or_else(|| "p".to_owned(), |h| format!("h{}", h.min(6)));
                out.push_str(&format!("<{tag}>{}</{tag}>\n", x(&b.text).replace('\n', "<br>")))
            }
            "md" => {
                if let Some(h) = b.heading {
                    out.push_str(&"#".repeat(h.min(6) as usize));
                    out.push(' ')
                }
                for line in b.text.split('\n') {
                    out.push_str(&crate::text::md(line));
                    out.push_str("  \n")
                }
                out.push('\n')
            }
            "txt" => {
                out.push_str(&b.text);
                out.push_str("\n\n")
            }
            _ => return Err(bad()),
        }
    }
    if format == "html" {
        out.push_str("</article>")
    }
    Ok(out)
}

/// Render exactly one page of the PDF that Save as PDF would produce.
/// No private files, page text or encoded Word data leave the worker.
pub fn preview(source: Option<&[u8]>, review: &Review, page: usize) -> Result<serde_json::Value> {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    let docx = write(source, review, false)?;
    let (pdf, warnings) = crate::office::built_in(&docx, "docx", &Default::default())?;
    if pdf.len() > 128 << 20 {
        return Err(large());
    }
    let view = ff_pdf::Pdfium::get()?.open(pdf, None)?;
    if view.pages == 0 {
        return Err(bad());
    }
    let selected = page.clamp(1, view.pages);
    let (w, h) = view.size(selected - 1)?;
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
        return Err(bad());
    }
    let image = view.render(selected - 1, 72.0 * 1216.0 / w.max(h))?;
    let mut file = Cursor::new(Vec::new());
    image.write_to(&mut file, image::ImageFormat::Png).map_err(|_| bad())?;
    if file.position() > 8 << 20 {
        return Err(large());
    }
    Ok(
        serde_json::json!({"page":selected,"count":view.pages,"image":STANDARD.encode(file.into_inner()),"warnings":warnings}),
    )
}
