//! What a sheet says besides its cells: colour rules, checks for what is typed, the page for printing and protection.
//! It is read from the file and never guessed. A rule that can't be judged here stays in the file and is not shown.
use super::{
    edit::{shift_break, shift_condition, shift_rect, step_change, Change},
    store::Store,
    views::Views,
};
use crate::builtin::{
    conditions::{judge, Effect},
    ink::{Rgb, Rule as Line},
    numbers,
    pack::{on, tree, El, Step},
    xlsx::{area, cell_at, iso, Formats},
};
use ff_core::{FfError, Result, SheetKind};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

/// The parts of a worksheet that are kept while it is read. All of them together are small in an honest file.
const PARTS: [&str; 10] = [
    "sheetPr",
    "sheetProtection",
    "conditionalFormatting",
    "dataValidations",
    "printOptions",
    "pageMargins",
    "pageSetup",
    "headerFooter",
    "rowBreaks",
    "colBreaks",
];
const MOST: usize = 2 << 20;
/// What else a worksheet can have that does not count on its rows.
const STILL: [&str; 17] = [
    "worksheet",
    "dimension",
    "sheetViews",
    "sheetView",
    "pane",
    "selection",
    "sheetFormatPr",
    "sheetCalcPr",
    "cols",
    "col",
    "sheetData",
    "phoneticPr",
    "mergeCells",
    "mergeCell",
    "picture",
    "legacyDrawingHF",
    "drawingHF",
];
/// Cells that all rules of a sheet may look at together. More would make each change slow. Every group of cells of a
/// rule counts as one more, also when it is empty, and a long text counts as several.
const CELLS: usize = 1_000_000;
/// Groups of cells that all checks of a sheet have together. Each typed value looks through them.
const GROUPS: usize = 50_000;

/// Puts the wanted parts of a sheet together again while its tags pass by. Rules and checks are apart from the page,
/// so that very many of them don't hide how the sheet is printed and protected.
#[derive(Default)]
pub(super) struct Kept {
    xml: [String; 2],
    /// Which of the two the open part goes to.
    now: usize,
    depth: usize,
    /// Extensions name spaces of their own and are left out.
    skipped: usize,
    /// Checks are among them. They are told of, so that a person can take them away.
    newer: bool,
}
impl Kept {
    pub fn see(&mut self, tag: &str, open: bool, attrs: &str, body: &str) {
        if self.skipped > 0 || tag == "extLst" {
            if open {
                self.newer |= tag == "dataValidations";
                self.skipped += 1;
            } else {
                self.skipped -= 1;
            }
            return;
        }
        if self.depth == 0 {
            if !open || !PARTS.contains(&tag) {
                return;
            }
            self.now = usize::from(!matches!(tag, "conditionalFormatting" | "dataValidations"));
        }
        let xml = &mut self.xml[self.now];
        let full = xml.len() > MOST;
        if open {
            self.depth += 1;
            if full {
                return;
            }
            xml.push('<');
            xml.push_str(tag);
            for (name, value) in attributes(attrs) {
                xml.push(' ');
                xml.push_str(name);
                xml.push('=');
                xml.push_str(value);
            }
            xml.push('>');
        } else {
            self.depth -= 1;
            if full {
                return;
            }
            xml.push_str(body);
            xml.push_str("</");
            xml.push_str(tag);
            xml.push('>');
        }
    }
    /// Whether the tag that was seen last is one that is moved with its rows, or that does not count on them.
    pub fn known(&self, tag: &str) -> bool {
        self.skipped == 0 && tag != "brk" && (self.depth > 0 || STILL.contains(&tag))
    }
    /// All that was kept, without a side that was too large.
    fn text(&self) -> String {
        let whole = self.xml.iter().filter(|x| x.len() <= MOST);
        format!("<sheet>{}</sheet>", whole.map(String::as_str).collect::<String>())
    }
}
/// The attributes without a name space, each with its quotes.
fn attributes(tag: &str) -> Vec<(&str, &str)> {
    let mut rest = tag.split_once(char::is_whitespace).map_or("", |(_, r)| r);
    let mut out = vec![];
    while let Some((name, after)) = rest.split_once('=') {
        let after = after.trim_start();
        let Some(quote) = after.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
            break;
        };
        let Some(end) = after[1..].find(quote) else { break };
        let name = name.trim();
        if !name.contains(':') && name != "xmlns" {
            out.push((name, &after[..end + 2]));
        }
        rest = &after[end + 2..];
    }
    out
}

#[derive(Serialize, Clone, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Tone {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colour: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strike: Option<bool>,
    /// The part of the cell that is filled, its colour, and whether the number is hidden.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bar: Option<(f64, String, bool)>,
}
pub(super) fn hex([r, g, b]: Rgb) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

