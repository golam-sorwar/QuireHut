//! Preserve untouched properties, including language, bidi, theme and section
//! settings. An edit replaces only the properties the person changed.
use super::{bad, x, Block, Node, Result, W};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Appearance {
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub font: Option<String>,
    /// In points. Word counts halves of them.
    pub size: Option<f32>,
    pub color: Option<String>,
    pub highlight: Option<String>,
    pub align: Option<String>,
    pub spacing: Option<u16>,
    pub page_break: Option<bool>,
    pub strike: Option<bool>,
    pub position: Option<String>,
    /// Twentieths of a point, as Word writes them.
    pub indent: Option<u16>,
    pub right: Option<u16>,
    /// The first line begins this much further in, or further out.
    pub first: Option<i16>,
    pub before: Option<u16>,
    pub after: Option<u16>,
}
impl Appearance {
    /// The part that belongs to the whole paragraph and not to its words.
    pub(super) fn paragraph(self) -> Self {
        Self {
            align: self.align,
            spacing: self.spacing,
            page_break: self.page_break,
            indent: self.indent,
            right: self.right,
            first: self.first,
            before: self.before,
            after: self.after,
            ..Self::default()
        }
    }
}
const INDENT: std::ops::RangeInclusive<u16> = 0..=5760;
const FIRST: std::ops::RangeInclusive<i16> = -5760..=5760;
const GAP: std::ops::RangeInclusive<u16> = 0..=1440;
/// Word refuses some files whose properties stand in another order than its schema has them.
const PARAGRAPH: [&str; 35] = [
    "pStyle",
    "keepNext",
    "keepLines",
    "pageBreakBefore",
    "framePr",
    "widowControl",
    "numPr",
    "suppressLineNumbers",
    "pBdr",
    "shd",
    "tabs",
    "suppressAutoHyphens",
    "kinsoku",
    "wordWrap",
    "overflowPunct",
    "topLinePunct",
    "autoSpaceDE",
    "autoSpaceDN",
    "bidi",
    "adjustRightInd",
    "snapToGrid",
    "spacing",
    "ind",
    "contextualSpacing",
    "mirrorIndents",
    "suppressOverlap",
    "jc",
    "textDirection",
    "textAlignment",
    "textboxTightWrap",
    "outlineLvl",
    "divId",
    "cnfStyle",
    "rPr",
    "sectPr",
];
const RUN: [&str; 39] = [
    "rStyle",
    "rFonts",
    "b",
    "bCs",
    "i",
    "iCs",
    "caps",
    "smallCaps",
    "strike",
    "dstrike",
    "outline",
    "shadow",
    "emboss",
    "imprint",
    "noProof",
    "snapToGrid",
    "vanish",
    "webHidden",
    "color",
    "spacing",
    "w",
    "kern",
    "position",
    "sz",
    "szCs",
    "highlight",
    "u",
    "effect",
    "bdr",
    "shd",
    "fitText",
    "vertAlign",
    "rtl",
    "cs",
    "em",
    "lang",
    "eastAsianLayout",
    "specVanish",
    "oMath",
];
fn position(s: &str) -> bool {
    matches!(s, "superscript" | "subscript")
}
fn hex(s: &str) -> bool {
    s.len() == 6 && s.bytes().all(|c| c.is_ascii_hexdigit())
}
fn font(s: &str) -> bool {
    !s.is_empty() && s.len() <= 96 && s.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
}
fn alignment(s: &str) -> bool {
    matches!(s, "left" | "right" | "center" | "both")
}
fn highlight(s: &str) -> bool {
    matches!(s, "yellow" | "cyan" | "green" | "magenta" | "lightGray" | "none")
}
fn enabled(s: Option<&str>) -> bool {
    !matches!(s, Some("false" | "off" | "none" | "0"))
}

