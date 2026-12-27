//! Coordinate-changing operations are limited to simple, independent worksheets.
//! Do not make a best guess at references in a chart, a macro or another part.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Change {
    pub row: bool,
    pub at: usize,
    pub to: Option<usize>,
    pub delete: bool,
}
impl Change {
    pub(super) fn remap(self, old: usize) -> Result<Option<usize>> {
        let n = if let Some(to) = self.to {
            if old == self.at {
                to
            } else if old > self.at && old <= to {
                old - 1
            } else if old < self.at && old >= to {
                old + 1
            } else {
                old
            }
        } else if self.delete {
            if old == self.at {
                return Ok(None);
            }
            old - usize::from(old > self.at)
        } else {
            old + usize::from(old >= self.at)
        };
        if n > if self.row { 1_048_576 } else { 16_384 } {
            return Err(large());
        }
        Ok(Some(n))
    }
    /// Rebase only A1 tokens whose sheet is being edited. A quoted label
    /// that happens to look like a reference stays a literal.
    fn scoped(self, src: &str, target: &str, local: bool) -> Result<String> {
        if !src.contains('!') {
            return if local { self.formula(src) } else { Ok(src.to_owned()) };
        }
        use std::sync::OnceLock;
        static TOKENS: OnceLock<std::result::Result<regex::Regex, regex::Error>> = OnceLock::new();
        let re=TOKENS.get_or_init(||regex::Regex::new(r#""(?:""|[^"])*"|(?P<sheet>'(?:''|[^'])+'|[\w.]+)!(?P<area>\$?[A-Za-z]{1,3}\$?[1-9][0-9]*(?::\$?[A-Za-z]{1,3}\$?[1-9][0-9]*)?)"#)).as_ref().map_err(|_|unsupported())?;
        let mut out = String::new();
        let fragment = |t: &str| -> Result<String> {
            if t.contains(['!', '[', ']', '\'']) || t.starts_with(':') || t.ends_with(':') {
                return Err(unsupported());
            }
            if local {
                self.formula(t)
            } else {
                Ok(t.to_owned())
            }
        };
        let mut last = 0;
        for token in re.captures_iter(src) {
            let hit = token.get(0).ok_or_else(unsupported)?;
            out.push_str(&fragment(&src[last..hit.start()])?);
            if let (Some(sheet), Some(area)) = (token.name("sheet"), token.name("area")) {
                if src[area.end()..].starts_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '$' | '.')) {
                    return Err(unsupported());
                }
                let name = sheet.as_str().trim_matches('\'').replace("''", "'");
                if name.to_lowercase() == target.to_lowercase() {
                    out.push_str(&src[hit.start()..area.start()]);
                    out.push_str(&self.formula(area.as_str())?);
                } else {
                    out.push_str(hit.as_str());
                }
            } else {
                out.push_str(hit.as_str());
            }
            last = hit.end();
        }
        out.push_str(&fragment(&src[last..])?);
        Ok(out)
    }
    fn formula(self, src: &str) -> Result<String> {
        if src.contains(['[', ']', '!', '\'']) || (self.to.is_some() || self.delete) && src.contains(':') {
            return Err(unsupported());
        }
        let bytes = src.as_bytes();
        let mut out = String::new();
        let (mut i, mut last, mut quote) = (0, 0, false);
        while i < bytes.len() {
            let c = bytes[i];
            if c == b'"' {
                quote = !quote;
                i += 1;
                continue;
            }
            if quote
                || !(c.is_ascii_alphabetic() || c == b'$')
                || (i > 0 && (bytes[i - 1].is_ascii_alphanumeric() || matches!(bytes[i - 1], b'.' | b'_')))
            {
                i += 1;
                continue;
            }
            let start = i;
            let col_lock = c == b'$';
            if col_lock {
                i += 1;
            }
            let col = i;
            while bytes.get(i).is_some_and(u8::is_ascii_alphabetic) {
                i += 1;
            }
            let row_lock = bytes.get(i) == Some(&b'$');
            if row_lock {
                i += 1;
            }
            let row = i;
            while bytes.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
            if i == start {
                i += 1;
                continue;
            }
            if row == i
                || col == row
                || bytes
                    .get(i)
                    .is_some_and(|b| matches!(b, b'(' | b'.' | b'_') || b.is_ascii_alphabetic())
            {
                if !self.row && bytes.get(i) == Some(&b':') {
                    return Err(unsupported());
                }
                continue;
            }
            let Some((r, c)) = crate::builtin::xlsx::cell_at(&src[start..i]) else {
                continue;
            };
            let original = if self.row { r + 1 } else { c + 1 };
            let shifted = self.remap(original)?.ok_or_else(unsupported)?;
            if shifted != original {
                out.push_str(&src[last..start]);
                if col_lock {
                    out.push('$')
                }
                out.push_str(&column(if self.row { c } else { shifted - 1 }));
                if row_lock {
                    out.push('$')
                }
                out.push_str(&(if self.row { shifted } else { r + 1 }).to_string());
                last = i;
            }
        }
        if quote {
            return Err(unsupported());
        }
        out.push_str(&src[last..]);
        Ok(out)
    }
}

