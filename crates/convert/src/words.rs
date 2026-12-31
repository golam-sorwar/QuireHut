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

pub mod about;
pub mod book;
mod comments;
pub mod contents;
#[cfg(test)]
mod copy_tests;
pub mod edges;
pub(crate) mod flow;
pub mod format;
pub(crate) mod gather;
#[cfg(test)]
mod letter_tests;
pub mod letters;
pub mod lists;
mod notes;
mod order;
pub mod page;
#[cfg(test)]
mod page_tests;
pub mod picture;
mod privacy;
mod review;
pub mod rich;
pub mod styling;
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
    /// A new paragraph that was split off one of the file keeps the style and settings of that one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub like: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<rich::Piece>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list: Option<lists::List>,
    /// A section of the document ends with this paragraph. These are its pages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends: Option<page::Paper>,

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
    /// The pages of the last section, which is the only one in most documents. The first block holds it, so that
    /// a change of the pages is one step like every other change.
    pub paper: Option<page::Paper>,
    /// What holds for all pages. The first block holds it too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub book: Option<book::Book>,
    /// New details about the file and new looks of its styles. The first block holds them as well.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<about::About>,
    #[serde(default, skip_serializing_if = "styling::Styling::is_empty")]
    pub styling: styling::Styling,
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
    #[serde(skip_deserializing)]
    pub book: book::Book,
    #[serde(skip_deserializing)]
    pub about: about::About,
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
            types(&[
                ("/word/document.xml".into(), "wordprocessingml.document.main"),
                ("/word/styles.xml".into(), "wordprocessingml.styles"),
            ])
            .into_bytes(),
        ),
        (
            "_rels/.rels".into(),
            rels(&[("rId1", "officeDocument", MAIN)]).into_bytes(),
        ),
        (
            MAIN.into(),
            format!("{HEAD}<w:document xmlns:w=\"{W}\"><w:body><w:p/></w:body></w:document>").into_bytes(),
        ),
        (RELS.into(), rels(&[("rStyles", "styles", "styles.xml")]).into_bytes()),
        ("word/styles.xml".into(), sheet().into_bytes()),
    ]
}
/// The looks of a new document. Without them Word takes Times New Roman, and the page would show something else.
fn sheet() -> String {
    let font = r#"<w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:cs="Calibri" w:eastAsia="Calibri"/>"#;
    let mut out = format!(
        r#"{HEAD}<w:styles xmlns:w="{W}"><w:docDefaults><w:rPrDefault><w:rPr>{font}<w:sz w:val="22"/><w:szCs w:val="22"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="276" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>"#
    );
    for level in 1..=6 {
        let (size, before) = match level {
            1 => (40, 240),
            2 => (32, 200),
            _ => (26, 160),
        };
        out.push_str(&format!(
            r#"<w:style w:type="paragraph" w:styleId="Heading{level}"><w:name w:val="heading {level}"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:keepLines/><w:spacing w:before="{before}" w:after="80"/><w:outlineLvl w:val="{}"/></w:pPr><w:rPr><w:b/><w:bCs/><w:sz w:val="{size}"/><w:szCs w:val="{size}"/></w:rPr></w:style>"#,
            level - 1
        ));
    }
    out.push_str("</w:styles>");
    out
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
    b.heading = format::heading(n);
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
        } else if t.has_tag_name((W, "tab")) && !t.parent().is_some_and(|p| p.has_tag_name((W, "tabs")))
            || t.has_tag_name((W, "tc")) && !b.text.is_empty()
        {
            b.text.push('\t');
        } else if t.has_tag_name((W, "p")) && !b.text.is_empty() {
            b.text.push('\n');
        }
    }
    b.ends = page::of(n).and_then(|s| extras.sections.get(&s.range().start).cloned());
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
            if b.locked && b.text.is_empty() {
                b.picture = picture::recognise(n, src);
                b.locked = b.picture.is_none();
            }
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
    open(source, true)
}
/// Which state of the file this is, once it was checked that it can be read. Its pictures are not drawn for that.
pub fn revision(source: Option<&[u8]>) -> Result<String> {
    open(source, false).map(|r| r.revision)
}
fn open(source: Option<&[u8]>, pictures: bool) -> Result<Review> {
    let parts = source.map(unpack).transpose()?.unwrap_or_else(blank);
    let src = xml(&parts, MAIN)?;
    if src.len() > 12 << 20 {
        return Err(large());
    }
    let doc = tree(src)?;
    let styles = privacy::Styles::read(&parts)?;
    let hidden = styles.hidden(doc.root_element());
    let mut extras = rich::Extras::read(&parts, &styles)?;
    extras.check_budget(body(&doc)?)?;
    let sections = page::sections(body(&doc)?);
    let papers = page::all(&sections, &edges::Desk::open(&parts, &sections, &styles)?);
    let last = sections.last().filter(|n| page::is_last(**n));
    let setup = match (last, papers.last()) {
        (Some(_), Some(p)) => p.1.clone(),
        _ if source.is_none() => page::Paper::default(),
        _ => page::unsaid(),
    };
    extras.sections = papers.into_iter().collect();
    let mut blocks: Vec<_> = body(&doc)?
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
    // A picture that cannot be shown stays a protected part, which the saved copy keeps as it is.
    let mut gallery = pictures.then(|| picture::Gallery::open(&parts));
    let mut unseen = vec![];
    for (i, (b, n)) in blocks
        .iter_mut()
        .zip(root_body.children().filter(paragraph))
        .enumerate()
    {
        let Some((picture, gallery)) = b.picture.as_mut().zip(gallery.as_mut()) else {
            continue;
        };
        match gallery.copy(n) {
            Ok(data) => picture.data = data,
            Err(why) => {
                b.picture = None;
                b.locked = true;
                unseen.push((i, why));
            }
        }
    }
    let mut visuals = visuals::read(&parts, root_body, doc.root_element(), &hidden);
    if source.is_none() {
        // The page of a new document comes from its own settings.
        visuals.page = None;
        visuals.blocks.clear();
    }
    for (i, why) in unseen {
        if let Some(look) = visuals.blocks.get_mut(i) {
            look.get_or_insert_default().unseen = Some(why);
        }
    }
    let comments = comments::open(&parts)?;
    let root = comments.as_ref().map(|doc| doc.root_element());
    Ok(Review {
        setup: Some(setup),
        book: book::read(&parts, doc.root_element())?,
        about: about::read(&parts),
        revision: identify(source),
        blocks,
        notes: review::notes(root, root_body, &styles)?,
        comments: comments::check(&parts, root_body, root).is_ok(),
        styles: Some(visuals),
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
    source: Option<(Node<'_, '_>, &Block)>,
    src: &str,
    writer: &mut rich::Writer<'_, '_>,
) -> Result<String> {
    let original = source.map(|s| s.0);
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
        writer.extras.lists.pass(None);
        return table::write(grid, original, src);
    }
    if let Some(n) = original {
        let raw = &src[n.range()];
        let open = &raw[..raw.find('>').ok_or_else(bad)?];
        out = format!("{}>", open.trim_end_matches('/'));
    }
    let like = match (original, b.like) {
        (None, Some(i)) => Some(writer.likes.get(&i).copied().ok_or_else(bad)?),
        _ => original,
    };
    let restyled = like.is_some_and(|n| format::heading(n) != b.heading);
    let numbering = writer.extras.lists.change(like, b.list.as_ref(), restyled)?;
    let turned = format::turns(b, like);
    let (paragraph, mut style) = format::properties(b, like, src, numbering, turned)?;
    if original.is_none() && b.runs.is_empty() {
        let donor = b
            .origin
            .map(|i| writer.origins.get(&i).copied().ok_or_else(bad))
            .transpose()?;
        style = format::properties(b, donor, src, None, format::turns(b, donor))?.1;
    }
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
        // The words of the file keep their looks, links and notes, so refusing the change brings all of it back.
        match source.filter(|(_, old)| old.text == *before) {
            Some((n, old)) => {
                let (_, looks) = format::properties(old, original, src, None, false)?;
                out.push_str(&writer.pieces(old, src, &looks, Some(n), Some(("del", &who)))?);
            }
            None => {
                let old = Block {
                    text: before.clone(),
                    ..Default::default()
                };
                out.push_str(&writer.pieces(&old, src, style, None, Some(("del", &who)))?);
            }
        }
        out.push_str(&writer.pieces(b, src, style, original, Some(("ins", &who)))?);
    } else {
        out.push_str(&writer.pieces(b, src, style, original, None)?);
    }
    if let Some(comment) = b.comment.as_ref().filter(|_| track) {
        out.push_str(&format!(
            "<w:commentRangeEnd w:id=\"{id}\"/><w:r><w:commentReference w:id=\"{id}\"/></w:r>"
        ));
        writer.comments.push_str(&format!(
            "<w:comment w:id=\"{id}\" {who}><w:p>{}</w:p></w:comment>",
            run(comment, "", false)
        ));
        if writer.comments.len() > 4 << 20 {
            return Err(large());
        }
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

pub fn write(source: Option<&[u8]>, review: &Review, track: bool) -> Result<Vec<u8>> {
    if let Some(file) = source.filter(|_| identify(source) == review.revision) {
        if let Some((file, review)) = order::arrange(file, review)? {
            return write(Some(&file), &review, track);
        }
    }
    let copy = compose(source, review, track, None)?;
    // The page numbers of a list in the copy, in the order of its lines, once the pages are known.
    let numbers = |places: &HashMap<String, usize>| -> Result<Vec<usize>> {
        let parts = unpack(&copy)?;
        let doc = tree(xml(&parts, MAIN)?)?;
        let list = body(&doc)?.children().find(|n| contents::read(*n).is_some());
        Ok(contents::numbers(&contents::shown(list.ok_or_else(bad)?), places))
    };
    // A PDF works its page numbers out by itself. A Word file keeps the last ones, so they have to be right.
    if !track || review.blocks.iter().all(|b| b.contents.is_none()) || source == Some(copy.as_slice()) {
        return Ok(copy);
    }
    match crate::builtin::places(&copy) {
        Ok(places) => compose(source, review, track, Some(&numbers(&places)?)),
        Err(_) => Ok(copy),
    }
}
/// `pages` tells where the headings of a contents list are. Without it Word is asked to work them out.
fn compose(source: Option<&[u8]>, review: &Review, track: bool, pages: Option<&[usize]>) -> Result<Vec<u8>> {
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
        likes: Default::default(),
        // Every paragraph takes two numbers, and the places of a contents list come after those.
        mark: id + 2 * review.blocks.len() as u64 + 20_000,
    };
    let places = contents::Places::read(body, id + 2 * review.blocks.len() as u64 + 3)?;
    writer.extras.check_budget(body)?;
    let sections = page::sections(body);
    let mut desk = edges::Desk::open(&parts, &sections, &styles)?;
    let papers = page::all(&sections, &desk);
    let section = sections.last().copied().filter(|n| page::is_last(*n));
    let setup = match (section, papers.last()) {
        (Some(_), Some(p)) => p.1.clone(),
        _ if source.is_none() => page::Paper::default(),
        _ => page::unsaid(),
    };
    writer.extras.sections = papers.into_iter().collect();
    // The first block holds the pages of the whole document.
    let (paper, book) = review.blocks.first().map(|b| (&b.paper, &b.book)).unzip();
    let paper = paper.and_then(Option::as_ref).unwrap_or(&setup);
    let papers = review.blocks.iter().filter_map(|b| b.ends.as_ref());
    desk.count(papers.chain([paper]), body, &sections);
    let root = &src[doc.root_element().range()];
    let root = &root[..=root.find('>').ok_or_else(bad)?];
    // A new part of the text can end a section, or take an end over from the text it was split off.
    let mut seat = |text: String, b: &Block, old: Option<&Block>| -> Result<String> {
        if old.map_or(b.ends.is_none() && !text.contains("sectPr"), |o| o.ends == b.ends) {
            return Ok(text);
        }
        let end = match &b.ends {
            Some(p) => Some(page::write(p, &sections, src, &mut desk)?),
            None => None,
        };
        page::seat(root, &text, end.as_deref())
    };
    let original: Vec<_> = body
        .children()
        .filter(paragraph)
        .enumerate()
        .map(|(i, n)| {
            let original = scan(n, src, &hidden, &writer.extras, Some(i));
            if !original.locked && original.table.is_none() && original.contents.is_none() {
                writer.likes.insert(i, n);
                for r in n.descendants().filter(|n| n.has_tag_name((W, "r"))) {
                    writer.origins.insert(r.range().start, r);
                }
            }
            (n, original)
        })
        .collect();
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
        old.is_some_and(|(n, block)| {
            let lines = contents::shown(*n);
            block.contents == b.contents
                && lines
                    .iter()
                    .map(|l| (l.level, &l.text))
                    .eq(headings.iter().map(|h| (h.0, &h.1)))
                && pages.is_none_or(|p| lines.iter().map(|l| l.page.parse().ok()).eq(p.iter().map(|n| Some(*n))))
        })
    });
    let between = |start: usize, end: usize| -> Result<String> {
        if fresh {
            src.get(start..end).map(str::to_owned).ok_or_else(bad)
        } else {
            places.between(src, start, end).ok_or_else(bad)
        }
    };
    let (mut slot, mut listed) = (None, 0);
    if review.blocks.is_empty()
        || review
            .blocks
            .iter()
            .skip(1)
            .any(|b| b.paper.is_some() || b.book.is_some() || b.about.is_some() || !b.styling.is_empty())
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
            mark = places.mark(listed);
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
            if b.locked || b.hidden || b.ends.is_some() && (b.picture.is_some() || b.contents.is_some()) {
                return Err(bad());
            }
            let insert = original.get(next).map_or(pos, |(n, _)| n.range().start);
            output.push_str(&between(at, insert)?);
            output.push_str(&mark);
            at = insert;
            if let Some(pic) = &b.picture {
                if pic.original {
                    return Err(bad());
                }
                pictures += 1;
                writer.extras.lists.pass(None);
                if pictures > 8 || !b.text.is_empty() || b.table.is_some() || b.comment.is_some() || b.before.is_some()
                {
                    return Err(bad());
                }
                output.push_str(&picture::add(&mut parts, pic, writer.id)?);
            } else if b.contents.is_some() {
                writer.extras.lists.pass(None);
                slot = Some(output.len());
            } else {
                output.push_str(&seat(render(b, None, src, &mut writer)?, b, None)?);
            }
            continue;
        };
        let (n, current) = original.get(i).ok_or_else(bad)?;
        for (omitted, block) in original.get(next..i).ok_or_else(bad)? {
            if (block.locked || block.table.is_some() || block.picture.is_some()) && !visuals::only_turns(*omitted) {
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
        requested.paper = None;
        requested.book = None;
        requested.about = None;
        requested.styling.clear();
        requested.ends.clone_from(&current.ends);
        if let Some(own) = &current.picture {
            match &mut requested.picture {
                // Only a small copy was shown. The bytes of the file stay whatever comes back.
                Some(p) if p.original => p.data.clear(),
                None if requested.locked => {
                    requested.picture = Some(own.clone());
                    requested.locked = false;
                }
                _ => return Err(bad()),
            }
        }
        if current.locked && current.before.is_some() && (!track || *current != requested) {
            if (track && requested.before.is_some())
                || !requested.locked
                || requested.comment.is_some()
                || (requested.text != current.text && current.before.as_ref() != Some(&requested.text))
            {
                return Err(bad());
            }
            writer.extras.lists.pass(b.list.as_ref());
            let text = review::resolve(*n, src, requested.text == current.text)?;
            output.push_str(&seat(text, b, Some(current))?);
        } else if requested.contents.is_some() && !fresh {
            if current.locked || current.table.is_some() {
                return Err(bad());
            }
            writer.extras.lists.pass(None);
            slot = Some(output.len());
        } else if *current == requested || writer.extras.notes_only(*n, current, &requested)? {
            writer.extras.lists.pass(b.list.as_ref());
            output.push_str(&seat(src[n.range()].to_owned(), b, Some(current))?);
        } else if let Some((old, new)) = current.picture.as_ref().zip(requested.picture.as_ref()) {
            let rest = Block {
                picture: current.picture.clone(),
                ..requested.clone()
            };
            if rest != *current {
                return Err(bad());
            }
            writer.extras.lists.pass(b.list.as_ref());
            output.push_str(&seat(picture::patch(*n, src, old, new)?, b, Some(current))?);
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
            let text = render(&requested, Some((*n, current)), src, &mut writer)?;
            output.push_str(&seat(text, b, Some(current))?);
        }
    }
    for (n, block) in &original[next..] {
        if (block.locked || block.table.is_some() || block.picture.is_some()) && !visuals::only_turns(*n) {
            return Err(bad());
        }
        output.push_str(&between(at, n.range().start)?);
        at = n.range().end;
    }
    output.push_str(&between(at, pos)?);
    let after = section.map_or(pos, |s| s.range().end);
    // Other programs take another paper than this one when a new document says nothing.
    if source.is_none() || *paper != setup {
        output.push_str(&page::write(paper, &sections, src, &mut desk)?);
    } else {
        output.push_str(&src[pos..after]);
    }
    let width = list
        .and_then(|l| {
            review
                .blocks
                .iter()
                .skip_while(|b| !std::ptr::eq(*b, l))
                .find_map(|b| b.ends.as_ref())
        })
        .unwrap_or(paper)
        .room()
        .clamp(1440, 31680) as u32;
    if let Some((at, list)) = slot.zip(list.and_then(|b| b.contents.as_ref())) {
        output.insert_str(at, &contents::write(list, &headings, width, pages, &places)?);
    }
    output.push_str(&src[after..]);
    let comments = writer.comments;
    if output.len() > 12 << 20 {
        return Err(large());
    }
    if let Some(book) = book.and_then(Option::as_ref) {
        output = book::write(&mut parts, output, book)?;
    }
    if output.len() > 12 << 20 {
        return Err(large());
    }
    let mut more = false;
    if let Some(first) = review.blocks.first() {
        more |= styling::write(&mut parts, &first.styling)?;
        if let Some(about) = &first.about {
            more |= about::write(&mut parts, about)?;
        }
    }
    let notes_changed = writer.extras.finish(&mut parts, tree(&output)?.root_element())?;
    let changed = desk.finish(&mut parts, &output)? || book.is_some_and(Option::is_some) || notes_changed || more;
    if let Some(original) = source.filter(|_| track && output == src && !changed) {
        return Ok(original.to_vec());
    }
    set(&mut parts, MAIN, output);
    if !comments.is_empty() {
        comments::add(&mut parts, body, &comments)?
    }
    if !track {
        styles.for_pdf(&mut parts)?;
    }
    let copy = package(&parts)?;
    let reopened = open(Some(&copy), false)?;
    if !comments.is_empty() && !reopened.comments
        || reopened.blocks.len() != review.blocks.len()
        || reopened.blocks.iter().zip(&review.blocks).any(|(a, b)| {
            let pages = a.ends.as_ref().zip(b.ends.as_ref());
            a.text != b.text
                || a.ends.is_some() != b.ends.is_some()
                || pages.is_some_and(|(a, b)| !a.alike(b))
                || !(b.locked || track && (b.before.is_some() || b.comment.is_some()))
                    && !notes::anchors(a).eq(notes::anchors(b))
        })
        || reopened.setup.is_none_or(|p| !p.alike(paper))
    {
        return Err(bad());
    }
    Ok(copy)
}