pub(super) struct Rule {
    /// Rules of one group share their cells.
    areas: Arc<[[usize; 4]]>,
    xml: String,
}
#[derive(Debug, Clone)]
struct Check {
    areas: Vec<[usize; 4]>,
    kind: String,
    how: String,
    first: String,
    second: String,
    title: String,
    message: String,
    hint: String,
    stops: bool,
    blank: bool,
}
/// The words of a list, or the cells that hold its values.
enum Source {
    Words(String),
    Cells([usize; 4]),
}
#[derive(Default)]
pub(super) struct Aside {
    rules: Vec<Rule>,
    /// What the colours of the rules mean in this workbook.
    colours: HashMap<String, Rgb>,
    looks: Vec<Tone>,
    checks: Vec<Check>,
    /// The sheet has checks of a newer Excel, which are not shown.
    newer: bool,
    page: Value,
    /// Set when the sheet is protected, and whether a password is needed to change that.
    protected: Option<bool>,
    /// Cell formats that may be changed on a protected sheet.
    unlocked: Vec<bool>,
    /// Names with what they stand for, as the workbook writes them.
    pub names: Vec<(String, String)>,
    pub views: Views,
    /// The workbook is calculated only when a person asks for it.
    pub manual: bool,
}
/// A word as Excel compares it: without regard to capitals, and a number by its value.
pub(super) fn plain(word: &str) -> String {
    let word = word.trim();
    match word.parse::<f64>() {
        Ok(n) if n.is_finite() => n.to_string(),
        _ => word.to_lowercase(),
    }
}
/// The words of a list that stands in the check itself.
pub(super) fn listed_words(formula: &str) -> Option<Vec<String>> {
    let words = formula.trim().strip_prefix('"')?.strip_suffix('"')?;
    Some(words.split(',').map(plain).collect())
}
/// The word or number that a rule waits for, when it colours the cells that are equal to one.
pub(super) fn word_of(rule: El) -> Option<String> {
    let equal = rule.at("type") == Some("cellIs") && rule.at("operator") == Some("equal");
    let formula = rule.kid("formula").filter(|_| equal)?.words();
    let word = formula.trim();
    match word.strip_prefix('"').and_then(|w| w.strip_suffix('"')) {
        Some(text) => Some(plain(&text.replace("\"\"", "\""))),
        None => word.parse::<f64>().is_ok().then(|| plain(word)),
    }
}
fn key(e: El) -> String {
    e.attributes().map(|a| format!("{}={} ", a.name(), a.value())).collect()
}
fn areas(e: El) -> Vec<[usize; 4]> {
    let list = e.at("sqref").unwrap_or("").split_whitespace();
    list.take(5000).filter_map(area).collect()
}
impl Aside {
    pub fn read(kept: Kept, formats: &Formats, styles: Option<&str>, names: Vec<(String, String)>) -> Self {
        let mut out = Self::default();
        let (print, names) = names.into_iter().partition(|(n, _)| n.starts_with("_xlnm."));
        out.names = names;
        out.newer = kept.newer;
        let text = kept.text();
        let Ok(doc) = tree(&text) else { return out };
        let root = doc.root_element();
        let mut rules: Vec<(i64, Rule)> = vec![];
        for group in root.kids("conditionalFormatting") {
            let areas: Arc<[_]> = areas(group).into();
            for r in group.kids("cfRule").take(1000) {
                if rules.len() < 1000 {
                    let xml = text[r.range()].to_owned();
                    let areas = areas.clone();
                    rules.push((r.whole("priority").unwrap_or(0), Rule { areas, xml }));
                }
                for c in r.descendants().filter(|n| n.is("color")) {
                    if let Some(rgb) = formats.colour(c) {
                        out.colours.insert(key(c), rgb);
                    }
                }
            }
        }
        rules.sort_by_key(|r| r.0);
        out.rules = rules.into_iter().map(|r| r.1).collect();
        out.looks = formats.tones();
        let list = root.kid("dataValidations").into_iter();
        let mut groups = GROUPS;
        for c in list.flat_map(|l| l.kids("dataValidation")).take(5000) {
            let areas = areas(c);
            let Some(rest) = groups.checked_sub(areas.len()) else {
                break;
            };
            groups = rest;
            let say = |k: &str| c.at(k).unwrap_or("").to_owned();
            let formula = |k: &str| c.kid(k).map(|f| f.words()).unwrap_or_default();
            out.checks.push(Check {
                areas,
                kind: say("type"),
                how: c.at("operator").unwrap_or("between").to_owned(),
                first: formula("formula1"),
                second: formula("formula2"),
                title: say("errorTitle"),
                message: say("error"),
                hint: if c.at("showInputMessage").is_some_and(on) {
                    say("prompt")
                } else {
                    String::new()
                },
                stops: c.at("showErrorMessage").is_some_and(on) && c.at("errorStyle").is_none_or(|s| s == "stop"),
                blank: c.at("allowBlank").is_some_and(on),
            });
        }
        out.page = page(root, &print);
        out.protected = root
            .kid("sheetProtection")
            .filter(|p| p.at("sheet").is_some_and(on))
            .map(|p| p.at("password").is_some() || p.at("hashValue").is_some());
        if let Some(doc) = styles.and_then(|s| tree(s).ok()) {
            let list = doc.root_element().kid("cellXfs").into_iter();
            let open = |x: El| x.kid("protection").and_then(|p| p.at("locked")).is_some_and(|v| !on(v));
            out.unlocked = list.flat_map(|l| l.kids("xf")).take(70_000).map(open).collect();
        }
        out
    }
    /// What the screen needs, at the places where rows and columns are now. The changes of other sheets are told for
    /// the names that lead there.
    fn summary(&self, own: &str, moved: &[Change], others: &[(String, Value)]) -> Value {
        let areas = |list: &[[usize; 4]]| {
            let now = |a: &[usize; 4]| {
                let mut now = Some(a.map(|n| n + 1));
                for &change in moved {
                    now = now.and_then(|a| shift_rect(a, change).ok().flatten());
                }
                now
            };
            list.iter().filter_map(now).take(20).collect::<Vec<_>>()
        };
        // One whose cells were all deleted is gone.
        let listed = |list: &mut dyn Iterator<Item = Vec<[usize; 4]>>| {
            list.filter(|a| !a.is_empty()).take(100).collect::<Vec<_>>()
        };
        let mut page = self.page.clone();
        for &change in moved {
            follow(&mut page, change);
        }
        let names = self.names.iter().take(500).map(|(name, target)| {
            let here = moved.iter().map(|c| (own.to_owned(), *c));
            (name, scoped(target.clone(), here.chain(changes(others))))
        });
        json!({
            "protected": self.protected.is_some(),
            "password": self.protected == Some(true),
            "page": page,
            "newerChecks": self.newer,
            "views": self.views.summary(moved),
            "manual": self.manual,
            "names": names.collect::<Vec<_>>(),
            "rules": listed(&mut self.rules.iter().map(|r| areas(&r.areas))),
            "checks": listed(&mut self.checks.iter().map(|c| areas(&c.areas))),
        })
    }
}
/// The steps of other sheets as what they do to a reference.
fn changes(steps: &[(String, Value)]) -> impl Iterator<Item = (String, Change)> + '_ {
    let one = |(sheet, step): &(String, Value)| Some((sheet.clone(), step_change(step).ok().flatten()?));
    steps.iter().filter_map(one)
}
/// A formula after these changes. One that can't be followed stays, as the file would refuse the same change.
fn scoped(mut formula: String, changes: impl Iterator<Item = (String, Change)>) -> String {
    for (sheet, change) in changes {
        if let Ok(next) = change.scoped(&formula, &sheet, false) {
            formula = next;
        }
    }
    formula
}
/// The page after a row or a column moved, in the way it is written into the file.
fn follow(page: &mut Value, change: Change) {
    let key = if change.row { "breaks" } else { "columnBreaks" };
    for at in page[key].as_array_mut().into_iter().flatten() {
        let next = at.as_u64().and_then(|n| shift_break(n as usize, change).ok());
        *at = next.map_or(Value::Null, |n| json!(n));
    }
    if let Ok(area) = serde_json::from_value::<[usize; 4]>(page["area"].clone()) {
        match shift_rect(area, change) {
            Ok(Some(next)) => page["area"] = json!(next),
            _ => {
                page["area"] = Value::Null;
                page["areaOther"] = json!(true);
            }
        }
    }
    let key = if change.row { "titleRows" } else { "titleColumns" };
    if let Ok([a, b]) = serde_json::from_value::<[usize; 2]>(page[key].clone()) {
        match change.remap_range(a, b) {
            Ok(Some((a, b))) => page[key] = json!([a, b]),
            _ => {
                page["titleRows"] = Value::Null;
                page["titleColumns"] = Value::Null;
                page["titlesOther"] = json!(true);
            }
        }
    }
}
/// Millimetres of an inch, as pages are set in most of the world.
const INCH: f64 = 25.4;
fn mm(inches: f64) -> f64 {
    (inches * INCH * 10.).round() / 10.
}
pub(crate) const PAPERS: [(&str, i64); 6] = [
    ("letter", 1),
    ("legal", 5),
    ("a3", 8),
    ("a4", 9),
    ("a5", 11),
    ("tabloid", 3),
];
pub(crate) const AREA: &str = "_xlnm.Print_Area";
pub(crate) const TITLES: &str = "_xlnm.Print_Titles";
/// The names for printing that belong to the sheet at this place of the workbook, with what they stand for.
pub(crate) fn print_names(workbook: El, at: usize) -> Vec<(String, String)> {
    let list = workbook.kid("definedNames").into_iter();
    list.flat_map(|l| l.kids("definedName"))
        .filter(|n| n.at("localSheetId").and_then(|i| i.parse().ok()) == Some(at))
        .filter_map(|n| Some((n.at("name").filter(|l| [AREA, TITLES].contains(l))?, n)))
        .map(|(label, n)| (label.to_owned(), n.words()))
        .collect()
}
/// The parts of a list of cells, without the name of their sheet. A name can have a comma or a quote in it.
fn parts(target: &str) -> Vec<&str> {
    let mut quoted = false;
    let list = target.split(move |c| {
        quoted ^= c == '\'';
        c == ',' && !quoted
    });
    list.map(|p| p.rsplit('!').next().unwrap_or(p).trim()).collect()
}
/// How the page is set. Forms that can't be shown are only told of, so that they are never written over.
pub(crate) fn page(root: El, print: &[(String, String)]) -> Value {
    let (mut print_area, mut rows, mut columns) = (None, None, None);
    let (mut area_other, mut titles_other) = (false, false);
    for (name, target) in print {
        let list = parts(target);
        if name == AREA {
            match list.as_slice() {
                [one] if area(one).is_some() => print_area = area(one).map(|a| a.map(|n| n + 1)),
                _ => area_other = true,
            }
            continue;
        }
        for part in list {
            let cells = part.replace('$', "");
            let (a, b) = cells.split_once(':').unwrap_or_default();
            if let (Some(a), Some(b), None) = (row_of(a), row_of(b), rows) {
                rows = Some([a.min(b), a.max(b)]);
            } else if let (Some(a), Some(b), None) = (column_of(a), column_of(b), columns) {
                columns = Some([a.min(b), a.max(b)]);
            } else {
                titles_other = true;
            }
        }
    }
    if titles_other {
        (rows, columns) = (None, None);
    }
    let setup = root.kid("pageSetup");
    let at = |k: &str| setup.and_then(|p| p.whole(k));
    let size = at("paperSize");
    let paper = PAPERS.iter().find(|(_, n)| Some(*n) == size).map(|p| p.0);
    let fits = root
        .path("sheetPr/pageSetUpPr")
        .and_then(|p| p.at("fitToPage"))
        .is_some_and(on);
    let margins = root.kid("pageMargins");
    let margin = |k: &str, d: f64| mm(margins.and_then(|m| m.number(k)).unwrap_or(d).clamp(0., 10.));
    let options = root.kid("printOptions");
    let yes = |k: &str| options.and_then(|o| o.at(k)).is_some_and(on);
    let texts = root.kid("headerFooter");
    let text = |k: &str| texts.and_then(|t| t.kid(k)).map(|t| t.words()).unwrap_or_default();
    let breaks = |k: &str, most: i64| -> (Vec<i64>, bool) {
        let list = root.kid(k).into_iter().flat_map(|b| b.kids("brk"));
        let mut all: Vec<_> = list.take(1001).map(|b| b.whole("id").unwrap_or(0)).collect();
        let other = all.len() > 1000 || all.iter().any(|n| !(1..=most).contains(n));
        all.retain(|n| (1..=most).contains(n));
        all.truncate(1000);
        (all, other)
    };
    let (row_breaks, more_rows) = breaks("rowBreaks", 1_048_575);
    let (column_breaks, more_columns) = breaks("colBreaks", 16_383);
    let first = setup
        .filter(|p| p.at("useFirstPageNumber").is_some_and(on))
        .and_then(|p| p.whole("firstPageNumber"));
    let pages = |k: &str| at(k).unwrap_or(1).clamp(0, 32_767);
    let own = ["differentFirst", "differentOddEven"].map(|k| texts.and_then(|t| t.at(k)).is_some_and(on));
    let notes = setup.and_then(|p| p.at("cellComments"));
    let notes = NOTES.iter().find(|n| Some(n.1) == notes).map(|n| n.0);
    let mut out = json!({
        "paper": paper,
        "landscape": setup.and_then(|p| p.at("orientation")) == Some("landscape"),
        "scale": at("scale").unwrap_or(100).clamp(10, 400),
        "fit": fits.then(|| [pages("fitToWidth"), pages("fitToHeight")]),
        "margins": [margin("top", 0.75), margin("right", 0.7), margin("bottom", 0.75), margin("left", 0.7)],
        "grid": yes("gridLines"),
        "headings": yes("headings"),
        "centre": [yes("horizontalCentered"), yes("verticalCentered")],
        "across": setup.and_then(|p| p.at("pageOrder")) == Some("overThenDown"),
        "first": first.filter(|n| u32::try_from(*n).is_ok()),
        "header": sections(&text("oddHeader")),
        "footer": sections(&text("oddFooter")),
        "own": own,
        "firstHeader": sections(&text("firstHeader")),
        "firstFooter": sections(&text("firstFooter")),
        "evenHeader": sections(&text("evenHeader")),
        "evenFooter": sections(&text("evenFooter")),
        "notes": notes,
        "breaks": row_breaks,
        "columnBreaks": column_breaks,
        "area": print_area,
        "titleRows": rows,
        "titleColumns": columns,
    });
    let others = [
        ("areaOther", area_other),
        ("titlesOther", titles_other),
        ("breaksOther", more_rows || more_columns),
    ];
    for (key, _) in others.into_iter().filter(|o| o.1) {
        out[key] = json!(true);
    }
    out
}
fn row_of(s: &str) -> Option<usize> {
    s.parse().ok().filter(|n| (1..=1_048_576).contains(n))
}
fn column_of(s: &str) -> Option<usize> {
    let letters = !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphabetic());
    cell_at(&format!("{s}1")).filter(|_| letters).map(|c| c.1 + 1)
}
/// The left, middle and right text of a header. Nothing when it has fonts or pictures, which can't be shown here.
fn sections(text: &str) -> Option<[String; 3]> {
    let mut out = [String::new(), String::new(), String::new()];
    let mut now = 1;
    let mut rest = text.chars();
    while let Some(c) = rest.next() {
        if c != '&' {
            out[now].push(c);
            continue;
        }
        match rest.next()?.to_ascii_uppercase() {
            'L' => now = 0,
            'C' => now = 1,
            'R' => now = 2,
            '&' => out[now].push('&'),
            c => out[now].push_str(FIELDS.iter().find(|f| f.0 == c)?.1),
        }
    }
    Some(out)
}
/// Where the comments of the cells are printed.
pub(crate) const NOTES: [(&str, &str); 2] = [("end", "atEnd"), ("shown", "asDisplayed")];
pub(crate) const FIELDS: [(char, &str); 6] = [
    ('P', "{page}"),
    ('N', "{pages}"),
    ('A', "{sheet}"),
    ('F', "{file}"),
    ('D', "{date}"),
    ('T', "{time}"),
];

