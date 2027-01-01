use super::*;
use crate::workbook::formula::Formula;
use serde_json::{json, Value};

/// One expression and a packed cache of decimal values. Even a million-row
/// fill stores just one undo step. Only visible cells need a formula string.
pub struct Fill {
    start: usize,
    end: usize,
    col: usize,
    expression: String,
    formula: Formula,
    offsets: Vec<u32>,
    bytes: String,
}
fn invalid() -> FfError {
    FfError::invalid(
        "Use a single formula column below the heading in an unfiltered CSV or TSV. Refer to numbers on the same row.",
    )
}
impl Fill {
    pub fn new(s: &Store, start: usize, end: usize, col: usize) -> Result<Self> {
        if !matches!(s.summary.kind.as_str(), "csv" | "tsv")
            || start <= s.heading()
            || start >= end
            || end >= s.rows()
            || end >= 1048576
            || col >= s.columns()
            || s.source_row(end) != end + 1
        {
            return Err(invalid());
        }
        let expression = s
            .changed(start, col)
            .and_then(|cell| cell.formula.clone())
            .ok_or_else(invalid)?;
        let formula = Formula::compile(&expression, start + 1, s.columns())?;
        if formula.references().any(|c| c == col) {
            return Err(invalid());
        }
        let mut offsets = Vec::with_capacity(end - start + 1);
        offsets.push(0);
        Ok(Self {
            start,
            end,
            col,
            expression,
            formula,
            offsets,
            bytes: String::new(),
        })
    }
    pub fn step(&self) -> Value {
        json!({"op":"fill","firstRow":self.start+1,"lastRow":self.end+1,"column":self.col+1})
    }
    pub fn from_step(s: &Store, p: &Value) -> Result<Self> {
        let at = |k: &str| {
            p[k].as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .and_then(|n| n.checked_sub(1))
                .ok_or_else(invalid)
        };
        Self::new(s, at("firstRow")?, at("lastRow")?, at("column")?)
    }
    pub fn progress(&mut self, s: &Store) -> Result<Option<usize>> {
        use std::fmt::Write;
        let first = self.start + self.offsets.len();
        let last = self.end.min(first + 16383);
        for row in first..=last {
            if s.changed(row, self.col).is_some() {
                return Err(FfError::invalid(
                    "Undo edits in the destination column before filling it.",
                ));
            }
            let n = self.formula.value(s, row)?;
            write!(self.bytes, "{n}").map_err(|_| limit())?;
            if self.bytes.len() > 64 << 20 {
                return Err(limit());
            }
            self.offsets.push(self.bytes.len() as u32);
        }
        Ok((last < self.end).then_some(last - self.start))
    }
    pub(super) fn raw(&self, row: usize, col: usize) -> Option<&str> {
        if col != self.col || row <= self.start || row > self.end {
            return None;
        }
        let i = row - self.start;
        self.bytes
            .get(self.offsets[i - 1] as usize..*self.offsets.get(i)? as usize)
    }
    pub(super) fn cell(&self, row: usize, col: usize) -> Option<SheetCell> {
        let raw = self.raw(row, col)?;
        Some(SheetCell {
            column: col + 1,
            kind: SheetKind::Number,
            raw: raw.into(),
            text: raw.into(),
            look: 0,
            formula: Some(self.formula.excel(row + 1)),
            doubtful: false,
        })
    }
    /// The rows and the column that were filled.
    pub(super) fn place(&self) -> (std::ops::Range<usize>, usize) {
        (self.start + 1..self.end + 1, self.col)
    }
    pub fn matches(&self, s: &Store) -> bool {
        s.changed(self.start, self.col)
            .is_some_and(|c| c.formula.as_ref() == Some(&self.expression))
            && self.offsets.len() == self.end - self.start + 1
    }
}

const MAX_BULK_CELLS: usize = 500_000;
const MAX_BULK_BYTES: usize = 64 << 20;

