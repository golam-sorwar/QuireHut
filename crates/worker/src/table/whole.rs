//! What is asked of the whole workbook: which formulas use a cell, what a formula reads, and what each column holds.
//! The work is done in short pages, so the grid stays in use and a search can be stopped. The open sheet is there
//! already. The others are read one at a time, and only one of them is kept.
use super::*;
use ff_convert::workbook::store::one_cell;
use ff_core::SheetKind;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, Instant};

/// How long one page may take.
const PAGE: Duration = Duration::from_millis(80);
/// Formulas of one sheet that are looked at. A sheet with more says so.
const FORMULAS: usize = 5_000_000;
/// Cells of one sheet whose columns are checked. One value in the last corner of a sheet makes it billions.
const CELLS: usize = 100_000_000;
/// Cells that one formula may read to be explained.
const INPUTS: usize = 500;
/// The change they belong to, the sheet, the places of its formulas, and whether these are all.
type Formulas = (u64, String, Vec<(u32, u32)>, bool);

#[derive(Default)]
pub(super) struct Whole {
    beside: Option<(u64, String, Store)>,
    formulas: Option<Formulas>,
    column: Option<Column>,
    /// The last row of a sheet with something in it.
    extent: Option<(u64, String, usize)>,
}
/// A sheet by the name in the file, the name it is shown with, and whether it is hidden.
pub(super) struct Tab {
    pub source: String,
    pub name: String,
    pub hidden: bool,
}
/// What was found in the part of a column that is read.
#[derive(Default)]
struct Column {
    at: (u64, usize, usize),
    next: usize,
    seen: Vec<(u64, u32)>,
    counts: BTreeMap<&'static str, usize>,
    found: BTreeMap<&'static str, (usize, usize)>,
    low: Option<f64>,
    high: Option<f64>,
    sum: f64,
}
impl Column {
    fn count(&mut self, what: &'static str) {
        *self.counts.entry(what).or_default() += 1;
    }
    /// Keeps the first place, and how many there are.
    fn note(&mut self, what: &'static str, row: usize) {
        self.found.entry(what).or_insert((row, 0)).1 += 1;
    }
    fn of(&self, what: &str) -> usize {
        self.counts.get(what).copied().unwrap_or(0)
    }
    fn read(&mut self, s: &Store, r: usize, c: usize) {
        let row = s.source_row(r);
        // A text file without changes has no formulas and no looks, and it can be very long.
        let plain = s.sheet().delimiter.is_some() && s.changed(r, c).is_none() && s.filled(r, c).is_none();
        let (kind, raw, formula, doubtful) = if plain {
            (s.cell_kind(r, c), Cow::Borrowed(s.raw(r, c)), false, false)
        } else {
            let cell = s.details(r, c);
            (cell.kind, Cow::Owned(cell.raw), cell.formula.is_some(), cell.doubtful)
        };
        if formula {
            self.count("formulas");
            if doubtful || raw.is_empty() && kind != SheetKind::Text {
                return self.note("doubtful", row);
            }
            if raw.is_empty() {
                return self.note("blankResult", row);
            }
        } else if raw.is_empty() {
            return self.note("empty", row);
        } else {
            self.note("typed", row);
        }
        let mut hash = DefaultHasher::new();
        let tag = match kind {
            SheetKind::Number => "numbers",
            SheetKind::Date => "dates",
            SheetKind::Boolean => "booleans",
            SheetKind::Text => "text",
            SheetKind::Error => return self.note("errors", row),
        };
        (tag, raw.as_ref()).hash(&mut hash);
        self.seen.push((hash.finish(), r as u32));
        self.count(tag);
        match kind {
            SheetKind::Number => {
                if let Some(n) = number(&raw) {
                    self.low = Some(self.low.map_or(n, |m| m.min(n)));
                    self.high = Some(self.high.map_or(n, |m| m.max(n)));
                    self.sum += n;
                }
            }
            SheetKind::Text if !formula => {
                let word = raw.trim();
                if word.len() != raw.len() {
                    self.note("spaces", row);
                }
                let digits = word.bytes().all(|b| b.is_ascii_digit());
                if word.len() > 1 && word.starts_with('0') && digits {
                    self.note("codes", row);
                } else if word.len() < 16 && number(word).is_some() {
                    self.note("textNumbers", row);
                }
            }
            _ => {}
        }
    }
    fn finish(mut self, s: &Store, c: usize) -> Value {
        let (all, mut distinct) = (self.seen.len(), 0);
        self.seen.sort_unstable();
        let mut again = None;
        for same in self.seen.chunk_by(|a, b| a.0 == b.0) {
            distinct += 1;
            // They are in the order of their rows.
            if let Some(second) = same.get(1) {
                again = Some(again.map_or(second.1, |row: u32| row.min(second.1)));
            }
        }
        if let Some(row) = again {
            self.found
                .insert("repeats", (s.source_row(row as usize), all - distinct));
        }
        let (formulas, numbers) = (self.of("formulas"), self.of("numbers"));
        // A few typed values among many formulas are worth a look. A column of values is not.
        if self
            .found
            .get("typed")
            .is_some_and(|t| formulas < 5 || t.1 * 10 > formulas)
        {
            self.found.remove("typed");
        }
        // In a text file the whole column is read as text on purpose, unless it has numbers too.
        if numbers == 0 && s.sheet().delimiter.is_some() {
            self.found.remove("textNumbers");
        }
        let name = s.value(s.heading(), c);
        let end = name.floor_char_boundary(name.len().min(128));
        let found: BTreeMap<_, _> = self
            .found
            .iter()
            .map(|(what, (row, count))| (*what, json!({"row":row,"count":count})))
            .collect();
        json!({"column":c + 1,"name":name[..end],"hidden":s.hidden_columns().contains(&(c + 1)),
            "filled":all + self.found.get("errors").map_or(0, |f| f.1),"distinct":distinct,"formulas":formulas,"numbers":numbers,
            "text":self.of("text"),"dates":self.of("dates"),"booleans":self.of("booleans"),
            "min":self.low,"max":self.high,"average":(numbers > 0).then_some(self.sum / numbers as f64),"found":found})
    }
}

