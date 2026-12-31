//! The results of the whole workbook before it is saved. A formula on one sheet often reads another one, so a result is
//! only written when everything it counts on is certain. All others keep the saved result and are counted.
use super::*;
use crate::workbook::tables::Table;

/// Cells that all formulas may read together, for the check of the saved results and for the new ones.
const READS: usize = 8_000_000;
const SHEETS: usize = 64;
const ROUNDS: usize = 64;

pub(in super::super) struct Settled {
    /// By the name of the sheet in the file.
    pub results: BTreeMap<String, HashMap<Coord, Data>>,
    pub pending: usize,
}
pub(in super::super) struct Known<'a> {
    pub edits: &'a BTreeMap<String, BTreeMap<Coord, Edit>>,
    /// The parts of the file with moved rows and columns, before a cell changed.
    pub before: &'a HashMap<String, String>,
    /// Formulas that were written anew because their cells moved.
    pub rewritten: &'a HashMap<String, HashSet<Coord>>,
    /// Names that stand for other cells than in the file.
    pub renamed: &'a HashSet<String>,
    /// What a typed formula gave, with the cells it fills.
    pub typed: &'a HashMap<String, HashMap<Coord, Data>>,
}
/// A table with the sheet it is on.
type Tables = HashMap<String, (String, Table)>;
/// The tables of a sheet. One that can't be read has no name here, so a formula with it keeps its result.
fn tables_of(book: &mut Book, before: &HashMap<String, String>, path: &str, sheet: &str, out: &mut Tables) {
    let Ok((_, rels)) = attach::beside_sheet(book, before, path) else {
        return;
    };
    let Ok(doc) = tree(&rels) else { return };
    for rel in doc.root_element().kids("Relationship").take(500) {
        let target = rel
            .at("Target")
            .filter(|_| rel.at("Type").is_some_and(|t| t.ends_with("/table")));
        let part = target.and_then(|t| metadata::part(book, before, &attach::full(t).ok()?).ok());
        let table = part.and_then(|part| Table::read(tree(&part).ok()?.root_element()));
        if let Some(table) = table {
            out.insert(table.name.to_uppercase(), (sheet.to_owned(), table));
        }
    }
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
        if formula.len() > 1024 {
            return None;
        }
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
/// Whether a formula uses one of these names. A name in a text counts too, which only means a second look.
fn uses(formula: &str, names: &HashSet<String>) -> bool {
    let upper = formula.to_uppercase();
    let part = |c: char| !(c.is_alphanumeric() || matches!(c, '_' | '.' | '\\'));
    !names.is_empty() && upper.split(part).any(|word| names.contains(word))
}
/// Nothing when the workbook is too large for this.
pub(in super::super) fn settle(book: &mut Book, index: &str, known: &Known) -> Result<Option<Settled>> {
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
        let xml = match known.before.get(&path) {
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
        if let Ok(values) = read(xml, &strings, late) {
            if values.wide {
                return Ok(None);
            }
            tables_of(book, known.before, &path, &info.name, &mut tables);
            all.insert(info.name.to_ascii_lowercase(), values);
            tabs.push(info.name);
        }
    }
    let own = tabs.iter().map(|name| Ok((name.as_str(), names(index, Some(name))?)));
    let names = own.collect::<Result<HashMap<_, _>>>()?;
    for name in &tabs {
        let values = all.get_mut(&name.to_ascii_lowercase()).ok_or_else(missing)?;
        for (at, formula) in &mut values.formulas {
            *formula = with_cells(formula, *at, name, &tables);
        }
        for (at, _, formula) in &mut values.arrays {
            *formula = with_cells(formula, *at, name, &tables);
        }
    }
    // The saved results are only replaced where the same formula gives them from the same cells.
    let none = BTreeMap::new();
    let mut reads = READS;
    let mut rejected = vec![];
    let mut arrays = vec![];
    for name in &tabs {
        let values = &all[&name.to_ascii_lowercase()];
        let anew = known.rewritten.get(name);
        let mut out = HashSet::new();
        for (at, formula) in &values.formulas {
            if anew.is_some_and(|a| a.contains(at)) || uses(formula, known.renamed) {
                continue;
            }
            let mut page = Page::new(values, &none, &all, name, &names[name.as_str()], late);
            page.saved = true;
            page.remaining = reads.min(page.remaining);
            let start = page.remaining;
            let same = page
                .typed_cell("", *at)
                .is_ok_and(|v| values.cells.get(at).is_some_and(|s| v.same(s)));
            reads -= start - page.remaining;
            if !same {
                out.insert(*at);
            }
        }
        rejected.push(out);
        let sure = values.arrays.iter().filter(|array| {
            let mut page = Page::new(values, &none, &all, name, &names[name.as_str()], late);
            page.saved = true;
            page.remaining = reads.min(page.remaining);
            let start = page.remaining;
            let found = page.array(array);
            reads -= start - page.remaining;
            found.is_some_and(|cells| {
                cells
                    .iter()
                    .all(|(at, v)| values.cells.get(at).is_some_and(|s| v.same(s)))
            })
        });
        arrays.push(sure.cloned().collect::<Vec<_>>());
    }
    let mut settled = HashMap::<String, HashMap<Coord, Data>>::new();
    for (name, out) in tabs.iter().zip(rejected) {
        let key = name.to_ascii_lowercase();
        let values = all.get_mut(&key).ok_or_else(missing)?;
        block(values, out);
        let done = settled.entry(key).or_default();
        for (at, e) in known.edits.get(name).into_iter().flatten() {
            let Some(kind) = e.kind.as_deref() else { continue };
            values.formulas.remove(at);
            values.blocked.remove(at);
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
    let mut reads = READS;
    for _ in 0..ROUNDS {
        let mut found = vec![];
        for (name, arrays) in tabs.iter().zip(&arrays) {
            let key = name.to_ascii_lowercase();
            let values = &all[&key];
            // From the top, so that a running total finds the one above it.
            let mut open: Vec<_> = values
                .formulas
                .keys()
                .filter(|at| !settled[&key].contains_key(at))
                .collect();
            let filling: Vec<_> = arrays.iter().filter(|a| !settled[&key].contains_key(&a.0)).collect();
            if open.is_empty() && filling.is_empty() || reads == 0 {
                continue;
            }
            open.sort_unstable();
            let mut page = Page::new(values, &none, &all, name, &names[name.as_str()], late);
            page.settled = Some(&settled);
            page.remaining = reads;
            for at in open {
                let _ = page.typed_cell("", *at);
            }
            for array in filling {
                let cells = page.array(array);
                page.computed.extend(cells.into_iter().flatten());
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
        if !done.is_empty() {
            out.results.insert(name, done);
        }
    }
    Ok(Some(out))
}
