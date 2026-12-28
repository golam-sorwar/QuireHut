//! A contents list that follows the headings. It is an ordinary Word field, so Word can bring it up to date as well.
//! The places it points to stand between the paragraphs, which therefore keep every byte.
use super::{bad, run, x, Block, Node, Result, W};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
pub struct Contents {
    pub title: String,
    /// How many levels of headings are listed.
    pub levels: u8,
}
const TAG: &str = "quirehut-contents-";
const PLACE: &str = "_TocQuire";
/// Far above the numbers other programs give, and below the largest that Word accepts.
const FIRST: usize = 1_900_000_000;

pub(super) fn is_place(n: &Node<'_, '_>) -> bool {
    n.has_tag_name((W, "bookmarkStart")) || n.has_tag_name((W, "bookmarkEnd"))
}
fn ours(n: &Node<'_, '_>) -> bool {
    n.attribute((W, "id"))
        .and_then(|v| v.parse::<usize>().ok())
        .is_some_and(|v| (FIRST..FIRST + 20000).contains(&v))
}
impl Contents {
    fn check(&self) -> Result<()> {
        let sensible = self.title.chars().count() <= 120 && !self.title.chars().any(char::is_control);
        if sensible && (1..=9).contains(&self.levels) {
            Ok(())
        } else {
            Err(bad())
        }
    }
    pub(super) fn lists(&self, b: &Block) -> bool {
        b.heading.is_some_and(|h| h <= self.levels) && !b.hidden && !b.text.trim().is_empty()
    }
}
fn line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
/// The headings a list has to show, as their level and words.
pub(super) fn wanted(list: &Contents, blocks: &[Block]) -> Vec<(u8, String)> {
    blocks
        .iter()
        .filter(|b| list.lists(b))
        .map(|b| (b.heading.unwrap_or(1), line(&b.text)))
        .collect()
}
/// A list written here. One by Word itself stays a protected part of the document.
pub(super) fn read(n: Node<'_, '_>) -> Option<Contents> {
    if !n.has_tag_name((W, "sdt")) {
        return None;
    }
    let kid = |n: Node<'_, '_>, name: &str| n.children().find(|c| c.has_tag_name((W, name))).map(|c| c.id());
    let node = |id| n.document().get_node(id);
    let props = node(kid(n, "sdtPr")?)?;
    let tag = node(kid(props, "tag")?)?;
    let levels = tag.attribute((W, "val"))?.strip_prefix(TAG)?.parse().ok()?;
    let inside = node(kid(n, "sdtContent")?)?;
    let first = inside.children().find(|c| c.has_tag_name((W, "p")))?;
    let list = Contents {
        title: words(first),
        levels,
    };
    list.check().ok()?;
    Some(list)
}
fn words(p: Node<'_, '_>) -> String {
    p.descendants()
        .filter(|n| n.has_tag_name((W, "t")))
        .filter_map(|n| n.text())
        .collect()
}
/// What the list in the file shows now.
pub(super) fn shown(n: Node<'_, '_>) -> Vec<(u8, String)> {
    n.descendants()
        .filter(|c| c.has_tag_name((W, "hyperlink")))
        .map(|link| {
            let level = link
                .parent()
                .and_then(|p| p.children().find(|c| c.has_tag_name((W, "pPr"))))
                .and_then(|p| p.children().find(|c| c.has_tag_name((W, "ind"))))
                .and_then(|i| i.attribute((W, "left"))?.parse::<u16>().ok())
                .map_or(1, |v| (v / 220) as u8 + 1);
            let mut text = String::new();
            for r in link.children().filter(|r| r.has_tag_name((W, "r"))) {
                if r.children().any(|c| c.has_tag_name((W, "tab"))) {
                    break;
                }
                text.extend(r.children().filter_map(|t| t.has_tag_name((W, "t")).then(|| t.text())?));
            }
            (level, text)
        })
        .collect()
}
pub(super) fn place(i: usize) -> String {
    format!(
        r#"<w:bookmarkStart w:id="{0}" w:name="{PLACE}{i}"/><w:bookmarkEnd w:id="{0}"/>"#,
        FIRST + i
    )
}
/// Text between two paragraphs, without the places an earlier list used.
pub(super) fn between(src: &str, start: usize, end: usize, body: Node<'_, '_>) -> Option<String> {
    let mut out = String::new();
    let mut at = start;
    for n in body.children().filter(|n| is_place(n) && ours(n)) {
        let range = n.range();
        if range.start < at || range.end > end {
            continue;
        }
        out.push_str(src.get(at..range.start)?);
        at = range.end;
    }
    out.push_str(src.get(at..end)?);
    Some(out)
}
fn field(code: &str, result: &str) -> String {
    format!(
        r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> {code} </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>{result}<w:r><w:fldChar w:fldCharType="end"/></w:r>"#
    )
}
/// `width` is the room for text on a page, in twentieths of a point.
pub(super) fn write(
    list: &Contents,
    headings: &[(u8, String)],
    width: u32,
    pages: Option<&HashMap<String, usize>>,
) -> Result<String> {
    list.check()?;
    let mut out = format!(
        r#"<w:sdt><w:sdtPr><w:tag w:val="{TAG}{}"/><w:docPartObj><w:docPartGallery w:val="Table of Contents"/><w:docPartUnique/></w:docPartObj></w:sdtPr><w:sdtContent><w:p>{}</w:p>"#,
        list.levels,
        run(&list.title, r#"<w:rPr><w:b/><w:sz w:val="32"/></w:rPr>"#, false)
    );
    let levels = list.levels;
    let open = format!(
        r#"<w:r><w:fldChar w:fldCharType="begin"{}/></w:r><w:r><w:instrText xml:space="preserve"> TOC \o "1-{levels}" \h \z \u </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>"#,
        if pages.is_none() { " w:dirty=\"true\"" } else { "" }
    );
    let close = r#"<w:r><w:fldChar w:fldCharType="end"/></w:r>"#;
    if headings.is_empty() {
        out.push_str(&format!("<w:p>{open}{close}</w:p>"));
    }
    for (i, (level, text)) in headings.iter().enumerate() {
        let name = format!("{PLACE}{i}");
        let number = pages.and_then(|p| p.get(&name)).copied().unwrap_or(1);
        let page = field(&format!(r"PAGEREF {name} \h"), &run(&number.to_string(), "", false));
        out.push_str(&format!(
            r#"<w:p><w:pPr><w:tabs><w:tab w:val="right" w:leader="dot" w:pos="{width}"/></w:tabs><w:spacing w:after="60"/><w:ind w:left="{}"/></w:pPr>{}<w:hyperlink w:anchor="{name}" w:history="1"><w:r><w:t xml:space="preserve">{}</w:t></w:r><w:r><w:tab/></w:r>{page}</w:hyperlink>{}</w:p>"#,
            220 * (u32::from(*level) - 1),
            if i == 0 { &open } else { "" },
            x(text),
            if i + 1 == headings.len() { close } else { "" },
        ));
    }
    out.push_str("</w:sdtContent></w:sdt>");
    Ok(out)
}
/// The room between the margins of the last section.
pub(super) fn room(section: Option<Node<'_, '_>>) -> u32 {
    let number = |tag: &str, name: &str| -> Option<u32> {
        section?
            .children()
            .find(|n| n.has_tag_name((W, tag)))?
            .attribute((W, name))?
            .parse()
            .ok()
    };
    let width = number("pgSz", "w").unwrap_or(11906);
    let sides = number("pgMar", "left").unwrap_or(1440) + number("pgMar", "right").unwrap_or(1440);
    width.saturating_sub(sides).clamp(1440, 31680)
}
/// The list in a copy without pages.
pub(super) fn text(list: &Contents, blocks: &[Block], format: &str) -> String {
    let headings = wanted(list, blocks);
    let mut out = String::new();
    match format {
        "html" => {
            out.push_str(&format!("<nav><p><strong>{}</strong></p>\n", x(&list.title)));
            for (level, text) in headings {
                let step = 2 * (level - 1);
                out.push_str(&format!("<p style=\"margin:0 0 .2em {step}em\">{}</p>\n", x(&text)));
            }
            out.push_str("</nav>\n");
        }
        "md" => {
            out.push_str(&format!("**{}**\n\n", crate::text::md(&list.title)));
            for (level, text) in headings {
                let step = "  ".repeat(usize::from(level) - 1);
                out.push_str(&format!("{step}- {}\n", crate::text::md(&text)));
            }
            out.push('\n');
        }
        _ => {
            out.push_str(&format!("{}\n", list.title));
            for (level, text) in headings {
                out.push_str(&format!("{}{text}\n", "  ".repeat(usize::from(level) - 1)));
            }
            out.push('\n');
        }
    }
    out
}
