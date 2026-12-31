//! The results of the whole workbook before it is saved. A formula on one sheet often reads another one, so a result is
//! only written when everything it counts on is certain. All others keep the saved result and are counted.
use super::*;
use crate::workbook::tables::Table;
use reach::{reached, Formula, Spot};

/// Cells that all formulas may read together, for the check of the saved results and for the new ones.
const READS: usize = 8_000_000;
/// The most that a single one may read.
const ONE: usize = 2_100_000;
const SHEETS: usize = 64;
const ROUNDS: usize = 64;

pub(in super::super) struct Settled {
    /// By the name of the sheet in the file.
    pub results: BTreeMap<String, HashMap<Coord, Data>>,
    pub pending: usize,
}
/// Formulas that gave their saved result from the cells of the file, with what they give exactly. By the sheet in small
/// letters. All others keep the saved result.
pub(in super::super) type Sure = HashMap<String, HashMap<Coord, Data>>;
pub(in super::super) struct Known<'a> {
    pub edits: &'a BTreeMap<String, BTreeMap<Coord, Edit>>,
    /// The parts of the file with moved rows and columns, before a cell changed.
    pub before: &'a HashMap<String, String>,
    /// What `origin` found, when rows or columns moved.
    pub origin: Option<&'a Sure>,
    /// What a typed formula gave, with the cells it fills.
    pub typed: &'a HashMap<String, HashMap<Coord, Data>>,
    /// The results that a sheet has by now, where they are others than in the file.
    pub written: &'a HashMap<String, HashMap<Coord, Data>>,
    /// The rows that are hidden once all steps are done, on each sheet where that changes.
    pub hidden: &'a Hidden,
}
/// A table with the sheet it is on.
type Tables = HashMap<String, (String, Table)>;
/// The tables of a sheet. One that can't be read has no name here, so a formula with it keeps its result.
fn tables_of(
    book: &mut Book,
    before: &HashMap<String, String>,
    path: &str,
    sheet: &str,
    values: &mut Values,
    out: &mut Tables,
) {
    let Ok((_, rels)) = attach::beside_sheet(book, before, path) else {
        return;
    };
    let Ok(doc) = tree(&rels) else { return };
    let mut unread = false;
    for rel in doc.root_element().kids("Relationship").take(500) {
        let target = rel
            .at("Target")
            .filter(|_| rel.at("Type").is_some_and(|t| t.ends_with("/table")));
        let Some(target) = target else { continue };
        let part = attach::full(target).and_then(|t| metadata::part(book, before, &t));
        let table = part
            .as_deref()
            .map_err(|_| ())
            .and_then(|part| tree(part).map_err(|_| ()));
        let Ok(doc) = table else {
            unread = true;
            continue;
        };
        values.filters.extend(filter_rows(doc.root_element()));
        if let Some(table) = Table::read(doc.root_element()) {
            out.insert(table.name.to_uppercase(), (sheet.to_owned(), table));
        }
    }
    // Every table was looked at, so their filters are known.
    values.unsure &= unread;
}
/// A formula with cells in place of `Sales[Price]` and `Sales[[#This Row],[Price]]`. It is only calculated and never
/// written. All other ways to name a part of a table stay, and such a formula keeps its result.
fn with_cells(formula: &str, at: Coord, sheet: &str, tables: &Tables) -> String {
    let bytes = formula.as_bytes();
    let part = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'\\') || !b.is_ascii();
    let mut out = String::new();
    let (mut i, mut last, mut quote) = (0, 0, None);
    while i < bytes.len() {
        match (quote, bytes[i]) {
            (Some(q), b) => quote = (q != b).then_some(q),
            (None, b @ (b'"' | b'\'')) => quote = Some(b),
            (None, b'[') => {
                let Ok(end) = rename::bracket(bytes, i) else {
                    return formula.to_owned();
                };
                let start = bytes[..i].iter().rposition(|b| !part(*b)).map_or(0, |n| n + 1);
                if let Some(cells) = cells_of(&formula[start..i], &formula[i + 1..end - 1], at, sheet, tables) {
                    out.push_str(&formula[last..start]);
                    out.push_str(&cells);
                    last = end;
                }
                i = end;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    out + &formula[last..]
}
fn cells_of(name: &str, inner: &str, at: Coord, sheet: &str, tables: &Tables) -> Option<String> {
    let (home, table) = tables.get(&name.to_uppercase())?;
    let same_row = inner.strip_prefix("[#This Row],[").and_then(|s| s.strip_suffix(']'));
    let column = same_row.unwrap_or(inner);
    if column.contains(['[', ']', '#', '\'', '@']) {
        return None;
    }
    let low = column.to_lowercase();
    let c = table.area[1] + table.columns.iter().position(|n| n.to_lowercase() == low)?;
    let letters = crate::ooxml::column(c - 1);
    let [first, last] = table.body();
    let home = format!("'{}'!", home.replace('\'', "''"));
    match same_row {
        Some(_) => (home == format!("'{}'!", sheet.replace('\'', "''")) && (first..=last).contains(&at.0))
            .then(|| format!("{home}${letters}${}", at.0)),
        None => (first <= last).then(|| format!("{home}${letters}${first}:${letters}${last}")),
    }
}
impl Page<'_> {
    /// What a formula gives that fills several cells, or nothing when it can't be told or has another size.
    fn array(&mut self, (at, end, formula): &(Coord, Coord, String)) -> Option<Vec<(Coord, Data)>> {
        if formula.len() > LONGEST {
            return None;
        }
        self.remaining = self.remaining.checked_sub(reach::effort(formula))?;
        self.visiting.insert(*at);
        let old = (self.at, self.ranges);
        (self.at, self.ranges) = (*at, Ranges::Whole);
        let found = self.parse(formula);
        (self.at, self.ranges) = old;
        self.visiting.remove(at);
        let input = found.ok().filter(|i| i.blanks == 0)?;
        let width = end.1 + 1 - at.1;
        if input.width != width || input.height() != end.0 + 1 - at.0 {
            return None;
        }
        let cell = |(i, v)| {
            (
                (at.0 + i / width, at.1 + i % width),
                if v == Data::Empty { Data::Num(0.) } else { v },
            )
        };
        Some(input.items.into_iter().enumerate().map(cell).collect())
    }
}
/// All sheets of a workbook with their formulas as cells, and what the names stand for on each of them.
pub(super) struct Whole {
    pub sheets: HashMap<String, Values>,
    pub names: solve::Names,
    tabs: Vec<String>,
}
/// Nothing when the workbook is too large for this. `changed` has the parts that are no longer those of the file.
pub(super) fn whole(book: &mut Book, index: &str, changed: &HashMap<String, String>) -> Result<Option<Whole>> {
    let strings = import_strings(book)?;
    let late = book.late;
    let list = book.sheets.clone();
    if list.len() > SHEETS {
        return Ok(None);
    }
    let mut budget = SIZE;
    let mut all = HashMap::new();
    let mut tabs = vec![];
    let mut tables = Tables::new();
    for (info, path) in list {
        let own;
        let xml = match changed.get(&path) {
            Some(text) => text,
            None => {
                own = read_text(book, &path)?;
                &own
            }
        };
        let Some(left) = budget.checked_sub(xml.len()) else {
            return Ok(None);
        };
        budget = left;
        // A sheet with a single chart has no cells.
        if let Ok(mut values) = read(xml, &strings, late) {
            if values.wide {
                return Ok(None);
            }
            tables_of(book, changed, &path, &info.name, &mut values, &mut tables);
            all.insert(info.name.to_ascii_lowercase(), values);
            tabs.push(info.name);
        }
    }
    let own = tabs
        .iter()
        .map(|name| Ok((name.to_ascii_lowercase(), names(index, Some(name))?)));
    let names = own.collect::<Result<_>>()?;
    for name in &tabs {
        let values = all.get_mut(&name.to_ascii_lowercase()).ok_or_else(missing)?;
        for (at, formula) in &mut values.formulas {
            *formula = with_cells(formula, *at, name, &tables);
        }
        for (at, _, formula) in &mut values.arrays {
            *formula = with_cells(formula, *at, name, &tables);
        }
    }
    Ok(Some(Whole {
        sheets: all,
        names,
        tabs,
    }))
}
impl Whole {
    fn sheet(&self, tab: usize) -> (String, &Values) {
        let key = self.tabs[tab].to_ascii_lowercase();
        let values = &self.sheets[&key];
        (key, values)
    }
    /// All formulas with the cells they use, from the top of each sheet. `hidden` has the rows that steps leave hidden.
    fn formulas(&self, hidden: &Hidden) -> Vec<Formula> {
        let folded = self.tabs.iter().enumerate().filter_map(|(tab, name)| {
            let rows = self.sheet(tab).1.hidden.symmetric_difference(hidden.get(name)?);
            Some((tab, rows.copied().collect()))
        });
        let folded = folded.collect();
        let place = |tab| {
            let (key, values) = self.sheet(tab);
            (key, (tab, values.last_row, values.last_col))
        };
        let places: HashMap<_, _> = (0..self.tabs.len()).map(place).collect();
        let mut out = vec![];
        for tab in 0..self.tabs.len() {
            let (key, values) = self.sheet(tab);
            let single = values.formulas.iter().map(|(at, text)| (*at, *at, text.as_str()));
            let filling = values.arrays.iter().map(|(at, end, text)| (*at, *end, text.as_str()));
            let mut list: Vec<_> = single.chain(filling).collect();
            list.sort_unstable();
            let names = &self.names[&key];
            out.extend(list.into_iter().map(|f| {
                let mut formula = Formula::new(f, tab, names, &places);
                formula.reopen(f.2, &folded);
                formula
            }));
        }
        out
    }
    /// Calculates each of these formulas from the saved results of all other cells, and keeps what gives its own.
    fn check(&self, formulas: &[&Formula], late: bool) -> Sure {
        let none = BTreeMap::new();
        let mut reads = READS;
        let mut out = Sure::new();
        for own in formulas.chunk_by(|a, b| a.fills.0 == b.fills.0) {
            let (key, values) = self.sheet(own[0].fills.0);
            let name = &self.tabs[own[0].fills.0];
            let arrays: HashMap<_, _> = values.arrays.iter().map(|array| (array.0, array)).collect();
            let mut page = Page::new(values, &none, &self.sheets, name, &self.names[&key], late);
            page.saved = true;
            let sure = out.entry(key).or_default();
            for formula in own {
                let start = reads.min(ONE);
                (page.remaining, page.text_left) = (start, SIZE);
                let found = match arrays.get(&formula.at) {
                    Some(array) => page.array(array),
                    None => page.typed_cell("", formula.at).ok().map(|v| vec![(formula.at, v)]),
                };
                reads -= start - page.remaining;
                let same = |(at, v): &(Coord, Data)| values.cells.get(at).is_some_and(|s| v.same(s));
                sure.extend(found.filter(|cells| cells.iter().all(same)).into_iter().flatten());
            }
        }
        out
    }
}
/// The formulas that can be calculated within the limit. When it isn't enough for all, only the short ones are, so that
/// nobody waits long for a copy that still needs Excel.
fn affordable(mut formulas: Vec<&Formula>) -> Vec<&Formula> {
    let all = formulas.iter().fold(0usize, |sum, f| sum.saturating_add(f.cost));
    if all > READS {
        formulas.sort_by_key(|f| f.cost);
        let mut left = READS / 4;
        let mut fits = |f: &&Formula| left.checked_sub(f.cost).map(|n| left = n).is_some();
        let count = formulas.iter().take_while(|f| fits(f)).count();
        formulas.truncate(count);
        formulas.sort_by_key(|f| (f.fills.0, f.at));
    }
    formulas
}
/// Which formulas are known here, for a copy with moved rows or columns. They are checked with the cells of the file, and
/// listed by the place that they have now. Nothing when the workbook is too large for this.
pub(in super::super) fn origin(book: &mut Book, index: &str, moves: &[(String, Vec<Change>)]) -> Result<Option<Sure>> {
    let Some(mut whole) = whole(book, index, &HashMap::new())? else {
        return Ok(None);
    };
    solve::supply(book, &HashMap::new(), &mut whole);
    let formulas = whole.formulas(&Hidden::new());
    let mut sure = whole.check(&affordable(formulas.iter().collect()), book.late);
    for (name, changes) in moves {
        let Some(own) = sure.get_mut(&name.to_ascii_lowercase()) else {
            continue;
        };
        for change in changes {
            let mut moved = HashMap::with_capacity(own.len());
            for ((row, column), value) in own.drain() {
                let place = if change.row { row } else { column };
                if let Some(place) = change.remap(place)? {
                    moved.insert(if change.row { (place, column) } else { (row, place) }, value);
                }
            }
            *own = moved;
        }
    }
    Ok(Some(sure))
}
/// Nothing when the workbook is too large for this.
pub(in super::super) fn settle(book: &mut Book, index: &str, known: &Known) -> Result<Option<Settled>> {
    let Some(mut whole) = whole(book, index, known.before)? else {
        return Ok(None);
    };
    // What the file has no result for gets one from its cells, and then counts like a saved one.
    solve::supply(book, known.before, &mut whole);
    let late = book.late;
    let formulas = whole.formulas(known.hidden);
    // Cells with a new value, and those whose value nobody knows.
    let mut changed: Vec<Spot> = vec![];
    for (tab, name) in whole.tabs.iter().enumerate() {
        let (_, values) = whole.sheet(tab);
        let edits = known.edits.get(name).into_iter().flatten();
        let edits = edits.filter(|(_, e)| e.kind.is_some()).map(|(at, _)| *at);
        let typed = known.typed.get(name).into_iter().flatten().map(|(at, _)| *at);
        let inside: HashSet<_> = values.arrays.iter().flat_map(|a| cells(a.0, a.1)).collect();
        let odd = values.blocked.iter().filter(|at| !inside.contains(at)).copied();
        changed.extend(edits.chain(typed).chain(odd).map(|(r, c)| (tab, [r, c, r, c])));
    }
    let empty = |f: &&Formula| {
        let (tab, [a, b, c, d]) = f.fills;
        let (_, values) = whole.sheet(tab);
        cells((a, b), (c, d)).any(|at| !values.cells.contains_key(&at))
    };
    changed.extend(formulas.iter().filter(empty).map(|f| f.fills));
    let reached = match known.origin {
        // A formula with whole columns looks the same after a row went away, and gives something else.
        Some(_) => vec![true; formulas.len()],
        None => reached(&formulas, changed),
    };
    let mut settled = Sure::new();
    let mut again = vec![];
    for (formula, reached) in formulas.iter().zip(reached) {
        if reached {
            again.push(formula);
            continue;
        }
        let (tab, [a, b, c, d]) = formula.fills;
        let (key, values) = whole.sheet(tab);
        let saved = cells((a, b), (c, d)).filter_map(|at| Some((at, values.cells.get(&at)?.clone())));
        settled.entry(key).or_default().extend(saved);
    }
    // The saved results are only replaced where the same formula gives them from the same cells.
    let again = affordable(again);
    let own;
    let sure = match known.origin {
        Some(sure) => sure,
        None => {
            own = whole.check(&again, late);
            &own
        }
    };
    let open: HashSet<(usize, Coord)> = again.iter().map(|f| (f.fills.0, f.at)).collect();
    drop(again);
    let Whole {
        sheets: mut all,
        names,
        tabs,
    } = whole;
    for (tab, name) in tabs.iter().enumerate() {
        let key = name.to_ascii_lowercase();
        let values = all.get_mut(&key).ok_or_else(missing)?;
        let done = settled.entry(key.clone()).or_default();
        let sure = sure.get(&key);
        let known_here = |at: &Coord| open.contains(&(tab, *at)) && sure.is_some_and(|s| s.contains_key(at));
        let unknown = values
            .formulas
            .keys()
            .filter(|at| !known_here(at) && !done.contains_key(at));
        let unknown = unknown.copied().collect();
        block(values, unknown);
        values.arrays.retain(|(at, ..)| known_here(at));
        values.sure = sure.cloned().unwrap_or_default();
        if let Some(rows) = known.hidden.get(name) {
            values.hidden.clone_from(rows);
        }
        for (at, e) in known.edits.get(name).into_iter().flatten() {
            let Some(kind) = e.kind.as_deref() else { continue };
            values.formulas.remove(at);
            values.blocked.remove(at);
            values.single.remove(at);
            values.subtotals.remove(at);
            if part_sum(e) {
                values.subtotals.insert(*at);
            }
            done.remove(at);
            values.last_row = values.last_row.max(at.0);
            values.last_col = values.last_col.max(at.1);
            if kind == "formula" {
                let text = e.value.trim().strip_prefix('=').ok_or_else(bad)?;
                values.formulas.insert(*at, text.to_owned());
                values.cells.remove(at);
            } else {
                values.cells.insert(*at, Data::raw(kind, &e.value, late)?);
            }
        }
        for (at, value) in known.typed.get(name).into_iter().flatten() {
            if values.formulas.contains_key(at) {
                done.insert(*at, value.clone());
            } else {
                values.cells.insert(*at, value.clone());
            }
        }
    }
    let none = BTreeMap::new();
    let mut reads = READS;
    for round in 0..ROUNDS {
        let mut found = vec![];
        for name in &tabs {
            let key = name.to_ascii_lowercase();
            let values = &all[&key];
            let done = &settled[&key];
            let mut open: Vec<_> = values.formulas.keys().filter(|at| !done.contains_key(at)).collect();
            let filling: Vec<_> = values.arrays.iter().filter(|a| !done.contains_key(&a.0)).collect();
            if open.is_empty() && filling.is_empty() || reads == 0 {
                continue;
            }
            // From the top, so that a running total finds the one above it, and then from the end.
            open.sort_unstable();
            if round % 2 == 1 {
                open.reverse();
            }
            let mut page = Page::new(values, &none, &all, name, &names[&key], late);
            page.settled = Some(&settled);
            page.remaining = reads;
            for at in open {
                let _ = page.typed_cell("", *at);
            }
            for array in filling {
                let cells = page.array(array).into_iter().flatten();
                let cells: Vec<_> = cells.map(|(at, v)| (at, values.kept(at, v))).collect();
                page.computed.extend(cells);
            }
            reads = page.remaining;
            if !page.computed.is_empty() {
                found.push((key, page.computed));
            }
        }
        if found.is_empty() {
            break;
        }
        for (key, new) in found {
            settled.entry(key).or_default().extend(new);
        }
    }
    let mut out = Settled {
        results: BTreeMap::new(),
        pending: 0,
    };
    for name in tabs {
        let key = name.to_ascii_lowercase();
        let (values, mut done) = (&all[&key], settled.remove(&key).unwrap_or_default());
        done.retain(|at, _| values.formulas.contains_key(at) || values.blocked.contains(at));
        let mut formulas = values.formulas.keys().chain(values.blocked.difference(&values.filled));
        out.pending += formulas.by_ref().filter(|at| !done.contains_key(at)).count();
        // What stands in the file already is not written again.
        let written = known.written.get(&name);
        let saved = |at: &Coord| values.cells.get(at).filter(|_| !values.solved.cells.contains_key(at));
        done.retain(|at, v| written.and_then(|w| w.get(at)).or(saved(at)) != Some(v));
        if !done.is_empty() {
            out.results.insert(name, done);
        }
    }
    Ok(Some(out))
}
fn cells(from: Coord, to: Coord) -> impl Iterator<Item = Coord> {
    (from.0..=to.0).flat_map(move |r| (from.1..=to.1).map(move |c| (r, c)))
}
