//! Results for formulas that have none in the file, as some programs write workbooks without calculating them. A result
//! that the file does have is only read here and never replaced.
use super::*;
use std::{
    hash::{BuildHasher, RandomState},
    sync::{Arc, LazyLock, Mutex, PoisonError},
};

/// What the names stand for on each sheet. The names of the sheets are in small letters.
pub(super) type Names = HashMap<String, HashMap<String, String>>;

/// Formulas can need others below them or on another sheet, so the sheets are gone through several times.
const PASSES: usize = 32;
/// Cells that all formulas of a workbook may read together. This takes about two seconds.
const BUDGET: usize = 12_000_000;
/// Workbooks whose results are kept, so that the next sheet, the next change and the copy need not calculate them again.
/// One with moved rows counts as another.
const RECENT: usize = 3;
/// Formulas that stay empty and are named, each with its reason.
const NAMED: usize = 1_000;
const ARRAY: &str = "Data tables and formulas that fill several cells are not calculated here.";

/// What became of the formulas of one sheet that had no result.
#[derive(Clone, Default)]
pub(crate) struct Solved {
    pub cells: BTreeMap<Coord, Data>,
    pub left: BTreeMap<Coord, String>,
    /// How many stay empty, also those that are not named.
    pub empty: usize,
}

/// Adds the missing results to the values of each sheet. The names of the sheets are in small letters.
pub(super) fn all(sheets: &mut HashMap<String, Values>, names: &Names, late: bool, store: Option<&Store>) {
    if sheets.values().all(|v| v.missing.is_empty()) {
        return;
    }
    let mut keys: Vec<String> = sheets.keys().cloned().collect();
    keys.sort_unstable();
    // Only the missing formulas are worked out. A cell with a saved result is a value here.
    let mut own = HashMap::new();
    for (key, values) in sheets.iter_mut() {
        let formula = |at: &Coord| Some((*at, values.formulas.get(at).filter(|f| !f.trim().is_empty())?.clone()));
        let todo = values.missing.iter().filter_map(formula).collect();
        let formulas = std::mem::replace(&mut values.formulas, todo);
        // Nothing is known about any other formula without a value, so it must not pass for an empty cell.
        let open = |at: &&Coord| !values.cells.contains_key(at) && !values.formulas.contains_key(at);
        let others = formulas.keys().chain(&values.blocked).filter(open);
        let blocked: HashSet<_> = others.copied().collect();
        own.insert(key.clone(), (formulas, std::mem::replace(&mut values.blocked, blocked)));
    }
    let (none, no_names) = (BTreeMap::new(), HashMap::new());
    let mut idle = 0;
    let mut budget = BUDGET;
    for pass in 0..PASSES {
        if idle == 2 || pass > 0 && budget == 0 {
            break;
        }
        idle += 1;
        for key in &keys {
            let Some(mut values) = sheets.remove(key) else { continue };
            let mut todo: Vec<Coord> = values.formulas.keys().copied().collect();
            todo.sort_unstable();
            if pass % 2 == 1 {
                todo.reverse();
            }
            let mut page = Page::new(&values, &none, sheets, key, names.get(key).unwrap_or(&no_names), late);
            (page.store, page.remaining) = (store, budget);
            page.away = store.map_or(&[], |s| s.hidden_rows());
            let mut left = BTreeMap::new();
            for at in todo {
                if let Err(why) = page.typed_cell("", at) {
                    left.insert(at, why);
                }
            }
            budget = page.remaining;
            for (at, value) in std::mem::take(&mut page.computed) {
                idle = 0;
                values.formulas.remove(&at);
                values.cells.insert(at, value.clone());
                values.solved.cells.insert(at, value);
            }
            values.solved.left = left.into_iter().map(|(at, why)| (at, reason(why))).collect();
            sheets.insert(key.clone(), values);
        }
    }
    for (key, (formulas, blocked)) in own {
        let Some(values) = sheets.get_mut(&key) else { continue };
        (values.formulas, values.blocked) = (formulas, blocked);
        for at in &values.missing {
            if !values.solved.cells.contains_key(at) {
                values.solved.empty += 1;
                let why = || match values.long.contains(at) {
                    true => reason(large()),
                    false => ARRAY.to_owned(),
                };
                values.solved.left.entry(*at).or_insert_with(why);
            }
        }
        while values.solved.left.len() > NAMED {
            values.solved.left.pop_last();
        }
    }
}
fn reason(why: FfError) -> String {
    let same = |other: FfError| why.to_string() == other.to_string();
    if same(large()) {
        return "It needs too many cells or steps.".to_owned();
    }
    match &why {
        FfError::InvalidRequest { detail } if !same(bad()) => detail.clone(),
        _ => "It uses something that can't be calculated here.".to_owned(),
    }
}
/// By the sheet in small letters.
type Results = Arc<HashMap<String, Solved>>;
static KEPT: Mutex<Vec<(u64, Results)>> = Mutex::new(Vec::new());

