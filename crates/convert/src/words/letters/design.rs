//! Build the shared design once. The edited copy is private: a recipient gets a
//! fresh package, never the template's comments, hidden text or unused media.
use super::{editable, large, Draft};
use crate::words::{
    bad, blank, body, book, edges, format, has, lists, package, page, paragraph, picture, privacy, run, set, tree,
    unpack, write, x, xml, Node, Parts, Review, HEAD, MAIN, REL, RELS, W,
};
use ff_core::{Result, Warning};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

pub(super) struct Design {
    parts: Parts,
    paragraphs: Vec<Paragraph>,
    end: String,
    restart: bool,
    book: book::Book,
}

struct Paragraph {
    props: String,
    next: String,
    /// End of each run in the template, in UTF-8 bytes, and its formatting.
    runs: Option<Vec<(usize, String)>>,
    logo: Option<String>,
    section: Option<String>,
}

/// Rebuild formatting only. In particular, do not copy previous properties,
/// revision authors, hidden runs, field instructions or relationships.
fn style(n: Node<'_, '_>, out: &mut String) {
    let tag = n.tag_name().name();
    let sheet = matches!(
        tag,
        "docDefaults" | "rPrDefault" | "pPrDefault" | "style" | "name" | "basedOn" | "qFormat"
    );
    let paragraph = matches!(
        tag,
        "pPr" | "pStyle" | "jc" | "ind" | "spacing" | "outlineLvl" | "keepNext" | "keepLines"
    ) || matches!(
        tag,
        "pageBreakBefore" | "widowControl" | "bidi" | "contextualSpacing" | "tabs" | "tab"
    );
    let border = matches!(
        tag,
        "pBdr" | "top" | "bottom" | "left" | "right" | "between" | "shd" | "bdr"
    );
    let run = matches!(
        tag,
        "rPr" | "rStyle" | "rFonts" | "b" | "bCs" | "i" | "iCs" | "u" | "caps" | "smallCaps"
    ) || matches!(
        tag,
        "strike"
            | "dstrike"
            | "color"
            | "highlight"
            | "sz"
            | "szCs"
            | "kern"
            | "rtl"
            | "vertAlign"
            | "lang"
            | "position"
    );
    if n.tag_name().namespace() != Some(W) || !(sheet || paragraph || border || run) {
        return;
    }
    out.push_str(&format!("<w:{tag}"));
    for attr in n
        .attributes()
        .filter(|a| a.namespace() == Some(W) && !matches!(a.name(), "author" | "date" | "id"))
    {
        out.push_str(&format!(" w:{}=\"{}\"", attr.name(), x(attr.value())));
    }
    if n.first_element_child().is_none() {
        out.push_str("/>");
        return;
    }
    out.push('>');
    for child in n.children().filter(Node::is_element) {
        style(child, out);
    }
    out.push_str(&format!("</w:{tag}>"));
}

/// Keep the defaults and the ancestry of the styles actually used, not the
/// names and formatting of unrelated or private parts of the template.
fn style_sheet(raw: &str, mut used: HashSet<String>) -> Result<String> {
    let sheet = tree(raw)?;
    let mut result = format!("{HEAD}<w:styles xmlns:w=\"{W}\">");
    let mut definitions = HashMap::new();
    for n in sheet.root_element().children().filter(Node::is_element) {
        if n.has_tag_name((W, "docDefaults")) {
            style(n, &mut result);
        } else if n.has_tag_name((W, "style")) && matches!(n.attribute((W, "type")), Some("paragraph" | "character")) {
            if let Some(id) = n.attribute((W, "styleId")) {
                if matches!(n.attribute((W, "default")), Some("1" | "true" | "on")) {
                    used.insert(id.to_owned());
                }
                definitions.insert(id, n);
            }
        }
    }
    let mut pending: Vec<_> = used.drain().collect();
    pending.sort_unstable();
    while let Some(id) = pending.pop() {
        let Some(n) = definitions.remove(id.as_str()) else {
            continue;
        };
        style(n, &mut result);
        if let Some(parent) = n
            .children()
            .find(|c| c.has_tag_name((W, "basedOn")))
            .and_then(|n| n.attribute((W, "val")))
        {
            pending.push(parent.to_owned());
        }
    }
    result.push_str("</w:styles>");
    Ok(result)
}