/// Words of a web page. A new line inside a paragraph stays a new line.
fn page_words(text: &str) -> String {
    text.split('\n').map(x).collect::<Vec<_>>().join("<br>")
}
/// Words that Markdown shows as they are, wherever a line of them starts.
fn plain_words(text: &str) -> String {
    let line = |s: &str| {
        let words = s.trim_start_matches([' ', '\t']);
        let safe = crate::text::md(words).replace('~', "\\~").replace('&', "\\&");
        let digits = words.len() - words.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let counts = digits > 0 && words[digits..].starts_with(['.', ')']);
        let safe = if counts {
            format!("{}\\{}", &safe[..digits], &safe[digits..])
        } else if words.starts_with('=') {
            format!("\\{safe}")
        } else {
            safe
        };
        // Signs at the end of a heading would be read as its end.
        let mut safe = safe;
        let end = safe.trim_end().len();
        if safe[..end].ends_with('#') && !safe[..end].ends_with("\\#") {
            safe.insert(end - 1, '\\');
        }
        format!("{}{safe}", &s[..s.len() - words.len()])
    };
    text.split('\n').map(line).collect::<Vec<_>>().join("\n")
}
/// The words of a paragraph with the marks that a web page or Markdown has for them.
fn marked(b: &Block, format: &str, notes: &mut Vec<String>) -> String {
    let (html, md) = (format == "html", matches!(format, "md" | "note"));
    // What reads the same is one piece, or Markdown would end and start a mark in the middle of a word.
    let mut pieces: Vec<rich::Piece> = vec![];
    let whole = rich::Piece {
        text: b.text.clone(),
        format: b.format.clone(),
        ..Default::default()
    };
    for p in if b.runs.is_empty() {
        std::slice::from_ref(&whole)
    } else {
        &b.runs[..]
    } {
        let look = p.format.clone().unwrap_or_default();
        let seen = format::Appearance {
            bold: look.bold.filter(|on| *on && b.heading.is_none()),
            italic: look.italic.filter(|on| *on),
            strike: look.strike.filter(|on| *on),
            underline: look.underline.filter(|on| *on && html),
            position: look.position,
            ..Default::default()
        };
        match pieces.last_mut() {
            Some(last) if last.note().is_none() && last.format.as_ref() == Some(&seen) && last.link == p.link => {
                last.text.push_str(&p.text);
                last.footnote.clone_from(&p.footnote);
                last.endnote.clone_from(&p.endnote);
            }
            _ => pieces.push(rich::Piece {
                format: Some(seen),
                origin: None,
                ..p.clone()
            }),
        }
    }
    let mut out = String::new();
    for (i, p) in pieces.iter().enumerate() {
        let inside = p.text.trim();
        let say = |s: &str| match format {
            "html" => page_words(s),
            "md" => plain_words(s),
            "note" => crate::text::quiet(s),
            _ => s.to_owned(),
        };
        if inside.is_empty() || !(html || md) {
            out.push_str(&say(&p.text));
        } else {
            let lead = p.text.len() - p.text.trim_start().len();
            let tail = p.text.trim_end().len();
            let after = p.text[tail..]
                .chars()
                .next()
                .or_else(|| pieces.get(i + 1)?.text.chars().next())
                .filter(|_| p.note().is_none() || tail < p.text.len());
            // Markdown sees its signs only at the edge of a word. Everywhere else the tags of a page say it.
            let open = |c: Option<char>| c.is_none_or(|c| c.is_whitespace() || ".,;:!?".contains(c));
            let edge = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
            let before = p.text[..lead].chars().last().or_else(|| out.chars().last());
            let signs = md
                && before.is_none_or(char::is_whitespace)
                && open(after)
                && edge(inside.chars().next())
                && edge(inside.chars().last());
            let look = p.format.clone().unwrap_or_default();
            let mut words = say(inside);
            let mut wrap = |on: bool, tag: &str, sign: &str| {
                if on && (sign.is_empty() || !signs) {
                    words = format!("<{tag}>{words}</{tag}>");
                } else if on {
                    words = format!("{sign}{words}{sign}");
                }
            };
            wrap(look.bold.is_some(), "strong", "**");
            wrap(look.italic.is_some(), "em", "*");
            wrap(look.strike.is_some(), "s", "~~");
            wrap(look.underline.is_some(), "u", "");
            wrap(look.position.as_deref() == Some("superscript"), "sup", "");
            wrap(look.position.as_deref() == Some("subscript"), "sub", "");
            if let Some(link) = &p.link {
                words = if html {
                    format!("<a href=\"{}\">{words}</a>", x(link))
                } else {
                    format!("[{words}](<{}>)", link.replace(['<', '>', '\n'], ""))
                };
            }
            out.push_str(&say(&p.text[..lead]));
            out.push_str(&words);
            out.push_str(&say(&p.text[tail..]));
        }
        if let Some(note) = p.note() {
            notes.push(note.clone());
            let n = notes.len();
            out.push_str(&match format {
                "html" => format!("<sup><a id=\"from{n}\" href=\"#note{n}\">{n}</a></sup>"),
                "md" | "note" => format!("[^{n}]"),
                _ => format!("[{n}]"),
            });
        }
    }
    out
}
/// The notes at the end of a copy without pages.
fn footnotes(notes: &[String], format: &str) -> String {
    let lines = notes.iter().enumerate().map(|(i, note)| {
        let n = i + 1;
        match format {
            "html" => format!(
                "<li id=\"note{n}\">{} <a href=\"#from{n}\">↩</a></li>\n",
                page_words(note)
            ),
            "md" => format!("[^{n}]: {}\n", plain_words(note).replace('\n', " ")),
            "note" => format!("[^{n}]: {}\n", crate::text::quiet(note).replace('\n', " ")),
            _ => format!("[{n}] {note}\n"),
        }
    });
    let lines: String = lines.collect();
    if format == "html" && !notes.is_empty() {
        format!("<hr><ol>\n{lines}</ol>\n")
    } else {
        lines
    }
}
/// What a copy without pages cannot show, so that nobody finds it missing later.
pub fn left_out(review: &Review, format: &str) -> Vec<ff_core::Warning> {
    let mut out = vec![];
    let locked = review
        .blocks
        .iter()
        .filter(|b| b.locked && !b.hidden && b.before.is_none())
        .count();
    if locked > 0 {
        out.push(ff_core::Warning::new(
            "words.protected",
            "Pictures and other protected parts are not in this copy. Only their words are.",
        ));
    }
    let pictures = |original: bool| {
        let mut all = review.blocks.iter().filter_map(|b| b.picture.as_ref());
        all.any(|p| p.original || !original)
    };
    if format != "html" && pictures(false) {
        out.push(ff_core::Warning::new(
            "words.pictures",
            "Pictures are not in this copy. Only their descriptions are.",
        ));
    } else if pictures(true) {
        out.push(ff_core::Warning::new(
            "words.reduced",
            "Pictures of the file are smaller copies in this web page. The Word copy keeps them as they are.",
        ));
    }
    out
}
/// Closes and opens lists until the wanted one is open.
fn shut(out: &mut String, open: &mut Vec<String>, want: Option<&(String, usize)>, number: usize) {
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
            open.push(kind.clone());
            if kind == "bullet" {
                out.push_str("<ul>");
            } else if number > 1 && open.len() == depth {
                out.push_str(&format!("<ol start=\"{number}\">"));
            } else {
                out.push_str("<ol>");
            }
            if open.len() < depth {
                out.push_str("<li>");
            }
        }
    }
}
pub fn text(review: &Review, format: &str) -> Result<String> {
    written(&review.blocks, format)
}
/// `note` is the Markdown of a file that nobody checked: only what was a link before is one.
fn written(blocks: &[Block], format: &str) -> Result<String> {
    let mut out = String::new();
    let mut open: Vec<String> = vec![];
    let mut notes: Vec<String> = vec![];
    let counts = lists::numbers(blocks);
    let mut deep = 0;
    let following = |i: usize| blocks.get(i + 1);
    if format == "html" {
        out.push_str("<!doctype html><meta charset=\"utf-8\"><title>Document</title><article>")
    }
    for (i, b) in blocks.iter().enumerate() {
        if b.contents.is_some() || b.table.is_some() || b.picture.is_some() {
            shut(&mut out, &mut open, None, 1);
        }
        if let Some(picture) = &b.picture {
            picture::text(&mut out, picture, format)?;
            continue;
        }
        if let Some(list) = &b.contents {
            out.push_str(&contents::text(list, blocks, format));
            continue;
        }
        if let Some(grid) = &b.table {
            if format == "html" {
                out.push_str("<table>");
                for (i, row) in grid.rows.iter().enumerate() {
                    let tag = if grid.header && i == 0 { "th" } else { "td" };
                    out.push_str("<tr>");
                    for cell in row {
                        out.push_str(&format!("<{tag}>{}</{tag}>", page_words(cell)))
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
                            .map(|v| plain_words(&v.replace('\n', " ")))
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
        let words = marked(b, format, &mut notes);
        let mut level = b.list.as_ref().map_or(0, |l| usize::from(l.level.min(8)));
        if format == "note" {
            // An item that stands deeper than one step below the last one would be read as code.
            level = level.min(deep);
            deep = b.list.as_ref().map_or(0, |_| level + 1);
        }
        match format {
            "html" => {
                let tag = b.heading.map_or_else(|| "p".to_owned(), |h| format!("h{}", h.min(6)));
                let item = b.list.as_ref().filter(|_| b.heading.is_none());
                let want = item.map(|l| (l.kind.clone(), level + 1));
                shut(&mut out, &mut open, want.as_ref(), counts[i]);
                if want.is_some() {
                    out.push_str(&format!("<li>{words}"));
                } else {
                    out.push_str(&format!("<{tag}>{words}</{tag}>\n"));
                }
            }
            "md" | "note" => {
                if let Some(h) = b.heading {
                    out.push_str(&format!(
                        "{} {}\n\n",
                        "#".repeat(h.min(6) as usize),
                        words.replace('\n', " ")
                    ));
                } else if let Some(list) = &b.list {
                    let step = "    ".repeat(level);
                    let sign = if list.kind == "bullet" {
                        "-".to_owned()
                    } else {
                        format!("{}.", counts[i])
                    };
                    out.push_str(&format!(
                        "{step}{sign} {}\n",
                        words.trim_start().replace('\n', &format!("  \n{step}    "))
                    ));
                    if following(i).is_none_or(|n| n.list.is_none()) {
                        out.push('\n')
                    }
                } else {
                    // Four spaces at the start would turn the words into code.
                    let lines: Vec<_> = words.trim_start().split('\n').collect();
                    let lines = lines.iter().map(|l| if format == "note" { l.trim_start() } else { l });
                    out.push_str(&lines.collect::<Vec<_>>().join("  \n"));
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
        shut(&mut out, &mut open, None, 1);
    }
    out.push_str(&footnotes(&notes, format));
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