/// The rows or columns from one to another. They are sorted.
fn within(all: &[(usize, usize)], from: usize, to: usize) -> &[(usize, usize)] {
    let start = all.partition_point(|p| p.0 < from);
    let end = all.partition_point(|p| p.0 <= to);
    &all[start..end.max(start)]
}
/// How a typed value compares with the bounds of a check.
fn compared(how: &str, v: f64, a: f64, b: Option<f64>) -> Option<bool> {
    Some(match how {
        "between" => v >= a && v <= b?,
        "notBetween" => v < a || v > b?,
        "equal" => v == a,
        "notEqual" => v != a,
        "greaterThan" => v > a,
        "lessThan" => v < a,
        "greaterThanOrEqual" => v >= a,
        "lessThanOrEqual" => v <= a,
        _ => return None,
    })
}
impl Store {
    fn aside(&self) -> Option<&Aside> {
        self.excel.as_ref().map(|e| &e.aside)
    }
    /// The other sheets are told with their steps that are not in the file yet.
    pub fn aside_summary(&self, others: &[(String, Value)]) -> Value {
        self.aside().map_or(Value::Null, |a| {
            let mut said = a.summary(self.source_name(), self.shifts(), others);
            let [rows, columns] = &self.levels;
            said["groups"] = json!({
                "rows": self.groups(true),
                "columns": self.groups(false),
                "before": [rows.before, columns.before],
                "more": rows.too_many() || columns.too_many(),
            });
            if let Some(excel) = &self.excel {
                said["tables"] = excel.tables.summary();
            }
            said
        })
    }
    /// Whether one of these cells, counted from 1, has a check. The checks of a newer Excel can be anywhere.
    pub fn has_check(&self, [top, left, bottom, right]: [usize; 4]) -> bool {
        let now = |a: &[usize; 4]| {
            let first = Some(a.map(|n| n + 1));
            self.shifts()
                .iter()
                .fold(first, |a, &change| shift_rect(a?, change).ok().flatten())
        };
        let over = |[a, b, c, d]: [usize; 4]| a <= bottom && top <= c && b <= right && left <= d;
        self.aside()
            .is_some_and(|aside| aside.newer || aside.checks.iter().flat_map(|c| &c.areas).filter_map(now).any(over))
    }
    /// A bound of a check for the first of its cells, where rows and columns are now.
    fn bound_now(&self, check: &Check, bound: &str) -> String {
        let mut now = bound.to_owned();
        let quoted = bound.starts_with('"') && bound.ends_with('"') && bound.matches('"').count() == 2;
        if quoted || self.shifts().is_empty() {
            return now;
        }
        let mut areas: Vec<_> = check.areas.iter().map(|a| a.map(|n| n + 1)).collect();
        for &change in self.shifts() {
            if let Ok(next) = shift_condition(&now, &areas, change, self.source_name()) {
                now = next;
            }
            areas.retain_mut(|a| match shift_rect(*a, change) {
                Ok(Some(next)) => {
                    *a = next;
                    true
                }
                _ => false,
            });
        }
        now
    }
    pub fn protected(&self) -> bool {
        self.aside().is_some_and(|a| a.protected.is_some())
    }
    /// Whether a cell of a protected sheet may be changed all the same.
    pub fn unlocked(&self, row: usize, col: usize) -> bool {
        let Some((r, c)) = self.in_file(row, col) else {
            return false;
        };
        let Some(excel) = &self.excel else { return true };
        excel.aside.unlocked.get(excel.style_at(r, c)).copied().unwrap_or(false)
    }
    fn check_of(&self, row: usize, col: usize) -> Option<&Check> {
        let (r, c) = self.in_file(row, col)?;
        let inside = |a: &[usize; 4]| (a[0]..=a[2]).contains(&r) && (a[1]..=a[3]).contains(&c);
        self.aside()?.checks.iter().find(|k| k.areas.iter().any(inside))
    }
    /// Where the values of a list come from.
    fn source(&self, check: &Check) -> Option<Source> {
        if check.kind != "list" {
            return None;
        }
        let from = self.bound_now(check, check.first.trim());
        if let Some(words) = from.strip_prefix('"').and_then(|f| f.strip_suffix('"')) {
            return Some(Source::Words(words.to_owned()));
        }
        let own = from.rsplit_once('!').is_none_or(|(sheet, _)| {
            let sheet = sheet
                .strip_prefix('\'')
                .and_then(|s| s.strip_suffix('\''))
                .unwrap_or(sheet);
            sheet.replace("''", "'") == self.source_name()
        });
        let [a, b, c, d] = area(&from.rsplit('!').next()?.replace('$', "")).filter(|_| own)?;
        let last = c.min(self.rows().saturating_sub(1));
        if (last + 1).saturating_sub(a).saturating_mul(d + 1 - b) > 1000 {
            return None;
        }
        Some(Source::Cells([a, b, last, d]))
    }
    /// The values a cell can be given: the words of a list, or the cells of this sheet it names.
    fn choices(&self, check: &Check, at: (usize, usize)) -> Option<Vec<Value>> {
        // The words are read as they would be typed. A cell says itself what it holds.
        Some(match self.source(check)? {
            Source::Words(words) => {
                let colours = self.word_colours(at);
                let item = |w: &str| match colours.get(&plain(w)) {
                    Some(fill) => json!({"text":w,"fill":fill}),
                    None => json!({"text":w}),
                };
                words.split(',').map(|w| item(w.trim())).collect()
            }
            Source::Cells([a, b, c, d]) => (a..=c)
                .flat_map(|r| (b..=d).map(move |c| (r, c)))
                .filter(|&(r, c)| !self.value(r, c).is_empty())
                .map(|(r, c)| {
                    let (kind, value) = self.held(r, c);
                    json!({"text":self.value(r, c),"kind":kind,"value":value})
                })
                .collect(),
        })
    }
    /// The colours that rules give to single words in this cell. The first rule for a word counts.
    fn word_colours(&self, (row, col): (usize, usize)) -> HashMap<String, String> {
        let mut out = HashMap::new();
        let Some(aside) = self.aside() else { return out };
        let here = |a: &&Rule| {
            a.areas
                .iter()
                .any(|a| (a[0]..=a[2]).contains(&row) && (a[1]..=a[3]).contains(&col))
        };
        for rule in aside.rules.iter().filter(here) {
            let Ok(doc) = tree(&rule.xml) else { continue };
            let rule = doc.root_element();
            let look = rule
                .whole("dxfId")
                .and_then(|i| aside.looks.get(usize::try_from(i).ok()?));
            if let Some((word, fill)) = word_of(rule).zip(look.and_then(|l| l.fill.clone())) {
                out.entry(word).or_insert(fill);
            }
        }
        out
    }
    /// The kind of a cell and its value, written as it would be typed. A day comes as year, month and day.
    fn held(&self, row: usize, col: usize) -> (&'static str, String) {
        let kind = self.details(row, col).kind;
        let raw = self.raw(row, col);
        let day = |n: f64| numbers::show(n, "yyyy-mm-dd", self.late()).text;
        match kind {
            SheetKind::Number => ("number", raw.trim().to_owned()),
            SheetKind::Boolean => ("boolean", self.value(row, col).to_uppercase()),
            SheetKind::Date => match raw.trim().parse::<f64>().ok().or_else(|| iso(raw, self.late())) {
                Some(n) if n.fract() == 0. => ("date", day(n)),
                Some(n) => ("number", n.to_string()),
                None => ("text", raw.to_owned()),
            },
            _ => ("text", raw.to_owned()),
        }
    }
    /// Whether a typed value is one of the list, however the cells of the list show it.
    fn listed(&self, check: &Check, kind: &str, value: &str) -> Option<bool> {
        let number = |s: &str| s.trim().parse::<f64>().ok().filter(|n| n.is_finite());
        let typed = match kind {
            "date" => iso(value, self.late()),
            "number" => number(value),
            _ => None,
        };
        let [a, b, c, d] = match self.source(check)? {
            Source::Words(words) => {
                let same = |w: &str| w == value || typed.is_some() && typed == number(w);
                return Some(words.split(',').any(|w| same(w.trim())));
            }
            Source::Cells(cells) => cells,
        };
        // Most cells are told apart without copying them.
        let same = |r: usize, c: usize| {
            let raw = self.raw(r, c);
            match typed {
                Some(_) => {
                    typed == number(raw).or_else(|| raw.contains('-').then(|| iso(raw, self.late())).flatten())
                        && matches!(self.details(r, c).kind, SheetKind::Number | SheetKind::Date)
                }
                None if kind == "boolean" => {
                    self.value(r, c).eq_ignore_ascii_case(value) && self.details(r, c).kind == SheetKind::Boolean
                }
                None => raw == value && matches!(self.details(r, c).kind, SheetKind::Text | SheetKind::Error),
            }
        };
        Some((a..=c).any(|r| (b..=d).any(|c| same(r, c))))
    }
    /// What the screen shows about the check of a cell.
    pub fn check_shown(&self, row: usize, col: usize, others: &[(String, Value)]) -> Value {
        let Some(check) = self.check_of(row, col) else {
            return Value::Null;
        };
        let now = |bound: &str| scoped(self.bound_now(check, bound), changes(others));
        json!({"kind":check.kind,"how":check.how,"from":now(&check.first),"to":now(&check.second),"title":check.title,
            "message":check.message,"hint":check.hint,"choices":self.choices(check, (row, col))})
    }
    /// Refuses a value that the check of its cell does not allow. A check that can't be judged here lets it pass.
    pub fn check_typed(&self, row: usize, col: usize, kind: &str, value: &str) -> Result<()> {
        let Some(check) = self.check_of(row, col).filter(|c| c.stops) else {
            return Ok(());
        };
        // The result of a formula is checked by Excel neither.
        if kind == "clear" || kind == "formula" || value.trim().is_empty() && check.blank {
            return Ok(());
        }
        let number = value.trim().parse::<f64>().ok().filter(|v| v.is_finite());
        let day = || match kind {
            "date" => iso(value, self.late()),
            "number" => number,
            _ => None,
        };
        let bound = |f: &str| f.trim().parse::<f64>().ok();
        let judge = |v: Option<f64>| match (v, bound(&check.first)) {
            (_, None) => None,
            (None, _) => Some(false),
            (Some(v), Some(a)) => compared(&check.how, v, a, bound(&check.second)),
        };
        let fits = match check.kind.as_str() {
            "list" => self.listed(check, kind, value),
            "whole" => judge(number.filter(|v| v.fract() == 0. && kind == "number")),
            "decimal" => judge(number.filter(|_| kind == "number")),
            "textLength" => judge(Some(value.encode_utf16().count() as f64)),
            "date" => judge(day()),
            _ => None,
        };
        if fits != Some(false) {
            return Ok(());
        }
        let own = [check.title.trim(), check.message.trim()];
        let own: Vec<&str> = own.into_iter().filter(|s| !s.is_empty()).collect();
        Err(FfError::invalid(if own.is_empty() {
            self.expected(check)
        } else {
            own.join(": ")
        }))
    }
    fn expected(&self, check: &Check) -> String {
        let show = |f: &str| match f.trim().parse::<f64>() {
            Ok(n) if check.kind == "date" => numbers::show(n, "yyyy-mm-dd", self.late()).text,
            _ => f.trim().to_owned(),
        };
        let what = match check.kind.as_str() {
            "list" => return "Choose a value from the list for this cell.".into(),
            "whole" => "a whole number",
            "decimal" => "a number",
            "date" => "a date",
            _ => "text with a length",
        };
        let (a, b) = (show(&check.first), show(&check.second));
        let how = match check.how.as_str() {
            "notBetween" => format!("outside {a} to {b}"),
            "equal" => format!("of {a}"),
            "notEqual" => format!("other than {a}"),
            "greaterThan" => format!("above {a}"),
            "lessThan" => format!("below {a}"),
            "greaterThanOrEqual" => format!("of at least {a}"),
            "lessThanOrEqual" => format!("of at most {a}"),
            _ => format!("from {a} to {b}"),
        };
        format!("This cell takes {what} {how}.")
    }
    /// The colours that the rules of this sheet give to its cells now.
    pub fn tones(&self) -> BTreeMap<(usize, usize), Tone> {
        let mut out: BTreeMap<(usize, usize), (Tone, bool)> = BTreeMap::new();
        let Some(aside) = self.aside().filter(|a| !a.rules.is_empty()) else {
            return BTreeMap::new();
        };
        // In the order of the file, so that the cells of a rule are found without a look at all others.
        let (mut rows, mut cols) = (self.view_rows(), self.view_columns());
        rows.sort_unstable();
        cols.sort_unstable();
        let mut budget = CELLS;
        for rule in &aside.rules {
            let mut at = vec![];
            let mut spend = |n: usize| {
                let rest = budget.checked_sub(n);
                budget = rest.unwrap_or(0);
                rest.is_some()
            };
            let all = rule.areas.iter().all(|a| {
                let cols = within(&cols, a[1], a[3]);
                let rows = if cols.is_empty() {
                    &[]
                } else {
                    within(&rows, a[0], a[2])
                };
                spend(1)
                    && rows.iter().all(|&(_, r)| {
                        cols.iter().all(|&(_, c)| {
                            at.push((r, c));
                            spend(1 + self.raw(r, c).len() / 32)
                        })
                    })
            });
            if !all {
                break;
            }
            let Ok(doc) = tree(&rule.xml) else { continue };
            let number = |&(r, c): &(usize, usize)| {
                let raw = self.raw(r, c).trim();
                let first = raw.as_bytes().first()?;
                // Most cells are told apart without copying them.
                if !first.is_ascii_digit() && !b"-.+".contains(first) {
                    return None;
                }
                let value = raw.parse::<f64>().ok().or_else(|| iso(raw, self.late()));
                value
                    .filter(|v| v.is_finite() && matches!(self.details(r, c).kind, SheetKind::Number | SheetKind::Date))
            };
            let words = |&(r, c): &(usize, usize)| self.value(r, c).into_owned();
            let colour = |e: El| aside.colours.get(&key(e)).copied();
            let Ok(judged) = judge(doc.root_element(), &at, number, words, colour) else {
                continue;
            };
            let look = judged.style.and_then(|i| aside.looks.get(i));
            for (p, effect) in judged.effects {
                let (tone, done) = out.entry(p).or_default();
                if *done {
                    continue;
                }
                match effect {
                    Effect::Fill(c) => {
                        tone.fill.get_or_insert_with(|| hex(c));
                    }
                    Effect::Bar { share, colour, bare } => {
                        tone.bar.get_or_insert((share.clamp(0., 1.), hex(colour), bare));
                    }
                    Effect::Look => {
                        if let Some(l) = look {
                            tone.fill = tone.fill.take().or_else(|| l.fill.clone());
                            tone.colour = tone.colour.take().or_else(|| l.colour.clone());
                            tone.bold = tone.bold.or(l.bold);
                            tone.italic = tone.italic.or(l.italic);
                            tone.underline = tone.underline.or(l.underline);
                            tone.strike = tone.strike.or(l.strike);
                        }
                        *done = judged.stop;
                    }
                }
            }
        }
        out.into_iter().map(|(p, (tone, _))| (p, tone)).collect()
    }
}
impl Formats {
    /// The looks that rules can give, without lines and shades.
    fn tones(&self) -> Vec<Tone> {
        let looks = self.changed_looks().map(|(set, look, fill)| Tone {
            fill: fill.map(hex),
            colour: set[4].then(|| hex(look.colour)),
            bold: set[0].then_some(look.bold),
            italic: set[1].then_some(look.italic),
            underline: set[2].then_some(look.under != Line::None),
            strike: set[3].then_some(look.strike != Line::None),
            bar: None,
        });
        looks.collect()
    }
}
