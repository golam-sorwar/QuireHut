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
    pub fn matches(&self, s: &Store) -> bool {
        s.changed(self.start, self.col)
            .is_some_and(|c| c.formula.as_ref() == Some(&self.expression))
            && self.offsets.len() == self.end - self.start + 1
    }
}
