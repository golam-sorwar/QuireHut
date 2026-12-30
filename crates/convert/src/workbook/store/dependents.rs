//! Read references, not values. A range is two corners, even if it spans the whole sheet.
use super::{shift_formula_changes, Store};
use crate::{builtin::xlsx, ooxml::column};
use ff_core::{FfError, Result};
use regex::Regex;
use serde_json::{json, Value};
use std::{collections::HashSet, sync::OnceLock, time::Instant};

const CELLS: usize = 1_000_000;
const FORMULA: usize = 1024;

fn tokens() -> Result<&'static Regex> {
    static TOKENS: OnceLock<std::result::Result<Regex, regex::Error>> = OnceLock::new();
    TOKENS
        .get_or_init(|| {
            Regex::new(concat!(
                r#""(?:""|[^"])*"|[A-Za-z_][A-Za-z0-9_.]*\s*\("#,
                r"|(?:(?P<sheet>'(?:''|[^'])+'|[\w.]+)!)?",
                r"(?P<area>\$?[A-Za-z]{1,3}\$?[1-9][0-9]*(?::\$?[A-Za-z]{1,3}\$?[1-9][0-9]*)?",
                r"|\$?[A-Za-z]{1,3}:\$?[A-Za-z]{1,3}|\$?[1-9][0-9]*:\$?[1-9][0-9]*)",
                r"|(?:[0-9]+\.?[0-9]*|\.[0-9]+)(?:[Ee][+-]?[0-9]+)?|(?i:true|false)|[\s+*/^&<>=%,;()-]+"
            ))
        })
        .as_ref()
        .map_err(|_| FfError::invalid("Could not check the formula references."))
}

fn covers(text: &str, (row, col): (usize, usize)) -> Option<bool> {
    if let Some((a, b)) = text.split_once(':') {
        let a = a.trim_start_matches('$');
        let b = b.trim_start_matches('$');
        if a.bytes().all(|c| c.is_ascii_alphabetic()) {
            let x = xlsx::cell_at(&format!("{a}1"))?.1;
            let y = xlsx::cell_at(&format!("{b}1"))?.1;
            return Some((x.min(y)..=x.max(y)).contains(&col));
        }
        if a.bytes().all(|c| c.is_ascii_digit()) {
            let x = xlsx::cell_at(&format!("A{a}"))?.0;
            let y = xlsx::cell_at(&format!("A{b}"))?.0;
            return Some((x.min(y)..=x.max(y)).contains(&row));
        }
    }
    let [top, left, bottom, right] = xlsx::area(text)?;
    Some((top..=bottom).contains(&row) && (left..=right).contains(&col))
}

/// A gap in the tokens could change the meaning of an address. Never turn part of a
/// name, a structured reference or an external workbook address into a local link.
fn uses(tokens: &Regex, text: &str, sheet: &str, target: (usize, usize)) -> Option<bool> {
    if text.len() > FORMULA || text.trim().is_empty() || text.contains(['[', ']']) {
        return None;
    }
    let (mut end, mut hit) = (0, false);
    for token in tokens.captures_iter(text) {
        let part = token.get(0)?;
        if part.start() != end {
            return None;
        }
        end = part.end();
        let Some(area) = token.name("area") else { continue };
        let before = text[..part.start()].trim_end();
        let after = text[end..].trim_start();
        if !before.is_empty() && !before.ends_with(['=', '+', '-', '*', '/', '^', '&', '<', '>', ',', ';', '('])
            || !after.is_empty()
                && !after.starts_with(['=', '+', '-', '*', '/', '^', '&', '<', '>', ',', ';', ')', '%'])
        {
            return None;
        }
        if let Some(name) = token.name("sheet") {
            let name = name.as_str().trim_matches('\'');
            if name.contains(':') {
                return None;
            }
            if name.replace("''", "'").to_lowercase() != sheet {
                continue;
            }
        }
        hit |= covers(area.as_str(), target)?;
    }
    (end == text.len()).then_some(hit)
}

