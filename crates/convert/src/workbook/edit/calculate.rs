//! Evaluate only the arithmetic subset. The parser cannot resolve a path,
//! a macro or a workbook other than the one the user opened.
mod ranges;
use super::formula::{function, number, Action};
use super::*;
use crate::builtin::xlsx::cell_at;

#[derive(Default)]
struct Values {
    numbers: HashMap<Coord, f64>,
    text: HashSet<Coord>,
    formulas: HashMap<Coord, String>,
    blocked: HashSet<Coord>,
}
fn read(xml: &str) -> Result<Values> {
    let d = tree(xml)?;
    let mut v = Values::default();
    let mut row = 0;
    for r in d.root_element().kid("sheetData").ok_or_else(missing)?.kids("row") {
        row = row_number(r, row)?;
        let mut col = 0;
        for c in r.kids("c") {
            col = column_number(c, row, col)?;
            let pos = (row, col);
            if let Some(f) = c.kid("f") {
                if f.at("t").is_some_and(|t| t != "normal") || f.text().is_none() {
                    v.blocked.insert(pos);
                } else {
                    v.formulas.insert(pos, f.words());
                }
            }
            if c.at("t").is_none_or(|t| t == "n") {
                if let Some(raw) = c.kid("v").and_then(|n| n.text()) {
                    if let Ok(n) = raw.parse::<f64>() {
                        v.numbers.insert(pos, n);
                    } else {
                        v.blocked.insert(pos);
                    }
                }
            } else if c.at("t") == Some("e") {
                v.blocked.insert(pos);
            } else {
                v.text.insert(pos);
            }
        }
    }
    Ok(v)
}
struct Page<'a> {
    values: &'a Values,
    edits: &'a BTreeMap<Coord, Edit>,
    visiting: HashSet<Coord>,
    computed: HashMap<Coord, f64>,
    other: HashMap<String, Values>,
    name: &'a str,
    remaining: usize,
}
fn bad() -> FfError {
    FfError::invalid("Check the formula. Use numbers, cell addresses or supported functions.")
}
impl Page<'_> {
    fn cell(&mut self, sheet: &str, at: Coord) -> Result<Option<f64>> {
        self.remaining = self.remaining.checked_sub(1).ok_or_else(large)?;
        if !sheet.is_empty() && !sheet.eq_ignore_ascii_case(self.name) {
            let v = self.other.get(&sheet.to_ascii_lowercase()).ok_or_else(bad)?;
            if v.blocked.contains(&at) || v.formulas.contains_key(&at) {
                return Err(bad());
            }
            return Ok(v.numbers.get(&at).copied());
        }
        if let Some(n) = self.computed.get(&at) {
            return Ok(Some(*n));
        }
        let e = self.edits.get(&at);
        let expr = match e.and_then(|e| e.kind.as_deref()) {
            Some("number") => return number(&e.ok_or_else(bad)?.value).map(Some),
            Some("text" | "clear") => return Ok(None),
            Some("formula") => e.ok_or_else(bad)?.value.trim().strip_prefix('=').ok_or_else(bad)?,
            Some(_) => return Err(invalid()),
            None => {
                if self.values.blocked.contains(&at) {
                    return Err(bad());
                }
                let Some(f) = self.values.formulas.get(&at) else {
                    return Ok(self.values.numbers.get(&at).copied());
                };
                f
            }
        };
        if self.visiting.len() >= 24 || expr.len() > 1024 {
            return Err(large());
        }
        if !self.visiting.insert(at) {
            return Err(FfError::invalid(format!(
                "{} is part of a circular reference.",
                address(at)
            )));
        }
        let mut p = Parser { src: expr, page: self };
        let result = p
            .expr(0, 0)
            .and_then(|v| if p.src.trim().is_empty() { Ok(v) } else { Err(bad()) });
        self.visiting.remove(&at);
        let n = result?;
        self.computed.insert(at, n);
        Ok(Some(n))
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
    fn expr(&mut self, min: u8, depth: usize) -> Result<f64> {
        if depth >= 24 {
            return Err(large());
        }
        self.trim();
        let mut n = if self.accept('(') {
            let v = self.expr(0, depth + 1)?;
            if !self.accept(')') {
                return Err(bad());
            }
            v
        } else if self.accept('-') {
            -self.expr(4, depth + 1)?
        } else if self.accept('+') {
            self.expr(4, depth + 1)?
        } else if self
            .src
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_digit() || *b == b'.')
        {
            let k = self
                .src
                .bytes()
                .take_while(|b| b.is_ascii_digit() || *b == b'.')
                .count();
            let (s, t) = self.src.split_at(k);
            self.src = t;
            number(s)?
        } else {
            let at = self.src;
            let name = self.word().to_ascii_uppercase();
            if self.accept('(') {
                self.call(&name, depth + 1)?
            } else {
                self.src = at;
                let (sheet, cell) = self.reference()?;
                self.page
                    .cell(sheet, cell)?
                    .ok_or_else(|| FfError::invalid(format!("{} needs a number.", address(cell))))?
            }
        };
        loop {
            self.trim();
            let (op, level) = match self.src.as_bytes().first() {
                Some(b'+') => (Action::Add, 1),
                Some(b'-') => (Action::Subtract, 1),
                Some(b'*') => (Action::Multiply, 2),
                Some(b'/') => (Action::Divide, 2),
                Some(b'^') => (Action::Power, 3),
                _ => break,
            };
            if level < min {
                break;
            }
            self.src = &self.src[1..];
            let right = self.expr(level + 1, depth + 1)?;
            n = op.apply(&[n, right]).map_err(FfError::invalid)?;
        }
        if !n.is_finite() || n.abs() >= 1e308 {
            return Err(bad());
        }
        Ok(n)
    }
    fn call(&mut self, name: &str, depth: usize) -> Result<f64> {
        if matches!(
            name,
            "SUMIF"
                | "SUMIFS"
                | "COUNTIF"
                | "COUNTIFS"
                | "AVERAGEIF"
                | "AVERAGEIFS"
                | "MINIFS"
                | "MAXIFS"
                | "IF"
                | "INDEX"
                | "MATCH"
                | "VLOOKUP"
                | "HLOOKUP"
                | "LARGE"
                | "SMALL"
                | "PERCENTILE"
                | "QUARTILE"
                | "SUMPRODUCT"
                | "CORREL"
                | "ROWS"
                | "COLUMNS"
                | "ROW"
                | "COLUMN"
        ) {
            return self.special(name, depth);
        }
        let mut vals = vec![];
        let aggregate = matches!(
            name,
            "SUM" | "MIN" | "MAX" | "COUNT" | "AVERAGE" | "PRODUCT" | "MEDIAN" | "STDEV" | "VAR"
        );
        loop {
            let start = self.src;
            if let Ok((sheet, (row, col))) = self.reference() {
                if self.accept(':') {
                    if !aggregate {
                        return Err(bad());
                    }
                    let (end_sheet, (r, c)) = self.reference()?;
                    if !end_sheet.is_empty()
                        || row > r
                        || col > c
                        || (r - row + 1).saturating_mul(c - col + 1) > 100_000
                    {
                        return Err(bad());
                    }
                    for i in row..=r {
                        for j in col..=c {
                            if let Some(n) = self.page.cell(sheet, (i, j))? {
                                vals.push(n)
                            }
                        }
                    }
                } else {
                    self.src = start;
                    vals.push(self.expr(0, depth)?);
                }
            } else {
                self.src = start;
                vals.push(self.expr(0, depth)?)
            }
            if self.accept(')') {
                break;
            }
            if !self.accept(',') || vals.len() > 100_000 {
                return Err(bad());
            }
        }
        if vals.is_empty() {
            return match name {
                "SUM" | "MIN" | "MAX" | "PRODUCT" | "COUNT" => Ok(0.),
                _ => Err(bad()),
            };
        }
        if let Some(result) = statistics::scalar(name, &vals) {
            return result;
        }
        match name {
            "CHOOSE" if vals.len() >= 2 && vals[0].fract() == 0. && vals[0] >= 1. && vals[0] < vals.len() as f64 => {
                Ok(vals[vals[0] as usize])
            }
            "MEDIAN" => {
                vals.sort_by(f64::total_cmp);
                Ok((vals[vals.len() / 2] + vals[(vals.len() - 1) / 2]) / 2.)
            }
            "STDEV" | "VAR" if vals.len() > 1 => {
                let avg = vals.iter().sum::<f64>() / vals.len() as f64;
                let var = vals.iter().map(|n| (n - avg).powi(2)).sum::<f64>() / (vals.len() - 1) as f64;
                Ok(if name == "VAR" { var } else { var.sqrt() })
            }
            _ => function(name, if aggregate { 1 } else { vals.len() })?
                .apply(&vals)
                .map_err(FfError::invalid),
        }
    }
}

