//! Extend the original style tables without reassigning existing indices.
use super::*;
use crate::ooxml::HEAD;
#[derive(Debug, Default, Clone, PartialEq, Eq, Hash, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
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
    /// One line each, such as `thin #000000` or `none`. A side that is not named keeps its line.
    border_top: Option<String>,
    border_right: Option<String>,
    border_bottom: Option<String>,
    border_left: Option<String>,
    /// Degrees from -90 to 90, or 255 for letters under one another.
    turn: Option<i32>,
    /// Whether a yes or no is shown as a tick box.
    tick: Option<bool>,
    underline: Option<bool>,
    strike: Option<bool>,
    valign: Option<String>,
    /// Whether the cell stays closed when the sheet is protected.
    locked: Option<bool>,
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
const BAGS: &str = "http://schemas.microsoft.com/office/spreadsheetml/2022/featurepropertybag";
const TICK: &str = "{C7286773-470A-42A8-94C5-96B5CB345126}";
/// The part that says what the additions to formats are, with a tick box among them, and the number of that addition.
fn ticked(old: Option<&str>) -> Result<(String, usize)> {
    let fresh = format!(r#"{HEAD}<FeaturePropertyBags xmlns="{BAGS}"></FeaturePropertyBags>"#);
    let src = old.unwrap_or(&fresh);
    let doc = tree(src)?;
    let root = doc.root_element();
    if root.lookup_namespace_uri(None) != Some(BAGS) || !root.is("FeaturePropertyBags") {
        return Err(unsupported());
    }
    let known = crate::builtin::xlsx::ticks(root);
    if let Some(i) = known.iter().position(|t| *t) {
        return Ok((src.to_owned(), i));
    }
    let n = root.kids("bag").count();
    let mut extra = format!(
        r#"<bag type="Checkbox"/><bag type="XFControls"><bagId k="CellControl">{n}</bagId></bag><bag type="XFComplement"><bagId k="XFControls">{}</bagId></bag>"#,
        n + 1
    );
    let mut changes = vec![];
    let list = root.kids("bag").find(|b| b.at("type") == Some("XFComplements"));
    if let Some(list) = list {
        let list = list
            .kids("a")
            .find(|a| a.at("k") == Some("MappedFeaturePropertyBags"))
            .ok_or_else(unsupported)?;
        let end = list.range().end;
        let end = src[..end]
            .rfind("</")
            .filter(|at| *at > list.range().start)
            .ok_or_else(unsupported)?;
        changes.push((end..end, format!("<bagId>{}</bagId>", n + 2)));
    } else {
        extra.push_str(&format!(
            r#"<bag type="XFComplements" extRef="XFComplementsMapperExtRef"><a k="MappedFeaturePropertyBags"><bagId>{}</bagId></a></bag>"#,
            n + 2
        ));
    }
    let end = src[..root.range().end].rfind("</").ok_or_else(unsupported)?;
    changes.push((end..end, extra));
    Ok((patch(src, changes)?, known.len()))
}
/// What a workbook has besides its formats when cells of it are tick boxes.
pub(crate) struct Bag {
    /// Where the part is, or will be.
    pub path: String,
    /// The part as it is in the file.
    pub old: Option<String>,
}
impl Bag {
    pub fn beside(workbook: &str) -> Self {
        let folder = workbook.rfind('/').map_or("", |i| &workbook[..=i]);
        Self {
            path: format!("{folder}featurePropertyBag/featurePropertyBag.xml"),
            old: None,
        }
    }
    /// The parts to write, after the list of kinds and the relations of the workbook were given.
    pub fn parts(&self, text: String, kinds: &str, rels: &str) -> Result<Vec<String>> {
        if self.old.is_some() {
            return Ok(vec![text]);
        }
        let doc = tree(kinds)?;
        let root = doc.root_element();
        let item = format!(
            r#"<Override PartName="/{}" ContentType="application/vnd.ms-excel.featurepropertybag+xml"/>"#,
            self.path
        );
        let kinds = patch(kinds, vec![(root.range(), append_to(kinds, root, &item, &[])?)])?;
        let doc = tree(rels)?;
        let root = doc.root_element();
        let taken = |id: &str| root.kids("Relationship").any(|r| r.at("Id") == Some(id));
        let id = (1..)
            .map(|n| format!("rQh{n}"))
            .find(|id| !taken(id))
            .ok_or_else(unsupported)?;
        let item = format!(
            r#"<Relationship Id="{id}" Type="http://schemas.microsoft.com/office/2022/11/relationships/FeaturePropertyBag" Target="/{}"/>"#,
            self.path
        );
        let rels = patch(rels, vec![(root.range(), append_to(rels, root, &item, &[])?)])?;
        Ok(vec![text, kinds, rels])
    }
}
#[derive(Default)]
pub(crate) struct Styles<'a> {
    src: Option<&'a str>,
    /// What the workbook says about additions to formats, and the number of the one for tick boxes once it is used.
    additions: Option<String>,
    tick: Option<usize>,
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
    /// Formats that are only looked at. Ones that can't be read leave every cell of a protected sheet locked.
    pub fn known(src: Option<&'a str>) -> Self {
        Self {
            src: None,
            ..Self::new(src).unwrap_or_default()
        }
    }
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
            additions: None,
            tick: None,
            codes: vec![],
            next_code: last + 1,
            fonts: List::new(s, root, "fonts", "font")?,
            fills: List::new(s, root, "fills", "fill")?,
            borders: List::new(s, root, "borders", "border")?,
            xf: List::new(s, root, "cellXfs", "xf")?,
            made: HashMap::new(),
        })
    }
    /// Tells what the file says about additions to formats.
    pub fn with(mut self, additions: Option<&str>) -> Self {
        self.additions = additions.map(str::to_owned);
        self
    }
    /// The part about additions when a tick box was used.
    pub fn additions(&self) -> Option<String> {
        self.tick.and(self.additions.clone())
    }
    fn tick(&mut self) -> Result<usize> {
        if let Some(i) = self.tick {
            return Ok(i);
        }
        let (text, i) = ticked(self.additions.as_deref())?;
        self.additions = Some(text);
        Ok(*self.tick.insert(i))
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
    /// The border of a cell with other lines on the sides that were chosen.
    fn border(&mut self, from: usize, s: &Style) -> Result<String> {
        let orig = self.borders.original.get(from).ok_or_else(unsupported)?;
        if orig.len() > 8192 {
            return Err(large());
        }
        let doc = tree(orig)?;
        let root = doc.root_element();
        let mut xml = String::new();
        for (name, side) in s.sides() {
            let line = side.or(s.border.map(|on| if on { "thin" } else { "none" }));
            let Some(line) = line else {
                // Some programs name the sides by the direction of writing.
                let other = match name {
                    "left" => "start",
                    "right" => "end",
                    _ => name,
                };
                let old = root.kid(name).or_else(|| root.kid(other));
                xml.push_str(&old.map_or(format!("<{name}/>"), |n| orig[n.range()].to_owned()));
                continue;
            };
            let (style, colour) = line.split_once(' ').unwrap_or((line, ""));
            if style == "none" {
                xml.push_str(&format!("<{name}/>"));
                continue;
            }
            if !matches!(
                style,
                "thin" | "medium" | "thick" | "dashed" | "mediumDashed" | "dotted" | "double"
            ) {
                return Err(invalid());
            }
            let colour = if colour.is_empty() {
                r#"<color auto="1"/>"#.into()
            } else {
                format!(r#"<color rgb="FF{}"/>"#, rgb(colour)?)
            };
            xml.push_str(&format!(r#"<{name} style="{style}">{colour}</{name}>"#));
        }
        // The slanted lines stay, and so does what a table needs inside.
        for n in root.children().filter(roxmltree::Node::is_element) {
            if !matches!(
                n.tag_name().name(),
                "left" | "right" | "top" | "bottom" | "start" | "end"
            ) {
                xml.push_str(&orig[n.range()]);
            }
        }
        self.borders
            .push(format!("{}{xml}</border>", opening(orig, root, &[])?))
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
        if s.border.is_some() || s.sides().iter().any(|(_, side)| side.is_some()) {
            let from = root.at("borderId").unwrap_or("0").parse().map_err(|_| invalid())?;
            let id = self.border(from, s)?;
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
        let alignment = s.align.is_some() || s.valign.is_some() || s.wrap.is_some() || s.turn.is_some();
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
            if let Some(turn) = s.turn {
                // Excel counts turns to the right on from 90.
                let kept = match turn {
                    255 | 0..=90 => turn,
                    -90..=-1 => 90 - turn,
                    _ => return Err(invalid()),
                };
                props.push(("textRotation", (kept != 0).then(|| kept.to_string())));
            }
            let empty = tree("<alignment/>")?;
            body = if let Some(a) = root.kid("alignment") {
                opening(&text, a, &props)?
            } else {
                opening("<alignment/>", empty.root_element(), &props)?
            };
            body.push_str("</alignment>");
        }
        if let Some(locked) = s.locked {
            attrs.push(("applyProtection", Some("1".into())));
            let hidden = root
                .kid("protection")
                .and_then(|p| p.at("hidden"))
                .is_some_and(crate::builtin::pack::on);
            let hidden = if hidden { r#" hidden="1""# } else { "" };
            // It stands behind the alignment, also when that is not changed.
            if let Some(a) = root.kid("alignment").filter(|_| !alignment) {
                body.push_str(&text[a.range()]);
            }
            body.push_str(&format!(r#"<protection locked="{}"{hidden}/>"#, u8::from(locked)));
        }
        for n in root.children().filter(roxmltree::Node::is_element) {
            if !((alignment || s.locked.is_some()) && n.is("alignment")
                || s.locked.is_some() && n.is("protection")
                || s.tick.is_some() && n.is("extLst"))
            {
                body.push_str(&text[n.range()]);
            }
        }
        if let Some(on) = s.tick {
            // The other additions stay as they are.
            let mut list = String::new();
            for e in root.kids("extLst").flat_map(|l| l.kids("ext")) {
                if e.at("uri") != Some(TICK) {
                    list.push_str(&text[e.range()]);
                }
            }
            if on {
                let i = self.tick()?;
                list.push_str(&format!(
                    r#"<ext uri="{TICK}" xmlns:xfpb="{BAGS}"><xfpb:xfComplement i="{i}"/></ext>"#
                ));
            }
            if !list.is_empty() {
                body.push_str(&format!("<extLst>{list}</extLst>"));
            }
        }
        let id = self.xf.original.len() + self.xf.extra.len();
        self.xf.push(format!("{}{body}</xf>", opening(&text, root, &attrs)?))?;
        self.made.insert(key, id);
        Ok(id)
    }
    /// Whether a format lets its cells change on a protected sheet.
    pub fn unlocked(&self, format: usize) -> bool {
        let added = format.wrapping_sub(self.xf.original.len());
        let known = self.xf.original.get(format).or_else(|| self.xf.extra.get(added));
        let open = |xf: &String| {
            let doc = tree(xf).ok()?;
            let locked = doc.root_element().kid("protection")?.at("locked")?;
            Some(!crate::builtin::pack::on(locked))
        };
        known.and_then(open) == Some(true)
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
    /// The four sides in the order the file has them.
    fn sides(&self) -> [(&'static str, Option<&str>); 4] {
        [
            ("left", self.border_left.as_deref()),
            ("right", self.border_right.as_deref()),
            ("top", self.border_top.as_deref()),
            ("bottom", self.border_bottom.as_deref()),
        ]
    }
    pub(super) fn date() -> Self {
        Self {
            format: Some("date".into()),
            ..Self::default()
        }
    }
}
