//! Explicit same-row calculations on a tabular export. The source stays read-only.
use super::{bad, Active};
use ff_convert::workbook::{formula::Formula, save};
use ff_core::{FfError, Result};
use serde_json::{json, Value};
use std::{
    fs::File,
    io::{BufReader, BufWriter},
    path::Path,
};

pub(super) struct Column<'a> {
    pub name: &'a str,
    pub formula: Formula,
    pub order: Vec<u32>,
}
impl Active {
    pub(super) fn column<'a>(&self, p: &'a Value) -> Result<Column<'a>> {
        let s = &self.store;
        let heading = self.heading;
        if self.preview
            || !self
                .source
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("csv") || e.eq_ignore_ascii_case("tsv"))
            || heading != 1
            || !s.hidden_columns().is_empty()
            || !s.hidden_rows().is_empty()
        {
            return Err(FfError::invalid(
                "Use a CSV or TSV file with headings in the first row.",
            ));
        }
        let name = p["calculated"]["name"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 128 && !s.chars().any(char::is_control))
            .ok_or_else(bad)?;
        let text = p["calculated"]["expression"]
            .as_str()
            .filter(|s| s.starts_with('=') && s.len() <= 512)
            .ok_or_else(bad)?;
        let formula = Formula::compile(text, 2, s.columns())?;
        let order = if let Some(source) = p["sourceRows"].as_array() {
            // The smaller sheet keeps its own sort order. Resolve original row
            // numbers and never let a page supply values for a calculation.
            if source.len() > 100_000 {
                return Err(bad());
            }
            let mut rows = Vec::with_capacity(source.len() + 1);
            rows.push(0);
            let mut used = std::collections::HashSet::new();
            for entry in source {
                let v = entry.as_u64().and_then(|n| usize::try_from(n).ok()).ok_or_else(bad)?;
                if v <= 1 || !used.insert(v) {
                    return Err(bad());
                }
                // A quoted field can span several physical lines. Match the
                // source line, which may be greater than the record count.
                let (mut lo, mut hi) = (1, s.rows());
                while lo < hi {
                    let mid = lo + (hi - lo) / 2;
                    if s.source_row(mid) < v {
                        lo = mid + 1;
                    } else {
                        hi = mid;
                    }
                }
                if s.source_row(lo) != v {
                    return Err(bad());
                }
                rows.push(lo as u32);
            }
            rows
        } else {
            self.order.clone()
        };
        if order.len() <= heading {
            return Err(FfError::invalid("Choose at least one data row."));
        }
        Ok(Column { name, formula, order })
    }
    pub(super) fn save_column(&self, p: &Value, out: Option<&Path>) -> Result<Value> {
        let c = self.column(p)?;
        let file = out.ok_or_else(bad)?;
        let calculated = Some((c.name, &c.formula));
        save::export(
            BufWriter::new(File::create(file)?),
            &self.store,
            &c.order,
            self.heading,
            calculated,
        )?;
        save::verify(
            BufReader::new(File::open(file)?),
            &self.store,
            &c.order,
            self.heading,
            calculated,
        )?;
        Ok(json!({"rows":c.order.len()-self.heading}))
    }
}
