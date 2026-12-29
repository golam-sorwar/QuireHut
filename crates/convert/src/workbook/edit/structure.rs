//! Coordinate-changing operations are limited to simple, independent worksheets.
//! Do not make a best guess at references in a chart, a macro or another part.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Change {
    pub row: bool,
    pub at: usize,
    pub to: Option<usize>,
    pub delete: bool,
}
/// A column of a reference, and whether it stays when the formula is copied.
type Side = (bool, usize);
impl Change {
    pub(crate) fn remap(self, old: usize) -> Result<Option<usize>> {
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
    pub(crate) fn remap_range(self, lo: usize, hi: usize) -> Result<Option<(usize, usize)>> {
        if lo > hi {
            return Err(unsupported());
        }
        if let Some(to) = self.to {
            if lo == hi {
                return Ok(self.remap(lo)?.map(|n| (n, n)));
            }
            if (self.at < lo && to < lo) || (self.at > hi && to > hi) {
                return Ok(Some((lo, hi)));
            }
            if self.at < lo && to >= hi {
                return Ok(Some((lo - 1, hi - 1)));
            }
            if self.at > hi && to <= lo {
                return Ok(Some((lo + 1, hi + 1)));
            }
            let axis = if self.row { "row" } else { "column" };
            return Err(FfError::invalid(format!(
                "Cannot move {axis} {} because it changes a formula range.",
                self.at
            )));
        }
        if self.delete {
            if self.at < lo {
                return Ok(Some((lo - 1, hi - 1)));
            }
            if self.at > hi {
                return Ok(Some((lo, hi)));
            }
            if lo == hi {
                return Ok(None);
            }
            return Ok(Some((lo, hi - 1)));
        }
        let a = self.remap(lo)?.ok_or_else(unsupported)?;
        let b = self.remap(hi)?.ok_or_else(unsupported)?;
        Ok(Some((a, b)))
    }
    pub(crate) fn reverse_remap(self, view: usize) -> Option<usize> {
        if let Some(to) = self.to {
            Some(if view == to {
                self.at
            } else if self.at < to && view >= self.at && view < to {
                view + 1
            } else if to < self.at && view > to && view <= self.at {
                view - 1
            } else {
                view
            })
        } else if self.delete {
            Some(view + usize::from(view >= self.at))
        } else if view == self.at {
            None
        } else {
            Some(view - usize::from(view > self.at))
        }
    }
    /// Rebase only A1 tokens whose sheet is being edited. A quoted label
    /// that happens to look like a reference stays a literal.
    pub(crate) fn scoped(self, src: &str, target: &str, local: bool) -> Result<String> {
        if !without_errors(src).contains('!') {
            return if local { self.formula(src) } else { Ok(src.to_owned()) };
        }
        let re = tokens()?;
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
            if hit.as_str().ends_with('!') && goes_on(&src[hit.end()..]) {
                return Err(unsupported());
            }
            out.push_str(&fragment(&src[last..hit.start()])?);
            if let (Some(sheet), Some(area)) = (token.name("sheet"), token.name("area")) {
                if goes_on(&src[area.end()..]) {
                    return Err(unsupported());
                }
                let name = sheet.as_str().trim_matches('\'').replace("''", "'");
                if name.to_lowercase() == target.to_lowercase() {
                    let mapped = self.formula(area.as_str())?;
                    if mapped == "#REF!" {
                        out.push_str("#REF!");
                    } else {
                        out.push_str(&src[hit.start()..area.start()]);
                        out.push_str(&mapped);
                    }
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
    fn parse_cell(src: &str, start: usize) -> Option<(usize, bool, usize, bool, usize)> {
        let bytes = src.as_bytes();
        let mut i = start;
        let col_lock = bytes.get(i) == Some(&b'$');
        if col_lock {
            i += 1;
        }
        let col_start = i;
        while bytes.get(i).is_some_and(u8::is_ascii_alphabetic) {
            i += 1;
        }
        let row_lock = bytes.get(i) == Some(&b'$');
        if row_lock {
            i += 1;
        }
        let row_start = i;
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if col_start == row_start || row_start == i {
            return None;
        }
        if bytes
            .get(i)
            .is_some_and(|b| matches!(b, b'(' | b'.' | b'_') || b.is_ascii_alphabetic())
        {
            return None;
        }
        let (r, c) = crate::builtin::xlsx::cell_at(&src[start..i])?;
        Some((i, col_lock, c + 1, row_lock, r + 1))
    }
    fn format_cell(col_lock: bool, c: usize, row_lock: bool, r: usize) -> String {
        let mut s = String::new();
        if col_lock {
            s.push('$');
        }
        s.push_str(&column(c - 1));
        if row_lock {
            s.push('$');
        }
        s.push_str(&r.to_string());
        s
    }
    fn parse_row_ref(src: &str, start: usize) -> Option<(usize, bool, usize)> {
        let bytes = src.as_bytes();
        let mut i = start;
        let locked = bytes.get(i) == Some(&b'$');
        if locked {
            i += 1;
        }
        let num = i;
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == num || bytes.get(num) == Some(&b'0') {
            return None;
        }
        let row: usize = src[num..i].parse().ok()?;
        if row == 0 || row > 1_048_576 {
            return None;
        }
        Some((i, locked, row))
    }
    /// Two columns with a colon between them, and where they end.
    fn parse_columns(src: &str, start: usize) -> Option<(usize, Side, Side)> {
        let one = |start: usize| {
            let rest = &src[start..];
            let locked = rest.starts_with('$');
            let letters = &rest[usize::from(locked)..];
            let count = letters.bytes().take_while(u8::is_ascii_alphabetic).count();
            let at = crate::builtin::xlsx::cell_at(&format!("{}1", &letters[..count])).filter(|_| count > 0)?;
            Some((start + usize::from(locked) + count, (locked, at.1 + 1)))
        };
        let (middle, first) = one(start)?;
        if src.as_bytes().get(middle) != Some(&b':') {
            return None;
        }
        let (end, last) = one(middle + 1)?;
        let goes_on = |b: &u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'(' | b'$');
        (!src.as_bytes().get(end).is_some_and(goes_on)).then_some((end, first, last))
    }
    fn formula(self, src: &str) -> Result<String> {
        // What stands in a text is only words. Every second part between the quotes is one.
        if src
            .split('"')
            .step_by(2)
            .any(|t| without_errors(t).contains(['[', ']', '!', '\'']))
        {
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
            // A column of a table can have a name that looks like a cell.
            if c == b'[' && !quote {
                i = rename::bracket(bytes, i)?;
                continue;
            }
            if quote
                || !(c.is_ascii_alphabetic() || c == b'$' || (self.row && c.is_ascii_digit()))
                || (i > 0 && (bytes[i - 1].is_ascii_alphanumeric() || matches!(bytes[i - 1], b'.' | b'_')))
            {
                i += 1;
                continue;
            }
            let start = i;
            if self.row {
                if let Some((end1, rl1, r1)) = Self::parse_row_ref(src, start) {
                    if bytes.get(end1) == Some(&b':') {
                        if let Some((end2, rl2, r2)) = Self::parse_row_ref(src, end1 + 1) {
                            if bytes
                                .get(end2)
                                .is_none_or(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.')))
                            {
                                let (lo, hi) = (r1.min(r2), r1.max(r2));
                                let mapped = self.remap_range(lo, hi).map_err(|_| {
                                    FfError::invalid(format!(
                                        "Cannot move row {} because formula {src} uses a whole-row range.",
                                        self.at
                                    ))
                                })?;
                                let Some((nlo, nhi)) = mapped else {
                                    out.push_str(&src[last..start]);
                                    out.push_str("#REF!");
                                    last = end2;
                                    i = end2;
                                    continue;
                                };
                                let (nr1, nr2) = if r1 <= r2 { (nlo, nhi) } else { (nhi, nlo) };
                                if (nr1, nr2) != (r1, r2) {
                                    out.push_str(&src[last..start]);
                                    if rl1 {
                                        out.push('$');
                                    }
                                    out.push_str(&nr1.to_string());
                                    out.push(':');
                                    if rl2 {
                                        out.push('$');
                                    }
                                    out.push_str(&nr2.to_string());
                                    last = end2;
                                }
                                i = end2;
                                continue;
                            }
                        }
                    }
                }
            }
            let Some((end1, cl1, c1, rl1, r1)) = Self::parse_cell(src, start) else {
                // Whole columns, such as A:C. Rows leave them as they are.
                let Some((end, (lock1, c1), (lock2, c2))) = Self::parse_columns(src, start) else {
                    i += 1;
                    continue;
                };
                i = end;
                if self.row {
                    continue;
                }
                let mapped = self.remap_range(c1.min(c2), c1.max(c2)).map_err(|_| {
                    FfError::invalid(format!(
                        "Cannot move column {} because formula {src} uses a whole-column range.",
                        self.at
                    ))
                })?;
                out.push_str(&src[last..start]);
                last = end;
                match mapped {
                    None => out.push_str("#REF!"),
                    Some((lo, hi)) => {
                        let (n1, n2) = if c1 <= c2 { (lo, hi) } else { (hi, lo) };
                        let name = |lock: bool, c: usize| format!("{}{}", if lock { "$" } else { "" }, column(c - 1));
                        out.push_str(&format!("{}:{}", name(lock1, n1), name(lock2, n2)));
                    }
                }
                continue;
            };
            if bytes.get(end1) == Some(&b':') {
                if let Some((end2, cl2, c2, rl2, r2)) = Self::parse_cell(src, end1 + 1) {
                    let (lo, hi) = if self.row {
                        (r1.min(r2), r1.max(r2))
                    } else {
                        (c1.min(c2), c1.max(c2))
                    };
                    let mapped = self.remap_range(lo, hi).map_err(|_| {
                        let axis = if self.row { "row" } else { "column" };
                        FfError::invalid(format!(
                            "Cannot move {axis} {} because formula {src} references part of a range.",
                            self.at
                        ))
                    })?;
                    let Some((nlo, nhi)) = mapped else {
                        out.push_str(&src[last..start]);
                        out.push_str("#REF!");
                        last = end2;
                        i = end2;
                        continue;
                    };
                    let (nc1, nr1, nc2, nr2) = if self.row {
                        if r1 <= r2 {
                            (c1, nlo, c2, nhi)
                        } else {
                            (c1, nhi, c2, nlo)
                        }
                    } else if c1 <= c2 {
                        (nlo, r1, nhi, r2)
                    } else {
                        (nhi, r1, nlo, r2)
                    };
                    if (nc1, nr1, nc2, nr2) != (c1, r1, c2, r2) {
                        out.push_str(&src[last..start]);
                        out.push_str(&Self::format_cell(cl1, nc1, rl1, nr1));
                        out.push(':');
                        out.push_str(&Self::format_cell(cl2, nc2, rl2, nr2));
                        last = end2;
                    }
                    i = end2;
                    continue;
                } else if self.to.is_some() || self.delete {
                    let axis = if self.row { "row" } else { "column" };
                    return Err(FfError::invalid(format!(
                        "Cannot change {axis} {} because formula {src} uses a whole-row or whole-column range.",
                        self.at
                    )));
                }
            }
            let original = if self.row { r1 } else { c1 };
            let Some(shifted) = self.remap(original)? else {
                out.push_str(&src[last..start]);
                out.push_str("#REF!");
                last = end1;
                i = end1;
                continue;
            };
            if shifted != original {
                out.push_str(&src[last..start]);
                out.push_str(&Self::format_cell(
                    cl1,
                    if self.row { c1 } else { shifted },
                    rl1,
                    if self.row { shifted } else { r1 },
                ));
                last = end1;
            }
            i = end1;
        }
        if quote {
            return Err(unsupported());
        }
        out.push_str(&src[last..]);
        Ok(out)
    }
}

/// A formula as it reads some rows and columns further on. What is fixed with $ stays. With `round`
/// it goes on at the start after the end of the sheet, as in Excel.
pub(super) fn along(src: &str, rows: isize, columns: isize, round: bool) -> Result<String> {
    let next = |locked: bool, n: usize, by: isize, most: usize| {
        let next = if locked { n as isize } else { n as isize + by };
        let last = most as isize;
        if !(1..=most).contains(&n) || !round && !(1..=last).contains(&next) {
            return Err(large());
        }
        Ok(((next - 1).rem_euclid(last) + 1) as usize)
    };
    let bytes = src.as_bytes();
    let (mut out, mut last, mut i) = (String::new(), 0, 0);
    // Inside a text, the name of a sheet or the brackets of a table nothing is a cell.
    let (mut quote, mut depth) = (None, 0usize);
    while i < bytes.len() {
        let c = bytes[i];
        if quote.is_some() || matches!(c, b'"' | b'\'') {
            quote = match quote {
                None => Some(c),
                Some(q) if q == c => None,
                open => open,
            };
            i += 1;
            continue;
        }
        match c {
            b'[' => depth += 1,
            b']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        let goes_on = i > 0 && (bytes[i - 1].is_ascii_alphanumeric() || matches!(bytes[i - 1], b'.' | b'_'));
        if depth > 0 || goes_on || !(c.is_ascii_alphanumeric() || c == b'$') {
            i += 1;
            continue;
        }
        let row = |start| Change::parse_row_ref(src, start);
        let (end, text) = if let Some((end, cl, c, rl, r)) = Change::parse_cell(src, i) {
            let (r, c) = (next(rl, r, rows, 1_048_576)?, next(cl, c, columns, 16_384)?);
            // A sheet can have a name such as Q1.
            if bytes.get(end) == Some(&b'!') {
                i = end;
                continue;
            }
            (end, Change::format_cell(cl, c, rl, r))
        } else if let Some((end, (l1, c1), (l2, c2))) = Change::parse_columns(src, i) {
            let name = |locked: bool, c: usize| -> Result<String> {
                let c = next(locked, c, columns, 16_384)?;
                Ok(format!("{}{}", if locked { "$" } else { "" }, column(c - 1)))
            };
            (end, format!("{}:{}", name(l1, c1)?, name(l2, c2)?))
        } else if let Some(((_, l1, r1), (end, l2, r2))) = row(i)
            .filter(|one| bytes.get(one.0) == Some(&b':'))
            .and_then(|one| Some((one, row(one.0 + 1)?)))
        {
            let name = |locked: bool, r: usize| -> Result<String> {
                Ok(format!(
                    "{}{}",
                    if locked { "$" } else { "" },
                    next(locked, r, rows, 1_048_576)?
                ))
            };
            (end, format!("{}:{}", name(l1, r1)?, name(l2, r2)?))
        } else {
            i += 1;
            continue;
        };
        out.push_str(&src[last..i]);
        out.push_str(&text);
        (last, i) = (end, end);
    }
    out.push_str(&src[last..]);
    Ok(out)
}
fn rects(sqref: &str) -> Vec<[usize; 4]> {
    let list = sqref.split_ascii_whitespace().filter_map(crate::builtin::xlsx::area);
    list.map(|a| a.map(|n| n + 1)).collect()
}
/// Texts, errors and references with the name of a sheet.
fn tokens() -> Result<&'static regex::Regex> {
    use std::sync::OnceLock;
    static TOKENS: OnceLock<std::result::Result<regex::Regex, regex::Error>> = OnceLock::new();
    let made = TOKENS.get_or_init(|| {
        regex::Regex::new(
            r#""(?:""|[^"])*"|#(?:REF|DIV/0|VALUE|NUM|NULL)!|(?:'(?:''|[^'])+'|[\w.]+)!(?:\$?[A-Za-z]{1,3}\$?[1-9][0-9]*:)?#REF!(?::\$?[A-Za-z]{1,3}\$?[1-9][0-9]*)?|(?P<sheet>'(?:''|[^'])+'|[\w.]+)!(?P<area>\$?[A-Za-z]{1,3}\$?[1-9][0-9]*(?::\$?[A-Za-z]{1,3}\$?[1-9][0-9]*)?|\$?[A-Za-z]{1,3}:\$?[A-Za-z]{1,3}|\$?[1-9][0-9]*:\$?[1-9][0-9]*)"#,
        )
    });
    made.as_ref().map_err(|_| unsupported())
}
/// The references of a formula that name a sheet, and what stands between them.
pub(crate) fn references(src: &str) -> Result<Vec<String>> {
    let (mut out, mut last) = (vec![], 0);
    for token in tokens()?.captures_iter(src) {
        if let (Some(hit), Some(_)) = (token.get(0), token.name("sheet")) {
            out.extend([src[last..hit.start()].to_owned(), hit.as_str().to_owned()]);
            last = hit.end();
        }
    }
    out.push(src[last..].to_owned());
    out.retain(|t| !t.is_empty());
    Ok(out)
}
/// Errors such as #REF! stand for themselves in a formula. Their sign does not end the name of a sheet.
const ERRORS: [&str; 5] = ["#REF!", "#DIV/0!", "#VALUE!", "#NUM!", "#NULL!"];
/// The words of a formula without its errors. One that leads to a cell, such as #REF!A1, stays.
fn without_errors(src: &str) -> std::borrow::Cow<'_, str> {
    let mut out = std::borrow::Cow::Borrowed(src);
    for error in ERRORS {
        if out.contains(error) {
            let parts: Vec<&str> = out.split(error).collect();
            if !parts.iter().skip(1).any(|t| goes_on(t)) {
                out = std::borrow::Cow::Owned(parts.join(" "));
            }
        }
    }
    out
}
fn goes_on(rest: &str) -> bool {
    rest.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '$' | '.'))
}
/// The formula of a rule or a check, which counts from the first of its cells. When that cell is deleted, the
/// formula is told for the next one that stays. The same when only the first cells look at the one that is deleted,
/// as in a comparison with the row above.
pub(crate) fn shift_condition(formula: &str, areas: &[[usize; 4]], change: Change, sheet: &str) -> Result<String> {
    let old = areas.first().map_or((1, 1), |a| (a[0], a[1]));
    let stays = |&[a, b, c, d]: &[usize; 4]| {
        let gone = change.at;
        match (change.delete, change.row) {
            (true, true) if a == gone => (a < c).then_some([a + 1, b, c, d]),
            (true, false) if b == gone => (b < d).then_some([a, b + 1, c, d]),
            _ => Some([a, b, c, d]),
        }
    };
    let [row, column, last_row, last_column] = areas.iter().find_map(stays).unwrap_or([old.0, old.1, old.0, old.1]);
    let broken = |f: &str| f.matches("#REF!").count();
    let by = |new: usize, old: usize| new as isize - old as isize;
    let there = |further: usize| match change.row {
        true => (row + further, column),
        false => (row, column + further),
    };
    let read = |(r, c)| along(formula, by(r, old.0), by(c, old.1), true);
    let told = |further: usize| -> Result<String> {
        let (r, c) = there(further);
        let moved = change.scoped(&read((r, c))?, sheet, true)?;
        let place = |n: usize| Ok::<_, FfError>(change.remap(n)?.unwrap_or(n) as isize);
        let back = if change.row {
            (place(row)? - place(r)?, 0)
        } else {
            (0, place(column)? - place(c)?)
        };
        along(&moved, back.0, back.1, true)
    };
    let room = if change.row {
        last_row - row
    } else {
        last_column - column
    };
    // The first cells can look past the edge, which is the far end of the sheet. A cell that looks at its own
    // neighbours says better how the others go on.
    let half = if change.row { (524_288, 0) } else { (0, 8_192) };
    let near = |n: &usize| read(there(*n)).is_ok_and(|f| along(&f, half.0, half.1, false).is_ok());
    let (mut order, far): (Vec<_>, Vec<_>) = (0..=room.min(5)).partition(near);
    order.extend(far);
    let whole = |f: &String| broken(f) <= broken(formula);
    let mut some = order.into_iter().filter_map(|n| told(n).ok());
    let Some(first) = some.next() else {
        return told(0);
    };
    if !change.delete || whole(&first) {
        return Ok(first);
    }
    Ok(some.find(whole).unwrap_or(first))
}
/// Where a page ends after rows or columns moved.
pub(crate) fn shift_break(at: usize, change: Change) -> Result<usize> {
    Ok(change.remap(at)?.unwrap_or(at.saturating_sub(1)).max(1))
}

pub(crate) fn shift_formula_changes(src: &str, changes: &[Change], sheet: &str) -> Result<String> {
    let mut out = src.to_owned();
    for &ch in changes {
        out = ch.scoped(&out, sheet, true)?;
    }
    Ok(out)
}

/// Whether a formula of a sheet can follow when one of its rows moves.
pub(crate) fn shifts(src: &str) -> bool {
    let change = Change {
        row: true,
        at: 1_048_576,
        to: None,
        delete: true,
    };
    !src.contains(['!', '[', '\'']) || change.scoped(src, "\u{1}", true).is_ok()
}

pub(crate) fn shift_area(area_ref: &str, change: Change) -> Result<Option<String>> {
    let Some([r0, c0, r1, c1]) = crate::builtin::xlsx::area(area_ref) else {
        return Err(unsupported());
    };
    let (a, b, c, d) = (r0 + 1, c0 + 1, r1 + 1, c1 + 1);
    let Some([na, nb, nc, nd]) = shift_rect([a, b, c, d], change)? else {
        return Ok(None);
    };
    if na == nc && nb == nd && !area_ref.contains(':') {
        Ok(Some(address((na, nb))))
    } else {
        Ok(Some(format!("{}:{}", address((na, nb)), address((nc, nd)))))
    }
}

pub(crate) fn shift_rect([a, b, c, d]: [usize; 4], change: Change) -> Result<Option<[usize; 4]>> {
    if change.row {
        Ok(change.remap_range(a, c)?.map(|(na, nc)| [na, b, nc, d]))
    } else {
        Ok(change.remap_range(b, d)?.map(|(nb, nd)| [a, nb, c, nd]))
    }
}

pub(crate) fn shift_sqref(sqref: &str, change: Change) -> Result<Option<String>> {
    let mut parts = Vec::new();
    for part in sqref.split_ascii_whitespace() {
        if let Some(next) = shift_area(part, change)? {
            parts.push(next);
        }
    }
    if parts.is_empty() {
        Ok(None)
    } else {
        Ok(Some(parts.join(" ")))
    }
}

fn shift_cols(src: &str, cols: El, change: Change) -> Result<String> {
    if change.row {
        return Ok(src[cols.range()].to_owned());
    }
    let mut out = opening(src, cols, &[])?;
    let mut items = vec![];
    let mut list = vec![];
    let mut previous = 0;
    for col in cols.kids("col") {
        let min = col
            .at("min")
            .and_then(|s| s.parse::<usize>().ok())
            .ok_or_else(unsupported)?;
        let max = col
            .at("max")
            .and_then(|s| s.parse::<usize>().ok())
            .ok_or_else(unsupported)?;
        if min <= previous || max < min || max > 16_384 {
            return Err(unsupported());
        }
        previous = max;
        list.push((min, max, col));
        let ends = |a: usize, b: usize| {
            let ends = [("min", Some(a.to_string())), ("max", Some(b.to_string()))];
            append_to(src, col, "", &ends)
        };
        if change.to.is_none() {
            if let Some((a, b)) = change.remap_range(min, max)? {
                items.push((a, ends(a, b)?));
            }
            continue;
        }
        // The columns of one item can go to different places.
        let mut now = vec![];
        for n in min..=max {
            now.extend(change.remap(n)?);
        }
        now.sort_unstable();
        for part in now.chunk_by(|a, b| a + 1 == *b) {
            if let [a, ..] = part {
                items.push((*a, ends(*a, a + part.len() - 1)?));
            }
        }
    }
    if !change.delete && change.to.is_none() && change.at > 1 {
        // Inside of one item it was made longer. Between two of a group the new column belongs to it too.
        let at = |n: usize| list.iter().find(|(a, b, _)| (*a..=*b).contains(&n));
        if let (Some(left), Some(right)) = (at(change.at - 1), at(change.at)) {
            let level = levels::between(Some(left.2), Some(right.2));
            if left.0 != right.0 && level > 0 {
                let ends = |c: El| {
                    let n = Some(change.at.to_string());
                    append_to(
                        src,
                        c,
                        "",
                        &[
                            ("min", n.clone()),
                            ("max", n),
                            ("collapsed", None),
                            ("hidden", None),
                            ("outlineLevel", Some(level.to_string())),
                        ],
                    )
                };
                items.push((change.at, ends(left.2)?));
            }
        }
    }
    items.sort_by_key(|i| i.0);
    out.extend(items.into_iter().map(|i| i.1));
    out.push_str("</cols>");
    Ok(out)
}

fn shift_sheet_views(src: &str, views: El, change: Change) -> Result<String> {
    let mut changes = Vec::new();
    for pane in views.descendants().filter(|n| n.is("pane")) {
        let x_split = pane.at("xSplit").and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);
        let y_split = pane.at("ySplit").and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);
        let (mut nx, mut ny) = (x_split, y_split);
        if change.row && ny > 0 {
            if change.to.is_some() {
                continue;
            } else if change.delete && change.at <= ny {
                ny -= 1;
            } else if !change.delete && change.at <= ny {
                ny = ny.checked_add(1).filter(|&v| v < 1_048_576).ok_or_else(large)?;
            }
        } else if !change.row && nx > 0 {
            if change.to.is_some() {
                continue;
            } else if change.delete && change.at <= nx {
                nx -= 1;
            } else if !change.delete && change.at <= nx {
                nx = nx.checked_add(1).filter(|&v| v < 16_384).ok_or_else(large)?;
            }
        }
        if (nx, ny) != (x_split, y_split) {
            if nx == 0 && ny == 0 {
                changes.push((pane.range(), String::new()));
            } else {
                let first = address((ny + 1, nx + 1));
                let active = if ny == 0 {
                    "topRight"
                } else if nx == 0 {
                    "bottomLeft"
                } else {
                    "bottomRight"
                };
                changes.push((
                    pane.range(),
                    append_to(
                        src,
                        pane,
                        "",
                        &[
                            ("xSplit", Some(nx.to_string())),
                            ("ySplit", Some(ny.to_string())),
                            ("topLeftCell", Some(first)),
                            ("activePane", Some(active.into())),
                        ],
                    )?,
                ));
            }
        }
    }
    if changes.is_empty() {
        return Ok(src[views.range()].to_owned());
    }
    let start = views.range().start;
    let rel: Vec<_> = changes
        .into_iter()
        .map(|(r, v)| (r.start - start..r.end - start, v))
        .collect();
    patch(&src[views.range()], rel)
}