enum BulkShape {
    Rect {
        first_row: usize,
        last_row: usize,
        first_col: usize,
        last_col: usize,
        seed_formulas: Vec<Option<(usize, String)>>,
    },
    Sparse {
        coords: Vec<(u32, u16)>,
    },
}

/// Compact, single-step bulk mutation (paste, fill, or replace) that can span
/// more than 10,000 cells while keeping memory bounded and undo/redo atomic.
pub struct BulkStep {
    op: &'static str,
    shape: BulkShape,
    offsets: Vec<u32>,
    kinds: Vec<u8>,
    bytes: String,
    meta: Value,
}

fn bulk_limit() -> FfError {
    FfError::invalid("Choose a smaller block. Bulk changes support up to 500,000 cells and 64 MB of text per step.")
}

fn classify_text(text: &str, allow_formula: bool) -> (u8, Cow<'_, str>) {
    if text.is_empty() {
        return (TEXT, Cow::Borrowed(""));
    }
    if allow_formula && text.starts_with('=') {
        return (TEXT, Cow::Borrowed(text));
    }
    if allow_formula && (text.eq_ignore_ascii_case("TRUE") || text.eq_ignore_ascii_case("FALSE")) {
        return (BOOLEAN, Cow::Owned(text.to_ascii_uppercase()));
    }
    if allow_formula && is_iso_date(text) {
        return (DATE, Cow::Borrowed(text));
    }
    if allow_formula {
        if let Some(stripped) = text.strip_prefix('\'') {
            return (TEXT, Cow::Borrowed(stripped));
        }
    }
    if is_plain_number(text) {
        return (NUMBER, Cow::Borrowed(text));
    }
    (TEXT, Cow::Borrowed(text))
}

fn is_plain_number(s: &str) -> bool {
    let body = s.strip_prefix('-').unwrap_or(s);
    if body.is_empty() {
        return false;
    }
    let digits = body.bytes().filter(u8::is_ascii_digit).count();
    if digits == 0 || digits > 15 {
        return false;
    }
    let mut parts = body.split('.');
    let int_part = parts.next().unwrap_or("");
    if int_part.is_empty() || !int_part.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    if int_part.len() > 1 && int_part.starts_with('0') {
        return false;
    }
    match parts.next() {
        None => true,
        Some(frac) => parts.next().is_none() && !frac.is_empty() && frac.bytes().all(|b| b.is_ascii_digit()),
    }
}

fn is_leap_year(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0)
}

fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(y) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

fn parse_iso_date(s: &str) -> Option<(i32, u32, u32)> {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let y: i32 = s[0..4].parse().ok()?;
    let m: u32 = s[5..7].parse().ok()?;
    let d: u32 = s[8..10].parse().ok()?;
    if (1..=9999).contains(&y) && (1..=12).contains(&m) && (1..=days_in_month(y, m)).contains(&d) {
        Some((y, m, d))
    } else {
        None
    }
}

fn is_iso_date(s: &str) -> bool {
    parse_iso_date(s).is_some()
}

fn advance_date(y: i32, m: u32, d: u32, step: usize) -> Option<String> {
    let (mut y, mut m, mut d) = (y, m, d);
    let mut rem = step;
    while rem > 0 {
        let dim = days_in_month(y, m);
        let left = (dim - d) as usize;
        if rem <= left {
            d += rem as u32;
            rem = 0;
        } else {
            rem -= left + 1;
            d = 1;
            if m == 12 {
                m = 1;
                y += 1;
                if y >= 10000 {
                    return None;
                }
            } else {
                m += 1;
            }
        }
    }
    Some(format!("{y:04}-{m:02}-{d:02}"))
}

const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