fn properties(n: Node<'_, '_>, tag: &str) -> String {
    let mut out = String::new();
    if let Some(props) = n.children().find(|c| c.has_tag_name((W, tag))) {
        style(props, &mut out);
    }
    out
}

/// Only an embedded picture in its own paragraph, not a drawing with other
/// content, a text box, or a linked picture.
fn logo(p: Node<'_, '_>, parts: &Parts) -> Option<picture::Picture> {
    let mut runs = p.children().filter(|n| n.has_tag_name((W, "r")));
    let r = runs.next()?;
    if !p.has_tag_name((W, "p"))
        || runs.next().is_some()
        || p.children()
            .filter(Node::is_element)
            .any(|n| n != r && !n.has_tag_name((W, "pPr")))
    {
        return None;
    }
    embedded(r, xml(parts, MAIN).ok()?, parts, RELS)
}

/// Resolve the original image, not the small preview sent to the editor.
fn header_logo(parts: &Parts, part: &str, origin: usize) -> Option<picture::Picture> {
    let links = tree(xml(parts, RELS).ok()?).ok()?;
    let rel = links
        .root_element()
        .children()
        .find(|n| n.attribute("Id") == Some(part))?;
    let name = rel.attribute("Target")?.trim_start_matches("/word/");
    if rel.attribute("TargetMode").is_some() || name.contains('/') {
        return None;
    }
    let raw = xml(parts, &format!("word/{name}")).ok()?;
    let header = tree(raw).ok()?;
    let r = header
        .descendants()
        .find(|n| n.range().start == origin && n.has_tag_name((W, "r")))?;
    embedded(r, raw, parts, &format!("word/_rels/{name}.rels"))
}

fn embedded(r: Node<'_, '_>, src: &str, parts: &Parts, rels: &str) -> Option<picture::Picture> {
    let mut content = r.children().filter(|n| n.is_element() && !n.has_tag_name((W, "rPr")));
    let drawing = content.next().filter(|c| c.has_tag_name((W, "drawing")))?;
    let draw = drawing.first_element_child()?;
    // A picture beside the words is only taken along when its place can be written again.
    let place = if draw.tag_name().name() == "anchor" {
        let kept = |v: &Option<String>| v.as_deref() == Some("kept");
        Some(picture::facts(draw, src).filter(|p| !kept(&p.wrap) && !kept(&p.align) && !kept(&p.vertical))?)
    } else {
        None
    };
    // Redrawing a cropped or hidden picture could expose pixels that were not on the page.
    if content.next().is_some()
        || place.is_none() && draw.tag_name().name() != "inline"
        || draw.descendants().any(|n| {
            matches!(n.attribute("hidden"), Some("1" | "true" | "on"))
                || n.tag_name().name() == "srcRect" && n.attributes().any(|a| a.value() != "0")
        })
    {
        return None;
    }
    let mut images = draw.descendants().filter(|n| n.tag_name().name() == "blip");
    let id = images.next()?.attribute((REL, "embed"))?;
    if images.next().is_some() {
        return None;
    }
    let links = tree(xml(parts, rels).ok()?).ok()?;
    let rel = links
        .root_element()
        .children()
        .find(|n| n.attribute("Id") == Some(id))?;
    let path = rel.attribute("Target")?.trim_start_matches("/word/");
    if rel.attribute("TargetMode").is_some()
        || !rel.attribute("Type")?.ends_with("/image")
        || !path.starts_with("media/")
        || path.contains("..")
    {
        return None;
    }
    let path = format!("word/{path}");
    let bytes = &parts.iter().find(|p| p.0 == path)?.1;
    let mut pic = picture::prepare(bytes).ok()?;
    let child = |name: &str| draw.children().find(|n| n.tag_name().name() == name);
    let width = child("extent")?.attribute("cx")?.parse::<u64>().ok()? / 9525;
    pic.width = width.clamp(48, 600) as u32;
    pic.description = child("docPr")
        .and_then(|n| n.attribute("descr"))
        .unwrap_or_default()
        .chars()
        .take(250)
        .collect();
    if let Some(place) = place {
        (pic.wrap, pic.align, pic.vertical) = (place.wrap, place.align, place.vertical);
    }
    Some(pic)
}