fn shift_merges(_src: &str, merges: El, change: Change) -> Result<String> {
    let mut items = Vec::new();
    for m in merges.kids("mergeCell") {
        let r = m.at("ref").ok_or_else(unsupported)?;
        let Some([a, b, c, d]) = crate::builtin::xlsx::area(r).map(|v| v.map(|n| n + 1)) else {
            return Err(unsupported());
        };
        let Some([na, nb, nc, nd]) = shift_rect([a, b, c, d], change)? else {
            continue;
        };
        if na == nc && nb == nd {
            continue;
        }
        items.push(format!(
            r#"<mergeCell ref="{}:{}"/>"#,
            address((na, nb)),
            address((nc, nd))
        ));
    }
    if items.is_empty() {
        Ok(String::new())
    } else {
        Ok(format!(
            r#"<mergeCells count="{}">{}</mergeCells>"#,
            items.len(),
            items.concat()
        ))
    }
}

pub(crate) fn shift_validations(src: &str, list: El, change: Change, sheet: &str) -> Result<String> {
    let mut items = Vec::new();
    for rule in list.kids("dataValidation") {
        let sqref = rule.at("sqref").ok_or_else(unsupported)?;
        let Some(next) = shift_sqref(sqref, change)? else {
            continue;
        };
        let mut inner = inside(src, rule)?.to_owned();
        for f in rule.children().filter(|n| n.is("formula1") || n.is("formula2")) {
            let bound = f.words();
            // The words of a list say no cells, whatever they look like.
            if bound.starts_with('"') && bound.ends_with('"') && bound.matches('"').count() == 2 {
                continue;
            }
            let moved = shift_condition(&bound, &rects(sqref), change, sheet)?;
            if moved.contains("#REF!") && !bound.contains("#REF!") {
                return Err(FfError::invalid(
                    "A check for typed values uses these cells. Change or remove that check first.",
                ));
            }
            if moved != bound {
                let name = f.tag_name().name();
                inner = inner.replacen(&src[f.range()], &format!("<{name}>{}</{name}>", x(&moved)), 1);
            }
        }
        items.push(format!(
            "{}{inner}</dataValidation>",
            opening(src, rule, &[("sqref", Some(next))])?
        ));
    }
    if items.is_empty() {
        Ok(String::new())
    } else {
        Ok(format!(
            r#"<dataValidations count="{}">{}</dataValidations>"#,
            items.len(),
            items.concat()
        ))
    }
}

