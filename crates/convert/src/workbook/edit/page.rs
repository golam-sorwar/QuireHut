//! The page for printing, protection and names. Everything that a file says besides is kept as it is.
use super::{metadata::part, *};
use crate::workbook::aside::{FIELDS, PAPERS};

/// The page as the screen shows it. A header with fonts or pictures can't be shown and is left alone.
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub(super) struct Page {
    paper: Option<String>,
    landscape: bool,
    scale: u32,
    /// Pages across and down. None of them means as many as needed.
    fit: Option<[u32; 2]>,
    /// Top, right, bottom and left in millimetres.
    margins: [f64; 4],
    grid: bool,
    headings: bool,
    centre: [bool; 2],
    /// Pages go across first, then down.
    across: bool,
    first: Option<u32>,
    header: Option<[String; 3]>,
    footer: Option<[String; 3]>,
    /// Rows and columns that end a page.
    breaks: Vec<usize>,
    column_breaks: Vec<usize>,
    pub area: Option<[usize; 4]>,
    pub title_rows: Option<[usize; 2]>,
    pub title_columns: Option<[usize; 2]>,
}
fn wrong() -> FfError {
    FfError::invalid("Check the page settings.")
}
impl Page {
    fn check(&self) -> Result<()> {
        let within = |v: &[usize], most: usize| v.iter().all(|n| (1..=most).contains(n));
        let span = |v: Option<[usize; 2]>, most: usize| v.is_none_or(|[a, b]| a >= 1 && a <= b && b <= most);
        let fits = (10..=400).contains(&self.scale)
            && self.fit.is_none_or(|[a, b]| a <= 1000 && b <= 1000 && a + b > 0)
            && self.margins.iter().all(|m| (0. ..=250.).contains(m))
            && self.first.is_none_or(|n| (1..=32_767).contains(&n))
            && self.breaks.len() <= 1000
            && self.column_breaks.len() <= 1000
            && within(&self.breaks, 1_048_575)
            && within(&self.column_breaks, 16_383)
            && span(self.title_rows, 1_048_576)
            && span(self.title_columns, 16_384)
            && self
                .area
                .is_none_or(|[a, b, c, d]| a >= 1 && b >= 1 && a <= c && b <= d && c <= 1_048_576 && d <= 16_384);
        fits.then_some(()).ok_or_else(wrong)
    }
    /// The worksheet with this page.
    pub(super) fn put(&self, src: &str) -> Result<String> {
        self.check()?;
        let mut out = src.to_owned();
        let mut set = |name: &str, make: &dyn Fn(&str, El) -> Result<String>| -> Result<()> {
            let next = {
                let doc = tree(&out)?;
                let xml = make(&out, doc.root_element())?;
                attach::place(&out, doc.root_element(), name, xml)?
            };
            out = next;
            Ok(())
        };
        let flag = |v: bool| v.then(|| "1".to_owned());
        // A part keeps what it says besides, such as its colour of the tab.
        let with = |src: &str, root: El, name: &str, attrs: &[(&str, Option<String>)]| match root.kid(name) {
            Some(old) => append_to(src, old, "", attrs),
            None => {
                let fresh = format!("<{name}/>");
                let doc = tree(&fresh)?;
                append_to(&fresh, doc.root_element(), "", attrs)
            }
        };
        set("sheetPr", &|src, root| {
            let fit = ("fitToPage", flag(self.fit.is_some()));
            let Some(old) = root.kid("sheetPr") else {
                return Ok(match self.fit {
                    Some(_) => r#"<sheetPr><pageSetUpPr fitToPage="1"/></sheetPr>"#.into(),
                    None => String::new(),
                });
            };
            match old.kid("pageSetUpPr") {
                Some(inner) => {
                    let at = old.range().start;
                    let next = append_to(src, inner, "", &[fit])?;
                    let span = inner.range();
                    patch(&src[old.range()], vec![(span.start - at..span.end - at, next)])
                }
                None if self.fit.is_some() => append_to(src, old, r#"<pageSetUpPr fitToPage="1"/>"#, &[]),
                None => Ok(src[old.range()].to_owned()),
            }
        })?;
        set("printOptions", &|src, root| {
            let attrs = [
                ("gridLines", flag(self.grid)),
                ("headings", flag(self.headings)),
                ("horizontalCentered", flag(self.centre[0])),
                ("verticalCentered", flag(self.centre[1])),
            ];
            if root.kid("printOptions").is_none() && attrs.iter().all(|a| a.1.is_none()) {
                return Ok(String::new());
            }
            with(src, root, "printOptions", &attrs)
        })?;
        set("pageMargins", &|src, root| {
            let old = root.kid("pageMargins");
            let inches = |v: f64| Some(format!("{}", (v / 25.4 * 1000.).round() / 1000.));
            let [top, right, bottom, left] = self.margins;
            let mut attrs = vec![
                ("left", inches(left)),
                ("right", inches(right)),
                ("top", inches(top)),
                ("bottom", inches(bottom)),
            ];
            for key in ["header", "footer"] {
                if old.and_then(|o| o.at(key)).is_none() {
                    attrs.push((key, Some("0.3".into())));
                }
            }
            with(src, root, "pageMargins", &attrs)
        })?;
        set("pageSetup", &|src, root| {
            let size = self.paper.as_ref().map(|p| {
                let known = PAPERS.iter().find(|(name, _)| name == p);
                known.map(|k| k.1.to_string()).ok_or_else(wrong)
            });
            let count = |i: usize| self.fit.map(|f| f[i].to_string());
            let mut attrs = vec![
                (
                    "orientation",
                    Some(if self.landscape { "landscape" } else { "portrait" }.to_owned()),
                ),
                (
                    "scale",
                    (self.fit.is_none() && self.scale != 100).then(|| self.scale.to_string()),
                ),
                ("fitToWidth", count(0)),
                ("fitToHeight", count(1)),
                ("pageOrder", self.across.then(|| "overThenDown".to_owned())),
                ("firstPageNumber", self.first.map(|n| n.to_string())),
                ("useFirstPageNumber", flag(self.first.is_some())),
            ];
            if let Some(size) = size {
                attrs.push(("paperSize", Some(size?)));
            }
            with(src, root, "pageSetup", &attrs)
        })?;
        set("headerFooter", &|src, root| {
            let old = root.kid("headerFooter");
            let mut body = String::new();
            let mut changes = vec![];
            for (name, text) in [("oddHeader", &self.header), ("oddFooter", &self.footer)] {
                let next = match text {
                    None => old.and_then(|o| o.kid(name)).map_or("", |n| &src[n.range()]).to_owned(),
                    Some(t) if t.iter().all(String::is_empty) => String::new(),
                    Some(t) => format!("<{name}>{}</{name}>", x(&written(t)?)),
                };
                changes.push(next);
            }
            // The two come first, in this order.
            body.push_str(&changes.concat());
            let Some(old) = old else {
                return Ok(if body.is_empty() {
                    body
                } else {
                    format!("<headerFooter>{body}</headerFooter>")
                });
            };
            let rest = old.children().filter(|n| n.is_element());
            for n in rest.filter(|n| !n.is("oddHeader") && !n.is("oddFooter")) {
                body.push_str(&src[n.range()]);
            }
            Ok(format!("{}{body}</headerFooter>", opening(src, old, &[])?))
        })?;
        for (name, list, most) in [
            ("rowBreaks", &self.breaks, 16_383),
            ("colBreaks", &self.column_breaks, 1_048_575),
        ] {
            let list: std::collections::BTreeSet<_> = list.iter().collect();
            set(name, &|_, _| {
                if list.is_empty() {
                    return Ok(String::new());
                }
                let one = |n: &&usize| format!(r#"<brk id="{n}" max="{most}" man="1"/>"#);
                let all: String = list.iter().map(one).collect();
                let count = list.len();
                Ok(format!(
                    r#"<{name} count="{count}" manualBreakCount="{count}">{all}</{name}>"#
                ))
            })?;
        }
        Ok(out)
    }
    /// The names Excel keeps the repeated rows and the printed cells under.
    pub(super) fn names(&self, sheet: &str) -> Vec<(&'static str, Option<String>)> {
        let sheet = quoted(sheet);
        let area = self
            .area
            .map(|[a, b, c, d]| format!("{sheet}!{}:{}", fixed((a, b)), fixed((c, d))));
        let rows = self.title_rows.map(|[a, b]| format!("{sheet}!${a}:${b}"));
        let columns = self
            .title_columns
            .map(|[a, b]| format!("{sheet}!${}:${}", column(a - 1), column(b - 1)));
        let titles: Vec<String> = columns.into_iter().chain(rows).collect();
        vec![
            ("_xlnm.Print_Area", area),
            ("_xlnm.Print_Titles", (!titles.is_empty()).then(|| titles.join(","))),
        ]
    }
}
pub(super) fn quoted(sheet: &str) -> String {
    format!("'{}'", sheet.replace('\'', "''"))
}
pub(super) fn fixed((r, c): Coord) -> String {
    format!("${}${r}", column(c - 1))
}
/// The code of a header for its left, middle and right text.
fn written(texts: &[String; 3]) -> Result<String> {
    let mut out = String::new();
    for (side, text) in ['L', 'C', 'R'].into_iter().zip(texts) {
        if text.is_empty() {
            continue;
        }
        if text.chars().any(char::is_control) {
            return Err(wrong());
        }
        let mut code = text.replace('&', "&&");
        for (letter, field) in FIELDS {
            code = code.replace(field, &format!("&{letter}"));
        }
        out.push('&');
        out.push(side);
        // A digit here would be read as the size of the letters.
        if code.starts_with(|c: char| c.is_ascii_digit()) {
            out.push(' ');
        }
        out.push_str(&code);
    }
    if out.encode_utf16().count() > 255 {
        return Err(FfError::invalid("A header or footer can have up to 255 characters."));
    }
    Ok(out)
}
pub(super) fn protect(src: &str, protect: bool) -> Result<String> {
    let doc = tree(src)?;
    let root = doc.root_element();
    let old = root.kid("sheetProtection");
    if old.is_some_and(|p| p.at("password").is_some() || p.at("hashValue").is_some()) {
        return Err(FfError::invalid(
            "This sheet is protected with a password. Remove it in the program that set it.",
        ));
    }
    let xml = if protect {
        r#"<sheetProtection sheet="1" objects="1" scenarios="1"/>"#
    } else {
        ""
    };
    if old.is_none() && !protect {
        return Ok(src.to_owned());
    }
    attach::place(src, root, "sheetProtection", xml.into())
}
/// A name that Excel takes for cells: letters, digits, dots and lines, and nothing that is an address already.
pub fn name_checked(name: &str) -> Result<()> {
    let mut letters = name.chars();
    let starts = letters.next().is_some_and(|c| c.is_alphabetic() || c == '_');
    let rest = letters.all(|c| c.is_alphanumeric() || c == '_' || c == '.');
    let upper = name.to_uppercase();
    let digits = upper.trim_start_matches(|c: char| c.is_ascii_uppercase());
    let cell = digits.len() < upper.len()
        && upper.len() - digits.len() <= 3
        && !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit());
    let turned = upper.starts_with('R') && {
        let rest = upper[1..].trim_start_matches(|c: char| c.is_ascii_digit());
        rest.is_empty()
            || rest
                .strip_prefix('C')
                .is_some_and(|c| c.bytes().all(|b| b.is_ascii_digit()))
    } || upper.starts_with('C') && upper[1..].bytes().all(|b| b.is_ascii_digit());
    if starts && rest && !cell && !turned && !matches!(upper.as_str(), "TRUE" | "FALSE") && name.chars().count() <= 64 {
        return Ok(());
    }
    Err(FfError::invalid(
        "Start a name with a letter. Use letters, digits and _ and nothing that looks like a cell, such as A1.",
    ))
}
/// One name of the workbook, or of one sheet, and what it stands for. Without a target the name goes.
pub(super) struct Name {
    pub name: String,
    pub sheet: Option<String>,
    pub target: Option<String>,
}
/// Writes names into the list of the workbook, after its sheets have their final order.
pub(super) fn define(index: &str, names: &[Name]) -> Result<String> {
    let mut out = index.to_owned();
    for n in names {
        let doc = tree(&out)?;
        let root = doc.root_element();
        let place = match &n.sheet {
            None => None,
            Some(sheet) => {
                let tabs = root.kid("sheets").ok_or_else(unsupported)?;
                let at = tabs.kids("sheet").position(|t| t.at("name") == Some(sheet));
                Some(at.ok_or_else(unsupported)?.to_string())
            }
        };
        let item = n.target.as_ref().map(|target| {
            let local = place
                .as_ref()
                .map_or(String::new(), |i| format!(r#" localSheetId="{i}""#));
            format!(
                r#"<definedName name="{}"{local}>{}</definedName>"#,
                x(&n.name),
                rename::text(target)
            )
        });
        let list = root.kid("definedNames");
        let mut kept = String::new();
        let mut gone = false;
        for old in list.into_iter().flat_map(|l| l.kids("definedName")) {
            let same = old
                .at("name")
                .is_some_and(|o| o.to_lowercase() == n.name.to_lowercase())
                && old.at("localSheetId") == place.as_deref();
            if same {
                gone = true;
            } else {
                kept.push_str(&out[old.range()]);
            }
        }
        if n.target.is_none() && n.sheet.is_none() && !gone {
            return Err(FfError::invalid(
                "This name belongs to one sheet. Change it in the program that made it.",
            ));
        }
        kept.push_str(item.as_deref().unwrap_or(""));
        let next = if kept.is_empty() {
            String::new()
        } else {
            format!("<definedNames>{kept}</definedNames>")
        };
        let after = ["sheets", "functionGroups", "externalReferences"];
        let change = match list {
            Some(list) => (list.range(), next),
            None => {
                let at = root
                    .children()
                    .filter(|c| after.contains(&c.tag_name().name()))
                    .map(|c| c.range().end)
                    .next_back()
                    .ok_or_else(unsupported)?;
                (at..at, next)
            }
        };
        out = patch(&out, vec![change])?;
    }
    Ok(out)
}
/// Refuses to take a name away while a formula still says it.
pub(super) fn unused(book: &mut Book, changed: &HashMap<String, String>, name: &str) -> Result<()> {
    let name = name.to_lowercase();
    for (_, path) in book.sheets.clone() {
        let text = part(book, changed, &path)?;
        if !text.to_lowercase().contains(&name) {
            continue;
        }
        let doc = tree(&text)?;
        let word = |c: char| c.is_alphanumeric() || c == '_' || c == '.';
        let says = |f: &str| f.to_lowercase().split(|c| !word(c)).any(|w| w == name);
        let formulas = doc.descendants().filter(|n| n.tag_name().name().starts_with('f'));
        if formulas.filter(|n| n.is_element()).any(|n| says(&n.words())) {
            return Err(FfError::invalid(
                "A formula uses this name. Change the formula before you remove the name.",
            ));
        }
    }
    Ok(())
}
