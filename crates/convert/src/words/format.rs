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
    pub size: Option<u16>,
    pub color: Option<String>,
    pub highlight: Option<String>,
    pub align: Option<String>,
    pub spacing: Option<u16>,
    pub page_break: Option<bool>,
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
            "sz" => {
                look.size = val
                    .and_then(|v| v.parse::<u16>().ok())
                    .filter(|v| (12..=192).contains(v))
                    .map(|v| v / 2)
            }
            "spacing" => {
                look.spacing = n
                    .attribute((W, "line"))
                    .and_then(|v| v.parse().ok())
                    .filter(|v| (120..=960).contains(v))
            }
            "jc" => look.align = val.filter(|s| alignment(s)).map(str::to_owned),
            "pageBreakBefore" => look.page_break = Some(enabled(val)),
            _ => {}
        }
    }
    (look != Appearance::default()).then_some(look)
}

fn rewrite(src: &str, old: Option<Node<'_, '_>>, name: &str, mut changes: Vec<(&str, String)>) -> String {
    if changes.is_empty() {
        return old.map(|n| src[n.range()].to_owned()).unwrap_or_default();
    }
    let mut before = String::new();
    let mut kept = String::new();
    if let Some(node) = old {
        for piece in node.children() {
            if piece.tag_name().namespace() == Some(W) && changes.iter().any(|(key, _)| *key == piece.tag_name().name())
            {
                continue;
            }
            if piece.has_tag_name((W, "pStyle")) || piece.has_tag_name((W, "rStyle")) {
                before.push_str(&src[piece.range()]);
            } else {
                kept.push_str(&src[piece.range()]);
            }
        }
    }
    for (_, xml) in changes.drain(..) {
        before.push_str(&xml)
    }
    if before.is_empty() && kept.is_empty() {
        return String::new();
    }
    format!("<w:{name}>{before}{kept}</w:{name}>")
}

pub(super) fn properties(
    block: &Block,
    original: Option<Node<'_, '_>>,
    src: &str,
    numbering: Option<String>,
) -> Result<(String, String)> {
    let old = original.and_then(read).unwrap_or_default();
    let look = block.format.clone().unwrap_or_default();
    if look.font.as_deref().is_some_and(|s| !font(s))
        || look.size.is_some_and(|n| !(6..=96).contains(&n))
        || look.color.as_deref().is_some_and(|s| !hex(s))
        || look.highlight.as_deref().is_some_and(|s| !highlight(s))
        || look.align.as_deref().is_some_and(|s| !alignment(s))
        || look.spacing.is_some_and(|n| !(120..=960).contains(&n))
        || block.heading.is_some_and(|v| !(1..=9).contains(&v))
    {
        return Err(bad());
    }
    let mut para = vec![];
    let mut run = vec![];
    let para_old = original.and_then(|p| props(p, true));
    let run_old = original.and_then(|p| props(p, false));
    let old_heading = para_old
        .and_then(|p| p.children().find(|n| n.has_tag_name((W, "pStyle"))))
        .and_then(|p| p.attribute((W, "val")))
        .and_then(|v| v.strip_prefix("Heading"))
        .and_then(|v| v.parse::<u8>().ok());
    if old_heading != block.heading {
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
    if old.spacing != look.spacing {
        let mut attrs = String::new();
        if let Some(spacing) = para_old.and_then(|p| p.children().find(|n| n.has_tag_name((W, "spacing")))) {
            for attr in spacing
                .attributes()
                .filter(|v| v.namespace() == Some(W) && !matches!(v.name(), "line" | "lineRule"))
            {
                attrs.push_str(&format!(" w:{}=\"{}\"", attr.name(), x(attr.value())));
            }
        }
        if let Some(line) = look.spacing {
            attrs.push_str(&format!(" w:line=\"{line}\" w:lineRule=\"auto\""))
        }
        para.push((
            "spacing",
            if attrs.is_empty() {
                String::new()
            } else {
                format!("<w:spacing{attrs}/>")
            },
        ));
    }
    if old.align != look.align {
        para.push((
            "jc",
            look.align.map(|v| format!("<w:jc w:val=\"{v}\"/>")).unwrap_or_default(),
        ));
    }
    if old_heading != block.heading {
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
                    .map(|v| format!("<w:{key} w:val=\"{}\"/>", 2 * v))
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
