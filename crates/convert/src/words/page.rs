//! The paper of each section. A setting that nobody changed keeps the bytes it has in the file.
use super::edges::{Desk, Edges};
use super::{bad, format::attributes, tree, x, FfError, Node, Result, REL, W};
use serde::{Deserialize, Serialize};

/// All sizes are twentieths of a point, as Word writes them, so that reading and writing changes nothing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Paper {
    /// The section of the file these settings come from. What is not listed here is copied from it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<usize>,
    /// As the page lies in front of the reader.
    pub width: u32,
    pub height: u32,
    /// Below zero at the top or bottom, a long header does not move the text.
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub left: i32,
    /// More room at the side where the pages are bound.
    pub binding: i32,
    /// From the edge of the paper to the header and to the footer.
    pub head: i32,
    pub foot: i32,
    pub columns: u32,
    pub gap: i32,
    pub divided: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vertical: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border: Option<Border>,
    /// How the section begins. Nothing means on a new page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number_from: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number_format: Option<String>,
    /// The first page of the section has a header and a footer of its own.
    pub first_page: bool,
    pub headers: Edges,
    pub footers: Edges,
}
impl Default for Paper {
    fn default() -> Self {
        Self {
            origin: None,
            width: 11906,
            height: 16838,
            top: INCH,
            right: INCH,
            bottom: INCH,
            left: INCH,
            binding: 0,
            head: HALF,
            foot: HALF,
            columns: 1,
            gap: HALF,
            divided: false,
            vertical: None,
            border: None,
            start: None,
            number_from: None,
            number_format: None,
            first_page: false,
            headers: Edges::default(),
            footers: Edges::default(),
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Border {
    pub style: String,
    /// Eighths of a point.
    pub width: u32,
    pub color: String,
}
const INCH: i32 = 1440;
const HALF: i32 = 720;
/// 20 mm. Words need at least this much room.
const LEAST: i32 = 1134;
const ORDER: [&str; 22] = [
    "headerReference",
    "footerReference",
    "footnotePr",
    "endnotePr",
    "type",
    "pgSz",
    "pgMar",
    "paperSrc",
    "pgBorders",
    "lnNumType",
    "pgNumType",
    "cols",
    "formProt",
    "vAlign",
    "noEndnote",
    "titlePg",
    "textDirection",
    "bidi",
    "rtlGutter",
    "docGrid",
    "printerSettings",
    "sectPrChange",
];
const SIDES: [&str; 4] = ["top", "left", "bottom", "right"];

fn number(s: &str) -> Option<i32> {
    let s = s.trim();
    let unit = s.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(s.len());
    let factor = match &s[unit..] {
        "" => 1.0,
        "pt" => 20.0,
        "in" => 1440.0,
        "cm" => 1440.0 / 2.54,
        "mm" => 144.0 / 2.54,
        "pc" | "pi" => 240.0,
        _ => return None,
    };
    let v = s[..unit].parse::<f64>().ok()? * factor;
    (v.abs() <= 100_000.0).then_some(v.round() as i32)
}
fn child<'a, 'b>(n: Node<'a, 'b>, name: &str) -> Option<Node<'a, 'b>> {
    n.children().find(|c| c.has_tag_name((W, name)))
}
fn on(n: Option<Node<'_, '_>>) -> bool {
    n.is_some_and(|n| yes(n.attribute((W, "val"))))
}
fn yes(v: Option<&str>) -> bool {
    !matches!(v, Some("false" | "off" | "0"))
}
/// The section that ends with this paragraph.
pub(super) fn of<'a, 'b>(p: Node<'a, 'b>) -> Option<Node<'a, 'b>> {
    child(child(p, "pPr")?, "sectPr").filter(|_| p.has_tag_name((W, "p")))
}
/// Every section that can be set here, in the order of the text. The last one stands behind all paragraphs.
pub(super) fn sections<'a, 'b>(body: Node<'a, 'b>) -> Vec<Node<'a, 'b>> {
    body.children()
        .filter_map(|n| if n.has_tag_name((W, "sectPr")) { Some(n) } else { of(n) })
        .collect()
}

/// Whether it stands behind the text and not in a paragraph.
pub(super) fn is_last(section: Node<'_, '_>) -> bool {
    section.parent().is_some_and(|p| p.has_tag_name((W, "body")))
}

pub(super) fn read(section: Node<'_, '_>, origin: usize, desk: &Desk) -> Paper {
    let value = |tag: &str, name: &str| child(section, tag).and_then(|n| n.attribute((W, name)));
    let size = |tag: &str, name: &str, other: i32| value(tag, name).and_then(number).unwrap_or(other);
    let word = |tag: &str| value(tag, "val").map(str::to_owned);
    let cols = child(section, "cols");
    let own = cols.map_or(0, |c| c.children().filter(|n| n.has_tag_name((W, "col"))).count());
    let border = child(section, "pgBorders").and_then(|b| {
        let side = SIDES.iter().find_map(|k| child(b, k))?;
        let style = side.attribute((W, "val")).filter(|v| !matches!(*v, "nil" | "none"))?;
        Some(Border {
            style: style.into(),
            width: side.attribute((W, "sz")).and_then(|v| v.parse().ok()).unwrap_or(4),
            color: side.attribute((W, "color")).unwrap_or("auto").into(),
        })
    });
    Paper {
        origin: Some(origin),
        // Without a size Word takes Letter.
        width: size("pgSz", "w", 12240).max(0) as u32,
        height: size("pgSz", "h", 15840).max(0) as u32,
        top: size("pgMar", "top", INCH),
        right: size("pgMar", "right", INCH),
        bottom: size("pgMar", "bottom", INCH),
        left: size("pgMar", "left", INCH),
        binding: size("pgMar", "gutter", 0),
        head: size("pgMar", "header", HALF),
        foot: size("pgMar", "footer", HALF),
        columns: match value("cols", "num").and_then(|v| v.parse().ok()) {
            _ if own > 1 && !yes(value("cols", "equalWidth")) => own as u32,
            n => n.unwrap_or(1),
        },
        gap: size("cols", "space", HALF),
        divided: value("cols", "sep").is_some_and(|v| yes(Some(v))),
        vertical: word("vAlign").filter(|v| v != "top"),
        border,
        start: word("type").filter(|v| v != "nextPage"),
        number_from: value("pgNumType", "start").and_then(|v| v.parse().ok()),
        number_format: value("pgNumType", "fmt").filter(|v| *v != "decimal").map(str::to_owned),
        first_page: on(child(section, "titlePg")),
        headers: desk.read(section, "header"),
        footers: desk.read(section, "footer"),
    }
}

/// The pages of a file that says nothing about them. Word takes Letter then.
pub(super) fn unsaid() -> Paper {
    Paper {
        width: 12240,
        height: 15840,
        ..Paper::default()
    }
}
/// All sections of a file, by the place where they stand.
pub(super) fn all(sections: &[Node<'_, '_>], desk: &Desk) -> Vec<(usize, Paper)> {
    let one = |(i, n): (usize, &Node<'_, '_>)| (n.range().start, read(*n, i, desk));
    sections.iter().enumerate().map(one).collect()
}
impl Paper {
    /// Whether two are the same on paper, wherever they stand in the file.
    pub(super) fn alike(&self, other: &Self) -> bool {
        let bare = |p: &Self| Self {
            origin: None,
            headers: Edges::default(),
            footers: Edges::default(),
            ..p.clone()
        };
        bare(self) == bare(other)
    }
    /// The room for words between the margins.
    pub(super) fn room(&self) -> i32 {
        self.width as i32 - self.left - self.right - self.binding
    }
    fn check(&self, old: &Self) -> Result<()> {
        let paper = (720..=31680).contains(&self.width) && (720..=31680).contains(&self.height);
        let side = |v: i32| (0..=31680).contains(&v);
        if !paper
            || ![self.right, self.left, self.binding, self.head, self.foot, self.gap]
                .into_iter()
                .all(side)
            || !side(self.top.abs())
            || !side(self.bottom.abs())
        {
            return Err(bad());
        }
        let tall = self.height as i32 - self.top.abs() - self.bottom.abs();
        if self.room() < LEAST || tall < LEAST {
            return Err(FfError::invalid(
                "The margins leave no room for text. Make them smaller, or choose a larger paper.",
            ));
        }
        if (self.columns, self.gap) != (old.columns, old.gap) {
            let columns = self.columns as i32;
            if !(1..=6).contains(&columns) || (self.room() - self.gap * (columns - 1)) / columns < HALF {
                return Err(FfError::invalid(
                    "The columns are too narrow. Use fewer columns or less room between them.",
                ));
            }
        }
        let known = |v: &Option<String>, was: &Option<String>, all: &[&str]| {
            v == was || v.as_deref().is_none_or(|v| all.contains(&v))
        };
        let formats = ["lowerRoman", "upperRoman", "lowerLetter", "upperLetter"];
        if !known(&self.vertical, &old.vertical, &["center", "bottom", "both"])
            || !known(
                &self.start,
                &old.start,
                &["continuous", "evenPage", "oddPage", "nextColumn"],
            )
            || !known(&self.number_format, &old.number_format, &formats)
            || self.number_from != old.number_from && self.number_from.is_some_and(|n| n > 99_999)
        {
            return Err(bad());
        }
        if let Some(b) = self.border.as_ref().filter(|_| self.border != old.border) {
            let color = b.color == "auto" || b.color.len() == 6 && b.color.bytes().all(|c| c.is_ascii_hexdigit());
            if !["single", "double", "dotted", "dashed"].contains(&b.style.as_str())
                || !(2..=96).contains(&b.width)
                || !color
            {
                return Err(bad());
            }
        }
        Ok(())
    }
}

/// A section as it is written. `sections` are those of the file.
pub(super) fn write(paper: &Paper, sections: &[Node<'_, '_>], src: &str, desk: &mut Desk) -> Result<String> {
    let from = paper
        .origin
        .map(|i| sections.get(i).copied().ok_or_else(bad))
        .transpose()?;
    // A setting that a new section has like every other document needs no line of its own.
    let old = from.map_or_else(Paper::default, |n| read(n, paper.origin.unwrap_or(0), desk));
    if from.is_some() && *paper == old {
        return Ok(src[from.map(|n| n.range()).unwrap_or_default()].to_owned());
    }
    paper.check(&old)?;
    let fresh = from.is_none();
    let mut changed: Vec<(&str, String)> = vec![];
    if fresh || (paper.width, paper.height) != (old.width, old.height) {
        let orient = if paper.width > paper.height {
            " w:orient=\"landscape\""
        } else {
            ""
        };
        let added = format!(" w:w=\"{}\" w:h=\"{}\"{orient}", paper.width, paper.height);
        changed.push(("pgSz", attributes(from, "pgSz", &["w", "h", "orient", "code"], &added)));
    }
    let sides = [
        ("top", paper.top, old.top),
        ("right", paper.right, old.right),
        ("bottom", paper.bottom, old.bottom),
        ("left", paper.left, old.left),
        ("header", paper.head, old.head),
        ("footer", paper.foot, old.foot),
        ("gutter", paper.binding, old.binding),
    ];
    if fresh || sides.iter().any(|s| s.1 != s.2) {
        let all = from.is_none_or(|n| child(n, "pgMar").is_none());
        let wanted: Vec<_> = sides.iter().filter(|s| all || s.1 != s.2).collect();
        let gone: Vec<&str> = wanted.iter().map(|s| s.0).collect();
        let added: String = wanted.iter().map(|s| format!(" w:{}=\"{}\"", s.0, s.1)).collect();
        changed.push(("pgMar", attributes(from, "pgMar", &gone, &added)));
    }
    if (paper.columns, paper.gap, paper.divided) != (old.columns, old.gap, old.divided) {
        let line = if paper.divided { " w:sep=\"1\"" } else { "" };
        // Only the line comes or goes, so columns of different widths keep them.
        let cols = from
            .and_then(|n| child(n, "cols"))
            .filter(|_| (paper.columns, paper.gap) == (old.columns, old.gap));
        let count = if paper.columns > 1 {
            format!(" w:num=\"{}\"", paper.columns)
        } else {
            String::new()
        };
        let plain = format!("<w:cols{count}{line} w:space=\"{}\"/>", paper.gap);
        changed.push((
            "cols",
            cols.map_or(plain, |c| {
                let open = attributes(from, "cols", &["sep"], line);
                let inside: String = c.children().map(|n| &src[n.range()]).collect();
                match open.strip_suffix("/>") {
                    Some(open) => format!("{open}>{inside}</w:cols>"),
                    None => String::new(),
                }
            }),
        ));
    }
    if paper.vertical != old.vertical {
        let v = paper.vertical.as_deref();
        changed.push((
            "vAlign",
            v.map(|v| format!("<w:vAlign w:val=\"{}\"/>", x(v))).unwrap_or_default(),
        ));
    }
    if paper.start != old.start {
        let v = paper.start.as_deref();
        changed.push((
            "type",
            v.map(|v| format!("<w:type w:val=\"{}\"/>", x(v))).unwrap_or_default(),
        ));
    }
    if paper.border != old.border {
        let lines = paper.border.as_ref().map(|b| {
            let (style, color) = (x(&b.style), x(&b.color));
            let side = |k: &&str| {
                format!(
                    "<w:{k} w:val=\"{style}\" w:sz=\"{}\" w:space=\"24\" w:color=\"{color}\"/>",
                    b.width
                )
            };
            let all: String = SIDES.iter().map(side).collect();
            format!("<w:pgBorders w:offsetFrom=\"page\">{all}</w:pgBorders>")
        });
        changed.push(("pgBorders", lines.unwrap_or_default()));
    }
    if (paper.number_from, &paper.number_format) != (old.number_from, &old.number_format) {
        let mut added = String::new();
        if let Some(f) = &paper.number_format {
            added = format!(" w:fmt=\"{}\"", x(f));
        }
        if let Some(n) = paper.number_from {
            added.push_str(&format!(" w:start=\"{n}\""));
        }
        changed.push(("pgNumType", attributes(from, "pgNumType", &["fmt", "start"], &added)));
    }
    if paper.first_page != old.first_page {
        let sign = if paper.first_page { "<w:titlePg/>" } else { "" };
        changed.push(("titlePg", sign.into()));
    }
    // The middle and the right of a header stand at places that follow the width of the paper.
    let moved = !fresh && paper.room() != old.room();
    for (kind, tag, now, was) in [
        ("header", "headerReference", &paper.headers, &old.headers),
        ("footer", "footerReference", &paper.footers, &old.footers),
    ] {
        if now != was || moved {
            let parts = desk.write(kind, now, paper, moved)?;
            // A part that changed in its place is still named by the same line of the document.
            let named: Vec<_> = from
                .iter()
                .flat_map(|n| n.children())
                .filter(|n| n.has_tag_name((W, tag)))
                .map(|n| (n.attribute((W, "type")), n.attribute((REL, "id"))))
                .collect();
            let same = named.len() == parts.len()
                && parts
                    .iter()
                    .all(|(which, id)| named.contains(&(Some(*which), Some(id.as_str()))));
            if !same {
                let one = |(which, id): &(&str, String)| {
                    format!(r#"<w:{tag} xmlns:r="{REL}" w:type="{which}" r:id="{}"/>"#, x(id))
                };
                changed.push((tag, parts.iter().map(one).collect()));
            }
        }
    }
    let rank = |tag: &str| ORDER.iter().position(|n| *n == tag).unwrap_or(ORDER.len() - 1);
    let mut parts: Vec<(usize, &str)> = vec![];
    for c in from.iter().flat_map(|n| n.children()).filter(Node::is_element) {
        let name = c.tag_name().name();
        if !changed.iter().any(|(tag, _)| *tag == name) {
            parts.push((rank(name), &src[c.range()]));
        }
    }
    parts.extend(changed.iter().map(|(tag, xml)| (rank(tag), xml.as_str())));
    parts.sort_by_key(|p| p.0);
    let open = match from {
        Some(n) => src[n.range()].split_once('>').ok_or_else(bad)?.0.trim_end_matches('/'),
        None => "<w:sectPr",
    };
    let inside: String = parts.into_iter().map(|p| p.1).collect();
    Ok(format!("{open}>{inside}</w:sectPr>"))
}

/// Puts the end of a section into a paragraph, or takes it out. `open` is the first tag of the document,
/// which names the short forms the paragraph uses.
pub(super) fn seat(open: &str, paragraph: &str, section: Option<&str>) -> Result<String> {
    let name = open
        .trim_start_matches('<')
        .split(|c: char| c.is_whitespace() || c == '>')
        .next()
        .ok_or_else(bad)?;
    let whole = format!("{open}{paragraph}</{name}>");
    let doc = tree(&whole)?;
    let p = doc
        .root_element()
        .first_element_child()
        .filter(|p| p.has_tag_name((W, "p")))
        .ok_or_else(bad)?;
    let section = section.unwrap_or_default();
    let splice = |from: usize, to: usize, new: &str| {
        let (from, to) = (from - open.len(), to - open.len());
        format!("{}{new}{}", &paragraph[..from], &paragraph[to..])
    };
    if let Some(old) = of(p) {
        return Ok(splice(old.range().start, old.range().end, section));
    }
    if section.is_empty() {
        return Ok(paragraph.to_owned());
    }
    let Some(props) = child(p, "pPr") else {
        let head = whole[p.range()].find('>').ok_or_else(bad)? + p.range().start;
        let new = format!("<w:pPr>{section}</w:pPr>");
        return Ok(if whole[..head].ends_with('/') {
            splice(head - 1, head + 1, &format!(">{new}</w:p>"))
        } else {
            splice(head + 1, head + 1, &new)
        });
    };
    let raw = &whole[props.range()];
    if raw.ends_with("/>") {
        return Ok(splice(
            props.range().start,
            props.range().end,
            &format!("{}>{section}</w:pPr>", raw.trim_end_matches("/>")),
        ));
    }
    let at = match child(props, "pPrChange") {
        Some(n) => n.range().start,
        None => props.range().start + raw.rfind("</").ok_or_else(bad)?,
    };
    Ok(splice(at, at, section))
}