fn next_series_value(seed: &str, index: usize) -> Result<String> {
    if let Some(pos) = WEEKDAYS.iter().position(|&d| d == seed) {
        return Ok(WEEKDAYS[(pos + index) % 7].to_owned());
    }
    if let Some((y, m, d)) = parse_iso_date(seed) {
        return advance_date(y, m, d, index).ok_or_else(|| FfError::invalid("The date series went past year 9999."));
    }
    let digits = seed.strip_prefix('-').unwrap_or(seed);
    if !digits.is_empty() && digits.len() <= 15 && digits.bytes().all(|b| b.is_ascii_digit()) {
        let n: i64 = seed
            .parse()
            .map_err(|_| FfError::invalid("Start with a whole number, an ISO date, or a weekday."))?;
        let next = n
            .checked_add(index as i64)
            .ok_or_else(|| FfError::invalid("The number series is too large."))?;
        if seed.starts_with('0') && next >= 0 {
            return Ok(format!("{next:0width$}", width = seed.len()));
        }
        return Ok(next.to_string());
    }
    Err(FfError::invalid(
        "Start with a whole number, an ISO date such as 2026-03-01, or a weekday such as Monday.",
    ))
}

fn parse_tsv_matrix(text: &str) -> Result<Vec<Vec<String>>> {
    if text.len() > MAX_BULK_BYTES {
        return Err(bulk_limit());
    }
    let mut lines = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut closing = false;
    let mut count = 0usize;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if quoted {
            if ch != '"' {
                field.push(ch);
            } else if chars.peek() == Some(&'"') {
                field.push('"');
                chars.next();
            } else {
                quoted = false;
                closing = true;
            }
        } else if ch == '\t' {
            count += 1;
            if count > MAX_BULK_CELLS {
                return Err(bulk_limit());
            }
            row.push(std::mem::take(&mut field));
            closing = false;
        } else if ch == '\n' || ch == '\r' {
            count += 1;
            if count > MAX_BULK_CELLS {
                return Err(bulk_limit());
            }
            row.push(std::mem::take(&mut field));
            closing = false;
            lines.push(std::mem::take(&mut row));
            if ch == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
        } else if closing {
            return Err(FfError::invalid("Check the quotes in the pasted cells."));
        } else if ch == '"' && field.is_empty() {
            quoted = true;
        } else {
            field.push(ch);
        }
    }
    if quoted {
        return Err(FfError::invalid("Check the quotes in the pasted cells."));
    }
    if !row.is_empty() || !field.is_empty() || closing {
        count += 1;
        if count > MAX_BULK_CELLS {
            return Err(bulk_limit());
        }
        row.push(field);
        lines.push(row);
    }
    if lines.is_empty() {
        return Err(FfError::invalid("Copy some cells first."));
    }
    Ok(lines)
}

fn check_target_editable(store: &Store, row: usize, col: usize) -> Result<()> {
    let r1 = store.source_row(row);
    let c1 = col + 1;
    if r1 == 0 || row >= store.rows() || col >= store.columns() {
        return Err(FfError::invalid("These cells do not fit inside the sheet."));
    }
    if store.hides_row(r1) || store.hidden_columns().contains(&c1) {
        return Err(FfError::invalid(
            "Unhide the selected rows or columns before editing them.",
        ));
    }
    if store
        .merged()
        .iter()
        .any(|&[a, b, d, e]| (a..=d).contains(&r1) && (b..=e).contains(&c1) && (r1, c1) != (a, b))
    {
        return Err(FfError::invalid("Edit the first cell of a merged range."));
    }
    if store.details(row, col).formula.is_some() {
        return Err(FfError::invalid(
            "An existing formula is protected. Choose another cell.",
        ));
    }
    Ok(())
}