fn shift_links(src: &str, list: El, change: Change, sheet: &str) -> Result<String> {
    let mut items = String::new();
    for link in list.kids("hyperlink") {
        let Some(next) = shift_area(link.at("ref").ok_or_else(unsupported)?, change)? else {
            continue;
        };
        let mut attrs = vec![("ref", Some(next))];
        if let Some(place) = link.at("location").filter(|_| link.rel("id").is_none()) {
            attrs.push(("location", Some(change.scoped(place, sheet, false)?)));
        }
        items.push_str(&append_to(src, link, "", &attrs)?);
    }
    if items.is_empty() {
        return Ok(items);
    }
    Ok(format!("{}{items}</hyperlinks>", opening(src, list, &[])?))
}

pub(crate) fn shift_cf(src: &str, cf: El, change: Change, sheet: &str) -> Result<String> {
    let sqref = cf.at("sqref").ok_or_else(unsupported)?;
    let Some(next) = shift_sqref(sqref, change)? else {
        return Ok(String::new());
    };
    let mut inner_changes = Vec::new();
    let inner_start = cf.range().start;
    for f in cf.descendants().filter(|n| n.is("formula")) {
        let expr = f.words();
        if !expr.is_empty() {
            let shifted = shift_condition(&expr, &rects(sqref), change, sheet)?;
            if shifted != expr {
                inner_changes.push((
                    f.range().start - inner_start..f.range().end - inner_start,
                    format!("<formula>{}</formula>", x(&shifted)),
                ));
            }
        }
    }
    let updated = if inner_changes.is_empty() {
        src[cf.range()].to_owned()
    } else {
        patch(&src[cf.range()], inner_changes)?
    };
    let d = tree(&updated)?;
    let node = d.root_element();
    Ok(format!(
        "{}{}</conditionalFormatting>",
        opening(&updated, node, &[("sqref", Some(next))])?,
        inside(&updated, node)?
    ))
}

