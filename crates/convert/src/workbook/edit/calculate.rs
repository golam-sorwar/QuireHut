//! Evaluate only local, allow-listed functions. A workbook can't supply code,
//! external data, or references to another file.
mod arrays;
mod data;
mod dates;
mod functions;
mod money;
mod parser;
mod ranges;
mod reach;
mod settle;
mod solve;
mod text;
use super::formula::{function, number, Action};
use super::*;
use crate::{builtin::xlsx::cell_at, workbook::store::Store};
pub(super) use data::Data;
use data::Input;
pub(in crate::workbook) use reach::has_parts;
pub(super) use settle::{origin, settle, Known, Sure};
pub(crate) use solve::Solved;
use std::collections::BTreeSet;

#[derive(Default)]
struct Values {
    cells: HashMap<Coord, Data>,
    formulas: HashMap<Coord, String>,
    blocked: HashSet<Coord>,
    /// Formulas without a result in the file.
    missing: BTreeSet<Coord>,
    solved: Solved,
    /// Formulas that were not carried to their cell, because they are too long to be calculated or too many.
    long: HashSet<Coord>,
    /// Formulas with a part of a sum, which other parts leave out.
    subtotals: HashSet<Coord>,
    /// Formulas that fill several cells, with the first and the last of them.
    arrays: Vec<(Coord, Coord, String)>,
    /// Array formulas with a single result. They stand among the other formulas.
    single: HashSet<Coord>,
    /// The cells that such a formula fills besides its own. They have a value and no formula.
    filled: HashSet<Coord>,
    /// There are too many of these cells to know them all.
    wide: bool,
    hidden: HashSet<usize>,
    /// The first and the last row of each filter that hides some of them.
    filters: Vec<(usize, usize)>,
    /// A table may have such a filter, but nobody looked.
    unsure: bool,
    last_row: usize,
    last_col: usize,
    /// What the formulas gave exactly, from the cells of the file.
    sure: HashMap<Coord, Data>,
}
impl Values {
    /// The saved result when a formula gives the same as before, or the same in 15 digits. Another program may have
    /// rounded it, and the cells that use it go on with what the file says.
    fn kept(&self, at: Coord, value: Data) -> Data {
        let Some(saved) = self.cells.get(&at) else { return value };
        let near = matches!((value.numeric(), saved.numeric()), (Some(x), Some(y)) if x == y || data::near(x, y));
        if near || self.sure.get(&at) == Some(&value) {
            saved.clone()
        } else {
            value
        }
    }
}
/// What an operator may do with a whole range.
#[derive(Clone, Copy, PartialEq)]
enum Ranges {
    No,
    Whole,
    /// Somebody types the formula, and it is written as an array formula when it needs one.
    Typed,
}
/// A longer formula is not calculated.
const LONGEST: usize = 1024;
fn bad() -> FfError {
    FfError::invalid("Check the formula, its arguments and its cell references.")
}
fn unclear() -> FfError {
    FfError::invalid("It uses a text that can be a date, a time or an amount, depending on the country.")
}
pub(super) fn import_strings(book: &mut Book) -> Result<Vec<String>> {
    let Some(path) = book
        .rels
        .values()
        .find(|r| !r.outside && r.kind == "sharedStrings")
        .map(|r| r.target.clone())
    else {
        return Ok(Vec::new());
    };
    let src = read_text(book, &path)?;
    let doc = tree(&src)?;
    Ok(doc.root_element().kids("si").map(inline_text).collect())
}
pub(super) fn inline_text(n: El) -> String {
    n.descendants()
        .filter(|c| {
            c.is_element() && c.tag_name().name() == "t" && !c.ancestors().any(|a| a.tag_name().name() == "rPh")
        })
        .filter_map(|c| c.text())
        .collect()
}
fn read(xml: &str, strings: &[String], late: bool) -> Result<Values> {
    let d = tree(xml)?;
    let mut v = Values::default();
    let (mut filled, _) = shared::listed(d.root_element(), LONGEST)?;
    let mut room = 200_000usize;
    let mut row = 0;
    let mut budget = SIZE;
    let mut max_col = 0;
    for r in d.root_element().kid("sheetData").ok_or_else(missing)?.kids("row") {
        row = row_number(r, row)?;
        if matches!(r.at("hidden"), Some("1" | "true")) {
            v.hidden.insert(row);
        }
        let mut col = 0;
        for c in r.kids("c") {
            col = column_number(c, row, col)?;
            max_col = max_col.max(col);
            let pos = (row, col);
            if let Some(f) = c.kid("f") {
                if crate::builtin::xlsx::unworked(c) {
                    v.missing.insert(pos);
                }
                if let Some(text) = filled.remove(&pos) {
                    v.formulas.insert(pos, text);
                } else if matches!(f.at("t"), Some("array" | "dataTable")) {
                    let [a, b, c, d] = f.at("ref").and_then(crate::builtin::xlsx::area).ok_or_else(bad)?;
                    let text = f.words();
                    if (a, b, c, d) == (row - 1, col - 1, row - 1, col - 1)
                        && f.at("t") == Some("array")
                        && !text.is_empty()
                    {
                        v.formulas.insert(pos, text);
                        v.single.insert(pos);
                    } else {
                        v.blocked.insert(pos);
                        match room.checked_sub((c - a + 1).saturating_mul(d - b + 1)) {
                            Some(left) => {
                                room = left;
                                v.filled
                                    .extend((a..=c).flat_map(|r| (b..=d).map(move |c| (r + 1, c + 1))));
                                v.filled.remove(&pos);
                                if f.at("t") == Some("array") && !text.is_empty() {
                                    v.arrays.push((pos, (c + 1, d + 1), text));
                                }
                            }
                            None => v.wide = true,
                        }
                    }
                } else if f.at("t").is_some_and(|t| t != "normal") || f.text().is_none() {
                    v.blocked.insert(pos);
                    if f.at("t") == Some("shared") {
                        v.long.insert(pos);
                    }
                } else {
                    v.formulas.insert(pos, f.words());
                }
            }
            let raw = c.kid("v").and_then(|n| n.text()).unwrap_or("");
            let value = match c.at("t").unwrap_or("n") {
                "inlineStr" => c.kid("is").map(|i| Data::Text(inline_text(i))),
                "s" => {
                    let text = raw.parse::<usize>().ok().and_then(|i| strings.get(i)).ok_or_else(bad)?;
                    budget = budget.checked_sub(text.len()).ok_or_else(large)?;
                    Some(Data::Text(text.clone()))
                }
                "str" if v.missing.contains(&pos) => None,
                "str" => Some(Data::Text(raw.to_owned())),
                "e" if raw.is_empty() => None,
                "e" => Some(Data::fault(raw)),
                "b" | "d" if v.missing.contains(&pos) => None,
                "b" => Some(Data::raw("boolean", raw, late)?),
                "d" => Some(Data::raw("date", raw, late)?),
                "n" if raw.is_empty() => None,
                "n" => Some(Data::Num(raw.parse().map_err(|_| bad())?).check()?),
                _ => {
                    v.blocked.insert(pos);
                    None
                }
            };
            if let Some(value) = value {
                v.cells.insert(pos, value);
            }
        }
    }
    let formulas = v.formulas.iter().chain(v.arrays.iter().map(|(at, _, f)| (at, f)));
    let parts = formulas.filter(|(_, f)| f.to_ascii_uppercase().contains("SUBTOTAL("));
    v.subtotals = parts.map(|(at, _)| *at).collect();
    v.filters.extend(filter_rows(d.root_element()));
    v.unsure = d.root_element().kid("tableParts").is_some();
    v.blocked.extend(&v.filled);
    v.last_row = row;
    v.last_col = max_col;
    Ok(v)
}
/// The rows of a filter that leaves some of them out.
fn filter_rows(root: El) -> Option<(usize, usize)> {
    let filter = root.kid("autoFilter").filter(|f| f.kid("filterColumn").is_some())?;
    let [top, _, bottom, _] = filter.at("ref").and_then(crate::builtin::xlsx::area)?;
    Some((top + 1, bottom + 1))
}
fn part_sum(e: &Edit) -> bool {
    e.kind.as_deref() == Some("formula") && e.value.to_ascii_uppercase().contains("SUBTOTAL(")
}
struct Page<'a> {
    values: &'a Values,
    edits: &'a BTreeMap<Coord, Edit>,
    store: Option<&'a Store>,
    /// The rows that are hidden in the open sheet, in their order.
    away: &'a [usize],
    /// The same as `subtotals` among what was typed.
    parts: HashSet<Coord>,
    visiting: HashSet<Coord>,
    computed: HashMap<Coord, Data>,
    other: &'a HashMap<String, Values>,
    name: &'a str,
    remaining: usize,
    text_left: usize,
    late: bool,
    names: &'a HashMap<String, String>,
    at: Coord,
    spills: BTreeMap<Coord, Coord>,
    children: HashMap<Coord, Data>,
    rewritten: Option<&'a HashSet<Coord>>,
    ranges: Ranges,
    /// The formula that was typed needed whole ranges.
    ranged: bool,
    /// Every formula is checked alone, against the saved results of all other cells.
    saved: bool,
    /// Results of all sheets that are certain already.
    settled: Option<&'a HashMap<String, HashMap<Coord, Data>>>,
}
impl<'a> Page<'a> {
    fn new(
        values: &'a Values,
        edits: &'a BTreeMap<Coord, Edit>,
        other: &'a HashMap<String, Values>,
        name: &'a str,
        names: &'a HashMap<String, String>,
        late: bool,
    ) -> Self {
        Self {
            values,
            edits,
            store: None,
            away: &[],
            parts: edits.iter().filter(|(_, e)| part_sum(e)).map(|(at, _)| *at).collect(),
            visiting: HashSet::new(),
            computed: HashMap::new(),
            other,
            name,
            remaining: 2_100_000,
            text_left: SIZE,
            late,
            names,
            at: (1, 1),
            spills: BTreeMap::new(),
            children: HashMap::new(),
            rewritten: None,
            ranges: Ranges::No,
            ranged: false,
            saved: false,
            settled: None,
        }
    }
    fn last_row(&self) -> usize {
        self.values
            .last_row
            .max(self.edits.keys().next_back().map_or(0, |p| p.0))
            .max(self.store.map_or(0, |s| s.source_row(s.rows().saturating_sub(1))))
    }
    fn last_col(&self, sheet: &str) -> Result<usize> {
        if !self.local(sheet) {
            return Ok(self.other.get(&sheet.to_ascii_lowercase()).ok_or_else(bad)?.last_col);
        }
        Ok(self
            .values
            .last_col
            .max(self.edits.keys().map(|p| p.1).max().unwrap_or(0))
            .max(self.store.map_or(0, Store::columns)))
    }
    fn local(&self, sheet: &str) -> bool {
        sheet.is_empty() || sheet.eq_ignore_ascii_case(self.name)
    }
    fn exclude(&self, sheet: &str, at: Coord, hidden: bool) -> Result<bool> {
        let v = if self.local(sheet) {
            self.values
        } else {
            self.other.get(&sheet.to_ascii_lowercase()).ok_or_else(bad)?
        };
        let out = v.hidden.contains(&at.0) || self.away.binary_search(&at.0).is_ok();
        // A row that a filter hides never counts, and one that a person hid only for some codes.
        let filtered = v.filters.iter().any(|(top, bottom)| (top..=bottom).contains(&&at.0));
        if out && !hidden && !filtered && v.unsure {
            return Err(FfError::invalid("A filter may hide some of its rows."));
        }
        let typed = self.local(sheet) && self.edits.get(&at).is_some_and(|e| e.kind.is_some());
        let parts = if typed { &self.parts } else { &v.subtotals };
        Ok(out && (hidden || filtered) || parts.contains(&at))
    }
    fn region(&mut self, sheet: &str, at: Coord, height: usize, width: usize, whole: bool) -> Result<Input> {
        if at.0 == 0
            || at.1 == 0
            || height == 0
            || width == 0
            || at.0.saturating_add(height) > 1_048_577
            || at.1.saturating_add(width) > 16_385
            || height.saturating_mul(width) > if whole { 1_048_576 } else { 100_000 }
        {
            return Err(bad());
        }
        let mut items = Vec::with_capacity(height * width);
        for row in at.0..at.0 + height {
            for col in at.1..at.1 + width {
                let v = self.typed_cell(sheet, (row, col))?;
                if let Data::Text(t) = &v {
                    self.text_left = self.text_left.checked_sub(t.len()).ok_or_else(large)?;
                }
                items.push(v)
            }
        }
        let mut input = Input::grid(items, width)?;
        input.reference = Some((sheet.into(), at));
        Ok(input)
    }
    fn original(&self, at: Coord) -> Result<Data> {
        let Some(s) = self.store else {
            return Ok(self.values.cells.get(&at).cloned().unwrap_or(Data::Empty));
        };
        if let Some(v) = self.values.solved.cells.get(&at) {
            return Ok(v.clone());
        }
        let Some(r) = s.source_index(at.0) else {
            return Ok(Data::Empty);
        };
        if at.1 > s.columns() {
            return Ok(Data::Empty);
        }
        let c = s.details(r, at.1 - 1);
        if c.raw.is_empty() {
            // A formula without a result is unknown, not empty.
            let unknown = c.doubtful && c.formula.is_some();
            return if unknown { Err(bad()) } else { Ok(Data::Empty) };
        }
        match c.kind {
            SheetKind::Text => Data::Text(c.raw).check(),
            SheetKind::Number => Data::Num(c.raw.parse().map_err(|_| bad())?).check(),
            SheetKind::Date => match c.raw.parse::<f64>() {
                Ok(d) => Data::Date(d).check(),
                Err(_) => Data::raw("date", &c.raw, self.late),
            },
            SheetKind::Boolean => Data::raw("boolean", &c.raw, self.late),
            SheetKind::Error => Ok(Data::fault(&c.raw)),
        }
    }
    fn typed_cell(&mut self, sheet: &str, at: Coord) -> Result<Data> {
        self.remaining = self.remaining.checked_sub(1).ok_or_else(large)?;
        let certain = |name: &str| self.settled.and_then(|s| s.get(&name.to_ascii_lowercase())?.get(&at));
        if !self.local(sheet) {
            let v = self.other.get(&sheet.to_ascii_lowercase()).ok_or_else(bad)?;
            if let Some(v) = certain(sheet) {
                return Ok(v.clone());
            }
            if (v.blocked.contains(&at) || v.formulas.contains_key(&at)) && !(self.saved && v.cells.contains_key(&at)) {
                return Err(bad());
            }
            return Ok(v.cells.get(&at).cloned().unwrap_or(Data::Empty));
        }
        if self.saved && !self.visiting.is_empty() {
            let formula = self.values.blocked.contains(&at) || self.values.formulas.contains_key(&at);
            return if formula {
                self.values.cells.get(&at).cloned().ok_or_else(bad)
            } else {
                self.original(at)
            };
        }
        if let Some(v) = self
            .computed
            .get(&at)
            .or_else(|| self.children.get(&at))
            .or_else(|| certain(self.name))
        {
            return Ok(v.clone());
        }
        let e = self.edits.get(&at);
        let expr = if let Some((kind, value)) = e.and_then(|e| e.kind.as_deref().map(|k| (k, e.value.as_str()))) {
            if kind != "formula" {
                return Data::raw(kind, value, self.late);
            }
            value.trim().strip_prefix('=').ok_or_else(bad)?
        } else {
            if self.values.blocked.contains(&at) {
                return Err(bad());
            }
            let Some(f) = self.values.formulas.get(&at) else {
                return self.original(at);
            };
            f.as_str()
        };
        if self.visiting.len() >= 24 || expr.len() > LONGEST {
            return Err(large());
        }
        self.remaining = self.remaining.checked_sub(reach::effort(expr)).ok_or_else(large)?;
        if !self.visiting.insert(at) {
            return Err(FfError::invalid(format!(
                "{} is part of a circular reference.",
                address(at)
            )));
        }
        let typed = e.is_some_and(|e| e.kind.is_some());
        let ranges = if typed {
            Ranges::Typed
        } else if self.values.single.contains(&at) {
            Ranges::Whole
        } else {
            Ranges::No
        };
        let old = (self.at, self.ranges, self.ranged);
        (self.at, self.ranges, self.ranged) = (at, ranges, false);
        let result = self.parse(expr);
        let ranged = self.ranged;
        (self.at, self.ranges, self.ranged) = old;
        self.visiting.remove(&at);
        let input = result?;
        if input.items.len() > 1 || input.blanks > 0 {
            if input.items.len() > 10000
                || input.blanks > 0
                || self.children.len() + input.items.len() > 10000
                || e.is_none()
            {
                return Err(large());
            }
            let end = (at.0 + input.height() - 1, at.1 + input.width - 1);
            if end.0 > 1_048_576 || end.1 > 16384 {
                return Err(large());
            }
            let mut cells = Vec::new();
            for (i, d) in input.items.iter().enumerate().skip(1) {
                let k = (at.0 + i / input.width, at.1 + i % input.width);
                if self.children.contains_key(&k)
                    || self.edits.contains_key(&k)
                    || self.values.formulas.contains_key(&k)
                    || self.values.blocked.contains(&k)
                    || self.original(k)? != Data::Empty
                {
                    return Err(FfError::invalid(format!(
                        "{} would overwrite {}. Make room for the result.",
                        address(at),
                        address(k)
                    )));
                }
                cells.push((k, d.clone()));
            }
            self.children.extend(cells);
            self.spills.insert(at, end);
        } else if ranged {
            // A single result, but only an array formula gives it.
            self.spills.insert(at, at);
        }
        let first = input.items.into_iter().next().ok_or_else(bad)?;
        let mut value = if first == Data::Empty { Data::Num(0.) } else { first };
        // An error of values can also mean that a text was not understood, so nobody gets that for an empty formula.
        if !typed && self.values.missing.contains(&at) && value == Data::Fault("#VALUE!") {
            return Err(FfError::invalid(
                "Its result would be #VALUE!. Check the cells it uses.",
            ));
        }
        if !typed && !self.saved {
            value = self.values.kept(at, value);
        }
        if let Data::Text(t) = &value {
            self.text_left = self.text_left.checked_sub(t.len()).ok_or_else(large)?;
        }
        self.computed.insert(at, value.clone());
        Ok(value)
    }
    fn parse(&mut self, expr: &str) -> Result<Input> {
        let mut p = Parser { src: expr, page: self };
        let v = p.typed(0, 0)?;
        if !p.src.trim().is_empty() {
            return Err(bad());
        }
        if v.unclear() {
            return Err(unclear());
        }
        Ok(v)
    }
}
struct Parser<'s, 'a, 'b> {
    src: &'s str,
    page: &'a mut Page<'b>,
}
impl<'s> Parser<'s, '_, '_> {
    fn trim(&mut self) {
        self.src = self.src.trim_ascii_start()
    }
    fn accept(&mut self, c: char) -> bool {
        self.trim();
        if let Some(s) = self.src.strip_prefix(c) {
            self.src = s;
            true
        } else {
            false
        }
    }
    fn word(&mut self) -> &'s str {
        self.trim();
        let k = self
            .src
            .bytes()
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, b'$' | b'_' | b'.'))
            .count();
        let (w, s) = self.src.split_at(k);
        self.src = s;
        w
    }
    fn reference(&mut self) -> Result<(&'s str, Coord)> {
        let (sheet, token) = if self.accept('\'') {
            let (sheet, tail) = self.src.split_once("'!").ok_or_else(bad)?;
            if sheet.is_empty() {
                return Err(bad());
            }
            self.src = tail;
            (sheet, self.word())
        } else {
            let word = self.word();
            if self.accept('!') {
                if word.is_empty() || word.contains('$') {
                    return Err(bad());
                }
                (word, self.word())
            } else {
                ("", word)
            }
        };
        if sheet.contains(['[', ']', '/', ':', '\\', '\'']) || sheet.len() > 128 {
            return Err(bad());
        }
        let (r, c) = cell_at(token).ok_or_else(bad)?;
        let raw = token.strip_prefix('$').unwrap_or(token);
        let letters = raw.bytes().take_while(u8::is_ascii_alphabetic).count();
        let (column, row) = raw.split_at(letters);
        let digits = row.strip_prefix('$').unwrap_or(row);
        if format!("{}{digits}", column.to_ascii_uppercase()) != address((r + 1, c + 1)) {
            return Err(bad());
        }
        Ok((sheet, (r + 1, c + 1)))
    }
}

