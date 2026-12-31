//! Read references, not values. A range is two corners, even if it spans the whole sheet.
use super::{shift_formula_changes, Store};
use crate::{builtin::xlsx, ooxml::column};
use ff_core::{FfError, Result};
use regex::Regex;
use std::{collections::HashSet, sync::OnceLock};

/// As long as Excel lets a formula be.
const FORMULA: usize = 8192;
/// A name leads to one area. What it says is no formula of its own.
type Names<'a> = &'a dyn Fn(&str) -> Option<&'a str>;

fn tokens() -> Result<&'static Regex> {
    static TOKENS: OnceLock<std::result::Result<Regex, regex::Error>> = OnceLock::new();
    TOKENS
        .get_or_init(|| {
            Regex::new(concat!(
                r#""(?:""|[^"])*"|[A-Za-z_][A-Za-z0-9_.]*\s*\("#,
                r"|(?:(?P<sheet>'(?:''|[^'])+'|[\w.]+)!)?",
                r"(?P<area>\$?[A-Za-z]{1,3}\$?[1-9][0-9]*(?::\$?[A-Za-z]{1,3}\$?[1-9][0-9]*)?",
                r"|\$?[A-Za-z]{1,3}:\$?[A-Za-z]{1,3}|\$?[1-9][0-9]*:\$?[1-9][0-9]*)",
                r"|(?:[0-9]+\.?[0-9]*|\.[0-9]+)(?:[Ee][+-]?[0-9]+)?|(?i:true|false)\b|[\s+*/^&<>=%,;()-]+",
                r"|(?P<name>[A-Za-z_][A-Za-z0-9_.]*)"
            ))
        })
        .as_ref()
        .map_err(|_| FfError::invalid("Could not check the formula references."))
}

/// The first and the last cell of an address, counted from 0. Whole rows and columns go to the end of the sheet.
fn corners(text: &str) -> Option<[usize; 4]> {
    if let Some((a, b)) = text.split_once(':') {
        let a = a.trim_start_matches('$');
        let b = b.trim_start_matches('$');
        if a.bytes().all(|c| c.is_ascii_alphabetic()) {
            let x = xlsx::cell_at(&format!("{a}1"))?.1;
            let y = xlsx::cell_at(&format!("{b}1"))?.1;
            return Some([0, x.min(y), 1_048_575, x.max(y)]);
        }
        if a.bytes().all(|c| c.is_ascii_digit()) {
            let x = xlsx::cell_at(&format!("A{a}"))?.0;
            let y = xlsx::cell_at(&format!("A{b}"))?.0;
            return Some([x.min(y), 0, x.max(y), 16_383]);
        }
    }
    xlsx::area(text)
}

