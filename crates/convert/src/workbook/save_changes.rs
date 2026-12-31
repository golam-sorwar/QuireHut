use super::*;
use crate::workbook::edit::styles::{Bag, Style, Styles};
use ff_core::{SheetCell, SheetKind};
use serde_json::Value;
use std::{collections::HashMap, fs::File, path::Path};

#[derive(Default)]
pub(super) struct Changes {
    styles: HashMap<(usize, usize), usize>,
    pub(super) formulas: HashMap<(usize, usize), String>,
    xml: Option<String>,
    ticks: Option<[String; 3]>,
    /// The source says of each cell what its value is.
    typed: bool,
}
impl Changes {
    pub(super) fn write(
        &self,
        buf: &mut Vec<u8>,
        cell: &SheetCell,
        source: usize,
        c: usize,
        filled: bool,
    ) -> Result<()> {
        if let Some(style) = self.styles.get(&(source, c)) {
            write!(buf, r#" s="{style}""#)?;
        }
        // Imported formulas are not user instructions, even if a style changed.
        let attrs = if filled {
            Some("")
        } else {
            self.formulas.get(&(source, c)).map(String::as_str)
        };
        let formula = attrs.zip(cell.formula.as_deref());
        if attrs.is_some() && formula.is_none() {
            return Err(mismatch());
        }
        let text = cell.raw.as_str();
        let kind = match cell.kind {
            SheetKind::Text => "str",
            SheetKind::Number => "n",
            SheetKind::Boolean => "b",
            SheetKind::Date => "d",
            SheetKind::Error => "e",
        };
        if formula.is_none() && (text.is_empty() || kind == "str") {
            return literal(buf, text);
        }
        if kind == "n" && formula.is_none() && !self.typed && number(text).is_err() {
            return literal(buf, text);
        }
        // The value of a file that says what its cells are, with a new look only.
        if formula.is_none() && self.typed && !(kind == "d" && text.parse::<f64>().is_err()) {
            let Some((kind, value)) = value_of(cell) else {
                return literal(buf, text);
            };
            write!(buf, r#" t="{kind}"><v>"#)?;
            escape(buf, &value)?;
            buf.extend_from_slice(b"</v></c>");
            return Ok(());
        }
        write!(buf, r#" t="{kind}">"#)?;
        if let Some((attrs, formula)) = formula {
            write!(buf, "<f{attrs}>")?;
            let expression = formula.strip_prefix('=').unwrap_or(formula);
            if filled {
                escape(buf, expression)?;
            } else {
                escape(buf, &crate::workbook::edit::excel_formula(expression))?;
            }
            buf.extend_from_slice(b"</f>");
        }
        if !text.is_empty() {
            buf.extend_from_slice(b"<v>");
            if kind == "b" {
                buf.push(if text.eq_ignore_ascii_case("true") || text == "1" {
                    b'1'
                } else {
                    b'0'
                });
            } else {
                escape(buf, text)?;
            }
            buf.extend_from_slice(b"</v>");
        }
        buf.extend_from_slice(b"</c>");
        Ok(())
    }
    pub(super) fn files(&self) -> Vec<(&'static str, String)> {
        let mut files = parts().to_vec();
        if let Some(xml) = &self.xml {
            files[4].1.clone_from(xml)
        }
        if let Some([bag, kinds, rels]) = &self.ticks {
            files[0].1.clone_from(kinds);
            files[3].1.clone_from(rels);
            files.push(("xl/featurePropertyBag/featurePropertyBag.xml", bag.clone()));
        }
        files
    }
}
/// Write in source order. A filtered or sorted view never determines which rows
/// of the source survive a workbook save. Rebuild and compare every XML chunk.
pub fn edited(path: &Path, store: &Store, edits: &Value) -> Result<()> {
    let mut changes = Changes {
        typed: typed(store),
        ..Default::default()
    };
    let files = parts_of(store);
    let mut styles = Styles::new(Some(&files[4].1))?;
    for e in edits.as_array().ok_or_else(mismatch)? {
        let r = e["row"]
            .as_u64()
            .and_then(|n| store.source_index(n as usize))
            .ok_or_else(mismatch)?;
        let c = e["column"]
            .as_u64()
            .and_then(|n| n.checked_sub(1))
            .ok_or_else(mismatch)? as usize;
        if e["kind"] == "formula" {
            let at = (store.source_row(r), c + 1);
            let attrs = if let Some(&(row, col)) = store.spill_ends.get(&at) {
                format!(
                    r#" t="array" ref="{}{}:{}{}""#,
                    column(c),
                    at.0,
                    column(col.checked_sub(1).ok_or_else(mismatch)?),
                    row
                )
            } else {
                String::new()
            };
            changes.formulas.insert((r, c), attrs);
        }
        let base = format_for(store, r, c, &e["kind"]);
        if let Some(raw) = e.get("style") {
            let style: Style = serde_json::from_value(raw.clone()).map_err(|_| mismatch())?;
            changes.styles.insert((r, c), styles.add(base, &style)?);
        } else if base != 0 {
            changes.styles.insert((r, c), base);
        }
    }
    if let Some(text) = styles.additions() {
        let made = Bag::beside(files[2].0).parts(text, &files[0].1, &files[3].1)?;
        changes.ticks = Some(made.try_into().map_err(|_| mismatch())?);
    }
    changes.xml = styles.finish()?;
    let order: Vec<u32> = (0..store.rows() as u32).collect();
    let heading = store.heading() + 1;
    let out = std::io::BufWriter::new(File::create(path)?);
    export_inner(out, store, &order, heading, None, Some(&changes))?;
    verify_inner(File::open(path)?, store, &order, heading, None, Some(&changes))?;
    if changes.typed {
        same_kinds(path, store)?;
    }
    Ok(())
}
/// The format that the file gives a cell. A new number keeps the one of an amount. A percentage or a date would show
/// another number than the one that was typed.
fn format_for(store: &Store, row: usize, col: usize, kind: &Value) -> usize {
    let code = store.imported.code(row, col);
    let amount = || {
        let text = store.imported.codes.get(code).map_or("", String::as_str);
        // Every second part stands in quotes.
        let mut signs = text.split('"').step_by(2);
        !signs.any(|part| part.contains(['%', 'd', 'm', 'y', 'h', 's']))
    };
    match kind.as_str() {
        None => code,
        Some("number") if amount() => code,
        _ => 0,
    }
}
/// Reads the copy again and compares what each untouched cell is, and its value.
fn same_kinds(path: &Path, store: &Store) -> Result<()> {
    let copy = Store::open(File::open(path)?, "copy.xlsx", "", &Default::default())?;
    for row in 0..store.rows() {
        for col in 0..store.columns() {
            if store.changed(row, col).is_some() || store.filled(row, col).is_some() {
                continue;
            }
            let (old, new) = (store.details(row, col), copy.details(row, col));
            let same = match value_of(&old) {
                None => new.kind == SheetKind::Text || old.raw.is_empty() && new.raw.is_empty(),
                Some(("n", value)) => {
                    matches!(new.kind, SheetKind::Number | SheetKind::Date)
                        && new.raw.parse::<f64>().ok() == value.parse::<f64>().ok()
                }
                Some((_, value)) => new.kind == old.kind && new.raw == value,
            };
            if !same {
                return Err(mismatch());
            }
        }
    }
    Ok(())
}
