//! What differs between the open workbook and an earlier one, and putting chosen cells back. Both files are only
//! read. A cell that is put back is a change like any other: it can be undone, and only Save writes a file.
use super::*;
use ff_convert::workbook::{edit, formula, store::one_cell};
use ff_core::SheetKind;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

/// Differences that are listed and can be chosen. All of them are counted.
const LISTED: usize = 10_000;
/// The text of the listed differences together.
const TEXT: usize = 16 << 20;
const FILE: u64 = 64 << 20;
/// Rows and columns that came or went between the two. Formulas are not followed over more than these.
const MOVED: usize = 64;
const PAGE: usize = 200;
/// The longest text that a cell can hold, and its line breaks.
const LONGEST: usize = 32_767;
const BREAKS: usize = 253;
/// How often formulas are tried to find those that can't be calculated in a text file. The rest counts as such.
const TRIES: usize = 48;

pub(super) fn gone() -> FfError {
    FfError::invalid("The workbook changed. Compare it with the earlier one again.")
}
/// The kind, the value and the formula of a cell. The formula has the places it would have in the open workbook.
#[derive(Clone)]
struct Seen {
    kind: SheetKind,
    raw: String,
    text: String,
    formula: Option<String>,
}
impl Seen {
    /// The kind of an edit that writes the value.
    fn edit(&self) -> &'static str {
        match self.kind {
            _ if self.raw.is_empty() => "clear",
            SheetKind::Date if number(&self.raw).is_some() => "number",
            SheetKind::Date => "date",
            SheetKind::Number => "number",
            SheetKind::Boolean => "boolean",
            SheetKind::Error => "error",
            SheetKind::Text => "text",
        }
    }
    fn shown(&self) -> Value {
        json!({"text":brief(&self.text),"formula":self.formula.as_deref().map(brief)})
    }
}
fn brief(text: &str) -> String {
    let mut short: String = text.chars().take(200).collect();
    if short.len() < text.len() {
        short.push('…');
    }
    short
}
struct Difference {
    /// Which pair of sheets.
    pair: usize,
    /// Row and column in the open workbook, counted from 1, and where the cell was.
    at: (usize, usize),
    from: (usize, usize),
    now: Seen,
    was: Seen,
    /// Why the cell can't be put back.
    stop: Option<&'static str>,
    /// The earlier value is a date and the cell would show it as a number.
    dated: bool,
}
#[derive(Default)]
struct Pair {
    source: String,
    name: String,
    count: usize,
    /// Formulas that are the same and only have another result.
    results: usize,
    /// Formulas of which only the result is left.
    values: usize,
    added: Vec<usize>,
    removed: Vec<usize>,
    added_columns: usize,
    removed_columns: usize,
}
pub(super) struct Compared {
    pub revision: u64,
    name: String,
    pairs: Vec<Pair>,
    /// Sheets that only one of the two workbooks has, or that could not be read.
    only_now: Vec<String>,
    only_then: Vec<String>,
    unread: Vec<String>,
    list: Vec<Difference>,
    /// Whether the changes go through a working copy, which can hold those of several sheets.
    whole: bool,
    /// What the files hold besides cells, now and then. Only two Excel files can be compared in this way.
    parts: Vec<(&'static str, usize, usize)>,
}
fn parts(now: &Input, then: &Input) -> Vec<(&'static str, usize, usize)> {
    use ff_convert::workbook::give_back::contents;
    let excel = |f: &Input| {
        [".xlsx", ".xlsm"]
            .iter()
            .any(|end| f.name.to_ascii_lowercase().ends_with(end))
    };
    if !excel(now) || !excel(then) {
        return vec![];
    }
    let (Ok(now), Ok(then)) = (contents(&now.path), contents(&then.path)) else {
        return vec![];
    };
    let all: std::collections::BTreeSet<_> = now.keys().chain(then.keys()).copied().collect();
    let count = |list: &BTreeMap<_, usize>, what| list.get(what).copied().unwrap_or(0);
    all.into_iter()
        .map(|what| (what, count(&now, what), count(&then, what)))
        .collect()
}

/// For each line of the new list the one it was in the old list, counted from 1, or 0. The order is kept.
fn align(old: &[u64], new: &[u64], like: &dyn Fn(usize, usize) -> f64) -> Vec<u32> {
    let mut map = vec![0u32; new.len()];
    let mut from = 0;
    while from < old.len().min(new.len()) && old[from] == new[from] {
        map[from] = from as u32 + 1;
        from += 1;
    }
    let (mut a, mut b) = (old.len(), new.len());
    while a > from && b > from && old[a - 1] == new[b - 1] {
        (a, b) = (a - 1, b - 1);
        map[b] = a as u32 + 1;
    }
    // Lines that are there once in both hold the rest in place.
    let mut once = HashMap::<u64, [usize; 4]>::new();
    for (i, hash) in old[from..a].iter().enumerate() {
        let seen = once.entry(*hash).or_default();
        (seen[0], seen[1]) = (seen[0] + 1, i + from);
    }
    for (i, hash) in new[from..b].iter().enumerate() {
        let seen = once.entry(*hash).or_default();
        (seen[2], seen[3]) = (seen[2] + 1, i + from);
    }
    let mut both: Vec<_> = once
        .iter()
        .filter(|(hash, s)| **hash != 0 && s[0] == 1 && s[2] == 1)
        .map(|(_, s)| (s[3], s[1]))
        .collect();
    both.sort_unstable();
    let mut anchors = rising(&both);
    anchors.push((b, a));
    let (mut i, mut j) = (from, from);
    for (new_at, old_at) in anchors {
        between(old, new, (i, old_at), (j, new_at), like, &mut map);
        if new_at < b {
            map[new_at] = old_at as u32 + 1;
        }
        (i, j) = (old_at + 1, new_at + 1);
    }
    map
}
/// The longest part of a list of places whose second numbers rise too.
fn rising(both: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let (mut ends, mut before): (Vec<usize>, Vec<Option<usize>>) = (vec![], vec![None; both.len()]);
    for (i, pair) in both.iter().enumerate() {
        let at = ends.partition_point(|&e| both[e].1 < pair.1);
        before[i] = at.checked_sub(1).map(|n| ends[n]);
        if at == ends.len() {
            ends.push(i);
        } else {
            ends[at] = i;
        }
    }
    let (mut out, mut at) = (vec![], ends.last().copied());
    while let Some(i) = at {
        out.push(both[i]);
        at = before[i];
    }
    out.reverse();
    out
}
fn between(
    old: &[u64],
    new: &[u64],
    (mut i, mut a): (usize, usize),
    (mut j, mut b): (usize, usize),
    like: &dyn Fn(usize, usize) -> f64,
    map: &mut [u32],
) {
    while i < a && j < b && old[i] == new[j] {
        map[j] = i as u32 + 1;
        (i, j) = (i + 1, j + 1);
    }
    while a > i && b > j && old[a - 1] == new[b - 1] {
        (a, b) = (a - 1, b - 1);
        map[b] = a as u32 + 1;
    }
    let (rows, columns) = (a - i, b - j);
    let mut in_order = |x: usize, y: usize, count: usize| {
        for k in 0..count {
            map[j + y + k] = (i + x + k) as u32 + 1;
        }
    };
    if rows.saturating_mul(columns) > 40_000 {
        return in_order(0, 0, rows.min(columns));
    }
    // Lines came, went or changed here. Those that are most alike belong together.
    let mut best = vec![vec![0f64; columns + 1]; rows + 1];
    let mut same = vec![vec![0f64; columns]; rows];
    for x in (0..rows).rev() {
        for y in (0..columns).rev() {
            same[x][y] = Some(like(i + x, j + y)).filter(|s| *s >= 0.5).unwrap_or(0.);
            best[x][y] = best[x + 1][y].max(best[x][y + 1]).max(best[x + 1][y + 1] + same[x][y]);
        }
    }
    let (mut x, mut y) = (0, 0);
    // Between two of them, as many old lines as new ones are the same lines with other values.
    let mut open = (0, 0);
    while x < rows && y < columns {
        if same[x][y] > 0. && best[x][y] == best[x + 1][y + 1] + same[x][y] {
            if x - open.0 == y - open.1 {
                in_order(open.0, open.1, x - open.0);
            }
            in_order(x, y, 1);
            (x, y) = (x + 1, y + 1);
            open = (x, y);
        } else if best[x][y] == best[x + 1][y] {
            x += 1;
        } else {
            y += 1;
        }
    }
    if rows - open.0 == columns - open.1 {
        in_order(open.0, open.1, rows - open.0);
    }
}
fn hashed(kind: SheetKind, raw: &str, hash: &mut DefaultHasher) {
    // Text files know no kinds, so a number there and in a workbook are the same.
    let kind = match kind {
        SheetKind::Number | SheetKind::Text => 0u8,
        SheetKind::Date => 1,
        SheetKind::Boolean => 2,
        SheetKind::Error => 3,
    };
    (kind, raw).hash(hash);
}
/// One number for each row. Rows without anything are 0.
fn rows_of(s: &Store, columns: &[usize]) -> Vec<u64> {
    let row = |r| {
        let (mut hash, mut some) = (DefaultHasher::new(), false);
        for &c in columns {
            some |= !s.raw(r, c).is_empty();
            hashed(s.cell_kind(r, c), s.raw(r, c), &mut hash);
        }
        if some {
            hash.finish().max(1)
        } else {
            0
        }
    };
    (0..s.rows()).map(row).collect()
}
fn columns_of(s: &Store) -> Vec<u64> {
    let column = |c| match s.value(s.heading(), c).trim() {
        "" => 0,
        name => {
            let mut hash = DefaultHasher::new();
            name.hash(&mut hash);
            hash.finish().max(1)
        }
    };
    (0..s.columns()).map(column).collect()
}
/// How two sheets lie on each other.
struct Lay {
    rows: Vec<u32>,
    columns: Vec<u32>,
    /// What happened to the rows and columns between the two, as the steps a person could have taken. Nothing when
    /// it is too much to follow.
    steps: Option<Vec<Value>>,
}
fn lay(then: &Store, now: &Store) -> Lay {
    let alike = |r: usize, q: usize, pairs: &[(usize, usize)]| {
        let (mut same, mut filled) = (0, 0);
        for &(old, new) in pairs.iter().take(64) {
            let (a, b) = (then.raw(r, old), now.raw(q, new));
            if !a.is_empty() || !b.is_empty() {
                filled += 1;
                same += usize::from(a == b);
            }
        }
        f64::from(same as u32) / f64::from(filled.max(1))
    };
    let column = |old: usize, new: usize| {
        let (mut same, mut filled) = (0u32, 0u32);
        for r in 0..then.rows().min(now.rows()).min(64) {
            let (a, b) = (then.raw(r, old), now.raw(r, new));
            if !a.is_empty() || !b.is_empty() {
                filled += 1;
                same += u32::from(a == b);
            }
        }
        f64::from(same) / f64::from(filled.max(1))
    };
    let columns = align(&columns_of(then), &columns_of(now), &column);
    let pairs: Vec<_> = columns
        .iter()
        .enumerate()
        .filter_map(|(new, old)| Some((old.checked_sub(1)? as usize, new)))
        .collect();
    let (olds, news): (Vec<_>, Vec<_>) = pairs.iter().copied().unzip();
    let rows = align(&rows_of(then, &olds), &rows_of(now, &news), &|r, q| alike(r, q, &pairs));
    let mut steps = vec![];
    for (map, old, removed, added) in [
        (&rows, then.rows(), "deleteRow", "insertRow"),
        (&columns, then.columns(), "deleteColumn", "insertColumn"),
    ] {
        // What is past the end of the other sheet moves nothing.
        let last = map.iter().rposition(|n| *n > 0).unwrap_or(0);
        let last_old = map.iter().max().map_or(0, |n| *n as usize);
        let left = missing(map, old);
        steps.extend(
            left.iter()
                .rev()
                .filter(|n| **n < last_old)
                .map(|n| json!({"op":removed,"at":n})),
        );
        let new = map[..last].iter().enumerate().filter(|(_, n)| **n == 0);
        steps.extend(new.map(|(i, _)| json!({"op":added,"at":i + 1})));
    }
    Lay {
        rows,
        columns,
        steps: Some(steps).filter(|s| s.len() <= MOVED),
    }
}
/// The old lines that no new one belongs to, counted from 1.
fn missing(map: &[u32], old: usize) -> Vec<usize> {
    let kept: HashSet<u32> = map.iter().copied().collect();
    (1..=old).filter(|n| !kept.contains(&(*n as u32))).collect()
}
fn plain(formula: &str) -> &str {
    formula.trim().trim_start_matches('=')
}
/// An earlier formula with the places its cells have now, or nothing when they can't be followed.
fn followed(formula: &str, own: usize, lays: &[(String, Lay)]) -> Option<String> {
    let mut now = json!(format!("={}", plain(formula)));
    for (i, (name, lay)) in lays.iter().enumerate() {
        if i != own && !formula.contains('!') {
            continue;
        }
        let Some(steps) = &lay.steps else {
            if i == own || formula.to_lowercase().contains(&name.to_lowercase()) {
                return None;
            }
            continue;
        };
        for step in steps {
            if i == own {
                now = edit::shift_own(&now, step, name).ok()?;
            } else if let Some(next) = edit::shift_foreign(&now, step, name).ok()? {
                now = next;
            }
        }
    }
    let now = plain(now.as_str()?);
    // A place that is gone can't be read again.
    (formula.contains("#REF!") || !now.contains("#REF!")).then(|| now.to_owned())
}
fn same_value(a: (&SheetKind, &str), b: (&SheetKind, &str), loose: bool) -> bool {
    if a.1.is_empty() && b.1.is_empty() {
        return true;
    }
    let kinds = a.0 == b.0 || loose;
    kinds
        && (a.1 == b.1
            || matches!((number(a.1), number(b.1)), (Some(x), Some(y)) if x == y && a.0 == b.0 && *a.0 != SheetKind::Text))
}
/// The number with the 15 digits that a spreadsheet keeps. A file can hold more of them. A long whole number is an ID
/// more often than an amount, so it is never shortened.
fn rounded(raw: &str) -> Option<String> {
    if formula::number(raw).is_ok() {
        return Some(raw.to_owned());
    }
    let whole = raw.trim_start_matches('-').trim_matches('0');
    if whole.len() > 15 && whole.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: f64 = format!("{:.14e}", number(raw)?).parse().ok()?;
    let (plain, short) = (n.to_string(), format!("{n:e}"));
    [plain, short].into_iter().find(|t| formula::number(t).is_ok())
}
/// A number that a text file writes as 1,234.50 or 1e5. A single comma alone could be a decimal one.
fn from_text(raw: &str) -> Option<String> {
    let plain = raw.strip_prefix('-').unwrap_or(raw);
    let (whole, rest) = plain.split_once('.').unwrap_or((plain, ""));
    let groups: Vec<&str> = whole.split(',').collect();
    let whole = |g: &&str| !g.is_empty() && g.bytes().all(|b| b.is_ascii_digit());
    let grouped = groups.len() > 1
        && groups[0].len() <= 3
        && groups[1..].iter().all(|g| g.len() == 3)
        && groups.iter().all(whole)
        && (groups.len() > 2 || plain.contains('.'));
    if grouped && rest.bytes().all(|b| b.is_ascii_digit()) {
        return rounded(&raw.replace(',', ""));
    }
    formula::number(raw).ok()?;
    let digits = plain
        .bytes()
        .all(|b| matches!(b, b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-'));
    (digits && plain.starts_with(|c: char| c.is_ascii_digit())).then(|| raw.to_owned())
}
fn seen(s: &Store, r: Option<usize>, c: usize) -> Seen {
    match r.filter(|r| *r < s.rows() && c < s.columns()) {
        Some(r) => {
            let cell = s.details(r, c);
            Seen {
                kind: cell.kind,
                raw: cell.raw,
                text: cell.text,
                formula: cell.formula.map(|f| plain(&f).to_owned()),
            }
        }
        None => Seen {
            kind: SheetKind::Text,
            raw: String::new(),
            text: String::new(),
            formula: None,
        },
    }
}

pub(super) fn compare(a: &Active, book: &changes::Book, input: &Input, earlier: &Input) -> Result<Compared> {
    let ext = earlier.name.rsplit_once('.').map_or("", |n| n.1).to_ascii_lowercase();
    if !matches!(ext.as_str(), "xlsx" | "xlsm" | "ods" | "csv" | "tsv") {
        return Err(FfError::invalid(
            "Choose a CSV, TSV, Excel or OpenDocument spreadsheet.",
        ));
    }
    if std::fs::metadata(&earlier.path)?.len() > FILE || std::fs::metadata(&input.path)?.len() > FILE {
        return Err(FfError::invalid("Workbooks of up to 64 MB can be compared here."));
    }
    let read = |name: &str| Store::open(File::open(&earlier.path)?, &earlier.name, name, &Default::default());
    let first = read("")?;
    let then: Vec<String> = first.summary().sheets.into_iter().map(|s| s.name).collect();
    let tabs = book.tabs(a);
    let whole = changes::excel(a) && !a.store.needs_stream_save();
    let mut out = Compared {
        revision: book.revision(),
        name: earlier.name.clone(),
        pairs: vec![],
        only_now: vec![],
        only_then: vec![],
        unread: vec![],
        list: vec![],
        whole,
        parts: parts(input, earlier),
    };
    // A text file has one sheet with the name of the file.
    let single = tabs.len() == 1 && then.len() == 1;
    let mut pairs = vec![];
    for tab in &tabs {
        match then
            .iter()
            .find(|n| single || n.to_lowercase() == tab.name.to_lowercase())
        {
            Some(name) => pairs.push((tab, name.clone())),
            None => out.only_now.push(tab.name.clone()),
        }
    }
    let known = |n: &&String| !pairs.iter().any(|(_, p)| p == *n);
    out.only_then = then.iter().filter(known).cloned().collect();
    drop(first);
    // Formulas can lead to every sheet, so all of them are laid on each other before a cell is compared.
    let mut lays: Vec<(String, Lay)> = vec![];
    let mut kept = None;
    let mut open = vec![];
    for (tab, name) in pairs {
        let other;
        let now = if tab.source == a.store.source_name() {
            &a.store
        } else {
            match book.other(input, &tab.source, &a.options) {
                Ok(store) => {
                    other = store;
                    &other
                }
                Err(_) => {
                    out.unread.push(tab.name.clone());
                    continue;
                }
            }
        };
        let Ok(old) = read(&name) else {
            out.unread.push(tab.name.clone());
            continue;
        };
        lays.push((tab.name.clone(), lay(&old, now)));
        kept = Some(old);
        open.push((tab, name));
    }
    let alone = open.len() == 1;
    let mut bytes = 0;
    for (i, (tab, name)) in open.into_iter().enumerate() {
        let other;
        let now = if tab.source == a.store.source_name() {
            &a.store
        } else {
            other = book.other(input, &tab.source, &a.options)?;
            &other
        };
        let old = match kept.take().filter(|_| alone) {
            Some(old) => old,
            None => read(&name)?,
        };
        let pair = sheet(&mut out, (i, tab), (&old, now), &lays, &mut bytes)?;
        out.pairs.push(pair);
    }
    Ok(out)
}
fn sheet(
    out: &mut Compared,
    (own, tab): (usize, &whole::Tab),
    (then, now): (&Store, &Store),
    lays: &[(String, Lay)],
    bytes: &mut usize,
) -> Result<Pair> {
    let Lay { rows, columns, .. } = &lays[own].1;
    let last = rows.iter().max().map_or(0, |n| *n as usize);
    let lost = missing(rows, then.rows());
    // Rows after the last one that both have can be written again below the others.
    let below: Vec<usize> = lost.iter().copied().filter(|n| *n > last).collect();
    let after = rows.iter().rposition(|n| *n > 0).map_or(0, |n| n + 1) == rows.len();
    let below = if after && out.whole && !tab.hidden {
        below
    } else {
        vec![]
    };
    let filled = |s: &Store, r: usize| (0..s.columns()).any(|c| !s.raw(r, c).is_empty());
    let mut pair = Pair {
        source: tab.source.clone(),
        name: tab.name.clone(),
        added: (0..rows.len())
            .filter(|r| rows[*r] == 0 && filled(now, *r))
            .map(|r| now.source_row(r))
            .collect(),
        removed: lost
            .iter()
            .filter(|n| !below.contains(n) && filled(then, **n - 1))
            .map(|n| then.source_row(n - 1))
            .collect(),
        added_columns: columns.iter().filter(|n| **n == 0).count(),
        removed_columns: missing(columns, then.columns()).len(),
        ..Default::default()
    };
    let loose = now.sheet().delimiter.is_some() || then.sheet().delimiter.is_some();
    let formulas = now.has_formulas() || then.has_formulas() || !loose;
    let lines = rows
        .iter()
        .enumerate()
        .filter_map(|(q, n)| Some((n.checked_sub(1)? as usize, Some(q), q)));
    let lines = lines.chain(below.iter().enumerate().map(|(i, n)| (n - 1, None, rows.len() + i)));
    for (r, q, place) in lines {
        for (c, n) in columns.iter().enumerate() {
            let Some(from) = n.checked_sub(1).map(|n| n as usize) else {
                continue;
            };
            if !formulas && q.is_some_and(|q| then.raw(r, from) == now.raw(q, c) && now.changed(q, c).is_none()) {
                continue;
            }
            let (mut was, is) = (seen(then, Some(r), from), seen(now, q, c));
            if then.sheet().delimiter.is_some() && was.kind == SheetKind::Text && is.kind == SheetKind::Number {
                if let Some(raw) = from_text(&was.raw) {
                    (was.kind, was.raw) = (SheetKind::Number, raw);
                }
            }
            let equal = same_value((&was.kind, &was.raw), (&is.kind, &is.raw), loose);
            let mut lost = false;
            match (&was.formula, &is.formula) {
                (None, None) if equal => continue,
                (Some(old), Some(new)) => {
                    let to = followed(old, own, lays);
                    if to.as_deref() == Some(new) || to.is_none() && (equal || old == new) {
                        pair.results += usize::from(!equal);
                        continue;
                    }
                    lost = to.is_none();
                    was.formula = to.or(was.formula);
                }
                (Some(old), None) => {
                    pair.values += usize::from(equal);
                    let to = followed(old, own, lays);
                    lost = to.is_none();
                    was.formula = to.or(was.formula);
                }
                _ => {}
            }
            pair.count += 1;
            let size = was.raw.len() + was.formula.as_ref().map_or(0, String::len) + is.text.len() + was.text.len();
            if out.list.len() >= LISTED || *bytes + size > TEXT {
                continue;
            }
            *bytes += size;
            let numeric = matches!(was.kind, SheetKind::Number | SheetKind::Date);
            if let Some(raw) = numeric.then(|| rounded(&was.raw)).flatten() {
                was.raw = raw;
            }
            let number = was.kind == SheetKind::Date && self::number(&was.raw).is_some();
            let at = match q {
                Some(q) => now.source_row(q),
                // Below the last row, as many as there were.
                None => now.source_row(now.rows().saturating_sub(1)) + place + 1 - now.rows(),
            };
            let stop = if lost {
                Some("moved")
            } else {
                stopped(out.whole, tab, (then, now), (q, c), &was, &is, at)
            };
            out.list.push(Difference {
                pair: own,
                at: (at, c + 1),
                from: (then.source_row(r), from + 1),
                // A protected sheet lets no cell change its look.
                dated: number && !now.protected() && !q.is_some_and(|q| now.shows_dates(q, c)),
                now: is,
                was,
                stop,
            });
        }
    }
    if !out.whole {
        let formula = |(_, d): &(usize, &Difference)| d.pair == own && d.stop.is_none() && d.was.formula.is_some();
        let tried: Vec<_> = (out.list.iter().enumerate())
            .filter(formula)
            .map(|(i, d)| (i, d.edit(false)))
            .collect();
        let mut stopped = vec![];
        unread(now, &tried, &mut TRIES.clone(), &mut stopped);
        for i in stopped {
            out.list[i].stop = Some("unread");
        }
    }
    Ok(pair)
}
/// Why a cell can't get its earlier value. It is asked before anything is chosen, so that a person can choose the rest.
fn stopped(
    whole: bool,
    tab: &whole::Tab,
    (then, now): (&Store, &Store),
    (q, c): (Option<usize>, usize),
    was: &Seen,
    is: &Seen,
    at: usize,
) -> Option<&'static str> {
    if tab.hidden {
        return Some("sheet");
    }
    if now.changeable().is_err() {
        return Some("closed");
    }
    if now.protected() && !q.is_some_and(|q| now.unlocked(q, c)) {
        return Some("protected");
    }
    let breaks = || was.raw.bytes().filter(|b| *b == b'\n').count();
    if was.raw.encode_utf16().count() > LONGEST
        || breaks() > BREAKS
        || was.formula.as_ref().is_some_and(|f| f.len() > 1024)
    {
        return Some("long");
    }
    if was.kind == SheetKind::Date && then.late() != now.late() {
        return Some("dates");
    }
    if now.hidden_columns().contains(&(c + 1)) || q.is_some() && now.hides_row(at) {
        return Some("hidden");
    }
    let inside =
        |[a, b, d, e]: [usize; 4]| (a..=d).contains(&at) && (b..=e).contains(&(c + 1)) && (at, c + 1) != (a, b);
    if now.merged().iter().copied().any(inside) {
        return Some("merged");
    }
    if !fits(was) {
        return Some("value");
    }
    // A working copy takes the cell as it was. Elsewhere it is an edit like one that a person types.
    if let Some(q) = q.filter(|_| !whole && was.formula.is_none()) {
        if now.check_typed(q, c, was.edit(), &was.raw).is_err() {
            return Some("refused");
        }
    }
    // The first cell of a formula for several cells can't be told from the values it fills.
    if is.formula.is_some() && !(whole && q.is_some_and(|q| now.stands_alone(q, c))) {
        return Some("formula");
    }
    (whole && q.is_some_and(|q| !now.stands_alone(q, c))).then_some("formula")
}

/// Whether the earlier value, or the result of the earlier formula, can be written into a cell at all.
fn fits(was: &Seen) -> bool {
    let odd = |c: char| c < ' ' && !matches!(c, '\t' | '\n' | '\r') || matches!(c, '\u{fffe}' | '\u{ffff}');
    match was.edit() {
        "clear" => true,
        "number" => formula::number(&was.raw).is_ok(),
        "text" => !was.raw.contains(odd),
        kind => {
            // An empty sheet reads the value the same way as the one it is for.
            let sheet = Store::open(std::io::Cursor::new(b"a"), "a.csv", "", &Default::default());
            let edits = json!([{"row":1,"column":1,"kind":kind,"value":was.raw}]);
            sheet.is_ok_and(|s| edit::calculate_store(&s, &edits).is_ok())
        }
    }
}
/// The formulas that can't be calculated in a file without a working copy, where no earlier result can stand in.
fn unread(now: &Store, formulas: &[(usize, Value)], tries: &mut usize, out: &mut Vec<usize>) {
    if formulas.is_empty() {
        return;
    }
    if *tries == 0 {
        out.extend(formulas.iter().map(|(i, _)| i));
        return;
    }
    *tries -= 1;
    let edits: Vec<_> = formulas.iter().map(|(_, e)| e).collect();
    if edit::calculate_store(now, &json!(edits)).is_ok() {
        return;
    }
    if let [(i, _)] = formulas {
        out.push(*i);
        return;
    }
    let (a, b) = formulas.split_at(formulas.len() / 2);
    unread(now, a, tries, out);
    unread(now, b, tries, out);
}

impl Compared {
    /// Part of the list, with everything that is counted.
    pub fn page(&self, p: &Value) -> Result<Value> {
        let after = p["after"].as_u64().unwrap_or(0) as usize;
        let only = p["only"].as_u64().map(|n| n as usize);
        let mine = |d: &&Difference| only.is_none_or(|i| d.pair == i);
        let mut bytes = 0;
        let rows: Vec<Value> = (self.list.iter().enumerate())
            .filter(|(_, d)| mine(d))
            .skip(after)
            .take(PAGE)
            .take_while(|(_, d)| {
                bytes += d.now.text.len().min(800) + d.was.text.len().min(800) + 2000;
                bytes < 700_000
            })
            .map(|(id, d)| {
                json!({"id":id,"sheet":self.pairs[d.pair].name,"cell":named(d.at),
                    "from":(d.at != d.from).then(|| named(d.from)),"now":d.now.shown(),"was":d.was.shown(),"stop":d.stop})
            })
            .collect();
        let few = |rows: &[usize]| rows.iter().take(20).copied().collect::<Vec<_>>();
        let sheets: Vec<Value> = (self.pairs.iter().enumerate())
            .map(|(i, s)| {
                let own = || self.list.iter().filter(|d| d.pair == i);
                json!({"name":s.name,"count":s.count,"listed":own().count(),"results":s.results,"values":s.values,
                    "free":own().filter(|d| d.stop.is_none()).count(),
                    "added":s.added.len(),"removed":s.removed.len(),"addedRows":few(&s.added),"removedRows":few(&s.removed),
                    "addedColumns":s.added_columns,"removedColumns":s.removed_columns})
            })
            .collect();
        Ok(
            json!({"name":self.name,"sheets":sheets,"onlyNow":self.only_now,"onlyThen":self.only_then,"unread":self.unread,
            "count":self.pairs.iter().map(|s| s.count).sum::<usize>(),"listed":self.list.len(),
            "total":self.list.iter().filter(mine).count(),"rows":rows,"whole":self.whole,
            "parts":self.parts.iter().map(|(what, now, then)| json!({"what":what,"now":now,"then":then})).collect::<Vec<_>>()}),
        )
    }
    /// The change that puts the chosen cells back. Everything or nothing is put back.
    pub fn chosen(&self, a: &Active, p: &Value) -> Result<Value> {
        let only = p["only"].as_u64().map(|n| n as usize);
        let picked: Vec<&Difference> = if p["all"] == true {
            let mine = |d: &&Difference| d.stop.is_none() && only.is_none_or(|i| d.pair == i);
            self.list.iter().filter(mine).collect()
        } else {
            let ids: Vec<usize> = serde_json::from_value(p["ids"].clone()).map_err(|_| bad())?;
            let once: std::collections::BTreeSet<usize> = ids.into_iter().collect();
            let one = |id: &usize| self.list.get(*id).ok_or_else(bad);
            once.iter().map(one).collect::<Result<_>>()?
        };
        if picked.is_empty() {
            return Err(FfError::invalid("Choose at least one cell to put back."));
        }
        if picked.iter().any(|d| d.stop.is_some()) {
            return Err(FfError::invalid(
                "One of these cells can't be put back. Choose the others.",
            ));
        }
        let mut sheets = BTreeMap::<usize, Vec<Value>>::new();
        for d in picked {
            one_cell(&named(d.at))?;
            sheets.entry(d.pair).or_default().push(d.edit(self.whole));
        }
        if self.whole {
            let all: Vec<_> = (sheets.into_iter())
                .map(|(i, edits)| json!({"sheet":self.pairs[i].name,"edits":edits}))
                .collect();
            if all.len() > 32 {
                return Err(FfError::invalid("Put back the cells of up to 32 sheets at a time."));
            }
            if serde_json::to_vec(&all).map_err(|_| bad())?.len() > 880_000 {
                return Err(FfError::invalid("Choose fewer cells. Put back up to 900 KB at a time."));
            }
            return Ok(json!({"operation":"putBack","sheets":all}));
        }
        let here = |i: &usize| self.pairs[*i].source == a.store.source_name();
        match sheets.pop_first() {
            Some((i, edits)) if sheets.is_empty() && here(&i) => Ok(json!({"edits":edits})),
            _ => Err(FfError::invalid(
                "In this file only cells of the open sheet can be put back together. Open the other sheet and compare again.",
            )),
        }
    }
}
fn named((row, column): (usize, usize)) -> String {
    format!("{}{row}", ff_convert::ooxml::column(column - 1))
}
impl Difference {
    fn edit(&self, whole: bool) -> Value {
        let (row, column) = self.at;
        let kind = self.was.edit();
        let mut edit = json!({"row":row,"column":column,"kind":kind,"value":self.was.raw});
        if whole {
            edit["earlier"] = json!([kind, self.was.raw]);
        }
        if let Some(formula) = &self.was.formula {
            edit["kind"] = json!("formula");
            edit["value"] = json!(format!("={formula}"));
        }
        if self.dated && !self.was.raw.is_empty() {
            edit["style"] = json!({"format":"date"});
        }
        edit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ff_convert::ooxml;

    /// A workbook with these sheets. Each has the contents of its cells part.
    fn book(sheets: &[(&str, &str)]) -> Vec<u8> {
        let mut parts: Vec<(String, Vec<u8>)> = vec![];
        let (mut kinds, mut tabs, mut rels) = (String::new(), String::new(), String::new());
        let main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
        let types = "application/vnd.openxmlformats-officedocument.spreadsheetml";
        for (i, (name, cells)) in sheets.iter().enumerate() {
            let n = i + 1;
            kinds +=
                &format!(r#"<Override PartName="/xl/worksheets/sheet{n}.xml" ContentType="{types}.worksheet+xml"/>"#);
            tabs += &format!(r#"<sheet name="{name}" sheetId="{n}" r:id="s{n}"/>"#);
            rels += &format!(
                r#"<Relationship Id="s{n}" Type="{}/worksheet" Target="worksheets/sheet{n}.xml"/>"#,
                ooxml::REL
            );
            let xml = format!(r#"<worksheet xmlns="{main}"><sheetData>{cells}</sheetData></worksheet>"#);
            parts.push((format!("xl/worksheets/sheet{n}.xml"), xml.into_bytes()));
        }
        let package = "http://schemas.openxmlformats.org/package/2006";
        let list = |inside: &str| format!(r#"<Relationships xmlns="{package}/relationships">{inside}</Relationships>"#);
        let root = format!(
            r#"<Relationship Id="a" Type="{}/officeDocument" Target="xl/workbook.xml"/>"#,
            ooxml::REL
        );
        for (name, text) in [
            (
                "[Content_Types].xml",
                format!(
                    r#"<Types xmlns="{package}/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="{types}.sheet.main+xml"/>{kinds}</Types>"#
                ),
            ),
            ("_rels/.rels", list(&root)),
            (
                "xl/workbook.xml",
                format!(
                    r#"<workbook xmlns="{main}" xmlns:r="{}"><sheets>{tabs}</sheets></workbook>"#,
                    ooxml::REL
                ),
            ),
            ("xl/_rels/workbook.xml.rels", list(&rels)),
        ] {
            parts.push((name.into(), text.into_bytes()));
        }
        ooxml::package(&parts).unwrap()
    }
    /// Rows of cells. A number, a text, or a formula with its result after `|`.
    fn cells(rows: &[&[&str]]) -> String {
        let cell = |(c, text): (usize, &&str), r: usize| {
            let at = named((r + 1, c + 1));
            match (text.split_once('|'), text.parse::<f64>()) {
                (Some((formula, result)), _) => format!(r#"<c r="{at}"><f>{formula}</f><v>{result}</v></c>"#),
                (None, Ok(n)) => format!(r#"<c r="{at}"><v>{n}</v></c>"#),
                _ if text.is_empty() => String::new(),
                _ => format!(r#"<c r="{at}" t="inlineStr"><is><t>{text}</t></is></c>"#),
            }
        };
        let row = |(r, row): (usize, &&[&str])| {
            let inside: String = row.iter().enumerate().map(|c| cell(c, r)).collect();
            format!(r#"<row r="{}">{inside}</row>"#, r + 1)
        };
        rows.iter().enumerate().map(row).collect()
    }
    struct Trial {
        dir: tempfile::TempDir,
        window: Window,
        now: Input,
        then: Input,
        /// The bytes of both files at the start.
        files: [Vec<u8>; 2],
    }
    impl Trial {
        fn new(now: (&str, Vec<u8>), then: (&str, Vec<u8>)) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let put = |folder: &str, (name, bytes): (&str, &Vec<u8>)| {
                let path = dir.path().join(folder).join(name);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(&path, bytes).unwrap();
                Input {
                    path,
                    name: name.into(),
                    ..Default::default()
                }
            };
            let inputs = (put("now", (now.0, &now.1)), put("then", (then.0, &then.1)));
            Self {
                dir,
                window: Window::default(),
                now: inputs.0,
                then: inputs.1,
                files: [now.1, then.1],
            }
        }
        fn ask(&mut self, kind: &str, p: Value) -> Result<Value> {
            self.window.run(kind, &self.now, &p, None)
        }
        fn compare(&mut self) -> Value {
            let p = json!({"operation":"earlier"});
            let then = std::slice::from_ref(&self.then);
            self.window.run_with("table.change", &self.now, then, &p, None).unwrap()
        }
        fn cell(&mut self, sheet: &str, row: usize, column: usize) -> (String, Option<String>) {
            let p = json!({"sheet":sheet,"row":row,"column":column});
            let cell = self.ask("table.cell", p).unwrap()["cell"].clone();
            (
                cell["raw"].as_str().unwrap().into(),
                cell["formula"].as_str().map(str::to_owned),
            )
        }
        /// Neither file is ever written, whatever was asked for.
        fn untouched(&self) {
            assert_eq!(std::fs::read(&self.now.path).unwrap(), self.files[0]);
            assert_eq!(std::fs::read(&self.then.path).unwrap(), self.files[1]);
        }
    }
    fn listed(reply: &Value) -> Vec<(String, Option<&str>)> {
        let rows = reply["rows"].as_array().unwrap().iter();
        let name = |r: &Value| format!("{}!{}", r["sheet"].as_str().unwrap(), r["cell"].as_str().unwrap());
        rows.map(|r| (name(r), r["stop"].as_str())).collect()
    }

    #[test]
    fn chosen_cells_of_two_sheets_come_back_as_one_step_and_one_undo_takes_them_away() {
        let then = book(&[
            (
                "Data",
                &cells(&[
                    &["Item", "Price", "Double"],
                    &["Pen", "4", "B2*2|8"],
                    &["Ink", "6", "B3*2|12"],
                ]),
            ),
            ("Total", &cells(&[&["Sum", "SUM(Data!B2:B3)|10"], &["Note", "Checked"]])),
        ]);
        let now = book(&[
            (
                "Data",
                &cells(&[
                    &["Item", "Price", "Double"],
                    &["Pen", "5", "9"],
                    &["Ink", "6", "B3*3|18"],
                ]),
            ),
            ("Total", &cells(&[&["Sum", "SUM(Data!B2:B3)|11"], &["Note", ""]])),
        ]);
        let mut t = Trial::new(("plan.xlsx", now), ("plan.xlsx", then));
        // An unsaved edit elsewhere stays, and has its own Undo.
        let typed = json!({"edits":[{"row":3,"column":1,"kind":"text","value":"Blue ink"}]});
        t.ask("table.change", typed).unwrap();
        let found = t.compare();
        let all = ["Data!B2", "Data!C2", "Data!A3", "Data!C3", "Total!B2"];
        assert_eq!(listed(&found), all.map(|a| (a.to_owned(), None)));
        assert_eq!(found["sheets"][1]["results"], 1);
        // The price, the formula that was typed over, the changed formula and the note. Not the edit.
        let ids: Vec<_> = [0, 1, 3, 4].into();
        let state = t
            .ask("table.change", json!({"operation":"putBack","ids":ids,"version":7}))
            .unwrap();
        assert_eq!((&state["reopen"], &state["version"]), (&json!("Data"), &json!(7)));
        assert_eq!(t.cell("Data", 2, 2), ("4".into(), None));
        assert_eq!(t.cell("Data", 2, 3), ("8".into(), Some("B2*2".into())));
        assert_eq!(t.cell("Data", 3, 3), ("12".into(), Some("B3*2".into())));
        assert_eq!(t.cell("Data", 3, 1).0, "Blue ink");
        assert_eq!(t.cell("Total", 2, 2).0, "Checked");
        assert_eq!(t.cell("Total", 1, 2).0, "10");
        let out = t.dir.path().join("copy.xlsx");
        t.window
            .run("table.save", &t.now, &json!({"sheet":"Data"}), Some(&out))
            .unwrap();
        let saved = Store::open(File::open(&out).unwrap(), "copy.xlsx", "Total", &Default::default()).unwrap();
        assert_eq!((saved.raw(0, 1), saved.raw(1, 1)), ("10", "Checked"));

        t.ask("table.history", json!({"sheet":"Data","act":"undo"})).unwrap();
        assert_eq!(t.cell("Data", 2, 2).0, "5");
        assert_eq!(t.cell("Data", 2, 3), ("9".into(), None));
        assert_eq!(t.cell("Data", 3, 3).1.as_deref(), Some("B3*3"));
        assert_eq!(t.cell("Total", 2, 2).0, "");
        assert_eq!(t.cell("Data", 3, 1).0, "Blue ink");
        t.ask("table.history", json!({"sheet":"Data","act":"redo"})).unwrap();
        assert_eq!(t.cell("Total", 2, 2).0, "Checked");
        t.untouched();
    }

    #[test]
    fn rows_that_came_or_went_do_not_make_every_cell_below_them_differ() {
        let then = cells(&[
            &["Item", "Price", "Double"],
            &["Pen", "4", "B2*2|8"],
            &["Ink", "6", "B3*2|12"],
            &["Cap", "7", "B4*2|14"],
            &["All", "SUM(B2:B4)|17", ""],
            &["Last", "1", ""],
        ]);
        let now = cells(&[
            &["Item", "Price", "Double"],
            &["New", "1", "B2*2|2"],
            &["Pen", "4", "B3*2|8"],
            &["Ink", "9", "B4*2|18"],
            &["Cap", "7", "B5*2|14"],
            &["All", "SUM(B2:B5)|21", ""],
        ]);
        let mut t = Trial::new(
            ("a.xlsx", book(&[("Data", &now)])),
            ("b.xlsx", book(&[("Data", &then)])),
        );
        let found = t.compare();
        let sheet = &found["sheets"][0];
        assert_eq!((&sheet["addedRows"], &sheet["removed"]), (&json!([2]), &json!(0)));
        // The new row stands above the first one of the sum, so the sum is a formula of its own now.
        let said = listed(&found);
        assert!(said.contains(&("Data!B4".into(), None)), "{said:?}");
        assert!(
            !said.iter().any(|(at, _)| at.starts_with("Data!C") || at == "Data!B3"),
            "{said:?}"
        );
        // The last row is gone. Nothing stands in its place, so it can be written again.
        assert!(said.contains(&("Data!A7".into(), None)), "{said:?}");
        t.ask("table.change", json!({"operation":"putBack","all":true}))
            .unwrap();
        assert_eq!(t.cell("Data", 4, 2).0, "6");
        assert_eq!(t.cell("Data", 4, 3), ("12".into(), Some("B4*2".into())));
        assert_eq!(
            (t.cell("Data", 7, 1).0, t.cell("Data", 7, 2).0),
            ("Last".into(), "1".into())
        );
        assert_eq!(t.cell("Data", 2, 1).0, "New");
        t.untouched();
    }

    #[test]
    fn a_cell_that_cannot_come_back_says_why_and_nothing_is_put_back_by_half() {
        let shared = r#"<row r="1"><c r="A1"><v>1</v></c><c r="B1"><f t="shared" ref="B1:B2" si="0">A1*2</f><v>2</v></c></row>
            <row r="2"><c r="A2"><v>2</v></c><c r="B2"><f t="shared" si="0"/><v>4</v></c></row>"#;
        let old = cells(&[&["1", "A1*5|5"], &["8", "A2*2|16"]]);
        let mut t = Trial::new(
            ("a.xlsx", book(&[("Data", shared)])),
            ("b.xlsx", book(&[("Data", &old)])),
        );
        let found = t.compare();
        assert_eq!(
            listed(&found),
            [("Data!B1".into(), Some("formula")), ("Data!A2".into(), None)]
        );
        for p in [
            json!({"ids":[0, 1]}),
            json!({"ids":[]}),
            json!({"ids":[7]}),
            json!({"ids":"all"}),
        ] {
            let mut p = p;
            p["operation"] = json!("putBack");
            assert!(t.ask("table.change", p).is_err());
            assert_eq!(t.cell("Data", 2, 1).0, "2");
        }
        // After another change the list no longer fits the workbook.
        t.ask(
            "table.change",
            json!({"edits":[{"row":1,"column":1,"kind":"number","value":"3"}]}),
        )
        .unwrap();
        let late = t.ask("table.change", json!({"operation":"putBack","ids":[1]}));
        assert!(late
            .unwrap_err()
            .to_string()
            .contains("Compare it with the earlier one again"));
        t.untouched();
    }

    #[test]
    fn a_text_file_gets_its_cells_back_on_the_open_sheet_and_a_damaged_file_is_refused() {
        let now = b"Id,Name\n0001,Ann\n0002,Bo\n".to_vec();
        let then = b"Id,Name\n0001,Anne\n0002,Bo\n0003,Cy\n".to_vec();
        let mut t = Trial::new(("list.csv", now), ("old.csv", then));
        let found = t.compare();
        assert_eq!(listed(&found), [("list.csv!B2".into(), None)]);
        assert_eq!(found["sheets"][0]["removedRows"], json!([4]));
        t.ask("table.change", json!({"operation":"putBack","all":true}))
            .unwrap();
        assert_eq!(t.cell("", 2, 2).0, "Anne");
        t.ask("table.history", json!({"act":"undo"})).unwrap();
        assert_eq!(t.cell("", 2, 2).0, "Ann");
        t.untouched();
        std::fs::write(&t.then.path, b"PK not a workbook").unwrap();
        t.then.name = "old.xlsx".into();
        let then = std::slice::from_ref(&t.then);
        let p = json!({"operation":"earlier"});
        assert!(t.window.run_with("table.change", &t.now, then, &p, None).is_err());
        assert_eq!(t.cell("", 2, 2).0, "Ann");
    }

    #[test]
    fn one_cell_that_cannot_come_back_does_not_stop_the_others() {
        let date = r#"<c r="A2" t="d"><v>2024-01-05T10:30:00</v></c>"#;
        let then = format!(
            r#"<row r="1"><c r="A1"><v>4.5999999999999997</v></c><c r="B1" t="e"><v>#SPILL!</v></c>
                <c r="C1"><f>CUBEVALUE(A1)</f><v>0.30000000000000004</v></c><c r="D1"><v>4111111111111111</v></c></row>
                <row r="2">{date}<c r="B2"><v>45296.520833333336</v></c><c r="C2" t="str"><v>Word</v></c></row>"#
        );
        let now = cells(&[&["5", "x", "6", "5"], &["7", "8", "Text"]]);
        let mut t = Trial::new(
            ("a.xlsx", book(&[("Data", &now)])),
            ("b.xlsx", book(&[("Data", &then)])),
        );
        let found = t.compare();
        let stops: Vec<_> = listed(&found).into_iter().filter(|(_, stop)| stop.is_some()).collect();
        let value = |cell: &str| (cell.to_owned(), Some("value"));
        assert_eq!(stops, [value("Data!B1"), value("Data!D1")]);
        t.ask("table.change", json!({"operation":"putBack","all":true}))
            .unwrap();
        assert_eq!(t.cell("Data", 1, 1).0, "4.6");
        assert_eq!(t.cell("Data", 1, 2).0, "x");
        assert_eq!(t.cell("Data", 1, 4).0, "5");
        assert_eq!(t.cell("Data", 1, 3), ("0.3".into(), Some("CUBEVALUE(A1)".into())));
        assert_eq!(t.cell("Data", 2, 1).0, "2024-01-05T10:30:00");
        assert_eq!(t.cell("Data", 2, 2).0, "45296.5208333333");
        assert_eq!(t.cell("Data", 2, 3).0, "Word");
        t.untouched();
    }

    #[test]
    fn a_text_file_marks_formulas_it_cannot_calculate_and_reads_numbers_as_numbers() {
        let then = cells(&[
            &["2", "CUBEVALUE(A1)|44"],
            &["3", "A2*2|6"],
            &["4", "GETPIVOTDATA(A1)|1"],
        ]);
        let mut t = Trial::new(
            ("a.csv", b"9,1\n3,1\n4,1\n".to_vec()),
            ("b.xlsx", book(&[("Data", &then)])),
        );
        let found = t.compare();
        let stops: Vec<_> = listed(&found).into_iter().map(|(_, stop)| stop).collect();
        assert_eq!(stops, [None, Some("unread"), None, Some("unread")]);
        t.ask("table.change", json!({"operation":"putBack","all":true}))
            .unwrap();
        assert_eq!(t.cell("", 1, 1).0, "2");
        assert_eq!(t.cell("", 2, 2).0, "6");

        let now = cells(&[
            &["Cost", "Code"],
            &["5", "x"],
            &["6", "y"],
            &["1234.5", "z"],
            &["7", "z"],
        ]);
        let then = "Cost,Code\n\"1,234.50\",1e5\n1e5,y\n\"1,234.50\",z\n\"1,234\",z\n";
        let mut t = Trial::new(
            ("a.xlsx", book(&[("Data", &now)])),
            ("Data.csv", then.as_bytes().to_vec()),
        );
        assert_eq!(listed(&t.compare()).len(), 4);
        t.ask("table.change", json!({"operation":"putBack","all":true}))
            .unwrap();
        let out = t.dir.path().join("copy.xlsx");
        t.window
            .run("table.save", &t.now, &json!({"sheet":"Data"}), Some(&out))
            .unwrap();
        let saved = Store::open(File::open(&out).unwrap(), "copy.xlsx", "Data", &Default::default()).unwrap();
        let kind = |r, c| (saved.details(r, c).kind, saved.raw(r, c).to_owned());
        assert_eq!(kind(1, 0), (SheetKind::Number, "1234.5".into()));
        assert_eq!(kind(1, 1), (SheetKind::Text, "1e5".into()));
        assert_eq!(kind(2, 0), (SheetKind::Number, "100000".into()));
        // It could be 1.234 as well.
        assert_eq!(kind(4, 0), (SheetKind::Text, "1,234".into()));
        t.untouched();
    }

    #[test]
    fn an_earlier_formula_that_is_not_calculated_here_keeps_its_result() {
        let then = cells(&[&["2", "CUBEVALUE(A1)|44"], &["7", "A2|7"]]);
        let now = cells(&[&["2", "3"], &["7", "A2|7"]]);
        let mut t = Trial::new(
            ("a.xlsx", book(&[("Data", &now)])),
            ("b.xlsx", book(&[("Data", &then)])),
        );
        assert_eq!(listed(&t.compare()), [("Data!B1".into(), None)]);
        t.ask("table.change", json!({"operation":"putBack","all":true}))
            .unwrap();
        assert_eq!(t.cell("Data", 1, 2), ("44".into(), Some("CUBEVALUE(A1)".into())));
    }
}