pub(super) struct Report {
    pub results: HashMap<Coord, Data>,
    pub spills: BTreeMap<Coord, Coord>,
    pub children: HashMap<Coord, Data>,
    pub reply: Value,
}
impl Page<'_> {
    /// Calculates the formulas that nobody typed. Gives how many have a result, and the others from the top.
    fn rest(&mut self) -> (usize, Vec<Coord>) {
        let typed = |at: &Coord| self.edits.get(at).is_some_and(|e| e.kind.is_some());
        let mut open: Vec<_> = self.values.formulas.keys().filter(|at| !typed(at)).copied().collect();
        open.sort_unstable();
        let all = open.len();
        // A chain of formulas can be longer than one of them may follow, down the sheet or up.
        let mut idle = 0;
        while idle < 2 && !open.is_empty() && self.remaining > 0 {
            let before = open.len();
            open.retain(|at| self.typed_cell("", *at).is_err());
            open.reverse();
            idle = if open.len() < before { 0 } else { idle + 1 };
        }
        open.sort_unstable();
        (all - open.len(), open)
    }
}
fn run_page(mut page: Page<'_>) -> Result<Report> {
    let mut kept = Vec::new();
    let typed = page.edits.iter().filter(|(_, e)| e.kind.is_some());
    // First what was typed, as an array can fill cells that others read. What needs a long chain of formulas waits for
    // them.
    let waiting: Vec<_> = typed.filter(|(at, _)| page.typed_cell("", **at).is_err()).collect();
    let (total, open) = page.rest();
    for (pos, e) in waiting {
        if let Err(err) = page.typed_cell("", *pos) {
            let Some((kind, value)) = e.earlier.as_ref().filter(|_| e.kind.as_deref() == Some("formula")) else {
                return Err(err);
            };
            let saved = match value.as_str() {
                "" => Data::Text(String::new()),
                value => Data::raw(kind, value, page.late)?,
            };
            page.computed.insert(*pos, saved);
            kept.push(*pos);
        }
    }
    let mut pending = page.values.blocked.difference(&page.values.filled).count() + kept.len();
    let marked: Vec<_> = kept
        .iter()
        .chain(page.values.blocked.difference(&page.values.filled))
        .chain(&open)
        .take(1000)
        .map(|pos| json!({"row":pos.0,"column":pos.1,"reason":kept_why(page.values, pos)}))
        .collect();
    pending += open.len();
    let mut updated = Vec::new();
    let mut results = Vec::new();
    for (&at, v) in &page.computed {
        if page
            .edits
            .get(&at)
            .is_some_and(|e| e.kind.as_deref() == Some("formula"))
        {
            let mut cell = v.json(at, page.late)?;
            if let Some(end) = page.spills.get(&at) {
                cell["spillEnd"] = json!(end);
            }
            results.push(cell)
        } else if updated.len() < 10000
            && page.values.formulas.contains_key(&at)
            && (page.values.cells.get(&at) != Some(v) || page.rewritten.is_some_and(|s| s.contains(&at)))
        {
            let mut cell = v.json(at, page.late)?;
            if page.rewritten.is_some_and(|s| s.contains(&at)) {
                if let Some(expr) = page.values.formulas.get(&at) {
                    cell["formula"] = json!(expr);
                }
            }
            updated.push(cell)
        }
    }
    for (&at, v) in &page.children {
        let mut cell = v.json(at, page.late)?;
        cell["spill"] = json!(true);
        updated.push(cell);
    }
    // Results that were calculated because the file has none, and that nobody could calculate again. They were right for
    // the cells as they were.
    let told: HashSet<_> = updated
        .iter()
        .map(|cell| (cell["row"].as_u64(), cell["column"].as_u64()))
        .collect();
    let stale = |at: &&Coord| match page.computed.get(at) {
        Some(v) => page.values.cells.get(at) != Some(v) && !told.contains(&(Some(at.0 as u64), Some(at.1 as u64))),
        None => page.values.solved.cells.contains_key(at),
    };
    // Only a sheet that is too large to be read as a whole keeps them on the screen.
    let missing = page.store.map(|_| &page.values.missing);
    let stale: Vec<_> = missing.into_iter().flatten().filter(stale).collect();
    let reply = json!({"stale":stale,"results":results,"pending":pending,"marked":marked,"recalculated":total,"updated":updated});
    if serde_json::to_vec(&reply).map_err(|_| large())?.len() > 3 << 20 {
        return Err(large());
    }
    // What stands in the file already is not written again.
    let typed = |at: &Coord| page.edits.get(at).is_some_and(|e| e.kind.is_some());
    page.computed
        .retain(|at, v| typed(at) || page.values.cells.get(at) != Some(v));
    Ok(Report {
        results: page.computed,
        children: page.children,
        spills: page.spills,
        reply,
    })
}