/// The cells of a large pasted block, with the row and column in the file counted from 1. It may go beyond the used
/// part of the sheet.
pub fn block(
    store: &Store,
    row: usize,
    col: usize,
    text: &str,
    formulas: bool,
) -> Result<Vec<(usize, usize, &'static str, String)>> {
    let matrix = parse_tsv_matrix(text)?;
    let width = matrix.iter().map(Vec::len).max().unwrap_or(0);
    let total = matrix.len().checked_mul(width).ok_or_else(bulk_limit)?;
    if total == 0 || total > MAX_BULK_CELLS {
        return Err(bulk_limit());
    }
    let first = if row < store.rows() {
        store.source_row(row)
    } else {
        row + 1
    };
    if first + matrix.len() - 1 > 1_048_576 || col + width > 16_384 {
        return Err(FfError::invalid(
            "These cells do not fit. Start further up or to the left.",
        ));
    }
    let mut cells = Vec::with_capacity(total);
    let mut bytes = 0;
    for (i, line) in matrix.into_iter().enumerate() {
        for (j, field) in line
            .into_iter()
            .chain(std::iter::repeat(String::new()))
            .take(width)
            .enumerate()
        {
            if row + i < store.rows() && col + j < store.columns() {
                check_target_editable(store, row + i, col + j)?;
            }
            bytes += field.len();
            if bytes > MAX_BULK_BYTES {
                return Err(bulk_limit());
            }
            let formula = formulas && field.starts_with('=');
            let (kind, value) = classify_text(&field, formulas);
            let kind = match kind {
                _ if formula => "formula",
                _ if value.is_empty() => "clear",
                NUMBER => "number",
                BOOLEAN => "boolean",
                DATE => "date",
                _ => "text",
            };
            cells.push((first + i, col + j + 1, kind, value.into_owned()));
        }
    }
    Ok(cells)
}

impl BulkStep {
    /// Parse and store a TSV clipboard block (including >10,000 cells) as one step.
    pub fn paste(store: &Store, start_row: usize, start_col: usize, text: &str, allow_formulas: bool) -> Result<Self> {
        let matrix = parse_tsv_matrix(text)?;
        let height = matrix.len();
        let width = matrix.iter().map(Vec::len).max().unwrap_or(0);
        if width == 0 {
            return Err(FfError::invalid("Copy some cells first."));
        }
        let total = height.checked_mul(width).ok_or_else(bulk_limit)?;
        if total > MAX_BULK_CELLS {
            return Err(bulk_limit());
        }
        let last_row = start_row.checked_add(height - 1).ok_or_else(bulk_limit)?;
        let last_col = start_col.checked_add(width - 1).ok_or_else(bulk_limit)?;
        if last_row >= store.rows() || last_col >= store.columns() {
            return Err(FfError::invalid(
                "These cells do not fit. Select a smaller block inside the sheet.",
            ));
        }
        let mut offsets = Vec::with_capacity(total + 1);
        offsets.push(0);
        let mut kinds = Vec::with_capacity(total);
        let mut bytes = String::with_capacity(text.len().min(MAX_BULK_BYTES));
        for (i, line) in matrix.iter().enumerate() {
            for j in 0..width {
                let r = start_row + i;
                let c = start_col + j;
                check_target_editable(store, r, c)?;
                let raw_text = line.get(j).map(String::as_str).unwrap_or("");
                let (kind, val) = classify_text(raw_text, allow_formulas);
                bytes.push_str(&val);
                if bytes.len() > MAX_BULK_BYTES {
                    return Err(bulk_limit());
                }
                offsets.push(bytes.len() as u32);
                kinds.push(kind);
            }
        }
        Ok(Self {
            op: "paste",
            shape: BulkShape::Rect {
                first_row: start_row,
                last_row,
                first_col: start_col,
                last_col,
                seed_formulas: vec![],
            },
            offsets,
            kinds,
            bytes,
            meta: json!({
                "op": "bulkPaste",
                "firstRow": start_row + 1,
                "lastRow": last_row + 1,
                "firstColumn": start_col + 1,
                "lastColumn": last_col + 1,
                "cells": total,
            }),
        })
    }

