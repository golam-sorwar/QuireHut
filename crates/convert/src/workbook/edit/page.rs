//! The page for printing, protection and names. Everything that a file says besides is kept as it is.
use super::{metadata::part, *};
use crate::workbook::aside::{page, AREA, FIELDS, NOTES, PAPERS, TITLES};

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
    /// Whether the first page and the even pages have texts of their own.
    own: [bool; 2],
    first_header: Option<[String; 3]>,
    first_footer: Option<[String; 3]>,
    even_header: Option<[String; 3]>,
    even_footer: Option<[String; 3]>,
    /// Where the comments of the cells are printed, if at all.
    notes: Option<String>,
    /// Rows and columns that end a page.
    breaks: Vec<usize>,
    column_breaks: Vec<usize>,
    area: Option<[usize; 4]>,
    title_rows: Option<[usize; 2]>,
    title_columns: Option<[usize; 2]>,
    /// The file has these in a form that is not shown. They stay as they are.
    area_other: bool,
    titles_other: bool,
    breaks_other: bool,
}
fn wrong() -> FfError {
    FfError::invalid("Check the page settings.")
}
impl Page {
    /// The page that the file has now, as the screen was told.
    fn read(root: El, names: &[(String, String)]) -> Result<Self> {
        serde_json::from_value(page(root, names)).map_err(|_| unsupported())
    }
    /// Only what differs from the file has to be in order. The rest is the choice of the program that wrote it.
    fn check(&self, was: &Self) -> Result<()> {
        let within = |v: &[usize], most: usize| v.len() <= 1000 && v.iter().all(|n| (1..=most).contains(n));
        let span = |v: Option<[usize; 2]>, most: usize| v.is_none_or(|[a, b]| a >= 1 && a <= b && b <= most);
        let fits = (self.scale == was.scale || (10..=400).contains(&self.scale))
            && (self.fit == was.fit || self.fit.is_none_or(|[a, b]| a <= 1000 && b <= 1000 && a + b > 0))
            && self.margins.iter().all(|m| (0. ..=254.).contains(m))
            && (self.first == was.first || self.first.is_none_or(|n| n <= 32_767))
            && (self.breaks == was.breaks || within(&self.breaks, 1_048_575))
            && (self.column_breaks == was.column_breaks || within(&self.column_breaks, 16_383))
            && span(self.title_rows, 1_048_576)
            && span(self.title_columns, 16_384)
            && self
                .area
                .is_none_or(|[a, b, c, d]| a >= 1 && b >= 1 && a <= c && b <= d && c <= 1_048_576 && d <= 16_384);
        if !fits {
            return Err(wrong());
        }
        if was.titles_other && (self.title_rows, self.title_columns) != (None, None) {
            return Err(FfError::invalid(
                "The repeated rows of this sheet are kept in a way that can't be changed here. They stay as they are.",
            ));
        }
        if was.breaks_other && (self.breaks != was.breaks || self.column_breaks != was.column_breaks) {
            return Err(FfError::invalid(
                "This sheet has more page breaks than can be changed here.",
            ));
        }
        Ok(())
    }
    /// The worksheet with this page and the names to write. What the person did not change stays as the file says it.
    pub(super) fn put(&self, src: &str, names: &[(String, String)]) -> Result<(String, Vec<PrintName>)> {
        let was = Self::read(tree(src)?.root_element(), names)?;
        self.check(&was)?;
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
        if self.fit.is_some() != was.fit.is_some() {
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
        }
        let options: Vec<_> = [
            ("gridLines", self.grid, was.grid),
            ("headings", self.headings, was.headings),
            ("horizontalCentered", self.centre[0], was.centre[0]),
            ("verticalCentered", self.centre[1], was.centre[1]),
        ]
        .into_iter()
        .filter(|o| o.1 != o.2)
        .map(|o| (o.0, flag(o.1)))
        .collect();
        if !options.is_empty() {
            set("printOptions", &|src, root| with(src, root, "printOptions", &options))?;
        }
        // The screen shows tenths of a millimetre, so a smaller difference is not a change.
        let moved = |i: usize| (self.margins[i] - was.margins[i]).abs() > 0.051;
        if (0..4).any(moved) {
            set("pageMargins", &|src, root| {
                let old = root.kid("pageMargins");
                let inches = |v: f64| Some(format!("{}", (v / 25.4 * 1000.).round() / 1000.));
                let mut attrs = vec![];
                for (i, key) in [(3, "left"), (1, "right"), (0, "top"), (2, "bottom")] {
                    if moved(i) || old.and_then(|o| o.at(key)).is_none() {
                        attrs.push((key, inches(self.margins[i])));
                    }
                }
                for key in ["header", "footer"] {
                    if old.and_then(|o| o.at(key)).is_none() {
                        attrs.push((key, Some("0.3".into())));
                    }
                }
                with(src, root, "pageMargins", &attrs)
            })?;
        }
        let mut attrs = vec![];
        if let Some(paper) = self.paper.as_ref().filter(|_| self.paper != was.paper) {
            let known = PAPERS.iter().find(|(name, _)| name == paper).ok_or_else(wrong)?;
            attrs.push(("paperSize", Some(known.1.to_string())));
        }
        if self.landscape != was.landscape {
            let way = if self.landscape { "landscape" } else { "portrait" };
            attrs.push(("orientation", Some(way.to_owned())));
        }
        if self.scale != was.scale {
            attrs.push(("scale", (self.scale != 100).then(|| self.scale.to_string())));
        }
        if self.fit != was.fit {
            for (i, key) in ["fitToWidth", "fitToHeight"].into_iter().enumerate() {
                attrs.push((key, self.fit.map(|f| f[i].to_string())));
            }
        }
        if self.across != was.across {
            attrs.push(("pageOrder", self.across.then(|| "overThenDown".to_owned())));
        }
        if self.first != was.first {
            attrs.push(("firstPageNumber", self.first.map(|n| n.to_string())));
            attrs.push(("useFirstPageNumber", flag(self.first.is_some())));
        }
        if self.notes != was.notes {
            let place = |own: &String| {
                NOTES
                    .iter()
                    .find(|n| n.0 == own)
                    .map(|n| n.1.to_owned())
                    .ok_or_else(wrong)
            };
            attrs.push(("cellComments", self.notes.as_ref().map(place).transpose()?));
        }
        if !attrs.is_empty() {
            set("pageSetup", &|src, root| with(src, root, "pageSetup", &attrs))?;
        }
        // Nothing is said about a text that can't be shown.
        let texts = [
            ("oddHeader", &self.header, &was.header),
            ("oddFooter", &self.footer, &was.footer),
            ("evenHeader", &self.even_header, &was.even_header),
            ("evenFooter", &self.even_footer, &was.even_footer),
            ("firstHeader", &self.first_header, &was.first_header),
            ("firstFooter", &self.first_footer, &was.first_footer),
        ]
        .map(|(name, now, old)| (name, now.as_ref().filter(|_| now != old)));
        if self.own != was.own || texts.iter().any(|t| t.1.is_some()) {
            set("headerFooter", &|src, root| {
                let old = root.kid("headerFooter");
                let own: Vec<_> = ["differentFirst", "differentOddEven"]
                    .into_iter()
                    .enumerate()
                    .filter(|(i, _)| self.own[*i] != was.own[*i])
                    .map(|(i, name)| (name, flag(self.own[i])))
                    .collect();
                // They stand in this order.
                let mut body = String::new();
                for (name, text) in texts {
                    match text {
                        None => body.push_str(old.and_then(|o| o.kid(name)).map_or("", |n| &src[n.range()])),
                        Some(t) if t.iter().all(String::is_empty) => {}
                        Some(t) => body.push_str(&format!("<{name}>{}</{name}>", lines(&written(t)?))),
                    }
                }
                let Some(old) = old else {
                    let own: String = own.iter().map(|(name, _)| format!(r#" {name}="1""#)).collect();
                    return Ok(if body.is_empty() && own.is_empty() {
                        body
                    } else {
                        format!("<headerFooter{own}>{body}</headerFooter>")
                    });
                };
                Ok(format!("{}{body}</headerFooter>", opening(src, old, &own)?))
            })?;
        }
        for (name, list, before, most) in [
            ("rowBreaks", &self.breaks, &was.breaks, 16_383),
            ("colBreaks", &self.column_breaks, &was.column_breaks, 1_048_575),
        ] {
            if list == before {
                continue;
            }
            set(name, &|src, root| {
                // A break that stays keeps how far it goes and who set it.
                let mut all: std::collections::BTreeMap<usize, String> = list
                    .iter()
                    .map(|n| (*n, format!(r#"<brk id="{n}" max="{most}" man="1"/>"#)))
                    .collect();
                for old in root.kid(name).into_iter().flat_map(|b| b.kids("brk")) {
                    let own = old.whole("id").and_then(|n| usize::try_from(n).ok());
                    if let Some(text) = own.and_then(|n| all.get_mut(&n)) {
                        src[old.range()].clone_into(text);
                    }
                }
                if all.is_empty() {
                    return Ok(String::new());
                }
                let set = all.values().filter(|b| b.contains(r#"man="1""#)).count();
                Ok(format!(
                    r#"<{name} count="{}" manualBreakCount="{set}">{}</{name}>"#,
                    all.len(),
                    all.into_values().collect::<String>()
                ))
            })?;
        }
        Ok((out, self.names(&was)))
    }
    /// The names Excel keeps the repeated rows and the printed cells under, where they change.
    /// The name of the sheet is put in front when it is final.
    fn names(&self, was: &Self) -> Vec<PrintName> {
        let mut out = vec![];
        if self.area != was.area {
            let area = self
                .area
                .map(|[a, b, c, d]| format!("''!{}:{}", fixed((a, b)), fixed((c, d))));
            out.push((AREA, area));
        }
        if (self.title_rows, self.title_columns) != (was.title_rows, was.title_columns) {
            let rows = self.title_rows.map(|[a, b]| format!("''!${a}:${b}"));
            let columns = self
                .title_columns
                .map(|[a, b]| format!("''!${}:${}", column(a - 1), column(b - 1)));
            let titles: Vec<String> = columns.into_iter().chain(rows).collect();
            out.push((TITLES, (!titles.is_empty()).then(|| titles.join(","))));
        }
        out
    }
}
/// The name of what is printed or repeated, and what it stands for now.
type PrintName = (&'static str, Option<String>);
pub(super) fn quoted(sheet: &str) -> String {
    format!("'{}'", sheet.replace('\'', "''"))
}
pub(super) fn fixed((r, c): Coord) -> String {
    format!("${}${r}", column(c - 1))
}
/// Text with its line breaks, which a header can have.
fn lines(text: &str) -> String {
    text.split('\n').map(x).collect::<Vec<_>>().join("\n")
}
/// The code of a header for its left, middle and right text.
fn written(texts: &[String; 3]) -> Result<String> {
    let mut out = String::new();
    for (side, text) in ['L', 'C', 'R'].into_iter().zip(texts) {
        if text.is_empty() {
            continue;
        }
        if text.chars().any(|c| c.is_control() && c != '\n') {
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
    let Some(old) = old else {
        let plain = r#"<sheetProtection sheet="1" objects="1" scenarios="1"/>"#;
        return if protect {
            attach::place(src, root, "sheetProtection", plain.into())
        } else {
            Ok(src.to_owned())
        };
    };
    if protect == closed(root) {
        return Ok(src.to_owned());
    }
    // What the sheet allows, such as sorting, is kept for the next time. Excel does the same.
    let own = old.attributes().any(|a| match a.name() {
        "sheet" => false,
        "objects" | "scenarios" => !crate::builtin::pack::on(a.value()),
        _ => true,
    });
    let next = if protect || own {
        append_to(src, old, "", &[("sheet", protect.then(|| "1".to_owned()))])?
    } else {
        String::new()
    };
    patch(src, vec![(old.range(), next)])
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
/// Gives a copy of a sheet the names that the sheet has for itself, its print area among them. They stand for the cells
/// of the copy. Nothing when there are none.
pub(super) fn copy_names(index: &str, from: &str, to: &str) -> Result<Option<String>> {
    let doc = tree(index)?;
    let root = doc.root_element();
    let tabs = root.kid("sheets").ok_or_else(unsupported)?;
    let place = |name: &str| {
        let at = tabs.kids("sheet").position(|t| t.at("name") == Some(name));
        at.map(|i| i.to_string()).ok_or_else(unsupported)
    };
    let (source, copy) = (place(from)?, place(to)?);
    let Some(list) = root.kid("definedNames") else {
        return Ok(None);
    };
    let mut own = String::new();
    for name in list
        .kids("definedName")
        .filter(|n| n.at("localSheetId") == Some(&source))
    {
        let words = name.words();
        let refuse = |_| {
            metadata::refused(
                "duplicated",
                "a name that belongs to this sheet and uses INDIRECT, SHEET or several sheets",
            )
        };
        // A mark in place of the sheet shows whether the name reaches from this sheet to another one.
        let marked = rename::formula(&words, from, "\u{1}")
            .map_err(refuse)?
            .unwrap_or_default();
        if marked.contains("\u{1}:") || marked.contains(":\u{1}") {
            return Err(refuse(unsupported()));
        }
        let words = rename::formula(&words, from, to).map_err(refuse)?.unwrap_or(words);
        own.push_str(&opening(index, name, &[("localSheetId", Some(copy.clone()))])?);
        own.push_str(&rename::text(&words));
        own.push_str("</definedName>");
    }
    if own.is_empty() {
        return Ok(None);
    }
    let end = index[..list.range().end].rfind("</").ok_or_else(unsupported)?;
    patch(index, vec![(end..end, own)]).map(Some)
}
/// Refuses to take a name away while something in the workbook still says it.
pub(super) fn unused(book: &mut Book, changed: &HashMap<String, String>, name: &str) -> Result<()> {
    let name = name.to_lowercase();
    let mut places: Vec<String> = book.sheets.iter().map(|(_, path)| path.clone()).collect();
    places.push(metadata::INDEX.to_owned());
    // Charts and pivot tables name their cells too.
    let others = book.pack.names().into_iter();
    places.extend(others.filter(|p| {
        let p = p.to_lowercase();
        let named = ["xl/charts/", "xl/tables/", "xl/pivotcache/pivotcachedefinition"];
        named.iter().any(|n| p.starts_with(n)) && p.ends_with(".xml")
    }));
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '.';
    // A text and the name of a sheet can have the same letters.
    let says = |f: &str| {
        let bare: String = f.to_lowercase().split('"').step_by(2).collect::<Vec<_>>().join(" ");
        let bare: String = bare.split('\'').step_by(2).collect::<Vec<_>>().join(" ");
        let mut rest = bare.as_str();
        while let Some(at) = rest.find(word) {
            rest = &rest[at..];
            let end = rest.find(|c| !word(c)).unwrap_or(rest.len());
            if rest[..end] == name && !rest[end..].starts_with('!') {
                return true;
            }
            rest = &rest[end..];
        }
        false
    };
    let lower = |n: El, key: &str| n.at(key).map(str::to_lowercase);
    for path in places {
        let text = part(book, changed, &path)?;
        if !text.to_lowercase().contains(&name) {
            continue;
        }
        let doc = tree(&text)?;
        let uses = |n: El| match n.tag_name().name() {
            "definedName" => lower(n, "name").as_deref() != Some(&name) && says(&n.words()),
            "hyperlink" => n.at("location").is_some_and(says),
            "cfvo" => n.at("val").is_some_and(says),
            "worksheetSource" => lower(n, "name").as_deref() == Some(&name),
            tag => (tag.starts_with('f') || tag == "calculatedColumnFormula") && says(&n.words()),
        };
        if doc.descendants().filter(|n| n.is_element()).any(uses) {
            return Err(FfError::invalid(
                "A formula, chart or link still uses this name. Change it before you remove the name.",
            ));
        }
    }
    Ok(())
}