impl Whole {
    /// Forgets a sheet that is no longer needed, so that it does not stay in memory.
    fn rest(&mut self) {
        *self = Self::default();
    }
    /// The open sheet, or the one that is read beside it.
    fn sheet<'a>(&'a mut self, a: &'a Active, book: &changes::Book, input: &Input, name: &str) -> Result<&'a Store> {
        if name == a.store.source_name() {
            return Ok(&a.store);
        }
        let known = |(revision, sheet, _): &(u64, String, Store)| *revision == book.revision() && sheet == name;
        if !self.beside.as_ref().is_some_and(known) {
            self.beside = None;
            self.beside = Some((book.revision(), name.to_owned(), book.other(input, name, &a.options)?));
        }
        self.beside.as_ref().map(|b| &b.2).ok_or_else(bad)
    }
    /// The next formulas that use one cell of the open sheet.
    pub(super) fn uses(&mut self, a: &Active, book: &changes::Book, input: &Input, p: &Value) -> Result<Value> {
        let address = p["address"].as_str().ok_or_else(bad)?;
        one_cell(address)?;
        let tabs = book.tabs(a);
        let at = |key: &str| p[key].as_u64().and_then(|n| usize::try_from(n).ok()).ok_or_else(bad);
        let (index, mut after) = (at("sheet")?, at("after")?);
        let tab = tabs.get(index).ok_or_else(bad)?;
        let target = a.store.source_name().to_lowercase();
        let goes_on = (index + 1 < tabs.len()).then(|| json!({"sheet":index + 1,"after":0}));
        let known = |f: &Formulas| f.0 == book.revision() && f.1 == tab.source;
        let (at, cells, whole) = match self.formulas.take().filter(known) {
            Some((_, _, cells, whole)) => (book.revision(), cells, whole),
            // A place in a list that is gone says nothing.
            None if after != 0 => return Err(FfError::invalid("The workbook changed. Check this cell again.")),
            None => match self.sheet(a, book, input, &tab.source) {
                Ok(store) => {
                    let (cells, whole) = store.formula_cells(FORMULAS);
                    (book.revision(), cells, whole)
                }
                Err(_) => {
                    self.beside = None;
                    return Ok(json!({"hits":[],"sheet":tab.source,"checked":0,"total":0,"skipped":0,
                        "unread":true,"sheets":tabs.len(),"next":goes_on}));
                }
            },
        };
        let moved = book.moved();
        let store = self.sheet(a, book, input, &tab.source)?;
        let (start, mut skipped, mut hits) = (Instant::now(), 0, vec![]);
        while after < cells.len() && hits.len() < 500 {
            let cell = cells[after];
            after += 1;
            match store.uses(cell, &target, address, moved)? {
                Some(true) => {
                    let letters = ff_convert::ooxml::column(cell.1 as usize);
                    hits.push(format!("{letters}{}", store.source_row(cell.0 as usize)));
                }
                Some(false) => {}
                None => skipped += 1,
            }
            if after % 64 == 0 && start.elapsed() >= PAGE {
                break;
            }
        }
        let total = cells.len();
        let next = if after < total {
            self.formulas = Some((at, tab.source.clone(), cells, whole));
            Some(json!({"sheet":index,"after":after}))
        } else {
            goes_on
        };
        if next.is_none() {
            self.rest();
        }
        Ok(
            json!({"hits":hits,"sheet":tab.source,"checked":after,"total":total,"skipped":skipped,
            "limited":!whole,"sheets":tabs.len(),"next":next}),
        )
    }
    /// The values that a formula reads, also from other sheets and from cells that are hidden.
    pub(super) fn inputs(&mut self, a: &Active, book: &changes::Book, input: &Input, p: &Value) -> Result<Value> {
        #[derive(Deserialize)]
        struct Wanted {
            sheet: String,
            area: [usize; 4],
        }
        let wanted: Vec<Wanted> = serde_json::from_value(p.clone()).map_err(|_| bad())?;
        let (mut left, mut out) = (INPUTS, vec![]);
        for Wanted { sheet, area } in &wanted {
            let [top, first, bottom, last] = *area;
            let cells = (bottom + 1)
                .saturating_sub(top)
                .saturating_mul((last + 1).saturating_sub(first));
            left = left
                .checked_sub(cells)
                .filter(|_| top > 0 && first > 0 && cells > 0)
                .ok_or_else(|| FfError::invalid(format!("Steps are available for up to {INPUTS} input cells.")))?;
            let store = self.sheet(a, book, input, sheet)?;
            let mut list = vec![];
            let mut bytes = 0;
            for row in top..=bottom {
                let r = store.source_index(row);
                for c in first - 1..last {
                    let cell = r.filter(|_| c < store.columns()).map(|r| store.details(r, c));
                    bytes += cell.as_ref().map_or(0, |c| c.raw.len());
                    if bytes > 200_000 {
                        return Err(FfError::invalid("The inputs have too much text to show steps."));
                    }
                    list.push(cell.map_or(json!(["text", "", false]), |c| json!([c.kind, c.raw, c.doubtful])));
                }
            }
            out.push(list);
        }
        Ok(json!({"values":out}))
    }
    /// The next columns of the workbook with what they hold. Rows and columns that are hidden count too.
    pub(super) fn audit(&mut self, a: &Active, book: &changes::Book, input: &Input, p: &Value) -> Result<Value> {
        let tabs = book.tabs(a);
        let at = |key: &str| p[key].as_u64().and_then(|n| usize::try_from(n).ok()).ok_or_else(bad);
        let (index, mut c, row) = (at("sheet")?, at("column")?, at("row")?);
        let tab = tabs.get(index).ok_or_else(bad)?;
        let now = book.revision();
        let part = self
            .column
            .take()
            .filter(|p| p.at == (now, index, c) && p.next == row && row > 0);
        if row > 0 && part.is_none() {
            return Err(FfError::invalid("The workbook changed. Check it again."));
        }
        let goes_on = (index + 1 < tabs.len()).then(|| json!({"sheet":index + 1,"column":0,"row":0}));
        let mut reply =
            json!({"sheet":tab.source,"name":tab.name,"hidden":tab.hidden,"index":index,"sheets":tabs.len()});
        let extent = self
            .extent
            .take()
            .filter(|e| e.0 == now && e.1 == tab.source)
            .map(|e| e.2);
        let Ok(store) = self.sheet(a, book, input, &tab.source) else {
            self.beside = None;
            reply["unread"] = json!(true);
            reply["next"] = json!(goes_on);
            return Ok(reply);
        };
        let columns = store.columns();
        let end = extent.unwrap_or_else(|| {
            let filled = |r: &usize| (0..columns).any(|c| !store.raw(*r, c).is_empty());
            (0..store.rows()).rev().find(filled).map_or(0, |r| r + 1)
        });
        let first = (store.heading() + 1).min(end);
        let all = columns;
        let columns = all.min((CELLS / (end - first).max(1)).max(1));
        reply["rows"] = json!(end - first);
        reply["columns"] = json!(all);
        reply["checkedColumns"] = json!(columns);
        reply["hiddenRows"] = json!(store.hidden_rows().len());
        reply["heading"] = json!(store.source_row(store.heading()));
        reply["protected"] = json!(store.protected());
        let start = Instant::now();
        let (mut done, mut part, mut bytes) = (vec![], part, 0);
        let mut left = None;
        while c < columns && first < end && bytes < 300_000 {
            let mut own = part.take().unwrap_or_else(|| Column {
                at: (now, index, c),
                next: first,
                ..Default::default()
            });
            while own.next < end {
                own.read(store, own.next, c);
                own.next += 1;
                if own.next % 256 == 0 && start.elapsed() >= PAGE {
                    break;
                }
            }
            if own.next < end {
                left = Some(own);
                break;
            }
            let said = own.finish(store, c);
            bytes += 600;
            done.push(said);
            c += 1;
            if start.elapsed() >= PAGE {
                break;
            }
        }
        reply["done"] = json!(done);
        let more = first < end && c < columns;
        reply["next"] = if more {
            json!({"sheet":index,"column":c,"row":left.as_ref().map_or(0, |l| l.next)})
        } else {
            json!(goes_on)
        };
        self.column = left;
        if more {
            self.extent = Some((now, tab.source.clone(), end));
        } else if goes_on.is_none() {
            self.rest();
        }
        Ok(reply)
    }
}