fn props<'a, 'b>(p: Node<'a, 'b>, para: bool) -> Option<Node<'a, 'b>> {
    if para {
        p.children().find(|c| c.has_tag_name((W, "pPr")))
    } else if p.has_tag_name((W, "r")) {
        p.children().find(|c| c.has_tag_name((W, "rPr")))
    } else {
        p.children()
            .filter(|c| c.has_tag_name((W, "r")))
            .flat_map(|r| r.children())
            .find(|c| c.has_tag_name((W, "rPr")))
    }
}
pub(super) fn read(p: Node<'_, '_>) -> Option<Appearance> {
    let mut look = Appearance::default();
    for n in props(p, true)
        .into_iter()
        .chain(props(p, false))
        .flat_map(|v| v.children())
        .filter(|n| n.tag_name().namespace() == Some(W))
    {
        let val = n.attribute((W, "val"));
        match n.tag_name().name() {
            "b" => look.bold = Some(enabled(val)),
            "i" => look.italic = Some(enabled(val)),
            "u" => look.underline = Some(enabled(val)),
            "color" => look.color = val.filter(|s| hex(s)).map(str::to_owned),
            "highlight" => look.highlight = val.filter(|s| highlight(s)).map(str::to_owned),
            "rFonts" => look.font = n.attribute((W, "ascii")).filter(|s| font(s)).map(str::to_owned),
            // The half of 10.5 is only in the visual style. It stays in the file, because only a change is written.
            "sz" => {
                look.size = val
                    .and_then(|v| v.parse::<u16>().ok())
                    .filter(|v| (12..=192).contains(v))
                    .map(|v| f32::from(v / 2))
            }
            "spacing" => {
                let number = |name| n.attribute((W, name)).and_then(|v| v.parse::<u16>().ok());
                // The same name in the properties of words is the room between their letters.
                if n.parent().is_some_and(|p| p.has_tag_name((W, "pPr"))) {
                    // Fixed and minimum line heights are in points, not multiples. Keep them in the visual style.
                    if n.attribute((W, "lineRule")).unwrap_or("auto") == "auto" {
                        look.spacing = number("line").filter(|v| (120..=960).contains(v));
                    }
                    look.before = number("before").filter(|v| GAP.contains(v));
                    look.after = number("after").filter(|v| GAP.contains(v));
                }
            }
            "ind" => {
                let side = |a, b| {
                    n.attribute((W, a))
                        .or_else(|| n.attribute((W, b)))
                        .and_then(|v| v.parse().ok())
                        .filter(|v| INDENT.contains(v))
                };
                look.indent = side("left", "start");
                look.right = side("right", "end");
                let number = |name| n.attribute((W, name)).and_then(|v| v.parse::<i16>().ok());
                look.first = number("hanging")
                    .and_then(i16::checked_neg)
                    .or_else(|| number("firstLine"))
                    .filter(|v| FIRST.contains(v));
            }
            "strike" => look.strike = Some(enabled(val)),
            "vertAlign" => look.position = val.filter(|s| position(s)).map(str::to_owned),
            "jc" => look.align = val.filter(|s| alignment(s)).map(str::to_owned),
            "pageBreakBefore" => look.page_break = Some(enabled(val)),
            _ => {}
        }
    }
    (look != Appearance::default()).then_some(look)
}

pub(super) fn rewrite(src: &str, old: Option<Node<'_, '_>>, name: &str, mut changes: Vec<(&str, String)>) -> String {
    if changes.is_empty() {
        return old.map(|n| src[n.range()].to_owned()).unwrap_or_default();
    }
    let order: &[&str] = if name == "pPr" { &PARAGRAPH } else { &RUN };
    let rank = |tag: &str| match order.iter().position(|n| *n == tag) {
        Some(at) => at,
        // What this does not know goes last. Only the record of an earlier change comes after it.
        None if tag.ends_with("PrChange") => usize::MAX,
        None => order.len(),
    };
    let mut parts = vec![];
    if let Some(node) = old {
        for piece in node.children() {
            if piece.tag_name().namespace() == Some(W) && changes.iter().any(|(key, _)| *key == piece.tag_name().name())
            {
                continue;
            }
            let known = piece.tag_name().namespace() == Some(W);
            let at = if known {
                rank(piece.tag_name().name())
            } else {
                order.len()
            };
            parts.push((at, src[piece.range()].to_owned()));
        }
    }
    parts.extend(
        changes
            .drain(..)
            .filter(|c| !c.1.is_empty())
            .map(|(key, xml)| (rank(key), xml)),
    );
    if parts.is_empty() {
        return String::new();
    }
    parts.sort_by_key(|p| p.0);
    let inside: String = parts.into_iter().map(|p| p.1).collect();
    format!("<w:{name}>{inside}</w:{name}>")
}
/// An element that keeps every attribute except the ones that were changed.
pub(super) fn attributes(para: Option<Node<'_, '_>>, name: &str, gone: &[&str], added: &str) -> String {
    let mut out = String::new();
    if let Some(old) = para.and_then(|p| p.children().find(|n| n.has_tag_name((W, name)))) {
        for a in old
            .attributes()
            .filter(|v| v.namespace() == Some(W) && !gone.contains(&v.name()))
        {
            out.push_str(&format!(" w:{}=\"{}\"", a.name(), x(a.value())));
        }
    }
    out.push_str(added);
    if out.is_empty() {
        out
    } else {
        format!("<w:{name}{out}/>")
    }
}