pub(super) fn shift(src: &str, change: Change, sheet: &str) -> Result<(String, HashSet<Coord>)> {
    let d = tree(src)?;
    let root = d.root_element();
    let mut changes = Vec::new();
    let mut rewritten = HashSet::new();
    for child in root.children().filter(|n| n.is_element()) {
        match child.tag_name().name() {
            "sheetData" | "sheetPr" | "sheetFormatPr" | "dimension" | "pageMargins" | "printOptions" | "pageSetup" => {}
            "cols" => {
                if !change.row {
                    changes.push((child.range(), shift_cols(src, child, change)?));
                }
            }
            "sheetViews" => {
                let updated = shift_sheet_views(src, child, change)?;
                if updated != src[child.range()] {
                    changes.push((child.range(), updated));
                }
            }
            "mergeCells" => {
                changes.push((child.range(), shift_merges(src, child, change)?));
            }
            "dataValidations" => {
                changes.push((child.range(), shift_validations(src, child, change, sheet)?));
            }
            "conditionalFormatting" => {
                changes.push((child.range(), shift_cf(src, child, change, sheet)?));
            }
            "hyperlinks" => changes.push((child.range(), shift_links(src, child, change, sheet)?)),
            // Comments, pictures, charts and tables move in their own parts.
            "legacyDrawing" | "drawing" | "headerFooter" | "tableParts" => {}
            // It is off here and only says what it allows when it is on.
            "sheetProtection" => {}
            // A page ends after the same row or column as before.
            "rowBreaks" | "colBreaks" => {
                if child.is("rowBreaks") == change.row {
                    for item in child.kids("brk") {
                        let at = item.at("id").and_then(|v| v.parse::<usize>().ok()).filter(|n| *n > 0);
                        let at = at.ok_or_else(unsupported)?;
                        let next = shift_break(at, change)?;
                        if next != at {
                            let text = append_to(src, item, "", &[("id", Some(next.to_string()))])?;
                            changes.push((item.range(), text));
                        }
                    }
                }
            }
            "autoFilter" => {
                if child.at("ref").is_some() {
                    changes.push((child.range(), views::moved_filter(src, child, change)?));
                }
            }
            _ => return Err(unsupported()),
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
                if let Some(func) = [
                    "INDIRECT(",
                    "OFFSET(",
                    "ROW(",
                    "COLUMN(",
                    "ROWS(",
                    "COLUMNS(",
                    "COUNTBLANK(",
                ]
                .iter()
                .find(|s| upper.contains(*s))
                {
                    return Err(FfError::invalid(format!(
                        "Cannot shift formula in {} because it uses {func}...).",
                        address((r, c))
                    )));
                }
                let new = change.scoped(&formula, sheet, true)?;
                if new != formula {
                    inside = inside.replacen(&src[f.range()], &format!("<f>{}</f>", x(&new)), 1);
                    rewritten.insert((n, m));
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
    if change.row && !change.delete && change.to.is_none() && change.at > 1 {
        // A new row between two of a group belongs to it too.
        let (mut above, mut below, mut n) = (None, None, 0);
        for row in data.kids("row") {
            n = row_number(row, n)?;
            if n + 1 == change.at {
                above = Some(row);
            } else if n == change.at {
                below = Some(row);
            }
        }
        let level = levels::between(above, below);
        if level > 0 {
            let row = format!(r#"<row r="{}" outlineLevel="{level}"/>"#, change.at);
            rows.entry(change.at).or_insert(row);
        }
    }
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
    Ok((patch(src, changes)?, rewritten))
}

/// Formula-only changes to another sheet retain its formatting and every
/// byte outside the formula element. Unsupported indirect links stop the save.
pub(super) fn linked(
    src: &str,
    change: Change,
    target: &str,
    hidden: bool,
) -> Result<Option<(String, HashSet<Coord>)>> {
    if !src.contains('!') && !src.to_ascii_uppercase().contains("INDIRECT(") {
        return Ok(None);
    }
    let d = tree(src)?;
    let root = d.root_element();
    let mut changes = Vec::new();
    let mut rewritten = HashSet::new();
    for n in root.descendants().filter(|n| n.is_element()) {
        if let Some(place) = n.at("location").filter(|s| s.contains('!')) {
            if !n.is("hyperlink") || n.rel("id").is_some() {
                return Err(unsupported());
            }
            let next = change.scoped(place, target, false)?;
            if next != place {
                changes.push((n.range(), append_to(src, n, "", &[("location", Some(next))])?));
            }
            continue;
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
                || closed(root)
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
            if n.is("f") {
                if let Some(addr) = n.parent().filter(|p| p.is("c")).and_then(|p| p.at("r")) {
                    if let Some((r, c)) = crate::builtin::xlsx::cell_at(addr) {
                        rewritten.insert((r + 1, c + 1));
                    }
                }
            }
            changes.push((n.range(), new));
        }
    }
    if changes.is_empty() {
        Ok(None)
    } else {
        Ok(Some((patch(src, changes)?, rewritten)))
    }
}