impl Store {
    /// Follow the same overlays as details(), without copying or formatting unrelated cell values.
    fn trace_formula(&self, row: usize, col: usize) -> Option<String> {
        if let Some(cell) = self.changed(row, col) {
            return cell.formula.clone();
        }
        if let Some(cell) = self.bulk_cell(row, col).or_else(|| self.filled(row, col)) {
            return cell.formula;
        }
        let (r, c) = self.in_file(row, col)?;
        let text = match &self.excel {
            Some(excel) => excel.formula(r, c)?,
            None => self.imported.formula(r, c)?,
        };
        if self.shifts().is_empty() || text.len() > FORMULA {
            return Some(text);
        }
        // An empty formula is reported as skipped, not checked against its pre-edit addresses.
        Some(shift_formula_changes(&text, self.shifts(), self.source_name()).unwrap_or_default())
    }

    /// One cancellable page in view order. Only source addresses leave the worker.
    /// A formula keeps working in a row the view hides or a column that is folded away,
    /// so the search also walks what the view leaves out, after the cells it shows.
    pub fn dependents(&self, order: &[u32], cols: &[usize], address: &str, after: usize) -> Result<Value> {
        let bad = || FfError::invalid("Select a cell and check its references again.");
        let shown: HashSet<u32> = order.iter().copied().collect();
        let mut rows = order.to_vec();
        rows.extend((0..self.rows() as u32).filter(|r| !shown.contains(r)));
        let open: HashSet<usize> = cols.iter().copied().collect();
        let mut scan = cols.to_vec();
        scan.extend(
            self.hidden_columns()
                .iter()
                .map(|c| c - 1)
                .filter(|c| !open.contains(c)),
        );
        let total = rows.len().checked_mul(scan.len()).ok_or_else(bad)?;
        let limit = total.min(CELLS);
        if address.len() > 10 || after >= limit {
            return Err(bad());
        }
        let target = xlsx::cell_at(address).ok_or_else(bad)?;
        if address != format!("{}{}", column(target.1), target.0 + 1) || target.1 >= self.columns() {
            return Err(bad());
        }
        let sheet = self.source_name().to_lowercase();
        let tokens = tokens()?;
        let start = Instant::now();
        let (mut checked, mut skipped, mut bytes) = (after, 0, 0);
        let mut hits = Vec::new();
        while checked < limit.min(after + 8192) {
            let r = rows[checked / scan.len()] as usize;
            let c = scan[checked % scan.len()];
            checked += 1;
            if let Some(text) = self.trace_formula(r, c) {
                bytes += text.len();
                let verdict = uses(tokens, &text, &sheet, target);
                match verdict {
                    Some(true) => hits.push(format!("{}{}", column(c), self.source_row(r))),
                    Some(false) => {}
                    None => skipped += 1,
                }
            }
            if hits.len() == 100 || bytes >= 64 * 1024 || start.elapsed().as_millis() >= 50 {
                break;
            }
        }
        Ok(
            json!({"hits":hits,"checked":checked,"total":total,"skipped":skipped,"limited":checked == limit && limit < total}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sparse_sheet_stops_at_the_scan_limit_even_when_the_last_cell_matches() {
        use crate::ooxml;
        use std::io::Cursor;
        let book = format!(
            r#"<workbook xmlns:r="{}"><sheets><sheet name="List" r:id="a"/></sheets></workbook>"#,
            ooxml::REL
        );
        let rels = ooxml::rels(&[("a", "worksheet", "worksheets/one.xml")]);
        let sheet = format!(
            r#"<worksheet><sheetData><row r="1"><c r="A1"><v>3</v></c></row>
            <row r="1000"><c r="{}1000"><f>List!A1</f><v>3</v></c></row>
            <row r="1001"><c r="A1001"><f>A1</f><v>3</v></c></row></sheetData></worksheet>"#,
            column(999)
        );
        let data = ooxml::package(&[
            ("xl/workbook.xml".into(), book.into_bytes()),
            ("xl/_rels/workbook.xml.rels".into(), rels.into_bytes()),
            ("xl/worksheets/one.xml".into(), sheet.into_bytes()),
        ])
        .unwrap();
        let store = Store::open(Cursor::new(data), "list.xlsx", "", &Default::default()).unwrap();
        let order = (0..store.rows() as u32).collect::<Vec<_>>();
        let cols = (0..store.columns()).collect::<Vec<_>>();
        let page = store.dependents(&order, &cols, "A1", CELLS - 1).unwrap();
        assert_eq!(page["checked"], CELLS);
        assert_eq!(page["limited"], true);
        assert_eq!(page["hits"], json!(["ALL1000"]));
        assert!(store.dependents(&order, &cols, "A1", CELLS).is_err());
    }

    #[test]
    fn a_dependent_in_a_hidden_row_or_column_is_reported_like_a_visible_one() {
        use crate::ooxml;
        use std::io::Cursor;
        let book = format!(
            r#"<workbook xmlns:r="{}"><sheets><sheet name="List" r:id="a"/></sheets></workbook>"#,
            ooxml::REL
        );
        let rels = ooxml::rels(&[("a", "worksheet", "worksheets/one.xml")]);
        let sheet = r#"<worksheet><cols><col min="2" max="2" width="9" hidden="1" customWidth="1"/></cols><sheetData>
            <row r="1"><c r="A1"><v>3</v></c><c r="B1"><f>A1+1</f><v>4</v></c></row>
            <row r="2" hidden="1"><c r="A2"><f>A1*2</f><v>6</v></c></row>
            <row r="3"><c r="C3"><f>A1</f><v>3</v></c></row>
        </sheetData></worksheet>"#;
        let data = ooxml::package(&[
            ("xl/workbook.xml".into(), book.into_bytes()),
            ("xl/_rels/workbook.xml.rels".into(), rels.into_bytes()),
            ("xl/worksheets/one.xml".into(), sheet.as_bytes().to_vec()),
        ])
        .unwrap();
        let store = Store::open(Cursor::new(data), "list.xlsx", "", &Default::default()).unwrap();
        assert!(store.hidden_rows().contains(&2));
        assert!(store.hidden_columns().contains(&2));
        let visible = (0..store.rows() as u32)
            .filter(|r| !store.hidden_rows().contains(&(*r as usize + 1)))
            .collect::<Vec<_>>();
        let cols = (0..store.columns())
            .filter(|c| !store.hidden_columns().contains(&(c + 1)))
            .collect::<Vec<_>>();
        let page = store.dependents(&visible, &cols, "A1", 0).unwrap();
        assert_eq!(page["hits"], json!(["B1", "C3", "A2"]));
        assert_eq!(page["total"], 9);
    }

    #[test]
    fn only_direct_local_references_cover_the_selected_cell() {
        let check = |text| uses(tokens().unwrap(), text, "sue's list", (3, 1));
        for text in [
            "B4",
            "='Sue''s List'!$b$4",
            "SUM(C9:$A1)",
            "MIN(B:B)",
            "SUM($5:$3)",
            "IF(B4>2,B4,0)",
        ] {
            assert_eq!(check(text), Some(true), "{text}");
        }
        for text in [
            "B40+AB4",
            "Other!B4",
            "'B4'!A2",
            "INDIRECT(\"B4\")",
            "\"x\"\"B4\"",
            "1E4+LOG10(2)",
        ] {
            assert_eq!(check(text), Some(false), "{text}");
        }
        for text in [
            "Table[B4]",
            "[Other.xlsx]X!B4",
            "Q1:Q2!B4",
            "'Q1:Q2'!B4",
            "B4_rate",
            "XFE1",
            "#REF!B4",
            "",
        ] {
            assert_eq!(check(text), None, "{text}");
        }
        assert_eq!(check(&"B4+".repeat(342)), None);
    }
}
