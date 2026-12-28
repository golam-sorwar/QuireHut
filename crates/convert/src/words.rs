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
    collections::{HashMap, HashSet},
    io::{Cursor, Read},
};

pub mod contents;
pub mod format;
#[cfg(test)]
mod letter_tests;
pub mod letters;
pub mod lists;
pub mod page;
pub mod picture;
mod privacy;
mod review;
pub mod rich;
pub mod table;
#[cfg(test)]
mod tests;
pub mod visuals;

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const MAIN: &str = "word/document.xml";
const COMMENTS: &str = "word/comments.xml";
const RELS: &str = "word/_rels/document.xml.rels";
const TYPES: &str = "[Content_Types].xml";
type Parts = Vec<(String, Vec<u8>)>;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Block {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<rich::Piece>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list: Option<lists::List>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<page::Paper>,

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
    pub contents: Option<contents::Contents>,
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
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub setup: Option<page::Paper>,
    pub revision: String,
    pub blocks: Vec<Block>,
    pub comments: bool,
    #[serde(skip_deserializing)]
    pub notes: Vec<review::Note>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub styles: Option<visuals::Visuals>,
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

fn scan(n: Node<'_, '_>, src: &str, hidden: &privacy::Hidden, extras: &rich::Extras, source: Option<usize>) -> Block {
    let mut b = Block {
        source,
        locked: true,
        ..Default::default()
    };
    if let Some(p) = n.children().find(|c| c.has_tag_name((W, "pPr"))) {
        b.heading = p
            .children()
            .find(|p| p.has_tag_name((W, "pStyle")))
            .and_then(|p| p.attribute((W, "val")))
            .and_then(|v| v.strip_prefix("Heading"))
            .and_then(|v| v.parse().ok())
            .filter(|v| (1..=9).contains(v));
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
    if !b.hidden && n.lookup_namespace_uri(Some("w")) == Some(W) {
        if let Some((table, editable)) = table::read(n, src) {
            b.text = table::plain(&table.rows);
            b.locked = !editable;
            b.table = Some(table);
        } else if let Some(list) = contents::read(n) {
            // Its lines come from the headings, so they are not text of their own.
            b.text.clear();
            b.contents = Some(list);
            b.locked = false;
        } else {
            b.locked = !extras.paragraph(n, &mut b);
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
    n.is_element() && !n.has_tag_name((W, "sectPr")) && !contents::is_place(n)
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
    let extras = rich::Extras::read(&parts, &styles)?;
    extras.check_budget(body(&doc)?)?;
    let blocks: Vec<_> = body(&doc)?
        .children()
        .filter(paragraph)
        .take(10001)
        .enumerate()
        .map(|(i, p)| scan(p, src, &hidden, &extras, source.map(|_| i)))
        .collect();
    if blocks.len() > 10000
        || blocks.iter().map(|b| b.runs.len()).sum::<usize>() > 100000
        || blocks.iter().map(|b| b.text.len()).sum::<usize>() > 2 << 20
    {
        return Err(large());
    }
    let root_body = body(&doc)?;
    let visuals = source.map(|_| visuals::read(&parts, root_body, doc.root_element(), &hidden));
    Ok(Review {
        setup: page::read(&parts, root_body, &styles),
        revision: identify(source),
        blocks,
        notes: review::notes(&parts, root_body, &styles)?,
        comments: !has(&parts, COMMENTS) && !src.contains("commentReference"),
        styles: visuals,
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
fn render(b: &Block, original: Option<Node<'_, '_>>, src: &str, writer: &mut rich::Writer<'_, '_>) -> Result<String> {
    let (track, id) = (writer.track, writer.id);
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
        return table::write(grid, original, src);
    }
    if let Some(n) = original {
        let raw = &src[n.range()];
        let open = &raw[..raw.find('>').ok_or_else(bad)?];
        out = format!("{}>", open.trim_end_matches('/'));
    }
    let numbering = writer.extras.lists.change(original, b.list.as_ref())?;
    let (paragraph, mut style) = format::properties(b, original, src, numbering)?;
    if original.is_none() && b.runs.is_empty() {
        if let Some(origin) = b.origin {
            let donor = writer.origins.get(&origin).copied().ok_or_else(bad)?;
            style = format::properties(b, Some(donor), src, None)?.1;
        }
    }
    let pieces = writer.pieces(b, src, &style, original)?;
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
            out.push_str(&format!("<w:ins w:id=\"{}\" {who}>{}</w:ins>", id + 1, pieces))
        }
    } else {
        out.push_str(&pieces)
    }
    if let Some(comment) = b.comment.as_ref().filter(|_| track) {
        out.push_str(&format!(
            "<w:commentRangeEnd w:id=\"{id}\"/><w:r><w:commentReference w:id=\"{id}\"/></w:r>"
        ));
        writer.comments.push_str(&format!(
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
    let copy = compose(source, review, track, None)?;
    // A PDF works its page numbers out by itself. A Word file keeps the last ones, so they have to be right.
    if !track || review.blocks.iter().all(|b| b.contents.is_none()) || source == Some(copy.as_slice()) {
        return Ok(copy);
    }
    match crate::builtin::places(&copy) {
        Ok(pages) => compose(source, review, track, Some(&pages)),
        Err(_) => Ok(copy),
    }
}
/// `pages` tells where the headings of a contents list are. Without it Word is asked to work them out.
fn compose(
    source: Option<&[u8]>,
    review: &Review,
    track: bool,
    pages: Option<&HashMap<String, usize>>,
) -> Result<Vec<u8>> {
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
    let id = doc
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
    let mut writer = rich::Writer {
        extras: rich::Extras::read(&parts, &styles)?,
        track,
        id,
        comments: String::new(),
        origins: Default::default(),
    };
    writer.extras.check_budget(body)?;
    let original: Vec<_> = body
        .children()
        .filter(paragraph)
        .enumerate()
        .map(|(i, n)| {
            let original = scan(n, src, &hidden, &writer.extras, Some(i));
            if !original.locked && original.table.is_none() {
                for r in n.descendants().filter(|n| n.has_tag_name((W, "r"))) {
                    writer.origins.insert(r.range().start, r);
                }
            }
            (n, original)
        })
        .collect();
    let section = body.children().find(|n| n.has_tag_name((W, "sectPr")));
    let pos = section
        .map(|n| n.range().start)
        .or_else(|| src[body.range()].rfind("</").map(|offset| body.range().start + offset))
        .ok_or_else(bad)?;
    let (mut output, mut at, mut next, mut pictures) = (String::new(), 0, 0, 0);
    let mut lists = review.blocks.iter().filter(|b| b.contents.is_some());
    let list = lists.next();
    if lists.next().is_some() {
        return Err(FfError::invalid(
            "Keep one contents list in this document. Remove the other one first.",
        ));
    }
    let headings = list
        .and_then(|b| b.contents.as_ref())
        .map(|c| contents::wanted(c, &review.blocks))
        .unwrap_or_default();
    // A list that already says the right thing stays as it is, with the page numbers it has.
    let fresh = list.is_some_and(|b| {
        let old = b.source.and_then(|i| original.get(i));
        old.is_some_and(|(n, block)| block.contents == b.contents && contents::shown(*n) == headings)
    });
    let between = |start: usize, end: usize| -> Result<String> {
        if fresh {
            src.get(start..end).map(str::to_owned).ok_or_else(bad)
        } else {
            contents::between(src, start, end, body).ok_or_else(bad)
        }
    };
    let (mut slot, mut listed) = (None, 0);
    if review.blocks.is_empty()
        || review
            .blocks
            .iter()
            .skip(1)
            .any(|b| b.section.is_some() || b.paper.is_some())
        || review.blocks.iter().map(|b| b.text.len()).sum::<usize>() > 2 << 20
        || review.blocks.iter().map(|b| b.runs.len()).sum::<usize>() > 100000
    {
        return Err(large());
    }
    for b in &review.blocks {
        if output.len() > 12 << 20 {
            return Err(large());
        }
        writer.id += 2;
        let mut mark = String::new();
        if !fresh && list.and_then(|l| l.contents.as_ref()).is_some_and(|c| c.lists(b)) {
            mark = contents::place(listed);
            listed += 1;
        }
        if b.contents.is_some()
            && (!b.text.is_empty()
                || !b.runs.is_empty()
                || b.locked
                || b.heading.is_some()
                || b.table.is_some()
                || b.picture.is_some()
                || b.before.is_some()
                || b.comment.is_some())
        {
            return Err(bad());
        }
        let Some(i) = b.source else {
            if b.locked || b.hidden {
                return Err(bad());
            }
            let insert = original.get(next).map_or(pos, |(n, _)| n.range().start);
            output.push_str(&between(at, insert)?);
            output.push_str(&mark);
            at = insert;
            if let Some(pic) = &b.picture {
                pictures += 1;
                if pictures > 8 || !b.text.is_empty() || b.table.is_some() || b.comment.is_some() || b.before.is_some()
                {
                    return Err(bad());
                }
                output.push_str(&picture::add(&mut parts, pic, writer.id)?);
            } else if b.contents.is_some() {
                slot = Some(output.len());
            } else {
                output.push_str(&render(b, None, src, &mut writer)?);
            }
            continue;
        };
        let (n, current) = original.get(i).ok_or_else(bad)?;
        for (omitted, block) in original.get(next..i).ok_or_else(bad)? {
            if block.locked || block.table.is_some() {
                return Err(bad());
            }
            output.push_str(&between(at, omitted.range().start)?);
            at = omitted.range().end;
        }
        next = i + 1;
        output.push_str(&between(at, n.range().start)?);
        output.push_str(&mark);
        at = n.range().end;
        let mut requested = b.clone();
        requested.section = None;
        if current.locked && current.before.is_some() && (!track || *current != requested) {
            if (track && requested.before.is_some())
                || !requested.locked
                || requested.comment.is_some()
                || (requested.text != current.text && current.before.as_ref() != Some(&requested.text))
            {
                return Err(bad());
            }
            output.push_str(&review::resolve(*n, src, requested.text == current.text)?);
        } else if requested.contents.is_some() && !fresh {
            if current.locked || current.table.is_some() {
                return Err(bad());
            }
            slot = Some(output.len());
        } else if *current == requested {
            output.push_str(&src[n.range()]);
        } else {
            if current.locked
                || requested.locked
                || requested.hidden
                || requested.picture.is_some()
                || current.contents.is_some()
                || current.table.is_some() != requested.table.is_some()
            {
                return Err(bad());
            }
            output.push_str(&render(&requested, Some(*n), src, &mut writer)?);
        }
    }
    for (n, block) in &original[next..] {
        if block.locked || block.table.is_some() {
            return Err(bad());
        }
        output.push_str(&between(at, n.range().start)?);
        at = n.range().end;
    }
    output.push_str(&between(at, pos)?);
    let first = &review.blocks[0];
    let mut after = pos;
    let mut width = contents::room(section);
    if let Some(paper) = &first.paper {
        if source.is_some() || first.section.is_some() {
            return Err(bad());
        }
        width = page::room(paper)?;
        output.push_str(&page::render(&mut parts, paper)?);
    }
    if let Some(paper) = &first.section {
        let old = page::read(&parts, body, &styles).ok_or_else(bad)?;
        output.push_str(&page::update(&mut parts, paper, &old, section, src)?);
        after = section.map_or(pos, |s| s.range().end);
        if (paper.margin, paper.landscape, &paper.size) != (old.margin, old.landscape, &old.size) {
            width = page::room(paper)?;
        }
    }
    if let Some((at, list)) = slot.zip(list.and_then(|b| b.contents.as_ref())) {
        output.insert_str(at, &contents::write(list, &headings, width, pages)?);
    }
    output.push_str(&src[after..]);
    let comments = writer.comments;
    writer.extras.finish(&mut parts)?;
    if let Some(original) = source.filter(|_| track && output == src && first.section.is_none()) {
        return Ok(original.to_vec());
    }
    if output.len() > 12 << 20 {
        return Err(large());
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

/// The words of a paragraph with the marks that a web page or Markdown has for them.
fn marked(b: &Block, format: &str) -> String {
    let one = [rich::Piece {
        text: b.text.clone(),
        format: b.format.clone(),
        ..Default::default()
    }];
    let pieces = if b.runs.is_empty() { &one[..] } else { &b.runs[..] };
    let html = format == "html";
    let mut out = String::new();
    for p in pieces {
        let plain = if html {
            x(&p.text)
        } else if format == "md" {
            crate::text::md(&p.text)
        } else {
            p.text.clone()
        };
        let inside = plain.trim();
        if format == "txt" || inside.is_empty() {
            out.push_str(&plain);
            continue;
        }
        let look = p.format.clone().unwrap_or_default();
        let mut words = inside.to_owned();
        let mut wrap = |on: bool, tag: &str, sign: &str| {
            if on && (html || sign.is_empty()) {
                words = format!("<{tag}>{words}</{tag}>");
            } else if on {
                words = format!("{sign}{words}{sign}");
            }
        };
        // A heading is strong by itself.
        wrap(look.bold == Some(true) && b.heading.is_none(), "strong", "**");
        wrap(look.italic == Some(true), "em", "*");
        wrap(look.strike == Some(true), "s", "~~");
        wrap(html && look.underline == Some(true), "u", "");
        wrap(look.position.as_deref() == Some("superscript"), "sup", "");
        wrap(look.position.as_deref() == Some("subscript"), "sub", "");
        if let Some(link) = &p.link {
            words = if html {
                format!("<a href=\"{}\">{words}</a>", x(link))
            } else {
                format!("[{words}](<{}>)", link.replace(['<', '>', '\n'], ""))
            };
        }
        let lead = plain.len() - plain.trim_start().len();
        let tail = plain.trim_end().len();
        out.push_str(&plain[..lead]);
        out.push_str(&words);
        out.push_str(&plain[tail..]);
    }
    if html {
        out = out.replace('\n', "<br>");
    }
    out
}
/// Closes and opens lists until the wanted one is open.
fn shut(out: &mut String, open: &mut Vec<String>, want: Option<&(String, usize)>) {
    let depth = want.map_or(0, |w| w.1);
    let other = |open: &[String]| open.len() == depth && open.last() != want.map(|w| &w.0);
    let (had, mut closed) = (open.len(), false);
    while open.len() > depth || (depth > 0 && other(open)) {
        let kind = open.pop().unwrap_or_default();
        out.push_str(if kind == "bullet" {
            "</li></ul>\n"
        } else {
            "</li></ol>\n"
        });
        closed = true;
    }
    if let Some((kind, _)) = want {
        if open.len() == depth && had > 0 && (closed || had == depth) {
            out.push_str("</li>\n");
        }
        while open.len() < depth {
            out.push_str(if kind == "bullet" { "<ul>" } else { "<ol>" });
            open.push(kind.clone());
            if open.len() < depth {
                out.push_str("<li>");
            }
        }
    }
}
pub fn text(review: &Review, format: &str) -> Result<String> {
    let mut out = String::new();
    let mut open: Vec<String> = vec![];
    let following = |i: usize| review.blocks.get(i + 1);
    if format == "html" {
        out.push_str("<!doctype html><meta charset=\"utf-8\"><title>Document</title><article>")
    }
    for (i, b) in review.blocks.iter().enumerate() {
        if b.contents.is_some() || b.table.is_some() {
            shut(&mut out, &mut open, None);
        }
        if let Some(list) = &b.contents {
            out.push_str(&contents::text(list, &review.blocks, format));
            continue;
        }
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
        let words = marked(b, format);
        let level = b.list.as_ref().map_or(0, |l| usize::from(l.level.min(8)));
        match format {
            "html" => {
                let tag = b.heading.map_or_else(|| "p".to_owned(), |h| format!("h{}", h.min(6)));
                let item = b.list.as_ref().filter(|_| b.heading.is_none());
                let want = item.map(|l| (l.kind.clone(), level + 1));
                shut(&mut out, &mut open, want.as_ref());
                if want.is_some() {
                    out.push_str(&format!("<li>{words}"));
                } else {
                    out.push_str(&format!("<{tag}>{words}</{tag}>\n"));
                }
            }
            "md" => {
                if let Some(h) = b.heading {
                    out.push_str(&format!(
                        "{} {}\n\n",
                        "#".repeat(h.min(6) as usize),
                        words.replace('\n', " ")
                    ));
                } else if let Some(list) = &b.list {
                    let step = "    ".repeat(level);
                    let sign = if list.kind == "bullet" { "-" } else { "1." };
                    out.push_str(&format!(
                        "{step}{sign} {}\n",
                        words.replace('\n', &format!("  \n{step}    "))
                    ));
                    if following(i).is_none_or(|n| n.list.is_none()) {
                        out.push('\n')
                    }
                } else {
                    out.push_str(&words.replace('\n', "  \n"));
                    out.push_str("\n\n")
                }
            }
            "txt" => {
                out.push_str(&words);
                out.push_str("\n\n")
            }
            _ => return Err(bad()),
        }
    }
    if format == "html" {
        shut(&mut out, &mut open, None);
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
