//! A contents list that follows the headings. It is an ordinary Word field, so Word can bring it up to date as well.
//! The places it points to stand between the paragraphs, which therefore keep every byte.
use super::{bad, run, x, Block, Node, Result, W};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
pub struct Contents {
    pub title: String,
    /// How many levels of headings are listed.
    pub levels: u8,
}
const TAG: &str = "quirehut-contents-";
const PLACE: &str = "_TocQuire";
/// All that a list written here is made of. With anything else in it, it is somebody's own work.
const KNOWN: [&str; 23] = [
    "b",
    "bCs",
    "docPartGallery",
    "docPartObj",
    "docPartUnique",
    "fldChar",
    "hyperlink",
    "id",
    "ind",
    "instrText",
    "lang",
    "p",
    "pPr",
    "r",
    "rPr",
    "sdtContent",
    "sdtPr",
    "spacing",
    "sz",
    "t",
    "tab",
    "tabs",
    "tag",
];

pub(super) fn is_place(n: &Node<'_, '_>) -> bool {
    n.has_tag_name((W, "bookmarkStart")) || n.has_tag_name((W, "bookmarkEnd"))
}
/// The places in a document that a list points to.
pub(super) struct Places {
    /// Those of an earlier list, in the order of the document.
    old: Vec<Range<usize>>,
    name: u64,
    id: u64,
}
impl Places {
    /// `id` is the first number that no other mark of the document has.
    pub(super) fn read(body: Node<'_, '_>, id: u64) -> Result<Self> {
        let of = |n: Node<'_, '_>| n.attribute((W, "id")).map(str::to_owned);
        // Only the places of a list that can be written anew are given up. Those that anything else leads to stay.
        let list = body.children().find(|n| read(*n).is_some()).map(|n| n.range());
        let mut used = HashSet::new();
        for n in body.descendants() {
            if list.as_ref().is_some_and(|l| l.contains(&n.range().start)) {
                continue;
            }
            let code = n.text().filter(|_| n.has_tag_name((W, "instrText")));
            for words in n.attribute((W, "anchor")).into_iter().chain(code) {
                for rest in words.split(PLACE).skip(1) {
                    let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
                    used.extend(rest[..digits].parse::<u32>());
                }
            }
        }
        let mut starts: HashMap<_, usize> = HashMap::new();
        for n in body.descendants().filter(|n| n.has_tag_name((W, "bookmarkStart"))) {
            *starts.entry(of(n)).or_default() += 1;
        }
        let ends: HashMap<_, _> = body
            .children()
            .filter(|n| n.has_tag_name((W, "bookmarkEnd")))
            .map(|n| (of(n), n.range()))
            .collect();
        let mut out = Self {
            old: vec![],
            name: 0,
            id,
        };
        for n in body.descendants().filter(|n| n.has_tag_name((W, "bookmarkStart"))) {
            let number = n
                .attribute((W, "name"))
                .and_then(|v| v.strip_prefix(PLACE)?.parse::<u32>().ok());
            let Some(number) = number else { continue };
            let end = ends.get(&of(n)).filter(|_| starts.get(&of(n)) == Some(&1));
            let free = list.is_some() && !used.contains(&number) && n.parent() == Some(body);
            match end.filter(|_| free) {
                Some(end) => out.old.extend([n.range(), end.clone()]),
                // It is still needed, or another program moved it into a paragraph. Its name stays taken.
                None => out.name = out.name.max(u64::from(number) + 1),
            }
        }
        if out.old.len() > 40_000 {
            return Err(bad());
        }
        out.old.sort_by_key(|r| r.start);
        Ok(out)
    }
    fn called(&self, i: usize) -> String {
        format!("{PLACE}{}", self.name + i as u64)
    }
    pub(super) fn mark(&self, i: usize) -> String {
        format!(
            r#"<w:bookmarkStart w:id="{0}" w:name="{1}"/><w:bookmarkEnd w:id="{0}"/>"#,
            self.id + i as u64,
            self.called(i)
        )
    }
    /// Text between two paragraphs, without the places an earlier list used.
    pub(super) fn between(&self, src: &str, start: usize, end: usize) -> Option<String> {
        let mut out = String::new();
        let mut at = start;
        let first = self.old.partition_point(|r| r.start < start);
        for range in self.old[first..].iter().take_while(|r| r.end <= end) {
            out.push_str(src.get(at..range.start)?);
            at = range.end;
        }
        out.push_str(src.get(at..end)?);
        Some(out)
    }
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
/// A list written here. One by Word itself, or one that somebody wrote in, stays a protected part of the document.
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
    let known = n.descendants().filter(Node::is_element).skip(1).all(|c| {
        let name = c.tag_name();
        let code = c.text().unwrap_or_default().trim_start();
        name.namespace() == Some(W)
            && KNOWN.contains(&name.name())
            && (name.name() != "instrText" || code.starts_with("TOC ") || code.starts_with("PAGEREF "))
    });
    let mut whole = list.title.clone();
    for line in shown(n) {
        whole.push_str(&line.text);
        whole.push_str(&line.page);
    }
    (known && whole == words(n)).then_some(list)
}
pub(super) fn words(p: Node<'_, '_>) -> String {
    p.descendants()
        .filter(|n| n.has_tag_name((W, "t")))
        .filter_map(|n| n.text())
        .collect()
}
/// One line of the list in the file.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Line {
    pub level: u8,
    pub text: String,
    pub page: String,
    pub place: String,
}
/// What the list in the file shows now.
pub(super) fn shown(n: Node<'_, '_>) -> Vec<Line> {
    n.descendants()
        .filter(|c| c.has_tag_name((W, "hyperlink")))
        .map(|link| {
            let left = link
                .parent()
                .and_then(|p| p.children().find(|c| c.has_tag_name((W, "pPr"))))
                .and_then(|p| p.children().find(|c| c.has_tag_name((W, "ind"))))
                .and_then(|i| i.attribute((W, "left"))?.parse::<u16>().ok())
                .unwrap_or(0);
            let mut line = Line {
                level: (left / 220 + 1).min(9) as u8,
                place: link.attribute((W, "anchor")).unwrap_or_default().to_owned(),
                ..Default::default()
            };
            let mut tab = false;
            for c in link.descendants() {
                tab |= c.has_tag_name((W, "tab"));
                if c.has_tag_name((W, "t")) {
                    let to = if tab { &mut line.page } else { &mut line.text };
                    to.push_str(c.text().unwrap_or_default());
                }
            }
            line
        })
        .collect()
}
/// The page of every line, from the pages where the places were found.
pub(super) fn numbers(lines: &[Line], found: &HashMap<String, usize>) -> Vec<usize> {
    let page = |l: &Line| {
        found
            .get(&l.place)
            .copied()
            .or_else(|| l.page.parse().ok())
            .unwrap_or(1)
    };
    lines.iter().map(page).collect()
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
    pages: Option<&[usize]>,
    places: &Places,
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
        let name = places.called(i);
        let number = pages.and_then(|p| p.get(i)).copied().unwrap_or(1);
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