/// The areas that a formula uses, each with the sheet it names. A gap in the tokens could change the meaning of an
/// address. Never turn part of a name, a structured reference or an external workbook address into a local link.
pub(crate) fn areas<'a>(text: &str, names: Names<'a>) -> Option<Vec<(Option<String>, [usize; 4])>> {
    let tokens = tokens().ok()?;
    if text.len() > FORMULA || text.trim().is_empty() || text.contains(['[', ']']) {
        return None;
    }
    let (mut end, mut out) = (0, vec![]);
    for token in tokens.captures_iter(text) {
        let part = token.get(0)?;
        if part.start() != end {
            return None;
        }
        end = part.end();
        let named = token.name("name");
        let Some(area) = token.name("area").or(named) else {
            continue;
        };
        let before = text[..part.start()].trim_end();
        let after = text[end..].trim_start();
        if !before.is_empty() && !before.ends_with(['=', '+', '-', '*', '/', '^', '&', '<', '>', ',', ';', '('])
            || !after.is_empty()
                && !after.starts_with(['=', '+', '-', '*', '/', '^', '&', '<', '>', ',', ';', ')', '%'])
        {
            return None;
        }
        let sheet = |name: &str| name.trim_matches('\'').replace("''", "'");
        if named.is_some() {
            let place = names(area.as_str())?;
            let whole = tokens.captures(place)?;
            if whole.get(0)?.as_str() != place {
                return None;
            }
            let (name, area) = (whole.name("sheet")?, whole.name("area")?);
            out.push((Some(sheet(name.as_str())), corners(area.as_str())?));
            continue;
        }
        let name = token.name("sheet").map(|name| sheet(name.as_str()));
        if name.as_ref().is_some_and(|name| name.contains(':')) {
            return None;
        }
        out.push((name, corners(area.as_str())?));
    }
    (end == text.len()).then_some(out)
}
/// `sheet` is the one of the cell, and `here` says whether the formula stands on it.
fn uses(text: &str, sheet: &str, (row, col): (usize, usize), here: bool, names: Names) -> Option<bool> {
    let hit = |(name, [top, left, bottom, right]): &(Option<String>, [usize; 4])| {
        name.as_ref().map_or(here, |name| name.to_lowercase() == sheet)
            && (top..=bottom).contains(&&row)
            && (left..=right).contains(&&col)
    };
    Some(areas(text, names)?.iter().any(hit))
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

    /// The places of up to `limit` formulas, also of those that were typed since or that nobody sees, and whether that
    /// is all of them. Empty cells are never walked, so a large sheet with few formulas is short.
    pub fn formula_cells(&self, limit: usize) -> (Vec<(u32, u32)>, bool) {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let mut typed: Vec<_> = self.changes.iter().filter(|(_, c)| c.formula.is_some()).collect();
        typed.sort_unstable_by_key(|(at, _)| **at);
        let bulk = self.bulk.iter().flat_map(|step| step.iter_cells());
        let typed = typed.into_iter().map(|(at, _)| *at);
        for (r, c) in typed.chain(bulk.filter(|(_, cell)| cell.formula.is_some()).map(|(at, _)| at)) {
            if seen.insert((r, c)) {
                out.push((r as u32, c as u32));
            }
        }
        if let Some((rows, col)) = self.fill.as_ref().map(|f| f.place()) {
            out.extend(
                rows.filter(|&r| !seen.contains(&(r, col)))
                    .map(|r| (r as u32, col as u32)),
            );
        }
        let mut add = |(r, c): (usize, usize)| {
            let at = match &self.layout {
                None => Some((r, c)),
                Some(_) => self.map_orig_to_view(r + 1, c + 1).map(|(r, c)| (r - 1, c - 1)),
            };
            // What was typed over a formula has been looked at already.
            if let Some((r, c)) = at.filter(|&(r, c)| self.changed(r, c).is_none() && !seen.contains(&(r, c))) {
                out.push((r as u32, c as u32));
            }
        };
        match &self.excel {
            Some(excel) => excel.formula_positions(limit + 1).into_iter().for_each(&mut add),
            None => {
                let mut all: Vec<_> = self.imported.formula_positions().collect();
                all.sort_unstable();
                all.into_iter().for_each(add);
            }
        }
        let more = out.len() > limit;
        out.truncate(limit);
        (out, !more)
    }

    /// Whether the formula of a cell uses `address` on `sheet`. Nothing says that it can't be read. After rows or
    /// columns of any sheet `moved`, the names still have their places in the file and are not followed.
    pub fn uses(&self, (row, col): (u32, u32), sheet: &str, address: &str, moved: bool) -> Result<Option<bool>> {
        let target = one_cell(address)?;
        let Some(text) = self.trace_formula(row as usize, col as usize) else {
            return Ok(Some(false));
        };
        let known = self
            .excel
            .as_ref()
            .filter(|_| !moved && self.shifts().is_empty())
            .map(|e| &e.names);
        let names = |name: &str| known?.get(&name.to_ascii_uppercase()).map(String::as_str);
        let here = self.source_name().to_lowercase() == sheet;
        Ok(uses(&text, sheet, target, here, &names))
    }
}
/// An address such as B4, written as Excel writes it.
pub fn one_cell(address: &str) -> Result<(usize, usize)> {
    let at = xlsx::cell_at(address).filter(|_| address.len() <= 10);
    at.filter(|at| address == format!("{}{}", column(at.1), at.0 + 1))
        .ok_or_else(|| FfError::invalid("Select a cell and check its references again."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(name: &str, xml: &str) -> Store {
        use crate::ooxml;
        let book = format!(
            r#"<workbook xmlns:r="{}"><sheets><sheet name="{name}" r:id="a"/></sheets><definedNames>
            <definedName name="Rate">List!$A$1</definedName><definedName name="Half">0.5</definedName>
            <definedName name="Tax">List!$A$1</definedName><definedName name="TAX" localSheetId="0">List!$A$9</definedName></definedNames></workbook>"#,
            ooxml::REL
        );
        let rels = ooxml::rels(&[("a", "worksheet", "worksheets/one.xml")]);
        let data = ooxml::package(&[
            ("xl/workbook.xml".into(), book.into_bytes()),
            ("xl/_rels/workbook.xml.rels".into(), rels.into_bytes()),
            (
                "xl/worksheets/one.xml".into(),
                format!("<worksheet>{xml}</worksheet>").into_bytes(),
            ),
        ])
        .unwrap();
        Store::open(std::io::Cursor::new(data), "list.xlsx", "", &Default::default()).unwrap()
    }
    fn found(store: &Store) -> Vec<(u32, u32, Option<bool>)> {
        let cells = store.formula_cells(100).0.into_iter();
        cells
            .map(|at| (at.0, at.1, store.uses(at, "list", "A1", false).unwrap()))
            .collect()
    }

    #[test]
    fn a_formula_far_away_or_in_a_hidden_row_or_column_is_found_without_walking_empty_cells() {
        let far = column(999);
        let store = sheet(
            "List",
            &format!(
                r#"<cols><col min="2" max="2" width="9" hidden="1" customWidth="1"/></cols><sheetData>
                <row r="1"><c r="A1"><v>3</v></c><c r="B1"><f>A1+1</f><v>4</v></c></row>
                <row r="2" hidden="1"><c r="A2"><f>A3*2</f><v>6</v></c></row>
                <row r="90000"><c r="{far}90000"><f>List!A1</f><v>3</v></c></row></sheetData>"#
            ),
        );
        let all = [(1, 0, Some(false)), (0, 1, Some(true)), (89_999, 999, Some(true))];
        assert_eq!(found(&store), all);
        assert!(!store.formula_cells(2).1);
        assert!(store.uses((0, 1), "list", "A1:A2", false).is_err());
    }

    #[test]
    fn a_formula_of_another_sheet_counts_only_when_it_names_the_sheet_or_a_name_for_the_cell() {
        let store = sheet(
            "Other",
            r#"<sheetData><row r="1"><c r="A1"><f>A1+1</f><v>4</v></c><c r="B1"><f>List!A1*2</f><v>6</v></c>
            <c r="C1"><f>B1*Rate</f><v>6</v></c><c r="D1"><f>B1*Half</f><v>6</v></c><c r="E1"><f>B1*Unknown</f><v>6</v></c>
            <c r="F1"><f>B1*Tax</f><v>6</v></c></row></sheetData>"#,
        );
        let said: Vec<_> = found(&store).into_iter().map(|f| f.2).collect();
        assert_eq!(said, [Some(false), Some(true), Some(true), None, None, Some(false)]);
        // A row moved on another sheet, and the name still has its old place. An address is followed as before.
        assert_eq!(store.uses((0, 2), "list", "A1", true).unwrap(), None);
        assert_eq!(store.uses((0, 1), "list", "A1", true).unwrap(), Some(true));
    }

    #[test]
    fn only_direct_local_references_cover_the_selected_cell() {
        let check = |text| uses(text, "sue's list", (3, 1), true, &|_| None);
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
        assert_eq!(check(&"B4+".repeat(2731)), None);
    }
}