    /// Fill a rectangular block downward from `first_row` (0-based) as one step.
    pub fn fill(
        store: &Store,
        first_row: usize,
        last_row: usize,
        first_col: usize,
        last_col: usize,
        series: bool,
    ) -> Result<Self> {
        if first_row >= last_row || first_col > last_col {
            return Err(FfError::invalid(
                "Select the starting cell and at least one row below it.",
            ));
        }
        if last_row >= store.rows() || last_col >= store.columns() {
            return Err(FfError::invalid("Select a range inside the sheet."));
        }
        let width = last_col - first_col + 1;
        let fill_start = first_row + 1;
        let height = last_row - fill_start + 1;
        let total = height.checked_mul(width).ok_or_else(bulk_limit)?;
        if total > MAX_BULK_CELLS {
            return Err(bulk_limit());
        }
        let seeds: Vec<SheetCell> = (first_col..=last_col).map(|c| store.details(first_row, c)).collect();
        let seed_formulas: Vec<Option<(usize, String)>> = seeds
            .iter()
            .map(|seed| {
                if !series {
                    seed.formula
                        .as_ref()
                        .map(|f| (store.source_row(first_row), format!("={}", f.trim_start_matches('='))))
                } else {
                    None
                }
            })
            .collect();
        let mut offsets = Vec::with_capacity(total + 1);
        offsets.push(0);
        let mut kinds = Vec::with_capacity(total);
        let mut bytes = String::new();
        for r in fill_start..=last_row {
            let n = r - first_row;
            let r_source = store.source_row(r);
            for (j, seed) in seeds.iter().enumerate() {
                let c = first_col + j;
                check_target_editable(store, r, c)?;
                let (kind, val) = if series {
                    let s = next_series_value(&seed.raw, n)?;
                    let (k, v) = classify_text(&s, false);
                    (k, v.into_owned())
                } else if let Some((seed_r, ref expr)) = seed_formulas[j] {
                    match crate::workbook::edit::fill_formula(store, expr, seed_r, r_source) {
                        Ok((_, value, kind_str)) => {
                            let k = match kind_str {
                                "number" => NUMBER,
                                "boolean" => BOOLEAN,
                                "date" => DATE,
                                "error" => ERROR,
                                _ => TEXT,
                            };
                            (k, value)
                        }
                        Err(_) => (TEXT, String::new()),
                    }
                } else if seed.kind == SheetKind::Text && !seed.raw.is_empty() {
                    (TEXT, seed.raw.clone())
                } else {
                    let (k, v) = classify_text(&seed.raw, false);
                    (k, v.into_owned())
                };
                bytes.push_str(&val);
                if bytes.len() > MAX_BULK_BYTES {
                    return Err(bulk_limit());
                }
                offsets.push(bytes.len() as u32);
                kinds.push(kind);
            }
        }
        Ok(Self {
            op: "fill",
            shape: BulkShape::Rect {
                first_row: fill_start,
                last_row,
                first_col,
                last_col,
                seed_formulas,
            },
            offsets,
            kinds,
            bytes,
            meta: json!({
                "op": "bulkFill",
                "firstRow": first_row + 1,
                "lastRow": last_row + 1,
                "firstColumn": first_col + 1,
                "lastColumn": last_col + 1,
                "series": series,
                "cells": total,
            }),
        })
    }

    /// Replace exact text matches across any number of rows (including >10,000 cells)
    /// as one stored step. Formula cells are always left intact.
    pub fn replace(
        store: &Store,
        needle: &str,
        replacement: &str,
        col_filter: Option<usize>,
        rows: &[usize],
    ) -> Result<Self> {
        if needle.is_empty() || needle.len() > 1024 || replacement.len() > 4096 {
            return Err(FfError::invalid("Check the search and replacement text."));
        }
        let mut coords = Vec::new();
        let mut offsets = vec![0u32];
        let mut kinds = Vec::new();
        let mut bytes = String::new();
        let hidden_cols: std::collections::HashSet<usize> = store.hidden_columns().iter().copied().collect();
        let cols: Vec<usize> = match col_filter {
            Some(c) if c < store.columns() && !hidden_cols.contains(&(c + 1)) => vec![c],
            Some(_) => return Err(FfError::invalid("Choose a visible column.")),
            None => (0..store.columns())
                .filter(|c| !hidden_cols.contains(&(c + 1)))
                .collect(),
        };
        for &r in rows {
            if r >= store.rows() {
                continue;
            }
            for &c in &cols {
                let text = store.raw(r, c);
                if text.is_empty() || !text.contains(needle) {
                    continue;
                }
                if store.details(r, c).formula.is_some() {
                    continue;
                }
                let next = text.replace(needle, replacement);
                if next == text {
                    continue;
                }
                if coords.len() >= MAX_BULK_CELLS || bytes.len() + next.len() > MAX_BULK_BYTES {
                    return Err(bulk_limit());
                }
                let kind = if next.is_empty() {
                    TEXT
                } else {
                    classify_text(&next, false).0
                };
                coords.push((r as u32, c as u16));
                bytes.push_str(&next);
                offsets.push(bytes.len() as u32);
                kinds.push(kind);
            }
        }
        let count = coords.len();
        Ok(Self {
            op: "replace",
            shape: BulkShape::Sparse { coords },
            offsets,
            kinds,
            bytes,
            meta: json!({
                "op": "bulkReplace",
                "needle": needle,
                "replace": replacement,
                "cells": count,
            }),
        })
    }