pub(super) fn shift(src: &str, change: Change, sheet: &str) -> Result<String> {
    let d = tree(src)?;
    let root = d.root_element();
    for child in root.children().filter(|n| n.is_element()) {
        if !matches!(
            child.tag_name().name(),
            "sheetData"
                | "sheetPr"
                | "sheetFormatPr"
                | "sheetViews"
                | "dimension"
                | "pageMargins"
                | "printOptions"
                | "pageSetup"
        ) {
            return Err(unsupported());
        }
        if child.is("sheetViews") && child.descendants().any(|n| n.is("pane")) {
            return Err(unsupported());
        }
    }
    let data = root.kid("sheetData").ok_or_else(unsupported)?;
    let mut rows = BTreeMap::new();
    let mut r = 0;
    let mut max_col = 1;
    for row in data.children().filter(|n| n.is_element()) {
        if !row.is("row") {
            return Err(unsupported());
        }
        r = row_number(row, r)?;
        let Some(n) = (if change.row { change.remap(r)? } else { Some(r) }) else {
            if row.at("hidden").is_some_and(crate::builtin::pack::on) {
                return Err(unsupported());
            }
            continue;
        };
        let mut cells = BTreeMap::new();
        let mut c = 0;
        for cell in row.children().filter(|n| n.is_element()) {
            if !cell.is("c") || cell.at("cm").is_some() || cell.at("vm").is_some() {
                return Err(unsupported());
            }
            c = column_number(cell, r, c)?;
            let Some(m) = (if change.row { Some(c) } else { change.remap(c)? }) else {
                continue;
            };
            let mut inside = inside(src, cell)?.to_owned();
            if let Some(f) = cell.kid("f") {
                if f.attributes().len() != 0 || f.text().is_none_or(|s| s.len() > 1024) {
                    return Err(unsupported());
                }
                let formula = f.words();
                let upper = formula.to_ascii_uppercase();
                if [
                    "INDIRECT(",
                    "OFFSET(",
                    "ROW(",
                    "COLUMN(",
                    "ROWS(",
                    "COLUMNS(",
                    "COUNTBLANK(",
                ]
                .iter()
                .any(|s| upper.contains(s))
                {
                    return Err(unsupported());
                }
                let new = change.scoped(&formula, sheet, true)?;
                if new != formula {
                    inside = inside.replacen(&src[f.range()], &format!("<f>{}</f>", x(&new)), 1);
                }
            }
            max_col = max_col.max(m);
            let start = opening(src, cell, &[("r", Some(address((n, m))))])?;
            if cells.insert(m, format!("{start}{inside}</c>")).is_some() {
                return Err(unsupported());
            }
        }
        let start = opening(src, row, &[("r", Some(n.to_string())), ("spans", None)])?;
        if rows
            .insert(n, format!("{start}{}</row>", cells.into_values().collect::<String>()))
            .is_some()
        {
            return Err(unsupported());
        }
    }
    let mut changes = Vec::new();
    if let Some(dim) = root.kid("dimension") {
        let end = address((rows.keys().next_back().copied().unwrap_or(1), max_col));
        changes.push((dim.range(), format!(r#"<dimension ref="A1:{end}"/>"#)));
    }
    changes.push((
        data.range(),
        format!(
            "{}{}</sheetData>",
            opening(src, data, &[])?,
            rows.into_values().collect::<String>()
        ),
    ));
    patch(src, changes)
}

/// Formula-only changes to another sheet retain its formatting and every
/// byte outside the formula element. Unsupported indirect links stop the save.
pub(super) fn linked(src: &str, change: Change, target: &str, hidden: bool) -> Result<Option<String>> {
    if !src.contains('!') && !src.to_ascii_uppercase().contains("INDIRECT(") {
        return Ok(None);
    }
    let d = tree(src)?;
    let root = d.root_element();
    let mut changes = Vec::new();
    for n in root.descendants().filter(|n| n.is_element()) {
        if n.at("location").is_some_and(|s| s.contains('!')) {
            return Err(unsupported());
        }
        if !matches!(
            n.tag_name().name(),
            "f" | "formula" | "formula1" | "formula2" | "definedName"
        ) {
            continue;
        }
        let value = n.words();
        if value.len() > 1024 || value.to_ascii_uppercase().contains("INDIRECT(") {
            return Err(unsupported());
        }
        if !value.contains('!') {
            continue;
        }
        let next = change.scoped(&value, target, false)?;
        if next != value {
            if hidden
                || root.kid("sheetProtection").is_some()
                || n.at("hidden").is_some_and(crate::builtin::pack::on)
                || (n.is("f") && n.attributes().len() != 0)
                || n.children().any(|c| c.is_element())
            {
                return Err(unsupported());
            }
            let upper = value.to_ascii_uppercase();
            if ["OFFSET(", "ROW(", "COLUMN(", "ROWS(", "COLUMNS(", "COUNTBLANK("]
                .iter()
                .any(|s| upper.contains(s))
            {
                return Err(unsupported());
            }
            let new = format!("{}{}</{}>", opening(src, n, &[])?, x(&next), n.tag_name().name());
            changes.push((n.range(), new));
        }
    }
    if changes.is_empty() {
        Ok(None)
    } else {
        patch(src, changes).map(Some)
    }
}
