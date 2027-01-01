//! Range, conditional, lookup, and array-math functions over bounded grids.
use super::*;
use std::cmp::Ordering;

struct Rect {
    start: Coord,
    height: usize,
    width: usize,
}
impl Rect {
    fn len(&self) -> usize {
        self.height * self.width
    }
}
fn compare(left: f64, op: &str, right: f64) -> Result<bool> {
    if data::near(left, right) {
        return Err(unsure());
    }
    Ok(match op {
        "<=" => left <= right,
        ">=" => left >= right,
        "<>" => left != right,
        ">" => left > right,
        "<" => left < right,
        _ => left == right,
    })
}
/// Excel compares some numbers by all their digits and others by 15 of them.
pub(super) fn unsure() -> FfError {
    FfError::invalid("It looks for a number that differs only after its 15th digit.")
}
fn vague() -> FfError {
    FfError::invalid("It looks for a text that can also stand for a value.")
}
fn operator(s: &str) -> &'static str {
    ["<=", ">=", "<>", "<", ">", "="]
        .into_iter()
        .find(|p| s.starts_with(p))
        .unwrap_or("")
}

#[derive(Clone, Copy)]
enum Tok {
    Star,
    Any,
    Lit(char),
}

fn unescape_wildcard(pattern: &str) -> String {
    let mut out = String::with_capacity(pattern.len());
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        if c == '~' {
            match chars.next() {
                Some(n @ ('*' | '?' | '~')) => out.push(n),
                Some(n) => {
                    out.push('~');
                    out.push(n);
                }
                None => out.push('~'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Case-insensitive Excel wildcard match (`*` = 0+ chars, `?` = 1 char, `~` escapes).
/// Uses iterative backtracking with no regex compilation and no stack recursion.
pub(super) fn wildcard_match(pattern: &str, text: &str) -> bool {
    if pattern.len() > 2048 || text.len() > 131_068 {
        return false;
    }
    let mut toks = Vec::with_capacity(pattern.len());
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        match c {
            '*' => {
                if !matches!(toks.last(), Some(Tok::Star)) {
                    toks.push(Tok::Star);
                }
            }
            '?' => toks.push(Tok::Any),
            '~' => {
                let next = chars.next().unwrap_or('~');
                for lc in next.to_lowercase() {
                    toks.push(Tok::Lit(lc));
                }
            }
            _ => {
                for lc in c.to_lowercase() {
                    toks.push(Tok::Lit(lc));
                }
            }
        }
    }
    let hay: Vec<char> = text.chars().flat_map(char::to_lowercase).collect();
    let (mut pi, mut hi) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_hi = 0usize;
    while hi < hay.len() {
        if pi < toks.len() {
            match toks[pi] {
                Tok::Star => {
                    star_pi = Some(pi);
                    star_hi = hi;
                    pi += 1;
                    continue;
                }
                Tok::Any => {
                    pi += 1;
                    hi += 1;
                    continue;
                }
                Tok::Lit(c) if c == hay[hi] => {
                    pi += 1;
                    hi += 1;
                    continue;
                }
                _ => {}
            }
        }
        if let Some(sp) = star_pi {
            star_hi += 1;
            hi = star_hi;
            pi = sp + 1;
        } else {
            return false;
        }
    }
    while pi < toks.len() && matches!(toks[pi], Tok::Star) {
        pi += 1;
    }
    pi == toks.len()
}

enum Crit {
    Blank,
    /// Only a cell without anything, also without an empty text.
    Nothing,
    NotBlank,
    /// The last part says whether the number was written as a date.
    Num(&'static str, f64, bool),
    Text(&'static str, String),
    Bool(&'static str, bool),
    Fault(&'static str, &'static str),
}

/// The number behind a text, and whether it is written as a date. The words of a criterion and those of the cells are read
/// in the same way.
fn reading(text: &str, late: bool) -> Result<Option<(f64, bool)>> {
    if let Some(n) = data::parse_number(text) {
        return Ok(Some((n, false)));
    }
    if let Ok(day) = dates::parse_date_text(text, late) {
        return Ok(Some((day as f64, true)));
    }
    if data::perhaps(text) {
        return Err(unclear());
    }
    Ok(None)
}
/// Whether a text such as `10-2` has nothing but a day and a month, or a day of a year in two digits.
fn short_day(text: &str) -> bool {
    let parts: Vec<_> = text.trim().split(['-', '/']).collect();
    let digits = |p: &&str| (1..=2).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit());
    (2..=3).contains(&parts.len()) && parts.iter().all(digits)
}
/// The numbers of the days that such a text can stand for, from 1930 to 2099.
const SHORT_DAYS: std::ops::RangeInclusive<f64> = 9_000. ..=75_000.;
fn parse_crit(d: &Data, late: bool) -> Result<Crit> {
    Ok(match d {
        Data::Num(n) | Data::Date(n) => Crit::Num("=", *n, false),
        Data::Bool(b) => Crit::Bool("=", *b),
        // An empty cell asks for zeros.
        Data::Empty => Crit::Num("=", 0., false),
        Data::Fault(c) => Crit::Fault("=", c),
        Data::Text(s) => {
            if s.is_empty() {
                return Ok(Crit::Blank);
            }
            if s == "=" {
                return Ok(Crit::Nothing);
            }
            if s == "<>" {
                return Ok(Crit::NotBlank);
            }
            let op = operator(s);
            let rest = &s[op.len()..];
            let eff_op = if op.is_empty() { "=" } else { op };
            if rest.is_empty() {
                return Ok(Crit::Text(eff_op, String::new()));
            }
            if let Some((n, dated)) = reading(rest, late)? {
                return Ok(Crit::Num(eff_op, n, dated));
            }
            if matches!(eff_op, "=" | "<>") && rest.eq_ignore_ascii_case("TRUE") {
                return Ok(Crit::Bool(eff_op, true));
            }
            if matches!(eff_op, "=" | "<>") && rest.eq_ignore_ascii_case("FALSE") {
                return Ok(Crit::Bool(eff_op, false));
            }
            if matches!(eff_op, "=" | "<>") {
                for code in [
                    "#N/A", "#VALUE!", "#REF!", "#NUM!", "#DIV/0!", "#NULL!", "#NAME?", "#CALC!",
                ] {
                    if rest.eq_ignore_ascii_case(code) {
                        return Ok(Crit::Fault(eff_op, code));
                    }
                }
            }
            Crit::Text(eff_op, rest.to_owned())
        }
    })
}

fn matches_crit(cell: &Data, crit: &Crit, late: bool) -> Result<bool> {
    Ok(match crit {
        Crit::Nothing => matches!(cell, Data::Empty),
        Crit::Blank => matches!(cell, Data::Empty) || matches!(cell, Data::Text(t) if t.is_empty()),
        Crit::NotBlank => !matches!(cell, Data::Empty),
        Crit::Num(op, target, dated) => match cell {
            Data::Num(n) | Data::Date(n) => compare(*n, op, *target)?,
            // A code such as `10-2` is a day at most, so it's never a small number.
            Data::Text(t) if !dated && short_day(t) && !SHORT_DAYS.contains(target) => *op == "<>",
            Data::Text(t) if matches!(*op, "=" | "<>") => {
                let read = reading(t, late)?.filter(|(n, _)| n == target);
                // Whether a text with a date is the number of that day too isn't the same in every program.
                if read.is_some_and(|(_, day)| day != *dated) {
                    return Err(unclear());
                }
                let eq = read.is_some();
                if *op == "=" {
                    eq
                } else {
                    !eq
                }
            }
            _ => *op == "<>",
        },
        Crit::Text(op, pat) => match *op {
            "=" => matches!(cell, Data::Text(t) if wildcard_match(pat, t)),
            "<>" => !matches!(cell, Data::Text(t) if wildcard_match(pat, t)),
            _ => match cell {
                Data::Text(_) => {
                    let cmp = cell.sorted(&Data::Text(unescape_wildcard(pat)))?;
                    match *op {
                        "<" => cmp.is_lt(),
                        "<=" => cmp.is_le(),
                        ">" => cmp.is_gt(),
                        ">=" => cmp.is_ge(),
                        _ => cmp.is_eq(),
                    }
                }
                _ => false,
            },
        },
        // Words that look like TRUE or an error stand for either, by the program.
        Crit::Bool(..) if matches!(cell, Data::Text(t) if ["TRUE", "FALSE"].iter().any(|w| t.eq_ignore_ascii_case(w))) =>
        {
            return Err(vague());
        }
        Crit::Fault(_, code) if matches!(cell, Data::Text(t) if t.eq_ignore_ascii_case(code)) => return Err(vague()),
        Crit::Bool(op, target) => match cell {
            Data::Bool(b) => match *op {
                "=" => b == target,
                "<>" => b != target,
                "<" => b < target,
                "<=" => b <= target,
                ">" => b > target,
                _ => b >= target,
            },
            _ => *op == "<>",
        },
        Crit::Fault(op, code) => match cell {
            Data::Fault(c) => {
                if *op == "=" {
                    c == code
                } else {
                    c != code
                }
            }
            _ => *op == "<>",
        },
    })
}

fn same_type_cmp(a: &Data, b: &Data) -> Result<Option<Ordering>> {
    Ok(match (a, b) {
        (Data::Num(x) | Data::Date(x), Data::Num(y) | Data::Date(y)) => x.partial_cmp(y),
        (Data::Text(_), Data::Text(_)) => Some(a.sorted(b)?),
        (Data::Bool(x), Data::Bool(y)) => Some(x.cmp(y)),
        _ => None,
    })
}

/// Shared lookup matcher for `MATCH`, `VLOOKUP`, `HLOOKUP`, and `LOOKUP`.
/// `mode == 0`: exact match (with Excel wildcards for text).
/// `mode > 0`: largest/last matching-type value `<= target` (ascending).
/// `mode < 0`: smallest/last matching-type value `>= target` (descending).
fn lookup_index<'a>(target: &Data, items: impl Iterator<Item = &'a Data>, mode: i64) -> Result<Option<usize>> {
    let mut best = None;
    for (i, item) in items.enumerate() {
        if let (Some(x), Some(y)) = (target.numeric(), item.numeric()) {
            if data::near(x, y) {
                return Err(unsure());
            }
        }
        if mode == 0 {
            let hit = match (target, item) {
                (Data::Text(pat), Data::Text(t)) => wildcard_match(pat, t),
                (Data::Num(x) | Data::Date(x), Data::Num(y) | Data::Date(y)) => x == y,
                (Data::Bool(x), Data::Bool(y)) => x == y,
                _ => false,
            };
            if hit {
                return Ok(Some(i));
            }
        } else if mode > 0 {
            match same_type_cmp(item, target)? {
                Some(Ordering::Less | Ordering::Equal) => best = Some(i),
                Some(Ordering::Greater) => break,
                None => {}
            }
        } else {
            match same_type_cmp(item, target)? {
                Some(Ordering::Greater | Ordering::Equal) => best = Some(i),
                Some(Ordering::Less) => break,
                None => {}
            }
        }
    }
    Ok(best)
}

fn same_shape(name: &str, a: &Input, b: &Input) -> Result<()> {
    if (a.height(), a.width) != (b.height(), b.width) {
        return Err(FfError::invalid(format!(
            "{name}: the ranges must have the same number of rows and columns."
        )));
    }
    Ok(())
}

impl<'s> Parser<'s, '_, '_> {
    fn require(&mut self, c: char) -> Result<()> {
        if self.accept(c) {
            Ok(())
        } else {
            Err(bad())
        }
    }
    /// An argument that these functions look into. A text that is not understood makes the whole formula uncertain.
    fn known(&mut self, depth: usize) -> Result<Input> {
        let input = self.typed(0, depth)?;
        if input.unclear() {
            return Err(unclear());
        }
        Ok(input)
    }
    fn rectangle(&mut self) -> Result<Rect> {
        let (sheet, start) = self.reference()?;
        let (mut width, mut height) = (1, 1);
        if self.accept(':') {
            let (last, (r, c)) = self.reference()?;
            if !last.is_empty() || r < start.0 || c < start.1 {
                return Err(bad());
            }
            width = c - start.1 + 1;
            height = r - start.0 + 1;
        }
        if height.saturating_mul(width) > 100000
            || (!sheet.is_empty()
                && !sheet.eq_ignore_ascii_case(self.page.name)
                && !self.page.other.contains_key(&sheet.to_ascii_lowercase()))
        {
            return Err(bad());
        }
        Ok(Rect { start, height, width })
    }
    /// The cells that are added up. Only their first cell counts, and they go as far as those with the criterion.
    fn beside(&mut self, name: &str, base: &Input, cells: Input) -> Result<Input> {
        let same = same_shape(name, base, &cells);
        let Some((sheet, at)) = cells.reference.as_ref().filter(|_| same.is_err()) else {
            return same.map(|()| cells);
        };
        if base.blanks > 0 || cells.blanks > 0 {
            return same.map(|()| cells);
        }
        let cells = self.page.region(sheet, *at, base.height(), base.width, false)?;
        if cells.unclear() {
            return Err(unclear());
        }
        Ok(cells)
    }
    fn conditional(&mut self, name: &str, depth: usize) -> Result<Input> {
        let many = name.ends_with("IFS");
        let count = name.starts_with("COUNT");
        let first_range = self.known(depth)?;
        let (base, mut matched, mut first_is_sum) = if many && !count {
            self.require(',')?;
            let crit_range = self.known(depth)?;
            same_shape(name, &first_range, &crit_range)?;
            let len = crit_range.items.len();
            (first_range, vec![true; len], Some(crit_range))
        } else {
            let len = first_range.items.len();
            (first_range, vec![true; len], None)
        };
        let mut all_match_empty = true;
        let mut first_loop = true;
        loop {
            let cells = if let Some(cr) = first_is_sum.take() {
                cr
            } else if first_loop {
                base.clone()
            } else {
                self.require(',')?;
                let r = self.known(depth)?;
                same_shape(name, &base, &r)?;
                r
            };
            self.require(',')?;
            let crit_val = self.known(depth)?.single()?.clone();
            let crit = parse_crit(&crit_val, self.page.late)?;
            all_match_empty &= matches_crit(&Data::Empty, &crit, self.page.late)?;
            for (i, m) in matched.iter_mut().enumerate() {
                *m = *m && matches_crit(&cells.items[i], &crit, self.page.late)?;
            }
            first_loop = false;
            self.trim();
            if !many || !self.src.starts_with(',') {
                break;
            }
        }
        let source = if !many && !count && self.accept(',') {
            let s = self.known(depth)?;
            self.beside(name, &base, s)?
        } else {
            base
        };
        self.require(')')?;
        if count {
            let mut total = matched.iter().filter(|x| **x).count();
            if all_match_empty {
                total += source.blanks;
            }
            return Ok(Input::one(Data::Num(total as f64)));
        }
        let mut vals = Vec::new();
        for (i, yes) in matched.iter().enumerate() {
            if *yes {
                match &source.items[i] {
                    Data::Fault(c) => return Ok(Input::one(Data::Fault(c))),
                    d => {
                        if let Some(n) = d.numeric() {
                            vals.push(n);
                        }
                    }
                }
            }
        }
        let out = match name {
            "AVERAGEIF" | "AVERAGEIFS" => {
                if vals.is_empty() {
                    Data::Fault("#DIV/0!")
                } else {
                    Data::Num(vals.iter().sum::<f64>() / vals.len() as f64)
                }
            }
            "MINIFS" => Data::Num(vals.into_iter().reduce(f64::min).unwrap_or(0.)),
            "MAXIFS" => Data::Num(vals.into_iter().reduce(f64::max).unwrap_or(0.)),
            _ => Data::Num(vals.iter().sum()),
        };
        Ok(Input::one(out.check()?))
    }
    pub(super) fn special(&mut self, name: &str, depth: usize) -> Result<Input> {
        match name {
            "SUMIF" | "SUMIFS" | "COUNTIF" | "COUNTIFS" | "AVERAGEIF" | "AVERAGEIFS" | "MINIFS" | "MAXIFS" => {
                self.conditional(name, depth)
            }
            "MATCH" | "VLOOKUP" | "HLOOKUP" => {
                let target = self.known(depth)?.single()?.clone();
                self.require(',')?;
                let range = self.known(depth)?;
                let horizontal = name == "HLOOKUP" || (name == "MATCH" && range.height() == 1);
                if name == "MATCH" {
                    if range.height() > 1 && range.width > 1 {
                        return Err(FfError::invalid(
                            "MATCH: the lookup range must be a single row or a single column.",
                        ));
                    }
                    let mode = if self.accept(',') {
                        let m = self.known(depth)?.single()?.clone();
                        if matches!(m, Data::Fault(_)) {
                            self.require(')')?;
                            return Ok(Input::one(m));
                        }
                        let n = m
                            .number()
                            .map_err(|_| FfError::invalid("MATCH: match type must be -1, 0, or 1."))?;
                        if n == 0. {
                            0
                        } else if n > 0. {
                            1
                        } else {
                            -1
                        }
                    } else {
                        1
                    };
                    self.require(')')?;
                    if matches!(target, Data::Fault(_)) {
                        return Ok(Input::one(target));
                    }
                    let found = lookup_index(&target, range.items.iter(), mode)?;
                    return Ok(Input::one(match found {
                        Some(i) => Data::Num((i + 1) as f64),
                        None => Data::Fault("#N/A"),
                    }));
                }
                self.require(',')?;
                let idx_val = self.known(depth)?.single()?.clone();
                if matches!(target, Data::Fault(_)) {
                    let _ = self.accept(',');
                    if !self.src.trim_ascii_start().starts_with(')') {
                        let _ = self.known(depth)?;
                    }
                    self.require(')')?;
                    return Ok(Input::one(target));
                }
                if matches!(idx_val, Data::Fault(_)) {
                    if self.accept(',') {
                        let _ = self.known(depth)?;
                    }
                    self.require(')')?;
                    return Ok(Input::one(idx_val));
                }
                let Ok(idx_num) = idx_val.amount() else {
                    if self.accept(',') {
                        let _ = self.known(depth)?;
                    }
                    self.require(')')?;
                    return Ok(Input::one(idx_val.amount().map_or_else(|fault| fault, Data::Num)));
                };
                let idx_i = idx_num.trunc() as i64;
                let max_idx = if horizontal { range.height() } else { range.width } as i64;
                let approx = if self.accept(',') {
                    let flag = self.known(depth)?.single()?.clone();
                    if matches!(flag, Data::Fault(_)) {
                        self.require(')')?;
                        return Ok(Input::one(flag));
                    }
                    flag.logical().map_err(|_| {
                        FfError::invalid(format!("{name}: range_lookup must be TRUE or FALSE (or 1 or 0)."))
                    })?
                } else {
                    true
                };
                self.require(')')?;
                if idx_i < 1 {
                    return Ok(Input::one(Data::Fault("#VALUE!")));
                }
                if idx_i > max_idx {
                    return Ok(Input::one(Data::Fault("#REF!")));
                }
                let idx = (idx_i - 1) as usize;
                let mode = if approx { 1 } else { 0 };
                let found = if horizontal {
                    lookup_index(&target, range.items.iter().take(range.width), mode)?
                } else {
                    lookup_index(&target, range.items.iter().step_by(range.width), mode)?
                };
                Ok(Input::one(match found {
                    Some(i) => {
                        let cell_pos = if horizontal {
                            idx * range.width + i
                        } else {
                            i * range.width + idx
                        };
                        match range.items[cell_pos].clone() {
                            Data::Empty => Data::Num(0.),
                            v => v,
                        }
                    }
                    None => Data::Fault("#N/A"),
                }))
            }
            "LOOKUP" => {
                let target = self.known(depth)?.single()?.clone();
                self.require(',')?;
                let vec1 = self.known(depth)?;
                let has_vec2 = self.accept(',');
                let vec2 = if has_vec2 { Some(self.known(depth)?) } else { None };
                self.require(')')?;
                if matches!(target, Data::Fault(_)) {
                    return Ok(Input::one(target));
                }
                let (keys, vals): (Vec<&Data>, Vec<&Data>) = if let Some(ref v2) = vec2 {
                    if (vec1.height() > 1 && vec1.width > 1) || (v2.height() > 1 && v2.width > 1) {
                        return Err(FfError::invalid(
                            "LOOKUP: lookup_vector and result_vector must each be a single row or column.",
                        ));
                    }
                    (vec1.items.iter().collect(), v2.items.iter().collect())
                } else if vec1.height() == 1 || vec1.width == 1 {
                    let v: Vec<&Data> = vec1.items.iter().collect();
                    (v.clone(), v)
                } else if vec1.width > vec1.height() {
                    let k = vec1.items.iter().take(vec1.width).collect();
                    let last = (vec1.height() - 1) * vec1.width;
                    let v = vec1.items.iter().skip(last).take(vec1.width).collect();
                    (k, v)
                } else {
                    let k = vec1.items.iter().step_by(vec1.width).collect();
                    let v = vec1.items.iter().skip(vec1.width - 1).step_by(vec1.width).collect();
                    (k, v)
                };
                let found = lookup_index(&target, keys.into_iter(), 1)?;
                Ok(Input::one(match found.and_then(|i| vals.get(i).copied()) {
                    Some(Data::Empty) => Data::Num(0.),
                    Some(v) => v.clone(),
                    None => Data::Fault("#N/A"),
                }))
            }
            "INDEX" => {
                let array = self.known(depth)?;
                self.require(',')?;
                let row_val = self.known(depth)?.single()?.clone();
                let col_val = if self.accept(',') {
                    Some(self.known(depth)?.single()?.clone())
                } else {
                    None
                };
                self.require(')')?;
                if matches!(row_val, Data::Fault(_)) {
                    return Ok(Input::one(row_val));
                }
                if let Some(ref cv) = col_val {
                    if matches!(cv, Data::Fault(_)) {
                        return Ok(Input::one(cv.clone()));
                    }
                }
                let r_f = match row_val.amount() {
                    Ok(n) => n,
                    Err(fault) => return Ok(Input::one(fault)),
                };
                let r = r_f.trunc() as i64;
                let c = match col_val {
                    Some(cv) => {
                        let c_f = match cv.amount() {
                            Ok(n) => n,
                            Err(fault) => return Ok(Input::one(fault)),
                        };
                        c_f.trunc() as i64
                    }
                    None if array.width == 1 => 1,
                    None if array.height() == 1 => {
                        // Excel treats 1-row INDEX(range, n) as column n.
                        let pos = r;
                        if pos == 0 {
                            return Ok(array);
                        }
                        if pos < 0 || pos as usize > array.width {
                            return Ok(Input::one(Data::Fault("#REF!")));
                        }
                        let mut out = Input::one(array.items[pos as usize - 1].clone());
                        if let Some((sheet, at)) = array.reference {
                            out.reference = Some((sheet, (at.0, at.1 + pos as usize - 1)));
                        }
                        return Ok(out);
                    }
                    None if r == 0 => 0,
                    None => {
                        return Err(FfError::invalid(
                            "INDEX: specify a column number for a multi-column range.",
                        ));
                    }
                };
                let h = array.height() as i64;
                let w = array.width as i64;
                if r < 0 || r > h || c < 0 || c > w {
                    return Ok(Input::one(Data::Fault("#REF!")));
                }
                if r == 0 && c == 0 {
                    return Ok(array);
                }
                if r == 0 {
                    let ci = (c - 1) as usize;
                    let items: Vec<Data> = array.items.iter().skip(ci).step_by(array.width).cloned().collect();
                    let mut out = Input::grid(items, 1)?;
                    if let Some((sheet, at)) = array.reference {
                        out.reference = Some((sheet, (at.0, at.1 + ci)));
                    }
                    return Ok(out);
                }
                if c == 0 {
                    let ri = (r - 1) as usize;
                    let start = ri * array.width;
                    let items = array.items[start..start + array.width].to_vec();
                    let mut out = Input::grid(items, array.width)?;
                    if let Some((sheet, at)) = array.reference {
                        out.reference = Some((sheet, (at.0 + ri, at.1)));
                    }
                    return Ok(out);
                }
                let (ri, ci) = ((r - 1) as usize, (c - 1) as usize);
                let mut out = Input::one(array.items[ri * array.width + ci].clone());
                if let Some((sheet, at)) = array.reference {
                    out.reference = Some((sheet, (at.0 + ri, at.1 + ci)));
                }
                Ok(out)
            }
            "SUMPRODUCT" => {
                let mut arrays = vec![self.known(depth)?];
                while self.accept(',') {
                    if arrays.len() >= 255 {
                        return Err(large());
                    }
                    arrays.push(self.known(depth)?);
                }
                self.require(')')?;
                let first = &arrays[0];
                for a in &arrays[1..] {
                    same_shape(name, first, a)?;
                }
                let mut total = 0.;
                for i in 0..first.items.len() {
                    let mut prod = 1.;
                    for a in &arrays {
                        match &a.items[i] {
                            Data::Fault(c) => return Ok(Input::one(Data::Fault(c))),
                            Data::Num(n) | Data::Date(n) => prod *= n,
                            _ => prod = 0.,
                        }
                    }
                    total += prod;
                }
                Ok(Input::one(Data::Num(total).check()?))
            }
            "CORREL" => {
                let first = self.known(depth)?;
                self.require(',')?;
                let other = self.known(depth)?;
                self.require(')')?;
                same_shape(name, &first, &other)?;
                let mut pairs = Vec::new();
                for (l, r) in first.items.iter().zip(&other.items) {
                    if let Data::Fault(c) = l {
                        return Ok(Input::one(Data::Fault(c)));
                    }
                    if let Data::Fault(c) = r {
                        return Ok(Input::one(Data::Fault(c)));
                    }
                    if let (Some(a), Some(b)) = (l.numeric(), r.numeric()) {
                        pairs.push((a, b));
                    }
                }
                if pairs.len() < 2 {
                    return Ok(Input::one(Data::Fault("#DIV/0!")));
                }
                let n = pairs.len() as f64;
                let mx = pairs.iter().map(|(x, _)| x).sum::<f64>() / n;
                let my = pairs.iter().map(|(_, y)| y).sum::<f64>() / n;
                let (mut xy, mut xx, mut yy) = (0., 0., 0.);
                for (i, j) in pairs {
                    xy += (i - mx) * (j - my);
                    xx += (i - mx).powi(2);
                    yy += (j - my).powi(2);
                }
                let denom = xx.sqrt() * yy.sqrt();
                Ok(Input::one(if denom == 0. {
                    Data::Fault("#DIV/0!")
                } else {
                    Data::Num(xy / denom).check()?
                }))
            }
            "LARGE" | "SMALL" | "PERCENTILE" | "QUARTILE" => {
                let range = self.known(depth)?;
                self.require(',')?;
                let p_val = self.known(depth)?.single()?.clone();
                self.require(')')?;
                if matches!(p_val, Data::Fault(_)) {
                    return Ok(Input::one(p_val));
                }
                let mut values = Vec::new();
                for v in &range.items {
                    match v {
                        Data::Fault(c) => return Ok(Input::one(Data::Fault(c))),
                        d => {
                            if let Some(n) = d.numeric() {
                                values.push(n);
                            }
                        }
                    }
                }
                let p = p_val.number()?;
                Ok(Input::one(Data::Num(statistics::sample(name, &values, p)?).check()?))
            }
            _ => {
                let range = self.rectangle()?;
                let n = match name {
                    "ROWS" => range.height as f64,
                    "COLUMNS" => range.width as f64,
                    "ROW" | "COLUMN" if range.len() == 1 => {
                        if name == "ROW" {
                            range.start.0 as f64
                        } else {
                            range.start.1 as f64
                        }
                    }
                    _ => return Err(bad()),
                };
                self.require(')')?;
                Ok(Input::one(Data::Num(n)))
            }
        }
    }
}
