//! Read-only visual styles resolved from theme, styles and direct properties.
//! Kept separate from `Block` so untouched XML stays byte-for-byte identical.
use super::{has, privacy::Hidden, tree, xml, Node, Parts, W};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};

const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const MAX_STYLES: usize = 2000;
const MAX_DEPTH: usize = 16;

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Visuals {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<PageLook>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub normal: Option<Look>,
    /// The headings that have a style in this document. The others need their looks written with the words.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub headings: BTreeMap<u8, Look>,
    /// The levels whose style cannot be changed here. 0 is the usual text.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fixed: Vec<u8>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<Option<BlockLook>>,
    /// The rooms below and above two paragraphs are added. Usually only the larger one counts.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub added: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageLook {
    pub width_pt: f32,
    pub height_pt: f32,
    pub margin_pt: [f32; 4],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BorderLook {
    pub width_pt: f32,
    pub color: String,
    pub style: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Look {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strike: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caps: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub small_caps: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vert_align: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_pt: Option<f32>,
    /// Pairs of letters move together from this size on, and never at 0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kern_pt: Option<f32>,
    /// Room added between letters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spacing_pt: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub highlight: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shading: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<String>,
    /// The paragraph runs from right to left. Its "left" is then the side where the lines start.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rtl: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_height: Option<String>,
    /// The height of a line is the least one. Large letters get more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_least: Option<bool>,
    /// What decides where a page ends: the paragraph stays with the next one, its lines stay together, or its first
    /// and last line may stand alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keep_next: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keep_lines: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub widow: Option<bool>,
    /// No room between paragraphs of this style.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contextual: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space_before_pt: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space_after_pt: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indent_left_pt: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indent_right_pt: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indent_first_pt: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_top: Option<BorderLook>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_right: Option<BorderLook>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_bottom: Option<BorderLook>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_left: Option<BorderLook>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_space_pt: Option<f32>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockLook {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub para: Option<Look>,
    /// The paragraph's own fixed or minimum line height, unrounded for recovery copies.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_twips: Option<u16>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub runs: BTreeMap<usize, Look>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table: Option<TableLook>,
    /// A page break stands in this paragraph, so the page ends with it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub turns: bool,
    /// The paragraph holds nothing else, so it can go away with its page break.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub alone: bool,
    /// It is no paragraph but a table, or a box such as a cover page. A section can only end behind it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub apart: bool,
    /// Something of the block before it, such as a bookmark, goes on here. The two cannot be moved apart.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub tied: bool,
    /// The paragraph holds a picture that is not shown, and why.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unseen: Option<super::picture::Unseen>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TableLook {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub widths: Vec<f32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cells: Vec<Vec<CellLook>>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CellLook {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shading: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_top: Option<BorderLook>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_right: Option<BorderLook>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_bottom: Option<BorderLook>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_left: Option<BorderLook>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding_pt: Option<[f32; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub valign: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<Look>,
}

impl Look {
    fn over(&mut self, o: &Look) {
        macro_rules! take {
            ($($f:ident),* $(,)?) => {
                $(if o.$f.is_some() { self.$f.clone_from(&o.$f); })*
            };
        }
        take!(
            bold,
            italic,
            underline,
            strike,
            caps,
            small_caps,
            vert_align,
            font,
            size_pt,
            kern_pt,
            spacing_pt,
            color,
            highlight,
            shading,
            align,
            rtl,
            line_height,
            line_least,
            keep_next,
            keep_lines,
            widow,
            contextual,
            space_before_pt,
            space_after_pt,
            indent_left_pt,
            indent_right_pt,
            indent_first_pt,
            border_top,
            border_right,
            border_bottom,
            border_left,
            border_space_pt,
        );
    }
    fn opt(self) -> Option<Self> {
        (self != Self::default()).then_some(self)
    }
}

#[derive(Default)]
struct Theme {
    colors: HashMap<String, String>,
    map: HashMap<String, String>,
    major_font: Option<String>,
    minor_font: Option<String>,
}

impl Theme {
    fn read(parts: &Parts) -> Self {
        let mut t = Self::default();
        if has(parts, "word/settings.xml") {
            if let Ok(raw) = xml(parts, "word/settings.xml") {
                if raw.len() <= 1 << 20 {
                    if let Ok(doc) = tree(raw) {
                        if let Some(m) = doc
                            .root_element()
                            .children()
                            .find(|c| c.has_tag_name((W, "clrSchemeMapping")))
                        {
                            for a in m.attributes() {
                                t.map.insert(a.name().to_owned(), a.value().to_owned());
                            }
                        }
                    }
                }
            }
        }
        if has(parts, "word/theme/theme1.xml") {
            if let Ok(raw) = xml(parts, "word/theme/theme1.xml") {
                if raw.len() <= 1 << 20 {
                    if let Ok(doc) = tree(raw) {
                        for n in doc.descendants().filter(Node::is_element) {
                            if n.has_tag_name((A, "clrScheme")) {
                                for c in n.children().filter(Node::is_element) {
                                    let val = c.children().find_map(|s| {
                                        if s.has_tag_name((A, "srgbClr")) {
                                            s.attribute("val").and_then(clean_hex)
                                        } else if s.has_tag_name((A, "sysClr")) {
                                            s.attribute("lastClr").and_then(clean_hex)
                                        } else {
                                            None
                                        }
                                    });
                                    if let Some(hex) = val {
                                        t.colors.insert(c.tag_name().name().to_owned(), hex);
                                    }
                                }
                            } else if n.has_tag_name((A, "fontScheme")) {
                                for c in n.children().filter(Node::is_element) {
                                    let face = c
                                        .children()
                                        .find(|l| l.has_tag_name((A, "latin")))
                                        .and_then(|l| l.attribute("typeface"))
                                        .and_then(clean_font);
                                    if c.has_tag_name((A, "majorFont")) {
                                        t.major_font = face;
                                    } else if c.has_tag_name((A, "minorFont")) {
                                        t.minor_font = face;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        t
    }
    fn color(&self, name: &str) -> Option<String> {
        let mapped = match self.map.get(name).map(String::as_str).unwrap_or(name) {
            "t1" | "text1" => "dk1",
            "bg1" | "background1" => "lt1",
            "t2" | "text2" => "dk2",
            "bg2" | "background2" => "lt2",
            "hyperlink" => "hlink",
            "followedHyperlink" => "folHlink",
            other => other,
        };
        self.colors.get(mapped).cloned()
    }
    fn font(&self, name: &str) -> Option<String> {
        if name.starts_with("major") {
            self.major_font.clone()
        } else if name.starts_with("minor") {
            self.minor_font.clone()
        } else {
            None
        }
    }
    fn tint(&self, n: Node<'_, '_>, val_attr: &str, theme_attr: &str) -> Option<String> {
        n.attribute((W, val_attr))
            .and_then(clean_hex)
            .or_else(|| n.attribute((W, theme_attr)).and_then(|s| self.color(s)))
    }
    fn shade(&self, n: Node<'_, '_>) -> Option<String> {
        let fill = self.tint(n, "fill", "themeFill");
        let share = match n.attribute((W, "val")).unwrap_or("clear") {
            "solid" => 1.0,
            v => v
                .strip_prefix("pct")
                .and_then(|p| p.parse::<f64>().ok())
                .map_or(0.0, |p| (p / 100.0).clamp(0.0, 1.0)),
        };
        if share <= 0.0 {
            return fill;
        }
        let fg = parse_rgb(&self.tint(n, "color", "themeColor").unwrap_or_else(|| "000000".into()));
        let bg = parse_rgb(&fill.unwrap_or_else(|| "FFFFFF".into()));
        let out = [0, 1, 2].map(|i| (fg[i] as f64 * share + bg[i] as f64 * (1.0 - share)).round() as u8);
        Some(format!("{:02X}{:02X}{:02X}", out[0], out[1], out[2]))
    }
}

fn clean_hex(s: &str) -> Option<String> {
    (s.len() == 6 && s.bytes().all(|c| c.is_ascii_hexdigit())).then(|| s.to_ascii_uppercase())
}
fn parse_rgb(hex: &str) -> [u8; 3] {
    let b = hex.as_bytes();
    let byte = |i: usize| {
        std::str::from_utf8(&b[i..i + 2])
            .ok()
            .and_then(|s| u8::from_str_radix(s, 16).ok())
            .unwrap_or(0)
    };
    [byte(0), byte(2), byte(4)]
}
fn clean_font(s: &str) -> Option<String> {
    let trimmed = s.trim();
    (!trimmed.is_empty()
        && trimmed.len() <= 96
        && trimmed
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')))
    .then(|| trimmed.to_owned())
}
fn enabled(s: Option<&str>) -> bool {
    !matches!(s, Some("false" | "off" | "none" | "0"))
}
fn twips_pt(s: &str) -> Option<f32> {
    s.trim()
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite() && v.abs() < 1e6)
        .map(|v| (v / 20.0 * 100.0).round() / 100.0)
}
fn highlight_hex(name: &str) -> Option<&'static str> {
    Some(match name {
        "yellow" => "FFFF00",
        "green" => "00FF00",
        "cyan" => "00FFFF",
        "magenta" => "FF00FF",
        "blue" => "0000FF",
        "red" => "FF0000",
        "darkBlue" => "000080",
        "darkCyan" => "008080",
        "darkGreen" => "008000",
        "darkMagenta" => "800080",
        "darkRed" => "800000",
        "darkYellow" => "808000",
        "darkGray" => "808080",
        "lightGray" => "C0C0C0",
        "black" => "000000",
        "white" => "FFFFFF",
        _ => return None,
    })
}
fn border_look(n: Node<'_, '_>, theme: &Theme) -> Option<Option<BorderLook>> {
    let val = n.attribute((W, "val")).unwrap_or("none");
    if matches!(val, "nil" | "none") {
        return Some(None);
    }
    let sz = n
        .attribute((W, "sz"))
        .and_then(|s| s.parse::<f32>().ok())
        .unwrap_or(4.0);
    let width = (sz / 8.0).clamp(0.25, 12.0);
    let style = match val {
        "double" | "triple" | "thinThickSmallGap" | "thickThinSmallGap" | "thinThickMediumGap"
        | "thickThinMediumGap" => "double",
        "dotted" => "dotted",
        "dashed" | "dashSmallGap" | "dotDash" | "dotDotDash" => "dashed",
        _ => "solid",
    };
    let color = theme.tint(n, "color", "themeColor").unwrap_or_else(|| "000000".into());
    Some(Some(BorderLook {
        width_pt: if style == "double" { width * 3.0 } else { width },
        color,
        style: style.into(),
    }))
}

#[derive(Clone, Default)]
struct Borders {
    edges: [Option<Option<BorderLook>>; 6], // top, right, bottom, left, insideH, insideV
}
impl Borders {
    fn over(&mut self, o: &Self) {
        for (a, b) in self.edges.iter_mut().zip(&o.edges) {
            if b.is_some() {
                *a = b.clone();
            }
        }
    }
    fn read(n: Node<'_, '_>, theme: &Theme) -> Self {
        let mut out = Self::default();
        for c in n.children().filter(|c| c.tag_name().namespace() == Some(W)) {
            let idx = match c.tag_name().name() {
                "top" => 0,
                "right" | "end" => 1,
                "bottom" => 2,
                "left" | "start" => 3,
                "insideH" => 4,
                "insideV" => 5,
                _ => continue,
            };
            out.edges[idx] = border_look(c, theme);
        }
        out
    }
}

fn read_margins(n: Node<'_, '_>) -> [Option<f32>; 4] {
    let mut out = [None; 4];
    for c in n.children().filter(|c| c.tag_name().namespace() == Some(W)) {
        let idx = match c.tag_name().name() {
            "top" => 0,
            "right" | "end" => 1,
            "bottom" => 2,
            "left" | "start" => 3,
            _ => continue,
        };
        if let Some(pt) = c.attribute((W, "w")).and_then(twips_pt) {
            out[idx] = Some(pt.clamp(0.0, 72.0));
        }
    }
    out
}

fn read_rpr(n: Option<Node<'_, '_>>, theme: &Theme) -> Look {
    let mut look = Look::default();
    let Some(rpr) = n else { return look };
    for c in rpr.children().filter(|c| c.tag_name().namespace() == Some(W)) {
        let val = c.attribute((W, "val"));
        match c.tag_name().name() {
            "b" => look.bold = Some(enabled(val)),
            "i" => look.italic = Some(enabled(val)),
            "u" => look.underline = Some(enabled(val)),
            "strike" | "dstrike" => look.strike = Some(enabled(val)),
            "caps" => look.caps = Some(enabled(val)),
            "smallCaps" => look.small_caps = Some(enabled(val)),
            "vertAlign" => {
                look.vert_align = match val {
                    Some("superscript") => Some("super".into()),
                    Some("subscript") => Some("sub".into()),
                    _ => None,
                };
            }
            "rFonts" => {
                let face = c
                    .attribute((W, "asciiTheme"))
                    .or_else(|| c.attribute((W, "hAnsiTheme")))
                    .and_then(|s| theme.font(s))
                    .or_else(|| c.attribute((W, "ascii")).and_then(clean_font))
                    .or_else(|| c.attribute((W, "hAnsi")).and_then(clean_font))
                    .or_else(|| c.attribute((W, "cs")).and_then(clean_font))
                    .or_else(|| c.attribute((W, "eastAsia")).and_then(clean_font));
                if face.is_some() {
                    look.font = face;
                }
            }
            "sz" => {
                look.size_pt = val
                    .and_then(|v| v.parse::<f32>().ok())
                    .filter(|v| (2.0..=400.0).contains(v))
                    .map(|v| (v / 2.0 * 10.0).round() / 10.0);
            }
            "kern" => {
                let half = val.and_then(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite());
                look.kern_pt = Some(half.map_or(0.0, |v| (v / 2.0).clamp(0.0, 200.0)));
            }
            "spacing" => look.spacing_pt = val.and_then(twips_pt).map(|v| v.clamp(-50.0, 200.0)),
            "color" => {
                if let Some(hex) = theme.tint(c, "val", "themeColor") {
                    look.color = Some(hex);
                }
            }
            "highlight" => {
                if let Some(hex) = val.and_then(highlight_hex) {
                    look.highlight = Some(hex.into());
                }
            }
            "shd" => {
                if let Some(hex) = theme.shade(c) {
                    look.shading = Some(hex);
                }
            }
            _ => {}
        }
    }
    look
}

fn read_ppr(n: Option<Node<'_, '_>>, theme: &Theme) -> Look {
    let mut look = Look::default();
    let Some(ppr) = n else { return look };
    for c in ppr.children().filter(|c| c.tag_name().namespace() == Some(W)) {
        match c.tag_name().name() {
            "jc" => {
                if let Some(v) = c.attribute((W, "val")) {
                    look.align = match v {
                        "start" | "left" => Some("left".into()),
                        "end" | "right" => Some("right".into()),
                        "center" => Some("center".into()),
                        "both" | "distribute" => Some("both".into()),
                        _ => None,
                    };
                }
            }
            "bidi" => look.rtl = Some(enabled(c.attribute((W, "val")))),
            "keepNext" => look.keep_next = Some(enabled(c.attribute((W, "val")))),
            "keepLines" => look.keep_lines = Some(enabled(c.attribute((W, "val")))),
            "widowControl" => look.widow = Some(enabled(c.attribute((W, "val")))),
            "contextualSpacing" => look.contextual = Some(enabled(c.attribute((W, "val")))),
            "spacing" => {
                if let Some(v) = c.attribute((W, "before")).and_then(twips_pt) {
                    look.space_before_pt = Some(v.clamp(0.0, 200.0));
                }
                if let Some(v) = c.attribute((W, "after")).and_then(twips_pt) {
                    look.space_after_pt = Some(v.clamp(0.0, 200.0));
                }
                if let Some(line) = c.attribute((W, "line")).and_then(|v| v.parse::<f32>().ok()) {
                    if line.is_finite() && line > 0.0 {
                        let rule = c.attribute((W, "lineRule")).unwrap_or("auto");
                        if rule == "auto" {
                            let mult = (line / 240.0).clamp(0.5, 4.0);
                            look.line_height = Some(format!("{mult:.2}"));
                        } else {
                            let pt = ((line / 20.0 * 100.0).round() / 100.0).clamp(6.0, 180.0);
                            look.line_height = Some(format!("{pt:.1}pt"));
                        }
                        look.line_least = Some(rule == "atLeast");
                    }
                }
            }
            "ind" => {
                if let Some(v) = c
                    .attribute((W, "left"))
                    .or_else(|| c.attribute((W, "start")))
                    .and_then(twips_pt)
                {
                    look.indent_left_pt = Some(v.clamp(-72.0, 360.0));
                }
                if let Some(v) = c
                    .attribute((W, "right"))
                    .or_else(|| c.attribute((W, "end")))
                    .and_then(twips_pt)
                {
                    look.indent_right_pt = Some(v.clamp(-72.0, 360.0));
                }
                if let Some(v) = c.attribute((W, "firstLine")).and_then(twips_pt) {
                    look.indent_first_pt = Some(v.clamp(-180.0, 180.0));
                } else if let Some(v) = c.attribute((W, "hanging")).and_then(twips_pt) {
                    look.indent_first_pt = Some((-v).clamp(-180.0, 180.0));
                }
            }
            "shd" => {
                if let Some(hex) = theme.shade(c) {
                    look.shading = Some(hex);
                }
            }
            "pBdr" => {
                let b = Borders::read(c, theme);
                if let Some(Some(edge)) = b.edges[0].clone() {
                    look.border_top = Some(edge);
                }
                if let Some(Some(edge)) = b.edges[1].clone() {
                    look.border_right = Some(edge);
                }
                if let Some(Some(edge)) = b.edges[2].clone() {
                    look.border_bottom = Some(edge);
                }
                if let Some(Some(edge)) = b.edges[3].clone() {
                    look.border_left = Some(edge);
                }
                if let Some(sp) = c
                    .children()
                    .find_map(|e| e.attribute((W, "space")).and_then(|v| v.parse::<f32>().ok()))
                    .filter(|v| v.is_finite())
                {
                    look.border_space_pt = Some(sp.clamp(0.0, 31.0));
                }
            }
            _ => {}
        }
    }
    look
}

#[derive(Default)]
struct RawStyle {
    based_on: Option<String>,
    kind: String,
    look: Look,
    tbl_borders: Borders,
    tbl_pad: [Option<f32>; 4],
    cell_shading: Option<String>,
    first_row_look: Look,
    first_row_shading: Option<String>,
    first_row_borders: Borders,
}

#[derive(Default)]
struct Sheet {
    defaults: Look,
    default_para: Option<String>,
    default_table: Option<String>,
    styles: HashMap<String, RawStyle>,
}

impl Sheet {
    fn read(parts: &Parts, theme: &Theme) -> Self {
        let mut sheet = Self::default();
        if !has(parts, "word/styles.xml") {
            return sheet;
        }
        let Ok(raw) = xml(parts, "word/styles.xml") else {
            return sheet;
        };
        if raw.len() > 8 << 20 {
            return sheet;
        }
        let Ok(doc) = tree(raw) else {
            return sheet;
        };
        for node in doc.root_element().children().filter(Node::is_element) {
            if node.has_tag_name((W, "docDefaults")) {
                if let Some(rpr) = node
                    .children()
                    .find(|c| c.has_tag_name((W, "rPrDefault")))
                    .and_then(|c| c.children().find(|r| r.has_tag_name((W, "rPr"))))
                {
                    sheet.defaults.over(&read_rpr(Some(rpr), theme));
                }
                if let Some(ppr) = node
                    .children()
                    .find(|c| c.has_tag_name((W, "pPrDefault")))
                    .and_then(|c| c.children().find(|p| p.has_tag_name((W, "pPr"))))
                {
                    sheet.defaults.over(&read_ppr(Some(ppr), theme));
                }
            } else if node.has_tag_name((W, "style")) && sheet.styles.len() < MAX_STYLES {
                let Some(id) = node.attribute((W, "styleId")) else {
                    continue;
                };
                let kind = node.attribute((W, "type")).unwrap_or("").to_owned();
                if node.attribute((W, "default")).is_some_and(|v| enabled(Some(v))) {
                    if kind == "paragraph" {
                        sheet.default_para = Some(id.to_owned());
                    } else if kind == "table" {
                        sheet.default_table = Some(id.to_owned());
                    }
                }
                let mut st = RawStyle {
                    kind,
                    based_on: node
                        .children()
                        .find(|c| c.has_tag_name((W, "basedOn")))
                        .and_then(|c| c.attribute((W, "val")))
                        .map(str::to_owned),
                    ..Default::default()
                };
                st.look
                    .over(&read_ppr(node.children().find(|c| c.has_tag_name((W, "pPr"))), theme));
                st.look
                    .over(&read_rpr(node.children().find(|c| c.has_tag_name((W, "rPr"))), theme));
                if let Some(tpr) = node.children().find(|c| c.has_tag_name((W, "tblPr"))) {
                    if let Some(b) = tpr.children().find(|c| c.has_tag_name((W, "tblBorders"))) {
                        st.tbl_borders = Borders::read(b, theme);
                    }
                    if let Some(m) = tpr.children().find(|c| c.has_tag_name((W, "tblCellMar"))) {
                        st.tbl_pad = read_margins(m);
                    }
                }
                if let Some(tcpr) = node.children().find(|c| c.has_tag_name((W, "tcPr"))) {
                    st.cell_shading = tcpr
                        .children()
                        .find(|c| c.has_tag_name((W, "shd")))
                        .and_then(|s| theme.shade(s));
                }
                for tsp in node
                    .children()
                    .filter(|c| c.has_tag_name((W, "tblStylePr")) && c.attribute((W, "type")) == Some("firstRow"))
                {
                    st.first_row_look
                        .over(&read_rpr(tsp.children().find(|c| c.has_tag_name((W, "rPr"))), theme));
                    if let Some(tcpr) = tsp.children().find(|c| c.has_tag_name((W, "tcPr"))) {
                        st.first_row_shading = tcpr
                            .children()
                            .find(|c| c.has_tag_name((W, "shd")))
                            .and_then(|s| theme.shade(s));
                        if let Some(b) = tcpr.children().find(|c| c.has_tag_name((W, "tcBorders"))) {
                            st.first_row_borders = Borders::read(b, theme);
                        }
                    }
                }
                sheet.styles.insert(id.to_owned(), st);
            }
        }
        sheet
    }
    fn chain(&self, id: &str) -> Vec<&RawStyle> {
        let mut out = vec![];
        let mut seen = HashSet::new();
        let mut current = Some(id);
        while let Some(key) = current {
            if out.len() >= MAX_DEPTH || !seen.insert(key) {
                break;
            }
            if let Some(st) = self.styles.get(key) {
                out.push(st);
                current = st.based_on.as_deref();
            } else {
                break;
            }
        }
        out.reverse();
        out
    }
    fn resolve_para(&self, id: Option<&str>) -> Look {
        let mut look = self.defaults.clone();
        if let Some(target) = id.or(self.default_para.as_deref()) {
            for st in self.chain(target) {
                look.over(&st.look);
            }
        }
        look
    }
    /// A table's style stands below the styles of its paragraphs. The usual one counts only where it says something
    /// else than the defaults.
    fn in_table(&self, table: &Look) -> Look {
        let own = self.resolve_para(None);
        let mut look = own.clone();
        look.over(table);
        let differs = |a: Option<f32>, b: Option<f32>| a.is_some_and(|v| (v - b.unwrap_or(0.0)).abs() > 0.01);
        if differs(own.space_before_pt, self.defaults.space_before_pt) {
            look.space_before_pt = own.space_before_pt;
        }
        if differs(own.space_after_pt, self.defaults.space_after_pt) {
            look.space_after_pt = own.space_after_pt;
        }
        if own.line_height != self.defaults.line_height {
            (look.line_height, look.line_least) = (own.line_height, own.line_least);
        }
        look
    }
    fn styled(&self, table: &Look, id: Option<&str>) -> Look {
        let Some(id) = id.filter(|id| Some(*id) != self.default_para.as_deref()) else {
            return self.in_table(table);
        };
        let mut look = self.defaults.clone();
        look.over(table);
        for st in self.chain(id) {
            look.over(&st.look);
        }
        look
    }
    fn resolve_run(&self, base: &Look, rstyle: Option<&str>) -> Look {
        let mut look = base.clone();
        if let Some(target) = rstyle {
            for st in self.chain(target) {
                if st.kind == "character" {
                    look.over(&st.look);
                }
            }
        }
        look
    }
}

fn page_look(parts: &Parts, body: Node<'_, '_>, doc_root: Node<'_, '_>) -> Option<PageLook> {
    let section = body
        .descendants()
        .find(|n| n.has_tag_name((W, "sectPr")) && n.parent() == Some(body));
    let mut width_pt = 595.3f32;
    let mut height_pt = 841.9f32;
    let mut margin_pt = [72.0f32; 4];
    if let Some(s) = section {
        if let Some(pg) = s.children().find(|n| n.has_tag_name((W, "pgSz"))) {
            if let (Some(w), Some(h)) = (
                pg.attribute((W, "w")).and_then(twips_pt),
                pg.attribute((W, "h")).and_then(twips_pt),
            ) {
                if w > 72.0 && h > 72.0 {
                    width_pt = w;
                    height_pt = h;
                }
            }
        }
        if let Some(m) = s.children().find(|n| n.has_tag_name((W, "pgMar"))) {
            let side = |k: &str| m.attribute((W, k)).and_then(twips_pt).map(|v| v.clamp(0.0, 200.0));
            margin_pt = [
                side("top").unwrap_or(72.0),
                side("right").unwrap_or(72.0),
                side("bottom").unwrap_or(72.0),
                side("left").unwrap_or(72.0),
            ];
        }
    }
    let show_bg = has(parts, "word/settings.xml")
        && xml(parts, "word/settings.xml")
            .ok()
            .and_then(|raw| tree(raw).ok())
            .is_some_and(|doc| {
                doc.root_element()
                    .children()
                    .find(|n| n.has_tag_name((W, "displayBackgroundShape")))
                    .is_some_and(|n| enabled(n.attribute((W, "val"))))
            });
    let background = show_bg
        .then(|| {
            doc_root
                .children()
                .find(|n| n.has_tag_name((W, "background")))
                .and_then(|n| n.attribute((W, "color")))
                .and_then(clean_hex)
        })
        .flatten();
    Some(PageLook {
        width_pt,
        height_pt,
        margin_pt,
        background,
    })
}

fn table_look(tbl: Node<'_, '_>, sheet: &Sheet, theme: &Theme, hidden: &Hidden) -> Option<TableLook> {
    let tpr = tbl.children().find(|c| c.has_tag_name((W, "tblPr")));
    let style_id = tpr
        .and_then(|t| t.children().find(|c| c.has_tag_name((W, "tblStyle"))))
        .and_then(|s| s.attribute((W, "val")))
        .or(sheet.default_table.as_deref());
    let mut borders = Borders::default();
    let mut default_pad = [Some(0.0), Some(5.4), Some(0.0), Some(5.4)];
    let mut table_look = Look::default();
    let mut default_shade = None;
    let mut first_row_look = Look::default();
    let mut first_row_shade = None;
    let mut first_row_borders = Borders::default();
    if let Some(id) = style_id {
        for st in sheet.chain(id) {
            borders.over(&st.tbl_borders);
            for (d, s) in default_pad.iter_mut().zip(&st.tbl_pad) {
                if s.is_some() {
                    *d = *s;
                }
            }
            if st.cell_shading.is_some() {
                default_shade.clone_from(&st.cell_shading);
            }
            table_look.over(&st.look);
            first_row_look.over(&st.first_row_look);
            if st.first_row_shading.is_some() {
                first_row_shade.clone_from(&st.first_row_shading);
            }
            first_row_borders.over(&st.first_row_borders);
        }
    }
    if let Some(t) = tpr {
        if let Some(b) = t.children().find(|c| c.has_tag_name((W, "tblBorders"))) {
            borders.over(&Borders::read(b, theme));
        }
        if let Some(m) = t.children().find(|c| c.has_tag_name((W, "tblCellMar"))) {
            let m = read_margins(m);
            for (d, s) in default_pad.iter_mut().zip(&m) {
                if s.is_some() {
                    *d = *s;
                }
            }
        }
    }
    let cols: Vec<f32> = tbl
        .children()
        .find(|c| c.has_tag_name((W, "tblGrid")))
        .into_iter()
        .flat_map(|g| g.children())
        .filter_map(|c| c.attribute((W, "w")).and_then(|v| v.parse::<f32>().ok()))
        .filter(|v| v.is_finite() && *v > 0.0)
        .collect();
    let total: f32 = cols.iter().sum();
    let widths: Vec<f32> = if total > 0.0 {
        cols.into_iter()
            .map(|w| (w * 100.0 / total * 10.0).round() / 10.0)
            .collect()
    } else {
        vec![]
    };
    let rows: Vec<_> = tbl.children().filter(|c| c.has_tag_name((W, "tr"))).collect();
    let mut cells_out = Vec::with_capacity(rows.len());
    for (r_idx, tr) in rows.iter().enumerate() {
        let is_header = r_idx == 0
            && tr
                .children()
                .find(|c| c.has_tag_name((W, "trPr")))
                .is_some_and(|tp| tp.children().any(|c| c.has_tag_name((W, "tblHeader"))));
        let tcs: Vec<_> = tr.children().filter(|c| c.has_tag_name((W, "tc"))).collect();
        let mut row_out = Vec::with_capacity(tcs.len());
        for (c_idx, tc) in tcs.iter().enumerate() {
            let tcpr = tc.children().find(|c| c.has_tag_name((W, "tcPr")));
            let mut cb = Borders::default();
            cb.edges[0] = if r_idx == 0 {
                borders.edges[0].clone()
            } else {
                borders.edges[4].clone().or_else(|| borders.edges[0].clone())
            };
            cb.edges[2] = if r_idx + 1 == rows.len() {
                borders.edges[2].clone()
            } else {
                borders.edges[4].clone().or_else(|| borders.edges[2].clone())
            };
            cb.edges[3] = if c_idx == 0 {
                borders.edges[3].clone()
            } else {
                borders.edges[5].clone().or_else(|| borders.edges[3].clone())
            };
            cb.edges[1] = if c_idx + 1 == tcs.len() {
                borders.edges[1].clone()
            } else {
                borders.edges[5].clone().or_else(|| borders.edges[1].clone())
            };
            if is_header {
                cb.over(&first_row_borders);
            }
            let mut shading = if is_header {
                first_row_shade.clone().or_else(|| default_shade.clone())
            } else {
                default_shade.clone()
            };
            let mut pad = default_pad;
            let mut valign = None;
            if let Some(p) = tcpr {
                if let Some(s) = p.children().find(|c| c.has_tag_name((W, "shd"))) {
                    if let Some(hex) = theme.shade(s) {
                        shading = Some(hex);
                    }
                }
                if let Some(b) = p.children().find(|c| c.has_tag_name((W, "tcBorders"))) {
                    cb.over(&Borders::read(b, theme));
                }
                if let Some(m) = p.children().find(|c| c.has_tag_name((W, "tcMar"))) {
                    let m = read_margins(m);
                    for (d, s) in pad.iter_mut().zip(&m) {
                        if s.is_some() {
                            *d = *s;
                        }
                    }
                }
                valign = p
                    .children()
                    .find(|c| c.has_tag_name((W, "vAlign")))
                    .and_then(|v| v.attribute((W, "val")))
                    .and_then(|v| match v {
                        "top" => Some("top".into()),
                        "center" => Some("middle".into()),
                        "bottom" => Some("bottom".into()),
                        _ => None,
                    });
            }
            let mut beneath = table_look.clone();
            if is_header {
                beneath.over(&first_row_look);
            }
            let mut text_look = sheet.in_table(&beneath);
            if !hidden.contains(*tc) {
                if let Some(p) = tc.children().find(|c| c.has_tag_name((W, "p"))) {
                    if let Some(ppr) = p.children().find(|c| c.has_tag_name((W, "pPr"))) {
                        let pstyle = ppr
                            .children()
                            .find(|c| c.has_tag_name((W, "pStyle")))
                            .and_then(|c| c.attribute((W, "val")));
                        if pstyle.is_some() {
                            text_look = sheet.styled(&beneath, pstyle);
                        }
                        text_look.over(&read_ppr(Some(ppr), theme));
                    }
                    if let Some(r) = p.children().find(|c| c.has_tag_name((W, "r")) && !hidden.contains(*c)) {
                        let rpr = r.children().find(|c| c.has_tag_name((W, "rPr")));
                        let rstyle = rpr
                            .and_then(|rp| rp.children().find(|c| c.has_tag_name((W, "rStyle"))))
                            .and_then(|c| c.attribute((W, "val")));
                        text_look = sheet.resolve_run(&text_look, rstyle);
                        text_look.over(&read_rpr(rpr, theme));
                    }
                }
            }
            let span = tcpr
                .and_then(|p| p.children().find(|c| c.has_tag_name((W, "gridSpan"))))
                .and_then(|s| s.attribute((W, "val")))
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(1)
                .clamp(1, 16);
            row_out.push(CellLook {
                shading,
                border_top: cb.edges[0].clone().flatten(),
                border_right: cb.edges[1].clone().flatten(),
                border_bottom: cb.edges[2].clone().flatten(),
                border_left: cb.edges[3].clone().flatten(),
                padding_pt: Some([
                    pad[0].unwrap_or(0.0),
                    pad[1].unwrap_or(5.4),
                    pad[2].unwrap_or(0.0),
                    pad[3].unwrap_or(5.4),
                ]),
                valign,
                text: text_look.opt(),
            });
            for _ in 1..span {
                row_out.push(CellLook::default());
            }
        }
        cells_out.push(row_out);
    }
    Some(TableLook {
        widths,
        cells: cells_out,
    })
}

fn block_look(n: Node<'_, '_>, sheet: &Sheet, theme: &Theme, hidden: &Hidden) -> Option<BlockLook> {
    if !n.has_tag_name((W, "p")) {
        let shown = n.has_tag_name((W, "tbl")) && !hidden.contains(n);
        return Some(BlockLook {
            table: shown.then(|| table_look(n, sheet, theme, hidden)).flatten(),
            apart: true,
            ..Default::default()
        });
    }
    if hidden.contains(n) {
        return None;
    }
    let ppr = n.children().find(|c| c.has_tag_name((W, "pPr")));
    let pstyle = ppr
        .and_then(|p| p.children().find(|c| c.has_tag_name((W, "pStyle"))))
        .and_then(|c| c.attribute((W, "val")));
    let line_twips = ppr
        .and_then(|p| p.children().find(|c| c.has_tag_name((W, "spacing"))))
        .filter(|c| c.attribute((W, "lineRule")).unwrap_or("auto") != "auto")
        .and_then(|c| c.attribute((W, "line"))?.parse().ok());
    let mut para = sheet.resolve_para(pstyle);
    para.over(&read_ppr(ppr, theme));
    let mut runs = BTreeMap::new();
    for child in n.children().filter(Node::is_element) {
        let iter: Vec<Node<'_, '_>> = if child.has_tag_name((W, "hyperlink")) {
            child.children().filter(|r| r.has_tag_name((W, "r"))).collect()
        } else if child.has_tag_name((W, "r")) {
            vec![child]
        } else {
            continue;
        };
        for r in iter {
            if hidden.contains(r) {
                continue;
            }
            let rpr = r.children().find(|c| c.has_tag_name((W, "rPr")));
            let rstyle = rpr
                .and_then(|rp| rp.children().find(|c| c.has_tag_name((W, "rStyle"))))
                .and_then(|c| c.attribute((W, "val")));
            let mut rl = sheet.resolve_run(&para, rstyle);
            rl.over(&read_rpr(rpr, theme));
            if let Some(opt) = rl.opt() {
                runs.insert(r.range().start, opt);
            }
        }
    }
    // If paragraph has a single non-empty run, reflect its run-level look in `para`
    // only for font/size/color/weight/style so paragraph-level fallback matches.
    if let Some(first_run) = ppr
        .and_then(|p| p.children().find(|c| c.has_tag_name((W, "rPr"))))
        .map(|rp| read_rpr(Some(rp), theme))
    {
        para.over(&first_run);
    }
    Some(BlockLook {
        para: para.opt(),
        line_twips,
        runs,
        table: None,
        turns: n.descendants().any(|b| turns(b) && !hidden.contains(b)),
        alone: only_turns(n),
        apart: false,
        tied: false,
        unseen: None,
    })
}

fn turns(n: Node<'_, '_>) -> bool {
    n.has_tag_name((W, "br")) && n.attribute((W, "type")) == Some("page")
}
/// A paragraph that holds a page break and nothing else. It can go away without the loss of a word.
pub(super) fn only_turns(n: Node<'_, '_>) -> bool {
    let known = |c: Node<'_, '_>| {
        turns(c)
            || ["pPr", "r", "lastRenderedPageBreak"]
                .iter()
                .any(|name| c.has_tag_name((W, *name)))
            || c.ancestors()
                .any(|a| a.has_tag_name((W, "rPr")) || a.has_tag_name((W, "pPr")))
    };
    n.has_tag_name((W, "p"))
        && n.descendants().any(turns)
        && n.descendants().skip(1).filter(Node::is_element).all(known)
        && !n.descendants().any(|c| c.has_tag_name((W, "sectPr")))
}
fn added(parts: &Parts) -> bool {
    let name = "word/settings.xml";
    let Some(raw) = has(parts, name).then(|| xml(parts, name).ok()).flatten() else {
        return false;
    };
    let Some(doc) = (raw.len() <= 1 << 20).then(|| tree(raw).ok()).flatten() else {
        return false;
    };
    let found = doc
        .descendants()
        .find(|n| n.has_tag_name((W, "doNotUseHTMLParagraphAutoSpacing")));
    found.is_some_and(|n| enabled(n.attribute((W, "val"))))
}
pub(super) fn read(parts: &Parts, body: Node<'_, '_>, doc_root: Node<'_, '_>, hidden: &Hidden) -> Visuals {
    let theme = Theme::read(parts);
    let sheet = Sheet::read(parts, &theme);
    let page = page_look(parts, body, doc_root);
    let normal = sheet.resolve_para(None).opt();
    let blocks: Vec<_> = body
        .children()
        .filter(super::paragraph)
        .take(10000)
        .zip(super::order::tied(body))
        .map(|(n, tied)| match block_look(n, &sheet, &theme, hidden) {
            Some(look) => Some(BlockLook { tied, ..look }),
            None => tied.then(|| BlockLook {
                tied,
                ..Default::default()
            }),
        })
        .collect();
    let headings = (1..=9)
        .filter_map(|level| {
            let id = format!("Heading{level}");
            let known = sheet.styles.contains_key(&id);
            known.then(|| (level, sheet.resolve_para(Some(&id))))
        })
        .collect();
    Visuals {
        page,
        normal,
        headings,
        fixed: super::styling::fixed(parts).unwrap_or_else(|_| (0..=9).collect()),
        blocks,
        added: added(parts),
    }
}
