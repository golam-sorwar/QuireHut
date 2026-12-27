//! Extend the original style tables without reassigning existing indices.
use super::*;
#[derive(Debug, Default, Clone, PartialEq, Eq, Hash, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Style {
    bold: Option<bool>,
    italic: Option<bool>,
    wrap: Option<bool>,
    colour: Option<String>,
    fill: Option<String>,
    align: Option<String>,
    format: Option<String>,
    size: Option<u8>,
    font: Option<String>,
    border: Option<bool>,
    underline: Option<bool>,
    strike: Option<bool>,
    valign: Option<String>,
    decimals: Option<u8>,
    symbol: Option<String>,
    /// Start from the workbook's normal style instead of the cell's own.
    reset: Option<bool>,
}
/// The Excel code for a number format. Used on screen and in the saved copy, so both show the same.
pub(crate) fn number_code(format: &str, decimals: Option<u8>, symbol: Option<&str>) -> Result<String> {
    let places = decimals.unwrap_or(2);
    if places > 10 || symbol.is_some_and(|s| !matches!(s, "$" | "€" | "£" | "¥")) {
        return Err(FfError::invalid("Choose a supported number format."));
    }
    let point = if places == 0 { "" } else { "." };
    let digits = format!("{point}{}", "0".repeat(places.into()));
    Ok(match format {
        "general" => "General".into(),
        "date" => "yyyy-mm-dd".into(),
        "number" => format!("#,##0{digits}"),
        "percent" => format!("0{digits}%"),
        "currency" => format!("\"{}\"#,##0{digits}", symbol.unwrap_or("$")),
        _ => return Err(FfError::invalid("Choose a supported number format.")),
    })
}
fn rgb(text: &str) -> Result<&str> {
    text.strip_prefix('#')
        .filter(|v| v.len() == 6 && v.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(invalid)
}
#[derive(Default)]
struct List {
    original: Vec<String>,
    extra: Vec<String>,
}
impl List {
    fn new(src: &str, root: El, name: &str, element: &'static str) -> Result<Self> {
        let node = root.kid(name).ok_or_else(unsupported)?;
        let original: Vec<_> = node.kids(element).map(|child| src[child.range()].to_owned()).collect();
        if original.len() > 65_536 || original.is_empty() {
            return Err(unsupported());
        }
        Ok(Self {
            original,
            extra: vec![],
        })
    }
    fn push(&mut self, xml: String) -> Result<String> {
        let idx = self.original.len() + self.extra.len();
        if idx >= 65_490 || xml.len() > 8192 {
            return Err(large());
        }
        self.extra.push(xml);
        Ok(idx.to_string())
    }
    fn update(&self, src: &str, root: El, tag: &str) -> Result<Option<(std::ops::Range<usize>, String)>> {
        if self.extra.is_empty() {
            return Ok(None);
        }
        let node = root.kid(tag).ok_or_else(unsupported)?;
        let count = (self.original.len() + self.extra.len()).to_string();
        Ok(Some((
            node.range(),
            append_to(src, node, &self.extra.concat(), &[("count", Some(count))])?,
        )))
    }
}
#[derive(Default)]
pub(crate) struct Styles<'a> {
    src: Option<&'a str>,
    fonts: List,
    fills: List,
    borders: List,
    xf: List,
    /// Number formats the workbook did not have, each with its new identifier.
    codes: Vec<(String, usize)>,
    next_code: usize,
    made: HashMap<(usize, Style), usize>,
}
impl<'a> Styles<'a> {
    pub fn new(src: Option<&'a str>) -> Result<Self> {
        let Some(s) = src else { return Ok(Self::default()) };
        let doc = tree(s)?;
        let root = doc.root_element();
        if root.lookup_namespace_uri(None) != Some(NS) {
            return Err(unsupported());
        }
        // Identifiers below 164 belong to Excel.
        let used = root.kid("numFmts").into_iter().flat_map(|n| n.kids("numFmt"));
        let last = used
            .filter_map(|n| n.at("numFmtId")?.parse::<usize>().ok())
            .fold(163, usize::max);
        if last > 60_000 {
            return Err(unsupported());
        }
        Ok(Self {
            src,
            codes: vec![],
            next_code: last + 1,
            fonts: List::new(s, root, "fonts", "font")?,
            fills: List::new(s, root, "fills", "fill")?,
            borders: List::new(s, root, "borders", "border")?,
            xf: List::new(s, root, "cellXfs", "xf")?,
            made: HashMap::new(),
        })
    }
    fn font(&mut self, base: usize, style: &Style) -> Result<String> {
        let orig = self.fonts.original.get(base).ok_or_else(unsupported)?;
        if orig.len() > 8192 {
            return Err(large());
        }
        let doc = tree(orig)?;
        let root = doc.root_element();
        let mut xml = String::from("<font>");
        for n in root.children().filter(roxmltree::Node::is_element) {
            let changed = match n.tag_name().name() {
                "b" => style.bold.is_some(),
                "i" => style.italic.is_some(),
                "u" => style.underline.is_some(),
                "strike" => style.strike.is_some(),
                "color" => style.colour.is_some(),
                "name" | "scheme" => style.font.is_some(),
                "sz" => style.size.is_some(),
                _ => false,
            };
            if !changed {
                xml.push_str(&orig[n.range()]);
            }
        }
        if style.bold == Some(true) {
            xml.push_str("<b/>")
        }
        if style.italic == Some(true) {
            xml.push_str("<i/>")
        }
        if style.underline == Some(true) {
            xml.push_str("<u/>")
        }
        if style.strike == Some(true) {
            xml.push_str("<strike/>")
        }
        if let Some(v) = style.colour.as_deref().filter(|v| *v != "auto") {
            xml.push_str(&format!(r#"<color rgb="FF{}"/>"#, rgb(v)?));
        }
        if let Some(n) = style.size {
            if !(6..=96).contains(&n) {
                return Err(invalid());
            }
            xml.push_str(&format!(r#"<sz val="{n}"/>"#));
        }
        if let Some(name) = &style.font {
            if name.is_empty() || name.len() > 64 {
                return Err(invalid());
            }
            xml.push_str(&format!(r#"<name val="{}"/>"#, x(name)));
        }
        xml.push_str("</font>");
        self.fonts.push(xml)
    }
    fn number(&mut self, s: &Style, format: &str) -> Result<usize> {
        let code = number_code(format, s.decimals, s.symbol.as_deref())?;
        let known = match (format, s.decimals.unwrap_or(2), s.symbol.as_deref().unwrap_or("$")) {
            ("general", ..) => Some(0),
            ("date", ..) => Some(14),
            ("number", 0, _) => Some(3),
            ("number", 2, _) => Some(4),
            ("percent", 0, _) => Some(9),
            ("percent", 2, _) => Some(10),
            ("currency", 2, "$") => Some(7),
            _ => None,
        };
        if let Some(id) = known.or_else(|| self.codes.iter().find(|(c, _)| *c == code).map(|(_, id)| *id)) {
            return Ok(id);
        }
        let id = self.next_code;
        self.next_code += 1;
        self.codes.push((code, id));
        Ok(id)
    }
    pub fn add(&mut self, base: usize, s: &Style) -> Result<usize> {
        let base = if s.reset == Some(true) { 0 } else { base };
        let key = (base, s.clone());
        if let Some(i) = self.made.get(&key) {
            return Ok(*i);
        }
        if self.made.len() >= 1024 {
            return Err(large());
        }
        let orig = self.xf.original.get(base).ok_or_else(unsupported)?;
        if orig.len() > 8192 {
            return Err(large());
        }
        let text = orig.clone();
        let doc = tree(&text)?;
        let root = doc.root_element();
        let mut attrs = vec![];
        if s.bold.is_some()
            || s.italic.is_some()
            || s.underline.is_some()
            || s.strike.is_some()
            || s.colour.is_some()
            || s.font.is_some()
            || s.size.is_some()
        {
            let id = self.font(root.at("fontId").unwrap_or("0").parse().map_err(|_| invalid())?, s)?;
            attrs.extend([("fontId", Some(id)), ("applyFont", Some("1".into()))]);
        }
        if let Some(fill) = &s.fill {
            let id = if fill == "none" {
                "0".into()
            } else {
                self.fills.push(format!(
                    r#"<fill><patternFill patternType="solid"><fgColor rgb="FF{}"/><bgColor indexed="64"/></patternFill></fill>"#,
                    rgb(fill)?
                ))?
            };
            attrs.extend([("fillId", Some(id)), ("applyFill", Some("1".into()))]);
        }
        if let Some(b) = s.border {
            let id = if b {
                self.borders.push(r#"<border><left style="thin"/><right style="thin"/><top style="thin"/><bottom style="thin"/><diagonal/></border>"#.into())?
            } else {
                "0".into()
            };
            attrs.extend([("borderId", Some(id)), ("applyBorder", Some("1".into()))]);
        }
        if let Some(fmt) = &s.format {
            let code = self.number(s, fmt)?;
            attrs.extend([
                ("numFmtId", Some(code.to_string())),
                ("applyNumberFormat", Some("1".into())),
            ]);
        }
        let mut body = String::new();
        let alignment = s.align.is_some() || s.valign.is_some() || s.wrap.is_some();
        if alignment {
            attrs.push(("applyAlignment", Some("1".into())));
            let mut props = vec![];
            if let Some(dir) = &s.align {
                if !matches!(dir.as_str(), "left" | "right" | "center") {
                    return Err(invalid());
                }
                props.push(("horizontal", Some(dir.clone())));
            }
            if let Some(at) = &s.valign {
                if !matches!(at.as_str(), "top" | "center" | "bottom") {
                    return Err(invalid());
                }
                props.push(("vertical", Some(at.clone())));
            }
            if let Some(v) = s.wrap {
                props.push(("wrapText", Some(u8::from(v).to_string())));
            }
            let empty = tree("<alignment/>")?;
            body = if let Some(a) = root.kid("alignment") {
                opening(&text, a, &props)?
            } else {
                opening("<alignment/>", empty.root_element(), &props)?
            };
            body.push_str("</alignment>");
        }
        for n in root.children().filter(roxmltree::Node::is_element) {
            if !(alignment && n.is("alignment")) {
                body.push_str(&text[n.range()]);
            }
        }
        let id = self.xf.original.len() + self.xf.extra.len();
        self.xf.push(format!("{}{body}</xf>", opening(&text, root, &attrs)?))?;
        self.made.insert(key, id);
        Ok(id)
    }
    pub fn finish(self) -> Result<Option<String>> {
        let Some(src) = self.src else { return Ok(None) };
        let d = tree(src)?;
        let root = d.root_element();
        let mut changes = vec![];
        for (list, tag) in [
            (&self.fonts, "fonts"),
            (&self.fills, "fills"),
            (&self.borders, "borders"),
            (&self.xf, "cellXfs"),
        ] {
            if let Some(item) = list.update(src, root, tag)? {
                changes.push(item)
            }
        }
        if !self.codes.is_empty() {
            let extra: String = self
                .codes
                .iter()
                .map(|(code, id)| format!(r#"<numFmt numFmtId="{id}" formatCode="{}"/>"#, x(code)))
                .collect();
            if let Some(node) = root.kid("numFmts") {
                let count = (node.kids("numFmt").count() + self.codes.len()).to_string();
                changes.push((node.range(), append_to(src, node, &extra, &[("count", Some(count))])?));
            } else {
                // The format list comes before every other part of the style sheet.
                let at = root.first_element_child().ok_or_else(unsupported)?.range().start;
                changes.push((
                    at..at,
                    format!(r#"<numFmts count="{}">{extra}</numFmts>"#, self.codes.len()),
                ));
            }
        }
        patch(src, changes).map(Some)
    }
}

impl Style {
    pub(super) fn date() -> Self {
        Self {
            format: Some("date".into()),
            ..Self::default()
        }
    }
}