/// Why a formula has no new result.
fn kept_why(values: &Values, at: &Coord) -> String {
    if values.solved.cells.contains_key(at) {
        return "This was calculated before the last change, and the file has no result. Check it in Excel.".into();
    }
    if values.cells.contains_key(at) {
        return "Kept the saved result. Check this formula in Excel.".into();
    }
    let why = values.solved.left.get(at).map_or("", String::as_str);
    format!("This formula stays empty. {why}").trim_end().to_owned()
}
/// The formulas that give their saved result from the saved results of all other cells, with what they give exactly.
fn verify(mut page: Page<'_>) -> HashMap<Coord, Data> {
    page.saved = true;
    let mut formulas: Vec<_> = page.values.formulas.keys().collect();
    formulas.sort_unstable();
    let mut sure = HashMap::new();
    for at in formulas {
        let Some(saved) = page.values.cells.get(at) else {
            continue;
        };
        if let Some(value) = page.typed_cell("", *at).ok().filter(|v| v.same(saved)) {
            sure.insert(*at, value);
        }
    }
    sure
}
/// All other formulas keep the saved result.
fn trust(values: &mut Values, sure: HashMap<Coord, Data>) {
    let unknown = values.formulas.keys().filter(|at| !sure.contains_key(at));
    let unknown = unknown.copied().collect();
    block(values, unknown);
    values.sure = sure;
}
fn block(values: &mut Values, rejected: HashSet<Coord>) {
    for at in rejected {
        values.formulas.remove(&at);
        values.blocked.insert(at);
    }
}
/// The results that the file lacks for one sheet: with the whole workbook, or from the cells of the sheet alone.
pub(in crate::workbook) fn missing_results(bytes: Option<&[u8]>, s: &Store, missing: &[(usize, usize)]) -> Solved {
    let whole = bytes.and_then(|bytes| solve::opened(bytes, s.source_name()).ok().flatten());
    whole.unwrap_or_else(|| solve::alone(s, missing))
}
pub(super) use solve::lacks;
/// What the names stand for in the whole workbook, or on one sheet.
fn names(index: &str, sheet: Option<&str>) -> Result<HashMap<String, String>> {
    Ok(super::super::excel::names_on(tree(index)?.root_element(), sheet))
}
/// What is known about a sheet from outside.
#[derive(Clone, Copy)]
pub(super) struct Outside<'a> {
    /// What `origin` found, when rows or columns moved.
    pub origin: Option<&'a Sure>,
    /// The cells that typed formulas fill on each sheet, besides their own.
    pub filled: &'a HashMap<String, HashMap<Coord, Data>>,
    /// The formulas that were changed because rows or columns moved.
    pub rewritten: &'a HashSet<Coord>,
    /// The rows that are hidden once all steps are done, on each sheet where that changes.
    pub hidden: &'a Hidden,
}
/// Rows that are hidden, by the name of the sheet.
pub(super) type Hidden = HashMap<String, HashSet<usize>>;
pub(super) fn evaluate(
    book: &mut Book,
    name: &str,
    src: &str,
    index: &str,
    all: &BTreeMap<String, BTreeMap<Coord, Edit>>,
    changed: &HashMap<String, String>,
    known: Outside,
) -> Result<Report> {
    let edits = all.get(name).ok_or_else(missing)?;
    let strings = import_strings(book)?;
    let mut values = read(src, &strings, book.late)?;
    let mut other = HashMap::new();
    let names = names(index, Some(name))?;
    if !names.is_empty()
        || values.formulas.values().any(|f| f.contains('!'))
        || edits
            .values()
            .any(|e| e.kind.as_deref() == Some("formula") && e.value.contains('!'))
    {
        let mut budget = SIZE;
        for (s, path) in book.sheets.clone() {
            if s.hidden || s.name == name {
                continue;
            }
            if other.len() >= 32 {
                return Err(large());
            }
            let xml = match changed.get(&path) {
                Some(text) => text.clone(),
                None => read_text(book, &path)?,
            };
            budget = budget.checked_sub(xml.len()).ok_or_else(large)?;
            other.insert(s.name.to_ascii_lowercase(), read(&xml, &strings, book.late)?);
        }
    }
    let none = BTreeMap::new();
    let lacking = std::iter::once(&values)
        .chain(other.values())
        .any(|v| !v.missing.is_empty());
    if known.origin.is_none() && lacking {
        let found = solve::now(book, index, changed)?;
        solve::add(&found, name, &mut values);
        for (sheet, values) in &mut other {
            solve::add(&found, sheet, values);
        }
    }
    let sure = match known.origin {
        Some(sure) => sure.get(&name.to_ascii_lowercase()).cloned().unwrap_or_default(),
        None => verify(Page::new(&values, &none, &other, name, &names, book.late)),
    };
    trust(&mut values, sure);
    for (sheet, rows) in known.hidden {
        if sheet == name {
            values.hidden.clone_from(rows);
        } else if let Some(target) = other.get_mut(&sheet.to_ascii_lowercase()) {
            target.hidden.clone_from(rows);
        }
    }
    for (sheet, changes) in all {
        if let Some(target) = other.get_mut(&sheet.to_ascii_lowercase()) {
            for (at, e) in changes {
                if let Some(kind) = e.kind.as_deref() {
                    target.subtotals.remove(at);
                    if kind == "formula" {
                        target.blocked.insert(*at);
                    } else {
                        target.formulas.remove(at);
                        target.blocked.remove(at);
                        target.cells.insert(*at, Data::raw(kind, &e.value, book.late)?);
                    }
                }
            }
        }
    }
    for (sheet, cells) in known.filled {
        if let Some(target) = other.get_mut(&sheet.to_ascii_lowercase()) {
            target.cells.extend(cells.iter().map(|(at, v)| (*at, v.clone())));
        }
    }
    let mut page = Page::new(&values, edits, &other, name, &names, book.late);
    page.rewritten = Some(known.rewritten);
    run_page(page)
}
/// Whether a filter may hide rows of a sheet that was not read as a whole. It can also be only an order.
fn unsure(s: &Store) -> bool {
    let views = s.excel.as_ref().map(|l| &l.aside.views);
    views.is_some_and(|v| v.tables || v.filter.as_ref().is_some_and(|f| f.1))
}
pub(super) fn store(s: &Store, edits: &BTreeMap<Coord, Edit>) -> Result<Value> {
    let mut values = Values {
        unsure: unsure(s),
        ..Values::default()
    };
    let other = HashMap::new();
    let empty_names = HashMap::new();
    let names = s.excel.as_ref().map_or(&empty_names, |l| &l.names);
    let none = BTreeMap::new();
    let mut partly = false;
    let positions = if let Some(layout) = &s.excel {
        let positions = layout.formula_positions(10001);
        if positions.len() <= 10000 {
            positions
        } else {
            // A million-row fill commonly repeats one same-row formula. Keep
            // this edit local and let Excel recalculate other rows on open.
            partly = true;
            let mut active = Vec::new();
            let mut budget = 100_000;
            let mut last = None;
            for &(source, _) in edits.keys() {
                if last == Some(source) {
                    continue;
                }
                last = Some(source);
                let Some(row) = s.source_index(source) else { continue };
                for col in 0..s.columns() {
                    if budget == 0 || active.len() == 10_000 {
                        break;
                    }
                    budget -= 1;
                    if layout.formula(row, col).is_some() {
                        active.push((row, col));
                    }
                }
            }
            active
        }
    } else if s.summary().kind == "ods" && s.rows().saturating_mul(s.columns()) <= 100000 {
        (0..s.rows())
            .flat_map(|r| (0..s.columns()).map(move |c| (r, c)))
            .collect()
    } else {
        Vec::new()
    };
    for (orig_row, orig_col) in positions {
        let Some((vr, vc)) = s.map_orig_to_view(orig_row + 1, orig_col + 1) else {
            continue;
        };
        let (row, col) = (vr - 1, vc - 1);
        let c = s.details(row, col);
        if let Some(expr) = c.formula {
            let at = (s.source_row(row), col + 1);
            if expr.to_ascii_uppercase().contains("SUBTOTAL(") {
                values.subtotals.insert(at);
            }
            values.formulas.insert(at, expr.trim_start_matches('=').to_string());
            if s.excel
                .as_ref()
                .is_some_and(|l| l.arrays.contains(&(orig_row, orig_col)))
            {
                values.single.insert(at);
            }
            if let Some(why) = s.empty_reason(row, col) {
                values.solved.left.insert(at, why.to_owned());
            }
            let solved = s.solved_here(row, col);
            if solved || c.doubtful && c.raw.is_empty() {
                values.missing.insert(at);
            }
            let value = match c.kind {
                _ if c.doubtful && c.raw.is_empty() => None,
                SheetKind::Number | SheetKind::Date => c.raw.parse().ok().map(Data::Num),
                SheetKind::Text => Some(Data::Text(c.raw)),
                SheetKind::Boolean => Data::raw("boolean", &c.raw, s.late()).ok(),
                SheetKind::Error => Some(Data::fault(&c.raw)),
            };
            if let Some(v) = value {
                if solved {
                    values.solved.cells.insert(at, v.clone());
                }
                values.cells.insert(at, v);
            }
        }
    }
    let mut check = Page::new(&values, &none, &other, &s.sheet().name, names, s.late());
    // The saved results are from the file, where a person may not have hidden these rows yet.
    (check.store, check.away) = (Some(s), s.hidden_in_file());
    let sure = verify(check);
    trust(&mut values, sure);
    let mut page = Page::new(&values, edits, &other, &s.sheet().name, names, s.late());
    (page.store, page.away) = (Some(s), s.hidden_rows());
    let mut reply = run_page(page)?.reply;
    // Formulas on other rows were left out, so nobody knows whether they count on this change.
    reply["partly"] = json!(partly);
    Ok(reply)
}
pub(super) fn fill(s: &Store, expression: &str, row: usize) -> Result<Data> {
    let values = Values::default();
    let edits = BTreeMap::new();
    let other = HashMap::new();
    let empty_names = HashMap::new();
    let names = s.excel.as_ref().map_or(&empty_names, |l| &l.names);
    let mut page = Page::new(&values, &edits, &other, &s.sheet().name, names, s.late());
    (page.store, page.away) = (Some(s), s.hidden_rows());
    page.at = (row, 1);
    let input = page.parse(expression.trim().strip_prefix('=').ok_or_else(bad)?)?;
    Ok(input.single()?.clone())
}
