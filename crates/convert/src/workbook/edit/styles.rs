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
        Ok(Self {
            src,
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
        if let Some(v) = &style.colour {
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
    pub fn add(&mut self, base: usize, s: &Style) -> Result<usize> {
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
        if s.bold.is_some() || s.italic.is_some() || s.colour.is_some() || s.font.is_some() || s.size.is_some() {
            let id = self.font(root.at("fontId").unwrap_or("0").parse().map_err(|_| invalid())?, s)?;
            attrs.extend([("fontId", Some(id)), ("applyFont", Some("1".into()))]);
        }
        if let Some(fill) = &s.fill {
            let id=self.fills.push(format!(r#"<fill><patternFill patternType="solid"><fgColor rgb="FF{}"/><bgColor indexed="64"/></patternFill></fill>"#,rgb(fill)?))?;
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
            let code = match fmt.as_str() {
                "general" => 0,
                "number" => 4,
                "currency" => 7,
                "percent" => 10,
                "date" => 14,
                _ => return Err(invalid()),
            };
            attrs.extend([
                ("numFmtId", Some(code.to_string())),
                ("applyNumberFormat", Some("1".into())),
            ]);
        }
        let mut body = String::new();
        let alignment = s.align.is_some() || s.wrap.is_some();
        if alignment {
            attrs.push(("applyAlignment", Some("1".into())));
            let mut props = vec![];
            if let Some(dir) = &s.align {
                if !matches!(dir.as_str(), "left" | "right" | "center") {
                    return Err(invalid());
                }
                props.push(("horizontal", Some(dir.clone())));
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