fn section(
    mut paper: page::Paper,
    original: &Parts,
    desk: &mut edges::Desk,
    omitted: &mut bool,
    remaining: &mut usize,
) -> Result<String> {
    paper.origin = None;
    for edges in [&mut paper.headers, &mut paper.footers] {
        for slot in [&mut edges.usual, &mut edges.first, &mut edges.even] {
            let Some(edge) = slot else { continue };
            if edge.kept {
                *omitted = true;
                *slot = None;
                continue;
            }
            let part = edge.part.take();
            for line in &mut edge.lines {
                for zone in [&mut line.left, &mut line.middle, &mut line.right] {
                    zone.retain_mut(|piece| {
                        let origin = piece.origin.take();
                        if piece.field.as_deref() == Some("kept") {
                            if piece.picture.is_some() && *remaining > 0 {
                                *remaining -= 1;
                                piece.picture = part
                                    .as_deref()
                                    .zip(origin)
                                    .and_then(|(name, at)| header_logo(original, name, at));
                                if piece.picture.is_some() {
                                    piece.field = Some("picture".into());
                                    return true;
                                }
                            }
                            *omitted = true;
                            return false;
                        } else if matches!(piece.field.as_deref(), Some("file" | "title" | "author")) {
                            // Never pass on a cached file name or author from the template.
                            piece.text.clear();
                        }
                        true
                    });
                }
            }
        }
    }
    page::write(&paper, &[], "", desk)
}

impl Design {
    pub(super) fn new(review: &Review, source: Option<&[u8]>, warnings: &mut Vec<Warning>) -> Result<Self> {
        // Resolve unsaved changes, including style inheritance and references to
        // pictures in the file, with the normal checked Word writer.
        let original = unpack(&write(source, review, false)?)?;
        let doc = tree(xml(&original, MAIN)?)?;
        let body = body(&doc)?;
        let sections = page::sections(body);
        if sections.len() > 32 {
            return Err(large());
        }
        let privacy = privacy::Styles::read(&original)?;
        let hidden = privacy.hidden(doc.root_element());
        let source_desk = edges::Desk::open(&original, &sections, &privacy)?;
        let mut papers = page::all(&sections, &source_desk).into_iter().map(|(_, p)| p);
        let paper = if sections.last().is_some_and(|s| page::is_last(*s)) {
            papers.next_back().ok_or_else(bad)?
        } else {
            page::unsaid()
        };
        let restart = paper.first_page || paper.number_from.is_some() || sections.iter().any(|s| !page::is_last(*s));
        let mut parts = blank();
        let mut desk = edges::Desk::default();
        let mut lists = lists::Lists::default();
        let mut used = HashSet::new();
        let mut omitted = false;
        let mut paragraphs = vec![];
        let mut pictures = 0;
        let mut header_pictures = 12;
        for (p, block) in body.children().filter(paragraph).zip(&review.blocks) {
            let section = if page::of(p).is_some() {
                Some(section(
                    papers.next().ok_or_else(bad)?,
                    &original,
                    &mut desk,
                    &mut omitted,
                    &mut header_pictures,
                )?)
            } else {
                None
            };
            let mut runs = vec![];
            let mut image = None;
            if editable(block) {
                let mut end = 0;
                for r in p.descendants().filter(|r| r.has_tag_name((W, "r"))) {
                    for n in r.children().filter(Node::is_element) {
                        if n.has_tag_name((W, "t")) {
                            end += n.text().unwrap_or_default().len();
                        } else if n.has_tag_name((W, "tab")) || n.has_tag_name((W, "br")) {
                            end += 1;
                        }
                    }
                    runs.push((end, properties(r, "rPr")));
                }
                if end != block.text.len() {
                    return Err(bad());
                }
            } else if !block.hidden
                && block.text.is_empty()
                && !p.descendants().any(|n| hidden.contains(n))
                && p.descendants().any(|n| n.has_tag_name((W, "drawing")))
            {
                pictures += 1;
                if pictures > 8 {
                    return Err(large());
                }
                if let Some(pic) = logo(p, &original) {
                    let id = format!("rPicture{pictures}");
                    let (drawing, bytes) = picture::drawn(&pic, 0, &id, 9_500_000)?;
                    picture::keep(&mut parts, RELS, &id, &format!("media/picture{pictures}.png"), bytes)?;
                    image = Some(drawing);
                } else {
                    omitted = true;
                }
            }
            if !editable(block) && image.is_none() {
                omitted = true;
                if section.is_none() {
                    continue;
                }
            }
            if editable(block) || image.is_some() {
                used.extend(
                    p.descendants()
                        .filter(|n| n.has_tag_name((W, "pStyle")) || n.has_tag_name((W, "rStyle")))
                        .filter_map(|n| n.attribute((W, "val")).map(str::to_owned)),
                );
            }
            let raw = format!("<w:p xmlns:w=\"{W}\">{}</w:p>", properties(p, "pPr"));
            let d = tree(&raw)?;
            let old = d.root_element().first_element_child();
            let mut changes = vec![];
            if let Some(numbering) = lists.change(None, block.list.as_ref(), false)? {
                changes.push(("numPr", numbering));
            }
            let props = format::rewrite(&raw, old, "pPr", changes.clone());
            changes.push(("pageBreakBefore", "<w:pageBreakBefore/>".into()));
            let next = format::rewrite(&raw, old, "pPr", changes);
            paragraphs.push(Paragraph {
                props,
                next,
                runs: editable(block).then_some(runs),
                logo: image,
                section,
            });
        }
        let end = section(paper, &original, &mut desk, &mut omitted, &mut header_pictures)?;
        if omitted {
            warnings.push(Warning::new(
                "letters.omitted",
                "Some protected parts, tables or pictures could not be included in the letters.",
            ));
        }
        if has(&original, "word/styles.xml") {
            set(
                &mut parts,
                "word/styles.xml",
                style_sheet(xml(&original, "word/styles.xml")?, used)?,
            );
        }
        lists.finish(&mut parts)?;
        desk.finish(&mut parts, xml(&original, MAIN)?)?;
        let book = book::read(&original, doc.root_element())?;
        Ok(Self {
            parts,
            paragraphs,
            end,
            restart,
            book,
        })
    }