    fn slot(&self, row: usize, col: usize) -> Option<usize> {
        match &self.shape {
            BulkShape::Rect {
                first_row,
                last_row,
                first_col,
                last_col,
                ..
            } => {
                if row < *first_row || row > *last_row || col < *first_col || col > *last_col {
                    return None;
                }
                let width = last_col - first_col + 1;
                Some((row - first_row) * width + (col - first_col))
            }
            BulkShape::Sparse { coords } => {
                let key = (u32::try_from(row).ok()?, u16::try_from(col).ok()?);
                coords.binary_search(&key).ok()
            }
        }
    }

    pub fn raw(&self, row: usize, col: usize) -> Option<&str> {
        let i = self.slot(row, col)?;
        self.bytes
            .get(self.offsets[i] as usize..*self.offsets.get(i + 1)? as usize)
    }

    pub fn cell(&self, row: usize, col: usize) -> Option<SheetCell> {
        let i = self.slot(row, col)?;
        let raw = self
            .bytes
            .get(self.offsets[i] as usize..*self.offsets.get(i + 1)? as usize)?;
        let kind = match *self.kinds.get(i)? {
            NUMBER => SheetKind::Number,
            BOOLEAN => SheetKind::Boolean,
            DATE => SheetKind::Date,
            ERROR => SheetKind::Error,
            _ => SheetKind::Text,
        };
        let formula = match &self.shape {
            BulkShape::Rect {
                first_row,
                first_col,
                seed_formulas,
                ..
            } if !seed_formulas.is_empty() => {
                seed_formulas
                    .get(col - first_col)
                    .and_then(Option::as_ref)
                    .and_then(|(seed_r, expr)| {
                        let target_r = seed_r + (row - first_row + 1);
                        crate::workbook::edit::shift_formula(expr, *seed_r, target_r)
                            .ok()
                            .map(|s| s.trim_start_matches('=').to_owned())
                    })
            }
            _ => None,
        };
        Some(SheetCell {
            column: col + 1,
            kind,
            raw: raw.to_owned(),
            text: raw.to_owned(),
            look: 0,
            formula,
            doubtful: false,
        })
    }

    pub fn cell_count(&self) -> usize {
        self.kinds.len()
    }

    pub fn op(&self) -> &'static str {
        self.op
    }

    pub fn summary_step(&self) -> &Value {
        &self.meta
    }

    pub fn iter_cells(&self) -> Vec<((usize, usize), SheetCell)> {
        let mut out = Vec::with_capacity(self.kinds.len());
        match &self.shape {
            BulkShape::Rect {
                first_row,
                last_row,
                first_col,
                last_col,
                ..
            } => {
                for r in *first_row..=*last_row {
                    for c in *first_col..=*last_col {
                        if let Some(cell) = self.cell(r, c) {
                            out.push(((r, c), cell));
                        }
                    }
                }
            }
            BulkShape::Sparse { coords } => {
                for &(r, c) in coords {
                    if let Some(cell) = self.cell(r as usize, c as usize) {
                        out.push(((r as usize, c as usize), cell));
                    }
                }
            }
        }
        out
    }
}