/// Which workbook this is, with the sheets that are no longer those of the file.
fn key(book: &Book, changed: &HashMap<String, String>) -> u64 {
    static HASHES: LazyLock<RandomState> = LazyLock::new(RandomState::new);
    let parts = book.sheets.iter().filter_map(|(_, path)| changed.get_key_value(path));
    HASHES.hash_one((book.pack.source, parts.collect::<Vec<_>>()))
}
fn kept(key: u64) -> Option<Results> {
    let list = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    list.iter().find(|(k, _)| *k == key).map(|(_, found)| found.clone())
}
pub(super) fn add(found: &HashMap<String, Solved>, name: &str, values: &mut Values) {
    values.solved = found.get(&name.to_ascii_lowercase()).cloned().unwrap_or_default();
    let cells = values.solved.cells.iter().map(|(at, v)| (*at, v.clone()));
    values.cells.extend(cells);
}
/// Adds the missing results to a workbook as it was read, before any cell changes.
pub(super) fn supply(book: &Book, changed: &HashMap<String, String>, whole: &mut settle::Whole) -> Results {
    if whole.sheets.values().all(|v| v.missing.is_empty()) {
        return Results::default();
    }
    let key = key(book, changed);
    if let Some(found) = kept(key) {
        for (name, values) in &mut whole.sheets {
            add(&found, name, values);
        }
        return found;
    }
    all(&mut whole.sheets, &whole.names, book.late, None);
    let sheets = whole.sheets.iter().map(|(name, v)| (name.clone(), v.solved.clone()));
    let found = Arc::new(sheets.collect::<HashMap<_, _>>());
    let mut list = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    list.truncate(RECENT - 1);
    list.insert(0, (key, found.clone()));
    found
}
/// The results that the file lacks, on all sheets as they are now. None when the workbook is too large for this.
fn found(book: &mut Book, index: &str, changed: &HashMap<String, String>) -> Result<Option<Results>> {
    if let Some(found) = kept(key(book, changed)) {
        return Ok(Some(found));
    }
    let whole = settle::whole(book, index, changed)?;
    Ok(whole.map(|mut whole| supply(book, changed, &mut whole)))
}
/// The same while somebody works in the workbook. Nothing is supplied in one that is too large.
pub(super) fn now(book: &mut Book, index: &str, changed: &HashMap<String, String>) -> Result<Results> {
    Ok(found(book, index, changed)?.unwrap_or_default())
}
/// The same for one sheet of a file that is opened.
pub(super) fn opened(bytes: &[u8], name: &str) -> Result<Option<Solved>> {
    let mut book = Book::open(bytes)?;
    let mut rels = book.pack.rels("").into_values();
    let main = rels.find(|r| r.kind == "officeDocument" && !r.outside);
    let main = main.map_or("xl/workbook.xml".to_owned(), |r| r.target);
    let index = read_text(&mut book, &main)?;
    let found = found(&mut book, &index, &HashMap::new())?;
    Ok(found.map(|found| found.get(&name.to_ascii_lowercase()).cloned().unwrap_or_default()))
}
/// Whether a formula of a sheet stands without a result. This looks at the signs only, as every save asks it.
pub(in super::super) fn lacks(xml: &str) -> bool {
    xml.match_indices("<f").any(|(at, _)| {
        let rest = &xml[at + 2..];
        if !rest.starts_with(['>', ' ', '/']) {
            return false;
        }
        let Some((tag, after)) = rest.split_once('>') else {
            return false;
        };
        let after = if tag.ends_with('/') {
            after
        } else {
            after.split_once("</f>").map_or("", |(_, after)| after)
        };
        let after = after.trim_start();
        !after.starts_with("<v") || after.starts_with("<v/>") || after.starts_with("<v></v>")
    })
}
/// The same for a sheet that is too large to be read as a whole. Only its own cells are known.
pub(super) fn alone(s: &Store, missing: &[(usize, usize)]) -> Solved {
    let Some(layout) = &s.excel else {
        return Solved::default();
    };
    let formula = |&(row, col): &(usize, usize)| Some(((row + 1, col + 1), layout.formula(row, col)?));
    let mut values = Values {
        unsure: unsure(s),
        single: layout.arrays.iter().map(|&(row, col)| (row + 1, col + 1)).collect(),
        missing: missing.iter().map(|&(row, col)| (row + 1, col + 1)).collect(),
        ..Default::default()
    };
    // A cell that an array formula fills has no formula of its own. Without a value it is unknown, not empty.
    if let Some(filled) = layout.filled(200_000) {
        let filled: HashSet<_> = filled.into_iter().collect();
        values.formulas = missing
            .iter()
            .filter(|at| !filled.contains(at))
            .filter_map(formula)
            .collect();
        let unknown = filled.into_iter().filter(|&(row, col)| s.raw(row, col).is_empty());
        values.blocked = unknown.map(|(row, col)| (row + 1, col + 1)).collect();
    }
    let subtotal = |at: &(usize, usize)| {
        let formula = layout.formula(at.0, at.1);
        formula.is_some_and(|f| f.to_ascii_uppercase().contains("SUBTOTAL("))
    };
    let parts = layout.formula_positions(100_000).into_iter().filter(subtotal);
    values.subtotals = parts.map(|(row, col)| (row + 1, col + 1)).collect();
    let key = s.sheet().name.to_ascii_lowercase();
    let mut sheets = HashMap::from([(key.clone(), values)]);
    let names = Names::from([(key.clone(), layout.names.clone())]);
    all(&mut sheets, &names, s.late(), Some(s));
    sheets.remove(&key).map(|v| v.solved).unwrap_or_default()
}