pub(super) struct Report {
    pub results: HashMap<Coord, f64>,
    pub recalculated: usize,
    pub pending: usize,
    pub updated: Vec<Value>,
}
pub(super) fn evaluate(book: &mut Book, name: &str, src: &str, edits: &BTreeMap<Coord, Edit>) -> Result<Report> {
    let mut values = read(src)?;
    let mut other = HashMap::new();
    if values.formulas.values().any(|f| f.contains('!'))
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
            let xml = read_text(book, &path)?;
            budget = budget.checked_sub(xml.len()).ok_or_else(large)?;
            other.insert(s.name.to_ascii_lowercase(), read(&xml)?);
        }
    }
    if !values.formulas.is_empty() {
        let none = BTreeMap::new();
        let mut before = Page {
            values: &values,
            edits: &none,
            visiting: HashSet::new(),
            computed: HashMap::new(),
            other,
            name,
            remaining: 1_000_000,
        };
        let rejected: Vec<Coord> = values
            .formulas
            .keys()
            .copied()
            .filter(|pos| {
                let Some(saved) = values.numbers.get(pos) else {
                    return true;
                };
                match before.cell("", *pos) {
                    Ok(Some(v)) => (saved - v).abs() > 1e-12 * saved.abs().max(1.),
                    _ => true,
                }
            })
            .collect();
        other = before.other;
        for pos in rejected {
            values.formulas.remove(&pos);
            values.blocked.insert(pos);
        }
    }
    let mut page = Page {
        values: &values,
        edits,
        visiting: HashSet::new(),
        computed: HashMap::new(),
        other,
        name,
        remaining: 1_000_000,
    };
    for (pos, e) in edits {
        if e.kind.as_deref() == Some("formula") {
            page.cell("", *pos)?;
        }
    }
    let mut total = 0;
    for pos in values.formulas.keys() {
        if page.cell("", *pos).is_ok() {
            total += 1
        }
    }
    let updated = page
        .computed
        .iter()
        .filter(|(k, n)| values.formulas.contains_key(k) && values.numbers.get(k) != Some(*n))
        .take(10000)
        .map(|(&(row, column), &value)| json!({"row":row,"column":column,"value":value}))
        .collect();
    Ok(Report {
        results: page.computed,
        recalculated: total,
        pending: values.formulas.len() - total + values.blocked.len(),
        updated,
    })
}
