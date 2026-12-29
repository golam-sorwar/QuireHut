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
        if kind == "n" && number(text).is_err() && formula.is_none() {
            return literal(buf, text);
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
    let mut changes = Changes::default();
    let files = parts();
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
        if let Some(raw) = e.get("style") {
            let style: Style = serde_json::from_value(raw.clone()).map_err(|_| mismatch())?;
            changes.styles.insert((r, c), styles.add(0, &style)?);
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
    verify_inner(File::open(path)?, store, &order, heading, None, Some(&changes))
}