    pub(super) fn document(&mut self, drafts: &[Draft]) -> Result<Vec<u8>> {
        let open = format!("<w:document xmlns:w=\"{W}\">");
        let mut body = format!("{HEAD}{open}<w:body>");
        let mut picture = 0;
        for (index, draft) in drafts.iter().enumerate() {
            let mut next = index > 0 && !self.restart;
            let mut lines = draft.lines.iter().zip(&draft.changes);
            let mut number = 0;
            let mut last = None;
            for p in &self.paragraphs {
                let mut text = String::new();
                if let Some(logo) = &p.logo {
                    picture += 1;
                    text = logo.replace(" id=\"0\"", &format!(" id=\"{picture}\""));
                } else if let Some(runs) = &p.runs {
                    number += 1;
                    if draft.omitted.binary_search(&number).is_ok() {
                        if p.section.is_none() {
                            continue;
                        }
                    } else {
                        let (line, edits) = lines.next().ok_or_else(bad)?;
                        text = render(runs, line, edits)?;
                    }
                }
                let props = if next { &p.next } else { &p.props };
                next = false;
                let mut para = format!("<w:p>{props}{text}</w:p>");
                if let Some(section) = &p.section {
                    para = page::seat(&open, &para, Some(section))?;
                }
                last = Some(body.len());
                body.push_str(&para);
                if body.len() > 24 << 20 {
                    return Err(large());
                }
            }
            if lines.next().is_some() {
                return Err(bad());
            }
            if self.restart && index + 1 < drafts.len() {
                let paragraph = body.split_off(last.ok_or_else(bad)?);
                body.push_str(&page::seat(&open, &paragraph, Some(&self.end))?);
            }
        }
        body.push_str(&self.end);
        body.push_str("</w:body></w:document>");
        let body = book::write(&mut self.parts, body, &self.book)?;
        tree(&body)?;
        set(&mut self.parts, MAIN, body);
        package(&self.parts)
    }
}

/// A value takes the style of the opening brace. Skip any run boundaries
/// inside the replaced range, including those in a removed condition.
fn render(runs: &[(usize, String)], line: &str, edits: &[(Range<usize>, usize)]) -> Result<String> {
    let mut out = String::new();
    let mut edits = edits.iter().peekable();
    let (mut old, mut at) = (0, 0);
    for (end, props) in runs {
        let start = at;
        while let Some((range, len)) = edits.next_if(|(r, _)| r.start < *end) {
            at += range.start.checked_sub(old).ok_or_else(bad)? + len;
            old = range.end;
        }
        at += end.saturating_sub(old);
        old = old.max(*end);
        if at > start {
            out.push_str(&run(line.get(start..at).ok_or_else(bad)?, props, false));
        }
    }
    if at != line.len() {
        return Err(bad());
    }
    Ok(out)
}
