//! Saved filter views of a sheet, in the form newer versions of Excel keep them. Only what can be shown here in the
//! same way is listed. Everything else stays in the file and is only counted.
use super::{
    edit::{shift_rect, Change},
    store::Store,
};
use crate::builtin::{
    numbers,
    pack::{on, tree, El, Step},
    xlsx::iso,
};
use ff_core::{FfError, Result, SheetKind};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;

/// Views one sheet can have, filters of one view, and values of one filter.
pub const VIEWS: usize = 100;
pub const FILTERS: usize = 32;
pub const VALUES: usize = 1_000;
pub const SORTS: usize = 5;
const WORD: usize = 1_024;

/// One rule for a column, which is counted from 1. The rows that keep all rules stay.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Filter {
    pub col: usize,
    pub op: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
    /// For the rule "any": texts as cells show them. An empty one stands for empty cells.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<String>,
    /// For the rule "any": years, months or days, such as 2024, 2024-03 or 2024-03-15.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub days: Vec<String>,
}
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Order {
    pub col: usize,
    #[serde(default)]
    pub desc: bool,
}
/// The cells with their headings, and which of the rows are shown in which order.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct View {
    pub area: [usize; 4],
    #[serde(default)]
    pub filters: Vec<Filter>,
    #[serde(default)]
    pub sort: Vec<Order>,
}
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Named {
    pub id: String,
    pub name: String,
    pub view: View,
}
/// What the sheet has of its own that a view depends on.
#[derive(Default)]
pub(super) struct Views {
    pub list: Vec<Named>,
    /// Views that only Excel can show.
    pub more: usize,
    /// The cells of the filter that the sheet has, and whether it hides rows already.
    pub filter: Option<([usize; 4], bool)>,
    pub tables: bool,
}
fn bad() -> FfError {
    FfError::invalid("This view can't be kept in the workbook.")
}
/// A name for a view as Excel takes it. The first one is the name of the sheet without a view.
pub fn named(name: &str) -> Result<()> {
    let length = name.encode_utf16().count();
    if name.trim() != name || !(1..=64).contains(&length) || name.chars().any(char::is_control) {
        return Err(FfError::invalid("Choose a name of up to 64 characters for the view."));
    }
    Ok(())
}
/// A year, a month or a day, as its numbers.
pub(super) fn day_parts(day: &str) -> Option<Vec<u32>> {
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit()).then(|| s.parse::<u32>().ok())?;
    let parts: Vec<_> = day.split('-').map(digits).collect::<Option<_>>()?;
    let fits = |at: usize, most: u32| parts.get(at).is_none_or(|n| (1..=most).contains(n));
    (matches!(day.len(), 4 | 7 | 10) && parts.len() == day.len() / 3 && fits(0, 9_999) && fits(1, 12) && fits(2, 31))
        .then_some(parts)
}
/// The text between the stars of a rule for a part of a text, without the signs that make a star an ordinary one.
fn part_of(pattern: &str) -> Option<String> {
    let inner = pattern.strip_prefix('*')?.strip_suffix('*')?;
    let mut out = String::new();
    let mut signs = inner.chars();
    while let Some(c) = signs.next() {
        match c {
            '~' => out.push(signs.next().filter(|n| matches!(n, '~' | '*' | '?'))?),
            '*' | '?' => return None,
            c => out.push(c),
        }
    }
    (!out.is_empty()).then_some(out)
}
pub(super) fn pattern(part: &str) -> String {
    let mut out = String::from("*");
    for c in part.chars() {
        if matches!(c, '~' | '*' | '?') {
            out.push('~');
        }
        out.push(c);
    }
    out + "*"
}
fn rule(col: usize, rule: El) -> Option<Filter> {
    let value = rule.at("val").unwrap_or("");
    let said = |op: &str, value: String| Filter {
        col,
        op: op.into(),
        value,
        ..Default::default()
    };
    match rule.at("operator").unwrap_or("equal") {
        "equal" => part_of(value).map(|v| said("contains", v)),
        "notEqual" if value.trim().is_empty() => Some(said("filled", String::new())),
        how @ ("greaterThan" | "lessThan") => {
            value.trim().parse::<f64>().ok().filter(|n| n.is_finite())?;
            let op = if how == "lessThan" { "less" } else { "greater" };
            Some(said(op, value.trim().to_owned()))
        }
        _ => None,
    }
}
/// The rules of one column, or nothing when one of them can't be shown here.
fn column(col: usize, filter: El) -> Option<Vec<Filter>> {
    let mut parts = filter.children().filter(|c| c.is_element());
    let part = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    match part.tag_name().name() {
        "customFilters" => {
            let rules: Vec<_> = part.kids("customFilter").map(|r| rule(col, r)).collect::<Option<_>>()?;
            let known = part.children().filter(|c| c.is_element()).count() == rules.len();
            let both = part.at("and").is_some_and(on);
            (known && (rules.len() == 1 || rules.len() == 2 && both)).then_some(rules)
        }
        "filters" => {
            let mut one = Filter {
                col,
                op: "any".into(),
                ..Default::default()
            };
            if part.at("calendarType").is_some_and(|c| c != "none") {
                return None;
            }
            for item in part.children().filter(|c| c.is_element()) {
                if one.values.len() + one.days.len() >= VALUES {
                    return None;
                }
                if item.is("filter") {
                    let text = item.at("val").filter(|v| !v.is_empty() && v.len() <= WORD)?;
                    one.values.push(text.to_owned());
                } else if item.is("dateGroupItem") {
                    let most = ["year", "month", "day"]
                        .iter()
                        .position(|k| item.at("dateTimeGrouping") == Some(k))?;
                    let number = |k| item.at(k)?.parse::<u32>().ok();
                    let mut day = format!("{:04}", number("year")?);
                    for key in &["month", "day"][..most] {
                        day += &format!("-{:02}", number(key)?);
                    }
                    day_parts(&day)?;
                    one.days.push(day);
                } else {
                    return None;
                }
            }
            if part.at("blank").is_some_and(on) {
                if one.values.is_empty() && one.days.is_empty() {
                    one.op = "empty".into();
                    return Some(vec![one]);
                }
                one.values.push(String::new());
            }
            (!one.values.is_empty() || !one.days.is_empty()).then(|| vec![one])
        }
        _ => None,
    }
}
fn children_of(node: El, known: &[&str]) -> bool {
    node.children()
        .filter(|c| c.is_element())
        .all(|c| known.contains(&c.tag_name().name()))
}
fn view(node: El) -> Option<Named> {
    let id = node.at("id").filter(|id| is_id(id))?.to_owned();
    let name = node.at("name").filter(|n| named(n).is_ok())?.to_owned();
    let mut filters = node.kids("nsvFilter");
    let own = filters.next()?;
    let table = own.at("tableId").is_some_and(|t| t != "0");
    if table || filters.next().is_some() || !children_of(node, &["nsvFilter"]) {
        return None;
    }
    if !children_of(own, &["columnFilter", "sortRules"]) {
        return None;
    }
    let area = own.at("ref").and_then(crate::builtin::xlsx::area)?.map(|n| n + 1);
    let col = |at: Option<&str>| {
        let n = area[1] + at?.parse::<usize>().ok()?;
        (n <= area[3]).then_some(n)
    };
    let mut out = View {
        area,
        ..Default::default()
    };
    for c in own.kids("columnFilter") {
        if !children_of(c, &["filter"]) || c.kids("filter").count() > 1 {
            return None;
        }
        let at = col(c.at("colId"))?;
        if let Some(f) = c.kid("filter") {
            out.filters.extend(column(at, f)?);
        }
    }
    if let Some(rules) = own.kid("sortRules") {
        if !children_of(rules, &["sortRule"]) || rules.at("caseSensitive").is_some_and(on) {
            return None;
        }
        for r in rules.kids("sortRule") {
            let how = r.kid("sortCondition").filter(|_| children_of(r, &["sortCondition"]))?;
            if how.at("sortBy").is_some_and(|b| b != "value") || how.at("customList").is_some() {
                return None;
            }
            out.sort.push(Order {
                col: col(r.at("colId"))?,
                desc: how.at("descending").is_some_and(on),
            });
        }
    }
    (out.filters.len() <= FILTERS && out.sort.len() <= SORTS).then_some(Named { id, name, view: out })
}
/// Whether a text is a number for a view in the way Excel writes it.
pub(super) fn is_id(id: &str) -> bool {
    let sizes = [8, 4, 4, 4, 12];
    let parts = id.strip_prefix('{').and_then(|s| s.strip_suffix('}')).unwrap_or("");
    let hex = |b: u8| b.is_ascii_digit() || (b'A'..=b'F').contains(&b);
    parts.split('-').map(str::len).eq(sizes) && parts.bytes().all(|b| b == b'-' || hex(b))
}
/// A part that can't be read is no reason to refuse the file. It counts as one view that only Excel can show.
pub(super) fn read(xml: &str) -> (Vec<Named>, usize) {
    let Ok(doc) = tree(xml) else { return (vec![], 1) };
    let mut list: Vec<Named> = vec![];
    let mut more = 0;
    for node in doc.root_element().kids("namedSheetView").take(10_000) {
        match view(node).filter(|v| list.len() < VIEWS && list.iter().all(|o| o.id != v.id)) {
            Some(v) => list.push(v),
            None => more += 1,
        }
    }
    (list, more)
}
/// Cells after a change. A row or a column that moves inside of them leaves them as they are, unless it is the row with
/// the headings.
pub(super) fn moved(area: [usize; 4], change: Change, headings: bool) -> Result<Option<[usize; 4]>> {
    let [a, b, c, d] = area;
    let own = if change.row {
        a + usize::from(headings)..=c
    } else {
        b..=d
    };
    match change.to {
        Some(to) if own.contains(&change.at) && own.contains(&to) && own.start() < own.end() => Ok(Some(area)),
        _ => shift_rect(area, change),
    }
}
/// A view after a row or a column moved. A rule for a column that was deleted goes with it.
fn follow(view: &View, change: Change) -> Option<View> {
    let mut out = view.clone();
    out.area = moved(out.area, change, true).ok()??;
    if !change.row {
        let next = |col: usize| change.remap(col).ok().flatten();
        out.filters.retain_mut(|f| next(f.col).map(|n| f.col = n).is_some());
        out.sort.retain_mut(|s| next(s.col).map(|n| s.col = n).is_some());
    }
    Some(out)
}
impl Views {
    /// The views for the screen, where rows and columns are now.
    pub fn summary(&self, moved: &[Change]) -> Value {
        let list = self.list.iter().filter_map(|v| {
            let now = moved.iter().try_fold(v.view.clone(), |v, c| follow(&v, *c))?;
            Some(json!({"id":v.id,"name":v.name,"filters":now.filters,"sort":now.sort}))
        });
        json!({"list": list.collect::<Vec<_>>(), "more": self.more})
    }
}
/// Compared as a filter of Excel does it, without regard to capitals.
pub fn word(text: &str) -> String {
    text.to_lowercase()
}
/// What one column of a view keeps in Excel, which looks at the kind of a cell and not only at its text.
enum Kept {
    List(HashSet<String>, Vec<String>, bool),
    Rules(Vec<(String, String, f64)>),
}
impl Store {
    /// The day of a cell that is a date, such as 2024-03-15.
    pub fn day(&self, row: usize, col: usize) -> Option<String> {
        let cell = self.details(row, col);
        let raw = cell.raw.trim();
        let number = raw.parse::<f64>().ok().or_else(|| iso(raw, self.late()));
        let number = number.filter(|n| cell.kind == SheetKind::Date && n.is_finite())?;
        Some(numbers::show(number, "yyyy-mm-dd", self.late()).text).filter(|d| d.len() == 10)
    }
    fn keeps(&self, kept: &Kept, row: usize, col: usize) -> bool {
        match kept {
            Kept::List(words, days, blank) => {
                let text = self.value(row, col);
                if text.is_empty() {
                    return *blank;
                }
                match self.day(row, col) {
                    Some(day) => days.iter().any(|d| day.starts_with(d.as_str())),
                    None => words.contains(&word(&text)),
                }
            }
            Kept::Rules(rules) => {
                let cell = self.details(row, col);
                let number = matches!(cell.kind, SheetKind::Number | SheetKind::Date)
                    .then(|| {
                        cell.raw
                            .trim()
                            .parse::<f64>()
                            .ok()
                            .or_else(|| iso(&cell.raw, self.late()))
                    })
                    .flatten();
                rules.iter().all(|(op, value, limit)| match op.as_str() {
                    "filled" => !cell.text.is_empty(),
                    "contains" => cell.kind == SheetKind::Text && word(&cell.text).contains(value),
                    "greater" => number.is_some_and(|n| n > *limit),
                    _ => number.is_some_and(|n| n < *limit),
                })
            }
        }
    }
    /// The view on the screen in words that Excel understands, or why there are none. The rows that Excel would show
    /// are worked out from those words alone and must be the same ones. `order` has the shown rows and `head` how
    /// many of them are headings.
    pub fn say_view(
        &self,
        filters: &[Filter],
        sort: &[(Order, bool)],
        order: &[u32],
        head: usize,
    ) -> std::result::Result<View, String> {
        let no = |why: &str| Err(why.to_owned());
        let Some(excel) = &self.excel else {
            return no("this kind of file has no place for views");
        };
        if excel.stream_save {
            return no("the workbook is very large");
        }
        if self.protected() {
            return no("the sheet is protected");
        }
        let views = &excel.aside.views;
        if views.tables {
            return no("the sheet has a table with a filter of its own");
        }
        if views.list.len() + views.more >= VIEWS {
            return no("the sheet has as many views as it can take");
        }
        let top = self.source_row(self.heading);
        let used = |r: &usize| (0..self.columns()).any(|c| !self.raw(*r, c).is_empty());
        let last = (self.heading + 1..self.rows())
            .rev()
            .find(used)
            .map(|r| self.source_row(r));
        let Some(bottom) = last.filter(|_| self.columns() > 0) else {
            return no("there are no rows below the headings");
        };
        // The empty columns that the screen adds behind the table are no part of the view.
        let chosen = filters.iter().map(|f| f.col).chain(sort.iter().map(|s| s.0.col));
        let filled = |c: &usize| (self.heading..self.rows()).any(|r| !self.raw(r, c - 1).is_empty());
        let right = (1..=self.columns()).rev().find(filled).unwrap_or(1);
        let mut area = [top, 1, bottom, chosen.fold(right, usize::max)];
        if let Some((own, hides)) = &views.filter {
            let now = self.shifts().iter().try_fold(*own, |a, c| moved(a, *c, true).ok()?);
            let whole = now.filter(|a| a[0] == top && a[1] == 1 && a[2] >= bottom && a[3] >= area[3]);
            match whole {
                Some(own) if !hides => area = own,
                _ => return no("the sheet has another filter already"),
            }
        }
        let mut columns: Vec<(usize, Kept)> = vec![];
        let mut said: Vec<Filter> = vec![];
        for f in filters {
            let mut next = f.clone();
            let col = f
                .col
                .checked_sub(1)
                .filter(|c| *c < self.columns())
                .ok_or("a column is not there")?;
            match f.op.as_str() {
                "equals" => {
                    let rows = self.heading + 1..self.rows();
                    let same = rows.filter(|r| self.raw(*r, col) == f.value).take(100_000);
                    let mut texts = HashSet::new();
                    for r in same {
                        let (list, text) = match self.day(r, col) {
                            Some(day) => (&mut next.days, day),
                            None => (&mut next.values, self.value(r, col).into_owned()),
                        };
                        if texts.insert(text.clone()) && list.len() < VALUES {
                            list.push(text);
                        }
                    }
                    (next.op, next.value) = ("any".into(), String::new());
                }
                "month" | "year" => {
                    next.days = vec![std::mem::take(&mut next.value)];
                    next.op = "any".into();
                }
                "quarter" => {
                    let (year, n) = f
                        .value
                        .split_once(" Q")
                        .ok_or("the filter has a quarter that is not known")?;
                    let first = n.parse::<u32>().ok().filter(|n| (1..=4).contains(n)).unwrap_or(1) * 3 - 2;
                    next.days = (first..first + 3).map(|m| format!("{year}-{m:02}")).collect();
                    (next.op, next.value) = ("any".into(), String::new());
                }
                "empty" => {
                    next = Filter {
                        col: f.col,
                        op: "empty".into(),
                        ..Default::default()
                    }
                }
                "display" => {
                    next.values = vec![std::mem::take(&mut next.value)];
                    next.op = "any".into();
                }
                "any" | "contains" | "greater" | "less" | "filled" => {}
                "colour" => return no("a view in Excel can't say this colour"),
                _ => return no("a view in Excel can't say one of the filters"),
            }
            if next.op == "any" && next.days.iter().any(|d| day_parts(d).is_none()) {
                return no("a view in Excel can't say one of the filters");
            }
            if next.op == "any" && next.values.is_empty() && next.days.is_empty() {
                return no("no row has the value of a filter");
            }
            let odd = |t: &String| t.len() > WORD || t.chars().any(char::is_control);
            if odd(&next.value) || next.values.iter().any(odd) {
                return no("a value has a line break or is very long");
            }
            if next.values.len() + next.days.len() > VALUES {
                return no("a filter has very many values");
            }
            let limit = f.value.trim().replace(',', "").parse::<f64>().unwrap_or(f64::NAN);
            if matches!(next.op.as_str(), "greater" | "less") {
                if !limit.is_finite() {
                    return no("a filter compares with something that is not a number");
                }
                next.value = limit.to_string();
            }
            let rule = matches!(next.op.as_str(), "contains" | "greater" | "less" | "filled");
            if next.op == "contains" && next.value.trim().is_empty() {
                continue;
            }
            let part = (next.op.clone(), word(&next.value), limit);
            match columns.iter_mut().find(|(c, _)| *c == col) {
                Some((_, Kept::Rules(rules))) if rule && rules.len() < 2 => rules.push(part),
                Some(_) => return no("one column has more rules than a view in Excel can say"),
                None if rule => columns.push((col, Kept::Rules(vec![part]))),
                None => {
                    let blank = next.op == "empty" || next.values.iter().any(String::is_empty);
                    let words = next.values.iter().map(|v| word(v)).collect();
                    columns.push((col, Kept::List(words, next.days.clone(), blank)));
                }
            }
            said.push(next);
        }
        let hidden: HashSet<_> = self.hidden_rows().iter().collect();
        let shown: HashSet<u32> = order[head.min(order.len())..].iter().copied().collect();
        // Rows below the last filled one are outside of the view and never seen.
        let end = self.rows().min(self.heading + 1 + bottom.saturating_sub(top));
        for r in self.heading + 1..end {
            let keeps = columns.iter().all(|(c, kept)| self.keeps(kept, r, *c));
            let gone = !hidden.is_empty() && hidden.contains(&self.source_row(r));
            if !gone && keeps != shown.contains(&(r as u32)) {
                return no("Excel would show other rows with these filters");
            }
        }
        for (s, number) in sort {
            let col = s
                .col
                .checked_sub(1)
                .filter(|c| *c < self.columns())
                .ok_or("a column is not there")?;
            let wrong = (self.heading + 1..self.rows()).any(|r| {
                let raw = self.raw(r, col);
                !raw.is_empty() && raw.trim().parse::<f64>().is_ok() != *number
            });
            if wrong {
                return no("Excel sorts numbers and texts of one column in another way");
            }
        }
        Ok(View {
            area,
            filters: said,
            sort: sort.iter().map(|s| s.0.clone()).collect(),
        })
    }
}
impl View {
    /// A view comes from the page, so it is looked at again before it is written.
    pub(super) fn check(&self) -> Result<()> {
        let [a, b, c, d] = self.area;
        let own = |col: usize| (b..=d).contains(&col);
        let short = |v: &String| v.len() <= WORD && !v.chars().any(char::is_control);
        let known = |f: &Filter| {
            own(f.col)
                && matches!(
                    f.op.as_str(),
                    "any" | "empty" | "filled" | "contains" | "greater" | "less"
                )
                && f.values.len() + f.days.len() <= VALUES
                && (f.op != "any" || !f.values.is_empty() || !f.days.is_empty())
                && f.values.iter().chain([&f.value]).all(short)
                && f.days.iter().all(|d| day_parts(d).is_some())
                && (!matches!(f.op.as_str(), "greater" | "less") || f.value.parse::<f64>().is_ok_and(f64::is_finite))
        };
        let fits = 1 <= a && a < c && c <= 1_048_576 && 1 <= b && b <= d && d <= 16_384;
        if !fits
            || self.filters.len() > FILTERS
            || self.sort.len() > SORTS
            || !self.filters.iter().all(known)
            || !self.sort.iter().all(|s| own(s.col))
        {
            return Err(bad());
        }
        for f in &self.filters {
            let same: Vec<_> = self.filters.iter().filter(|o| o.col == f.col).collect();
            if same.len() > 2 || same.len() == 2 && same.iter().any(|o| matches!(o.op.as_str(), "any" | "empty")) {
                return Err(bad());
            }
        }
        Ok(())
    }
}