pub(super) fn heading(n: Node<'_, '_>) -> Option<u8> {
    props(n, true)?
        .children()
        .find(|n| n.has_tag_name((W, "pStyle")))?
        .attribute((W, "val"))?
        .strip_prefix("Heading")?
        .parse()
        .ok()
        .filter(|level| (1..=9).contains(level))
}
/// Whether the first letter belongs to a script that is written from right to left.
pub(super) fn from_right(text: &str) -> bool {
    text.chars()
        .find(|c| c.is_alphabetic())
        .is_some_and(ff_pdf::bidi::is_rtl)
}
/// Whether words begin from the right side now, and did not in the part of the file they stand for.
pub(super) fn turns(block: &Block, before: Option<Node<'_, '_>>) -> bool {
    from_right(&block.text) && !before.is_some_and(|n| from_right(&super::contents::words(n)))
}
pub(super) fn properties(
    block: &Block,
    original: Option<Node<'_, '_>>,
    src: &str,
    numbering: Option<String>,
    turned: bool,
) -> Result<(String, String)> {
    let old = original.and_then(read).unwrap_or_default();
    let look = block.format.clone().unwrap_or_default();
    if look.font.as_deref().is_some_and(|s| !font(s))
        || look
            .size
            .is_some_and(|n| !(6.0..=96.0).contains(&n) || (2.0 * n).fract() != 0.0)
        || look.color.as_deref().is_some_and(|s| !hex(s))
        || look.highlight.as_deref().is_some_and(|s| !highlight(s))
        || look.align.as_deref().is_some_and(|s| !alignment(s))
        || look.spacing.is_some_and(|n| !(120..=960).contains(&n))
        || look.position.as_deref().is_some_and(|s| !position(s))
        || [look.indent, look.right].iter().flatten().any(|n| !INDENT.contains(n))
        || look.first.is_some_and(|n| !FIRST.contains(&n))
        || [look.before, look.after].iter().flatten().any(|n| !GAP.contains(n))
        || block.heading.is_some_and(|v| !(1..=9).contains(&v))
    {
        return Err(bad());
    }
    let mut para = vec![];
    let mut run = vec![];
    let para_old = original.and_then(|p| props(p, true));
    let run_old = original.and_then(|p| props(p, false));
    if turned {
        para.push(("bidi", "<w:bidi/>".to_owned()));
        run.push(("rtl", "<w:rtl/>".to_owned()));
    }
    if original.and_then(heading) != block.heading {
        para.push((
            "pStyle",
            block
                .heading
                .map(|level| format!("<w:pStyle w:val=\"Heading{level}\"/>"))
                .unwrap_or_default(),
        ));
    }
    if old.page_break != look.page_break {
        para.push((
            "pageBreakBefore",
            if look.page_break == Some(true) {
                "<w:pageBreakBefore/>".to_owned()
            } else {
                String::new()
            },
        ));
    }
    if let Some(xml) = numbering {
        para.push(("numPr", xml));
    }
    let mut gone: Vec<&str> = vec![];
    let mut added = String::new();
    if old.spacing != look.spacing {
        gone.extend(["line", "lineRule"]);
        if let Some(line) = look.spacing {
            added.push_str(&format!(" w:line=\"{line}\" w:lineRule=\"auto\""))
        }
    }
    for (was, now, name, others) in [
        (old.before, look.before, "before", ["beforeLines", "beforeAutospacing"]),
        (old.after, look.after, "after", ["afterLines", "afterAutospacing"]),
    ] {
        if was != now {
            gone.push(name);
            gone.extend(others);
            if let Some(v) = now {
                added.push_str(&format!(" w:{name}=\"{v}\""))
            }
        }
    }
    if !gone.is_empty() {
        para.push(("spacing", attributes(para_old, "spacing", &gone, &added)));
    }
    let mut gone: Vec<&str> = vec![];
    let mut added = String::new();
    for (was, now, names) in [
        (old.indent, look.indent, ["left", "start", "leftChars", "startChars"]),
        (old.right, look.right, ["right", "end", "rightChars", "endChars"]),
    ] {
        if was != now {
            gone.extend(names);
            added.extend(now.map(|v| format!(" w:{}=\"{v}\"", names[0])));
        }
    }
    if old.first != look.first {
        gone.extend(["firstLine", "hanging", "firstLineChars", "hangingChars"]);
        added.extend(look.first.map(|v| {
            let name = if v < 0 { "hanging" } else { "firstLine" };
            format!(" w:{name}=\"{}\"", v.unsigned_abs())
        }));
    }
    if !gone.is_empty() {
        para.push(("ind", attributes(para_old, "ind", &gone, &added)));
    }
    if old.align != look.align {
        para.push((
            "jc",
            look.align.map(|v| format!("<w:jc w:val=\"{v}\"/>")).unwrap_or_default(),
        ));
    }
    if original.and_then(heading) != block.heading {
        para.push((
            "outlineLvl",
            block
                .heading
                .map(|level| format!("<w:outlineLvl w:val=\"{}\"/>", level - 1))
                .unwrap_or_default(),
        ));
    }
    if old.font != look.font {
        run.push((
            "rFonts",
            look.font
                .map(|v| format!("<w:rFonts w:ascii=\"{v}\" w:hAnsi=\"{v}\" w:cs=\"{v}\" w:eastAsia=\"{v}\"/>"))
                .unwrap_or_default(),
        ));
    }
    for (key, current, desired) in [
        ("b", old.bold, look.bold),
        ("bCs", old.bold, look.bold),
        ("i", old.italic, look.italic),
        ("iCs", old.italic, look.italic),
        ("strike", old.strike, look.strike),
    ] {
        if current != desired {
            run.push((
                key,
                desired
                    .map(|on| format!("<w:{key} w:val=\"{}\"/>", u8::from(on)))
                    .unwrap_or_default(),
            ));
        }
    }
    if old.color != look.color {
        run.push((
            "color",
            look.color
                .map(|v| format!("<w:color w:val=\"{v}\"/>"))
                .unwrap_or_default(),
        ));
    }
    if old.size != look.size {
        for key in ["sz", "szCs"] {
            run.push((
                key,
                look.size
                    .map(|v| format!("<w:{key} w:val=\"{}\"/>", 2.0 * v))
                    .unwrap_or_default(),
            ));
        }
    }
    if old.highlight != look.highlight {
        run.push((
            "highlight",
            look.highlight
                .map(|v| format!("<w:highlight w:val=\"{v}\"/>"))
                .unwrap_or_default(),
        ));
    }
    if old.position != look.position {
        run.push((
            "vertAlign",
            look.position
                .map(|v| format!("<w:vertAlign w:val=\"{v}\"/>"))
                .unwrap_or_default(),
        ));
    }
    if old.underline != look.underline {
        run.push((
            "u",
            look.underline
                .map(|v| format!("<w:u w:val=\"{}\"/>", if v { "single" } else { "none" }))
                .unwrap_or_default(),
        ));
    }
    Ok((rewrite(src, para_old, "pPr", para), rewrite(src, run_old, "rPr", run)))
}
