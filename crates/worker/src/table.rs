//! Worker-local view and sparse changes over the compact store. Every request carries its
//! sheet and view description so that a cold viewer can rebuild the same order.
mod calculated;
mod changes;
mod earlier;
mod figures;
mod held;
mod scan;
mod shape;
mod slices;
mod views;
mod whole;
use ff_convert::workbook::{
    store::Store,
    summary,
    views::{word, Filter, FILTERS, SORTS, VALUES},
};
use ff_core::{protocol::Input, DataImportOptions, FfError, Result, SheetKind};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::{
    borrow::Cow,
    collections::HashSet,
    fs::File,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

const MAX_REPLY: usize = 1_000_000;
fn bad() -> FfError {
    FfError::invalid("Check the sheet, cells and filter.")
}
fn bounded(v: Value) -> Result<Value> {
    ff_convert::data::reconcile::check_message(&v, MAX_REPLY - 512)
        .map_err(|_| FfError::invalid("Select a smaller part of the sheet."))?;
    Ok(v)
}
#[derive(Default)]
pub(crate) struct Window(
    Option<Active>,
    changes::Book,
    PathBuf,
    whole::Whole,
    Option<earlier::Compared>,
);
struct Active {
    source: PathBuf,
    preview: bool,
    sheet: String,
    options: DataImportOptions,
    store: Store,
    query: Option<Query>,
    order: Vec<u32>,
    cols: Vec<usize>,
    heading: usize,
    /// The colours of the rules, for one revision of the workbook.
    tones: std::sync::Mutex<Option<(u64, Tones)>>,
    /// The revision that this file was read at. The page tells its pictures apart by it.
    base: u64,
}
type Tones = BTreeMap<(usize, usize), ff_convert::workbook::Tone>;
#[derive(Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
struct Query {
    filters: Vec<Filter>,
    sort: Vec<Sort>,
}
#[derive(Deserialize, PartialEq)]
struct Sort {
    col: usize,
    /// By the numbers and not by the texts. Without an answer the cells decide.
    #[serde(default)]
    number: Option<bool>,
    #[serde(default)]
    desc: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Range {
    first_row: usize,
    last_row: usize,
    first_column: usize,
    last_column: usize,
}

fn number(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|x| x.is_finite())
}
fn lower(s: &str) -> Cow<'_, str> {
    if s.bytes().all(|c| c.is_ascii() && !c.is_ascii_uppercase()) {
        Cow::Borrowed(s)
    } else {
        Cow::Owned(s.to_lowercase())
    }
}
fn contains(text: &str, needle: &str) -> bool {
    if needle.is_ascii() && text.is_ascii() {
        text.as_bytes()
            .windows(needle.len().max(1))
            .any(|p| p.eq_ignore_ascii_case(needle.as_bytes()))
    } else {
        lower(text).contains(needle)
    }
}
impl Window {
    pub(crate) fn run(&mut self, kind: &str, input: &Input, p: &Value, out: Option<&Path>) -> Result<Value> {
        self.run_with(kind, input, &[], p, out)
    }
    /// `pictures` are the files of new pictures: a chosen one, or those of a recovery copy.
    pub(crate) fn run_with(
        &mut self,
        kind: &str,
        input: &Input,
        pictures: &[Input],
        p: &Value,
        out: Option<&Path>,
    ) -> Result<Value> {
        let preview = kind == "table.preview" || p["preview"] == true;
        let sheet = p["sheet"].as_str().unwrap_or_default();
        let options: DataImportOptions = if p["options"].is_null() {
            Default::default()
        } else {
            serde_json::from_value(p["options"].clone()).map_err(|_| bad())?
        };
        if self.2 != input.path {
            self.0 = None;
            self.1 = changes::Book::default();
            self.3 = Default::default();
            self.4 = None;
            self.2.clone_from(&input.path);
        }
        if let (true, Some(out)) = (kind == "table.picture", out) {
            return self.1.keep(p["keep"].as_str().ok_or_else(bad)?, out);
        }
        let restoring = kind == "table.history" && p["act"] == "restore";
        if restoring {
            self.1.take(p, pictures)?;
        }
        // Edits come after a new sheet, so everything reads the working copy that has it.
        let input = &self.1.input(input);
        self.1.guard(p)?;
        if self
            .0
            .as_ref()
            .is_none_or(|a| a.source != input.path || a.sheet != sheet || a.preview != preview || a.options != options)
        {
            self.0 = None;
            let reader = File::open(&input.path)?;
            let store = if preview {
                Store::preview(reader, &input.name, sheet, &options)?
            } else {
                Store::open(reader, &input.name, sheet, &options)?
            };
            let hidden: HashSet<_> = store.hidden_columns().iter().copied().collect();
            let cols = (0..store.columns()).filter(|c| !hidden.contains(&(c + 1))).collect();
            self.0 = Some(Active {
                source: input.path.clone(),
                preview,
                sheet: sheet.to_owned(),
                options,
                store,
                order: vec![],
                cols,
                query: None,
                heading: 0,
                tones: Default::default(),
                base: self.1.revision(),
            });
            if let Err(err) = self.1.load(self.0.as_mut().ok_or_else(bad)?, input) {
                self.0 = None;
                return Err(err);
            }
        }
        let a = self.0.as_mut().ok_or_else(bad)?;
        let query = if p["query"].is_null() {
            Query::default()
        } else {
            serde_json::from_value(p["query"].clone()).map_err(|_| bad())?
        };
        if a.query.as_ref() != Some(&query) {
            a.update(query)?;
        }
        let asked = match kind {
            "table.find" | "table.view" if preview => None,
            "table.find" if p["uses"].is_object() => Some(self.3.uses(a, &self.1, input, &p["uses"])?),
            "table.find" if p["inputs"].is_array() => Some(self.3.inputs(a, &self.1, input, &p["inputs"])?),
            "table.view" if p["audit"].is_object() => Some(self.3.audit(a, &self.1, input, &p["audit"])?),
            _ => None,
        };
        if let Some(mut reply) = asked {
            self.1.show_names(&mut reply);
            reply["version"] = json!(p["version"].as_u64().unwrap_or(0));
            return bounded(reply);
        }
        let mut back;
        let p = if kind == "table.change" && p["operation"] == "earlier" {
            // Reading the earlier workbook changes nothing. What was found stays here until some of it is put back.
            let ([earlier], false) = (pictures, preview) else {
                return Err(FfError::invalid("Choose one earlier workbook."));
            };
            self.3 = Default::default();
            self.4 = None;
            let found = self.4.insert(earlier::compare(a, &self.1, input, earlier)?);
            let mut reply = found.page(p)?;
            reply["version"] = json!(p["version"].as_u64().unwrap_or(0));
            return bounded(reply);
        } else if kind == "table.change" && matches!(p["operation"].as_str(), Some("earlierPage" | "putBack")) {
            let now = self.1.revision();
            let found = self
                .4
                .as_ref()
                .filter(|c| c.revision == now)
                .ok_or_else(earlier::gone)?;
            if p["operation"] == "earlierPage" {
                let mut reply = found.page(p)?;
                reply["version"] = json!(p["version"].as_u64().unwrap_or(0));
                return bounded(reply);
            }
            back = found.chosen(a, p)?;
            // The page takes an answer only for the view it asked from.
            back["version"] = p["version"].clone();
            &back
        } else {
            p
        };
        let (wished, photo);
        let p = if kind == "table.change" && p["step"]["op"] == "picture" {
            (wished, photo) = self.1.wished(a, p, pictures)?;
            &wished
        } else {
            if !pictures.is_empty() && !restoring {
                return Err(bad());
            }
            photo = Value::Null;
            p
        };
        let mut reply = if matches!(kind, "table.change" | "table.history" | "table.save" | "table.draft") {
            self.1.handle(kind, a, input, p, out)?
        } else {
            a.answer(kind, p, out, &self.1)?
        };
        if kind == "table.open" {
            reply["state"] = self.1.status(a);
        }
        if reply["reopen"].is_string() {
            // The sheets are other ones now, also when a recovery copy left the file itself where it was.
            self.0 = None;
        }
        // A draft keeps the names in the file, because it is restored before the sheets are renamed again.
        if kind != "table.draft" {
            self.1.show_names(&mut reply);
        }
        if !photo.is_null() {
            reply["photo"] = photo;
        }
        reply["version"] = json!(p["version"].as_u64().unwrap_or(0));
        bounded(reply)
    }
}
/// Shared heading-row count used by both filtering/sorting and live layout sync.
pub(super) fn heading_rows(order: &[u32], heading: usize) -> usize {
    order.partition_point(|r| *r as usize <= heading)
}
/// The day of a cell as 2024-03-15, or with its time as 2024-03-15T10:30:00. A number that isn't a whole second gives
/// nothing, so that writing it back never changes it.
fn day_of(s: &Store, row: usize, col: usize) -> String {
    let cell = s.details(row, col);
    // The first days of the calendar are counted in two ways.
    let Some(n) = number(&cell.raw).filter(|n| (61. ..2_958_466.).contains(n)) else {
        return String::new();
    };
    let seconds = (n.fract() * 86_400.).round();
    if seconds >= 86_400. || (n.fract() * 86_400. - seconds).abs() > 1e-4 {
        return String::new();
    }
    let day = s.format_value(&cell, "date", None, None).unwrap_or_default();
    match seconds as u32 {
        0 => day,
        t => format!("{day}T{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60),
    }
}
/// Rows after those of the file count only when something was typed in them.
fn used_rows(s: &Store, order: &[u32], cols: &[usize], heading: usize) -> usize {
    let filled = |r: &&u32| cols.iter().any(|&c| !s.raw(**r as usize, c).is_empty());
    let below = &order[heading.min(order.len())..];
    if order.len() <= 5000 {
        return below.iter().filter(filled).count();
    }
    let (end, typed) = (s.own().0, s.typed_rows());
    let counts = |r: &&u32| (**r as usize) < end || typed.contains(&(**r as usize)) && filled(r);
    below.iter().filter(counts).count()
}
impl Active {
    /// Whether cells after the last row and column can be typed in. The rows that a filter or an order shows have no
    /// place after them.
    fn open_ended(&self) -> bool {
        let plain = |q: &Query| q.filters.is_empty() && q.sort.is_empty();
        !self.preview && self.query.as_ref().is_none_or(plain)
    }
    /// The row of the store at a place on the screen, both counted from their first. It can also be after the last one.
    fn row_at(&self, place: usize) -> Option<usize> {
        if let Some(&row) = self.order.get(place) {
            return Some(row as usize);
        }
        let s = &self.store;
        let mut at = s.rows() + (place - self.order.len());
        if !self.open_ended() || at >= 1_048_576 {
            return None;
        }
        let hidden = s.hidden_rows();
        let past = hidden.partition_point(|&r| r < s.source_row(s.rows()));
        for &row in &hidden[past..] {
            if row > s.source_row(at) {
                break;
            }
            at += 1;
        }
        (s.source_row(at) <= 1_048_576).then_some(at)
    }
    fn col_at(&self, place: usize) -> Option<usize> {
        if let Some(&col) = self.cols.get(place) {
            return Some(col);
        }
        if self.preview {
            return None;
        }
        let mut at = self.store.columns() + (place - self.cols.len());
        for &col in self.store.hidden_columns() {
            if col > self.store.columns() && col <= at + 1 {
                at += 1;
            }
        }
        (at < 16_384).then_some(at)
    }
    /// What the page needs to show empty rows and columns after the last ones: the first row, and the columns that are
    /// hidden there. A filter or sorting shows no such rows, but its end shows them again.
    fn after(&self) -> Value {
        if self.preview || self.store.changeable().is_err() {
            return Value::Null;
        }
        let end = self.store.columns();
        let mut hidden: Vec<[usize; 2]> = vec![];
        for &col in self.store.hidden_columns().iter().filter(|c| **c > end) {
            match hidden.last_mut() {
                Some(last) if last[1] + 1 == col => last[1] = col,
                _ => hidden.push([col, col]),
            }
        }
        json!({"row":self.store.source_row(self.store.rows()),"column":end + 1,"hidden":hidden})
    }
    /// Reads again which rows and columns are shown. A filter is asked for its rows later.
    fn measure(&mut self) {
        // A folded group can hide very many rows.
        let columns: HashSet<_> = self.store.hidden_columns().iter().copied().collect();
        self.cols = (0..self.store.columns())
            .filter(|c| !columns.contains(&(c + 1)))
            .collect();
        self.order = self.unhidden();
        self.heading = heading_rows(&self.order, self.store.heading());
    }
    /// The query without the filters and sorting of columns that are gone, as after an undo.
    fn still(&self, mut q: Query) -> Query {
        q.filters.retain(|f| f.col <= self.cols.len());
        q.sort.retain(|s| s.col <= self.cols.len());
        q
    }
    fn update(&mut self, q: Query) -> Result<()> {
        let text = |f: &Filter| f.values.iter().chain(&f.days).map(String::len).sum::<usize>() + f.value.len();
        if q.filters.len() > FILTERS
            || q.sort.len() > SORTS
            || q.filters
                .iter()
                .any(|f| f.col == 0 || f.col > self.cols.len() || f.value.len() > 4096)
            || q.filters.iter().any(|f| f.values.len() + f.days.len() > VALUES)
            || q.filters.iter().map(text).sum::<usize>() > 512 * 1024
            || q.sort.iter().any(|s| s.col == 0 || s.col > self.cols.len())
        {
            return Err(bad());
        }
        let s = &self.store;
        let mut order = self.unhidden();
        let head = heading_rows(&order, s.heading());
        for f in &q.filters {
            self.keep(&mut order, head, f)?;
        }
        for sort in q.sort.iter().rev() {
            let c = self.cols[sort.col - 1];
            if self.numeric(sort, &order[head..]) {
                let values: Vec<_> = (0..s.rows()).map(|r| number(s.raw(r, c))).collect();
                order[head..].sort_by(|&a, &b| {
                    let (x, y) = (values[a as usize], values[b as usize]);
                    if sort.desc {
                        y.partial_cmp(&x)
                    } else {
                        x.partial_cmp(&y)
                    }
                    .unwrap_or(std::cmp::Ordering::Equal)
                });
            } else {
                order[head..].sort_by(|&a, &b| {
                    let cmp = s.raw(a as usize, c).cmp(s.raw(b as usize, c));
                    if sort.desc {
                        cmp.reverse()
                    } else {
                        cmp
                    }
                });
            }
        }
        self.order = order;
        self.heading = head;
        self.query = Some(q);
        Ok(())
    }
    /// The rows of the store that the file does not hide.
    fn unhidden(&self) -> Vec<u32> {
        let s = &self.store;
        let hide: HashSet<_> = s.hidden_rows().iter().copied().collect();
        (0..s.rows() as u32)
            .filter(|r| hide.is_empty() || !hide.contains(&s.source_row(*r as usize)))
            .collect()
    }
    /// Send only positions and file row numbers, never the contents of hidden columns.
    fn saved_rows(&self) -> Result<Value> {
        use std::io::Read;
        let s = &self.store;
        if self.preview || self.heading != 1 || s.source_row(s.heading()) != 1 {
            return Err(bad());
        }
        // Delimited stores already contain one entry per record. For Excel, use the same
        // importer as both destinations: a formatted blank is not a record, but a formula is.
        let mut all = s.own().0.saturating_sub(1);
        let mut ids = None;
        if s.sheet().delimiter.is_none() {
            let book = s.summary();
            if book.kind != "xlsx" {
                return Err(bad());
            }
            let mut bytes = vec![];
            File::open(&self.source)?
                .take(ff_convert::workbook::MAX_BYTES as u64 + 1)
                .read_to_end(&mut bytes)?;
            let options = DataImportOptions {
                sheet: Some(s.source_name().to_owned()),
                has_header: true,
                ..Default::default()
            };
            let table = ff_convert::data::import_bytes(&bytes, &book.name, &options)?;
            all = table.rows.len();
            if all <= 10_000 {
                ids = Some(table.rows.iter().map(|r| r.source_row).collect::<HashSet<_>>());
            }
        }
        // Neither destination accepts a saved list above this size, even for a selection.
        let mut visible = vec![];
        if all <= 10_000 {
            let own = |(_, r): &(usize, &u32)| (**r as usize) < s.own().0;
            for (i, &row) in self.order.iter().enumerate().skip(self.heading).filter(own) {
                let source = s.source_row(row as usize);
                if ids.as_ref().is_none_or(|set| set.contains(&source)) {
                    visible.push([i + 1, source]);
                }
            }
        }
        Ok(json!({"all":all,"visible":visible}))
    }
    /// Leaves the rows of `order` that one filter lets through.
    fn keep(&self, order: &mut Vec<u32>, head: usize, f: &Filter) -> Result<()> {
        let s = &self.store;
        let c = self.cols[f.col - 1];
        let val = f.value.as_str();
        let needle = lower(val);
        let test = number(val);
        let mut repeated = HashSet::new();
        if f.op == "duplicate" {
            let mut seen = HashSet::new();
            for r in &order[head..] {
                let raw = s.raw(*r as usize, c);
                if !seen.insert(raw) {
                    repeated.insert(raw);
                }
            }
        }
        let words: HashSet<_> = f.values.iter().map(|v| word(v)).collect();
        let words_only = s.summary().kind == "ods";
        if !matches!(
            f.op.as_str(),
            "any"
                | "equals"
                | "contains"
                | "empty"
                | "filled"
                | "greater"
                | "less"
                | "duplicate"
                | "before"
                | "after"
                | "colour"
                | "display"
                | "month"
                | "quarter"
                | "year"
        ) {
            return Err(bad());
        }
        order.retain(|&r| {
            let row = r as usize;
            if row <= s.heading() {
                return true;
            }
            let text = s.raw(row, c);
            // An ODS file has its own words for days, amounts and a yes or no.
            let said = if words_only { s.value(row, c) } else { text.into() };
            match f.op.as_str() {
                "any" => {
                    words.contains(&word(&s.value(row, c)))
                        || !f.days.is_empty()
                            && s.day(row, c)
                                .is_some_and(|day| f.days.iter().any(|d| day.starts_with(d.as_str())))
                }
                "equals" => said == val || words_only && test.is_some() && s.exact(row, c) == test,
                "contains" => val.is_empty() || contains(&said, &needle),
                "empty" => text.is_empty(),
                "filled" => !text.is_empty(),
                "greater" => number(text).zip(test).is_some_and(|(x, y)| x > y),
                "less" => number(text).zip(test).is_some_and(|(x, y)| x < y),
                "before" => s.value(row, c).as_ref() < val,
                "after" => s.value(row, c).as_ref() > val,
                "display" | "month" | "quarter" | "year" => {
                    summary::group(self.dated(row, c, &f.op), &f.op, &s.sheet().date_convention) == val
                }
                "colour" => s.looks().get(s.details(row, c).look).and_then(|l| l.fill.as_deref()) == Some(val),
                _ => repeated.contains(text),
            }
        });
        Ok(())
    }
    /// What editing starts with when that is not the stored value: the day, or the words with the time.
    fn typed(&self, row: usize, col: usize) -> Option<String> {
        let s = &self.store;
        let day = s.day(row, col).filter(|_| s.summary().kind == "ods")?;
        let whole = s.raw(row, col).parse::<f64>().is_ok_and(|n| n.fract() == 0.);
        Some(if whole { day } else { s.value(row, col).into_owned() })
    }
    fn answer(&self, kind: &str, p: &Value, out: Option<&Path>, book: &changes::Book) -> Result<Value> {
        let s = &self.store;
        let rows = self.order.len();
        let heading = self.heading;
        let columns = self.cols.len();
        let row = |i: usize| self.order.get(i.wrapping_sub(1)).map(|r| *r as usize).ok_or_else(bad);
        let col = |i: usize| self.cols.get(i.wrapping_sub(1)).copied().ok_or_else(bad);
        // What is only looked at can also be an empty cell after the data.
        let any_row = |i: usize| i.checked_sub(1).and_then(|i| self.row_at(i)).ok_or_else(bad);
        let any_col = |i: usize| i.checked_sub(1).and_then(|i| self.col_at(i)).ok_or_else(bad);
        let index = |k: &str| p[k].as_u64().and_then(|v| usize::try_from(v).ok()).ok_or_else(bad);
        match kind {
            "table.open" | "table.preview" => {
                let moves = book.moves(s);
                let book = s.summary();
                let mut remaining = 64 * 1024usize;
                let headings = self
                    .cols
                    .iter()
                    .take(512)
                    .map(|&c| {
                        let name = s.value(s.heading(), c);
                        let end = name.floor_char_boundary(remaining.min(128).min(name.len()));
                        remaining -= end;
                        name[..end].to_string()
                    })
                    .collect::<Vec<_>>();
                let used = used_rows(s, &self.order, &self.cols, heading);
                Ok(
                    json!({"rows":rows,"usedRows":used,"columns":columns,"heading":heading,"name":s.name(),"book":book,"headings":headings,
        "savedHeading":s.source_row(s.heading()),"hiddenColumns":s.hidden_columns().len(),
        "widths":self.cols.iter().map(|&c|s.widths().get(c).copied().unwrap_or_default()).collect::<Vec<_>>(),
        "sourceColumns":self.cols.iter().map(|&c|c+1).collect::<Vec<_>>(),"frozen":s.frozen_columns(),"frozenRows":s.frozen_rows(),
        "aside":s.aside_summary(&moves),"notices":s.sheet().notices,"looks":s.looks().iter().take(256).collect::<Vec<_>>() }),
                )
            }
            "table.chart" => ff_convert::workbook::edit::chart(&p["chart"], out.ok_or_else(bad)?),
            "table.export" if self.preview => Err(bad()),
            "table.export" => {
                let mut p = p.clone();
                // Empty cells after the data can be selected too.
                for (key, end) in [("lastRow", rows), ("lastColumn", columns)] {
                    if let Some(last) = p["selection"].get_mut(key) {
                        let place = last.as_u64().and_then(|v| usize::try_from(v).ok()).ok_or_else(bad)?;
                        if key == "lastRow" {
                            any_row(place)?
                        } else {
                            any_col(place)?
                        };
                        *last = json!(place.min(end));
                    }
                }
                let out = out.ok_or(FfError::PermissionDenied)?;
                ff_convert::workbook::give_back::export(s, &p, out, &self.order, &self.cols, heading)
            }
            "table.xlsx" => self.save_column(p, out),
            "table.summary" => {
                let config = &p["config"];
                let field = |k: &str| config[k].as_u64().and_then(|v| usize::try_from(v).ok()).ok_or_else(bad);
                let keys = match field("rows")? {
                    0 => None,
                    n => Some(col(n)?),
                };
                let cross = match field("columns")? {
                    0 => None,
                    i => Some(col(i)?),
                };
                let currency = if config["currencyColumn"].is_null() || config["calc"] == "count" {
                    None
                } else {
                    Some(col(field("currencyColumn")?)?)
                };
                let currency_at = |i| currency.map_or("", |c| s.raw(i, c));
                if !p["calculated"].is_null() {
                    let c = self.column(p)?;
                    let order = &c.order[heading..];
                    let records = order.iter().map(|&r| {
                        let i = r as usize;
                        (
                            keys.map_or(Cow::Borrowed("All rows"), |c| s.value(i, c)),
                            cross.map_or(Cow::Borrowed(""), |c| s.value(i, c)),
                            "",
                            currency_at(i),
                        )
                    });
                    let values = self.calculate(order, &c.formula)?;
                    let mut values = values.iter().flatten();
                    let mut sample = vec![];
                    let mut result = summary::aggregate_with(config, records, &s.sheet().date_convention, |i, _| {
                        let row = order[i] as usize;
                        let value = *values.next().ok_or_else(bad)?;
                        if sample.len() < 3 {
                            sample.push(json!({"row":s.source_row(row),"value":value}));
                        }
                        Ok(Some(value))
                    })?;
                    result["sample"] = json!(sample);
                    return Ok(result);
                }
                let values = col(field("values")?)?;
                let period = config["period"].as_str().unwrap_or("display");
                let records = self.order[heading..].iter().filter_map(|&r| {
                    let i = r as usize;
                    let key_val = keys.map_or(Cow::Borrowed("All rows"), |c| self.dated(i, c, period));
                    let cross_val = cross.map_or(Cow::Borrowed(""), |c| s.value(i, c));
                    let metric = s.raw(i, values);
                    let row_empty = !self.cols.iter().any(|&c| !s.raw(i, c).trim().is_empty());
                    (!row_empty).then_some((key_val, cross_val, metric, currency_at(i)))
                });
                summary::aggregate(config, records, &s.sheet().date_convention)
            }
            "table.view" if !p["choices"].is_null() => {
                let c = col(index("choices")?)?;
                let mut values = std::collections::BTreeSet::new();
                if rows <= 512 {
                    for &r in &self.order[heading..] {
                        let value = s.raw(r as usize, c);
                        if value.len() > 1024 || values.len() > 100 {
                            return Ok(json!({"choices":[]}));
                        }
                        if !value.is_empty() {
                            values.insert(value);
                        }
                    }
                }
                Ok(json!({"choices":values}))
            }
            "table.view" if p["saved"] == true => self.saved_rows(),
            "table.view" if p["say"] == true => Ok(self.say()),
            "table.view" if !p["slices"].is_null() => self.slices(&p["slices"]),
            "table.view" if !p["figures"].is_null() => self.figures(&p["figures"], &p["place"]),
            "table.view" => {
                let used = used_rows(s, &self.order, &self.cols, heading);
                Ok(json!({"rows":rows,"usedRows":used,"heading":heading}))
            }
            "table.link" => {
                let (top, left, height, width) = (index("row")?, index("column")?, index("height")?, index("width")?);
                if top == 0
                    || top > 5_000_000
                    || left == 0
                    || left > 16_384
                    || !(1..=50).contains(&height)
                    || !(1..=16).contains(&width)
                    || height * width > 200
                    || left + width - 1 > s.columns()
                    || (left..left + width).any(|c| s.hidden_columns().contains(&c))
                {
                    return Err(bad());
                }
                // A reference uses source coordinates, never the positions in
                // a filtered view. Refuse holes and hidden data.
                let start = (0..s.rows()).find(|&r| s.source_row(r) == top).ok_or_else(bad)?;
                if start + height > s.rows() {
                    return Err(bad());
                }
                let mut data = Vec::new();
                let mut bytes = 0;
                for i in 0..height {
                    if s.source_row(start + i) != top + i || s.hides_row(top + i) {
                        return Err(bad());
                    }
                    let mut line = Vec::new();
                    for c in left - 1..left - 1 + width {
                        let text = s.details(start + i, c).text;
                        bytes += text.len();
                        if bytes > 16384 {
                            return Err(FfError::invalid("Choose a smaller table to link."));
                        }
                        line.push(text);
                    }
                    data.push(line);
                }
                Ok(json!({"rows":data}))
            }
            "table.window" => {
                let numbers = |key: &str| serde_json::from_value::<Vec<usize>>(p[key].clone()).map_err(|_| bad());
                let rr = numbers("rows")?;
                let cc = numbers("columns")?;
                if rr.len() > 512 || cc.len() > 256 || rr.len() * cc.len() > 16384 {
                    return Err(bad());
                }
                let copy = p["copy"] == true;
                let full = p["full"] == true;
                let mut data = Vec::with_capacity(rr.len());
                let mut bytes = 0;
                let mut known = self.tones.lock().unwrap_or_else(|e| e.into_inner());
                let (_, tones) = match &mut *known {
                    Some(old) if old.0 == book.revision() => old,
                    slot => slot.insert((book.revision(), s.tones())),
                };
                for i in rr {
                    let r = any_row(i)?;
                    let mut toned = BTreeMap::new();
                    let mut under = BTreeMap::new();
                    let mut cells = vec![];
                    let mut values = Vec::with_capacity(cc.len());
                    let mut styles = Vec::with_capacity(cc.len());
                    let mut extra = BTreeMap::new();
                    let mut notes = Vec::new();
                    let mut remarks = BTreeMap::new();
                    for &j in &cc {
                        let c = any_col(j)?;
                        let cell = s.details(r, c);
                        let mut text = cell.text;
                        if !copy && text.len() > 4096 {
                            text.truncate(text.floor_char_boundary(4096));
                            text.push('…');
                        }
                        bytes += text.len();
                        if full {
                            let raw = cell.raw;
                            bytes += raw.len() + cell.formula.as_ref().map_or(0, String::len);
                            let mut line = json!([cell.kind, raw, cell.formula]);
                            let styled = book.style(s, r, c).is_some_and(|look| look["format"] == "date");
                            if cell.kind == SheetKind::Date || raw.is_empty() && (styled || s.shows_dates(r, c)) {
                                line.as_array_mut().ok_or_else(bad)?.push(json!(day_of(s, r, c)));
                            }
                            cells.push(line);
                        }
                        if bytes >= MAX_REPLY {
                            return Err(FfError::invalid("Select a smaller part of the sheet."));
                        }
                        values.push(text);
                        if let Some(appearance) = book.style(s, r, c) {
                            extra.insert(j, appearance);
                        }
                        if let Some(tone) = tones.get(&(r, c)) {
                            toned.insert(j, tone);
                        }
                        if let Some(tone) = s.table_tone(r, c) {
                            under.insert(j, tone);
                        }
                        let note = book.attached(s, "note", r, c).or(s.comment(r, c));
                        if let Some(text) = note.filter(|t| !t.is_empty()) {
                            notes.push(j);
                            if p["remarks"] == true {
                                bytes += text.len();
                                remarks.insert(j, text);
                            }
                        }
                        styles.push((cell.kind, cell.look, cell.doubtful && cell.formula.is_some()));
                    }
                    data.push(json!({"row":i,"source":s.source_row(r),"values":values,"styles":styles,"extra":extra,"notes":notes,"remarks":remarks,"tones":toned,"under":under,"cells":cells}));
                }
                let mut reply = json!({"data":data});
                if !p["suggest"].is_null() {
                    reply["suggested"] = book.suggest(self, &p["suggest"])?;
                }
                if p["charts"] == true {
                    reply["charts"] = book.charts(self)?;
                    reply["pictures"] = book.pictures(self)?;
                    reply["morePictures"] = json!(s.pictures().1);
                }
                Ok(reply)
            }
            "table.picture" => book.thumb(self, p),
            "table.cell" => {
                let r = any_row(index("row")?)?;
                let c = any_col(index("column")?)?;
                Ok(
                    json!({"source":s.source_row(r),"cell":s.details(r,c),"style":book.style(s,r,c),
                        "comment":book.attached(s,"note",r,c).or(s.comment(r,c)),
                        "link":book.attached(s,"link",r,c).or(s.link(r,c)),
                        "check":s.check_shown(r,c,&book.moves(s)),"loose":s.unlocked(r,c),
                        "open":!s.protected()||s.unlocked(r,c),"empty":s.empty_reason(r,c),"made":s.solved_here(r,c),"typed":self.typed(r,c)}),
                )
            }
            "table.position" if !p["direction"].is_null() => {
                let direction = p["direction"].as_str().ok_or_else(bad)?;
                let (mut r, mut c) = (index("row")?, index("column")?);
                let filled = |r: usize, c: usize| Ok::<_, FfError>(!s.value(any_row(r)?, any_col(c)?).is_empty());
                let (from, mut before) = (filled(r, c)?, (r, c));
                // From inside a filled block to its end, and otherwise to the next filled cell.
                let mut inside = None;
                loop {
                    match direction {
                        "up" if r > 1 => r -= 1,
                        "down" if r < rows => r += 1,
                        "left" if c > 1 => c -= 1,
                        "right" if c < columns => c += 1,
                        "up" | "down" | "left" | "right" => break,
                        _ => return Err(bad()),
                    }
                    let here = filled(r, c)?;
                    if *inside.get_or_insert(from && here) {
                        if !here {
                            (r, c) = before;
                            break;
                        }
                    } else if here {
                        break;
                    }
                    before = (r, c);
                }
                Ok(json!({"row":r,"column":c}))
            }
            // The last row and column with something in them. What is printed ends there.
            "table.position" if p["end"] == true => {
                let last = |&r: &u32| self.cols.iter().rposition(|&c| !s.raw(r as usize, c).is_empty());
                let end = self.order.iter().rposition(|r| last(r).is_some()).map_or(0, |i| i + 1);
                let column = if end > 50_000 {
                    columns
                } else {
                    self.order[..end].iter().filter_map(last).max().map_or(0, |i| i + 1)
                };
                Ok(json!({"row":end,"column":column}))
            }
            "table.position" => {
                let source = index("source")?;
                let pos = self.order.iter().position(|&i| s.source_row(i as usize) == source);
                let after = || {
                    let at = s.reach(source).filter(|at| *at >= s.rows())?;
                    let hidden = s.hidden_rows().iter().filter(|r| **r < source);
                    let hidden = hidden.filter(|r| s.reach(**r).is_some_and(|r| r >= s.rows())).count();
                    let place = self.order.len() + at - s.rows() - hidden;
                    (self.row_at(place) == Some(at)).then_some(place)
                };
                Ok(json!({"row":pos.or_else(after).map(|n|n+1)}))
            }
            "table.find" => {
                let key = p["needle"]
                    .as_str()
                    .filter(|v| !v.is_empty() && v.len() <= 1024)
                    .ok_or_else(bad)?;
                let key = lower(key);
                let start = p["after"].as_u64().unwrap_or_default() as usize;
                self.find(&key, start)
            }
            "table.selection" => {
                let a: Range = serde_json::from_value(p["range"].clone()).map_err(|_| bad())?;
                if a.first_row > a.last_row
                    || a.first_column > a.last_column
                    || a.first_row == 0
                    || a.first_column == 0
                    || any_row(a.last_row).is_err()
                    || any_col(a.last_column).is_err()
                {
                    return Err(bad());
                }
                // Nothing is after the last row and column.
                let a = Range {
                    last_row: a.last_row.min(rows),
                    last_column: a.last_column.min(columns),
                    ..a
                };
                let (mut sum, mut correction, mut count, mut numbers, mut min, mut max) =
                    (0.0, 0.0, 0u64, 0u64, f64::INFINITY, f64::NEG_INFINITY);
                for i in a.first_row..=a.last_row {
                    let r = row(i)?;
                    for j in a.first_column..=a.last_column {
                        let c = col(j)?;
                        let value = s.raw(r, c);
                        count += u64::from(!value.is_empty());
                        if value.is_empty() || s.cell_kind(r, c) != ff_core::SheetKind::Number {
                            continue;
                        }
                        if let Some(x) = number(value) {
                            let y = x - correction;
                            let t = sum + y;
                            correction = (t - sum) - y;
                            sum = t;
                            numbers += 1;
                            min = min.min(x);
                            max = max.max(x);
                        }
                    }
                }
                Ok(
                    json!({"count":count,"sum":(numbers>0).then_some(sum),"average":sum/numbers as f64,"min":min,"max":max}),
                )
            }
            "table.csv" => {
                if self.preview {
                    return Err(bad());
                }
                let mut dest = BufWriter::new(File::create(out.ok_or_else(bad)?)?);
                for &r in &self.order {
                    for (j, &c) in self.cols.iter().enumerate() {
                        if j > 0 {
                            dest.write_all(b",")?;
                        }
                        let text = ff_convert::data::safe_spreadsheet_text(&s.value(r as usize, c));
                        if text.contains([',', '"', '\r', '\n']) {
                            write!(dest, "\"{}\"", text.replace('"', "\"\""))?;
                        } else {
                            dest.write_all(text.as_bytes())?;
                        }
                    }
                    dest.write_all(b"\r\n")?;
                }
                dest.flush()?;
                Ok(json!({"rows":rows}))
            }
            _ => Err(bad()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_doubtful_formula_values_are_marked_in_the_requested_window() {
        let dir = tempfile::tempdir().unwrap();
        let file = Input {
            path: dir.path().join("prices.csv"),
            name: "prices.csv".into(),
            ..Default::default()
        };
        std::fs::write(&file.path, "Price,Cost\n3,27\n").unwrap();
        let mut session = Window::default();
        session.run("table.open", &file, &json!({}), None).unwrap();
        let store = &mut session.0.as_mut().unwrap().store;
        let mut old = store.details(1, 1);
        old.formula = Some("UNSUPPORTED(9)".to_owned());
        old.doubtful = true;
        store.changes(std::collections::HashMap::from([((1, 1), old)]));
        let result = session
            .run("table.window", &file, &json!({"rows":[2],"columns":[1,2]}), None)
            .unwrap();
        assert_eq!(result["data"][0]["styles"][0][2], false);
        assert_eq!(result["data"][0]["styles"][1][2], true);
        assert_eq!(result["data"][0]["values"][1], "27");
    }
    #[test]
    fn a_number_format_shows_at_once_and_clearing_it_brings_back_the_plain_value() {
        let dir = tempfile::tempdir().unwrap();
        let file = Input {
            path: dir.path().join("prices.csv"),
            name: "prices.csv".into(),
            ..Default::default()
        };
        std::fs::write(&file.path, "Price\n1234.5\n").unwrap();
        let mut session = Window::default();
        let mut style = |style: Value| {
            let edit = json!({"view":true,"edits":[{"row":2,"column":1,"style":style}]});
            session.run("table.change", &file, &edit, None).unwrap();
            let data = session
                .run("table.window", &file, &json!({"rows":[2],"columns":[1]}), None)
                .unwrap()["data"][0]
                .clone();
            (
                data["values"][0].as_str().unwrap().to_owned(),
                data["extra"]["1"].clone(),
            )
        };
        let euro = json!({"bold":true,"format":"currency","symbol":"€","decimals":1});
        assert_eq!(style(euro).0, "€1,234.5");
        let (text, look) = style(json!({"decimals":0,"format":"percent"}));
        assert_eq!(text, "123450%");
        assert_eq!(look["bold"], true);
        let (text, look) = style(json!({"reset":true,"format":"general"}));
        assert_eq!(text, "1234.5");
        assert!(look["bold"].is_null() && look["decimals"].is_null());
    }
    #[test]
    fn a_renamed_sheet_keeps_its_edits_through_undo_redo_and_saving() {
        use ff_convert::workbook::{edit, save};
        let dir = tempfile::tempdir().unwrap();
        let blank = dir.path().join("blank.xlsx");
        save::blank(File::create(&blank).unwrap()).unwrap();
        let file = Input {
            path: dir.path().join("two.xlsx"),
            name: "two.xlsx".into(),
            ..Default::default()
        };
        let make = json!({"sheet":"Data","edits":[{"row":1,"column":1,"kind":"text","value":"Item"}],
            "steps":[{"op":"copySheet","name":"Other"}]});
        edit::run(&blank, "two.xlsx", &make, Some(&file.path)).unwrap();
        let mut session = Window::default();
        let mut run = |kind: &str, p: Value| {
            session
                .run(kind, &file, &p, None)
                .unwrap_or_else(|e| panic!("{kind} {p}: {e:?}"))
        };
        let typed = |sheet: &str, value: &str| json!({"sheet":sheet,"edits":[{"row":2,"column":1,"kind":"text","value":value}]});
        run("table.change", typed("Other", "elsewhere"));
        run("table.change", typed("Data", "before"));
        let rename = json!({"sheet":"Data","operation":"layout","step":{"op":"renameSheet","name":"Budget"}});
        let state = run("table.change", rename);
        assert_eq!(state["name"], "Budget");
        assert_eq!(state["canUndo"], true);
        assert_eq!(state["changes"], 3);
        run("table.change", typed("Data", "after"));
        let cell = json!({"sheet":"Data","row":2,"column":1});
        assert_eq!(run("table.cell", cell.clone())["cell"]["raw"], "after");
        run("table.history", json!({"sheet":"Data","act":"undo"}));
        assert_eq!(run("table.cell", cell.clone())["cell"]["raw"], "before");
        let state = run("table.history", json!({"sheet":"Data","act":"undo"}));
        assert_eq!(state["name"], "Data");
        run("table.history", json!({"sheet":"Data","act":"redo"}));
        let state = run("table.history", json!({"sheet":"Data","act":"redo"}));
        assert_eq!(state["name"], "Budget");
        let state = run("table.open", json!({"sheet":"Other"}))["state"].clone();
        assert_eq!(state["changedSheets"], json!(["Data", "Other"]));
        assert_eq!(run("table.cell", cell)["cell"]["raw"], "after");
        let out = dir.path().join("saved.xlsx");
        session.run("table.save", &file, &json!({}), Some(&out)).unwrap();
        for (sheet, value) in [("Budget", "after"), ("Other", "elsewhere")] {
            let saved = Store::open(File::open(&out).unwrap(), "saved.xlsx", sheet, &Default::default()).unwrap();
            assert_eq!((saved.name(), saved.raw(1, 0)), (sheet, value));
        }
    }
    #[test]
    fn formulas_show_and_accept_the_new_name_of_a_sheet() {
        use ff_convert::workbook::{edit, save};
        let dir = tempfile::tempdir().unwrap();
        let blank = dir.path().join("blank.xlsx");
        save::blank(File::create(&blank).unwrap()).unwrap();
        let file = Input {
            path: dir.path().join("two.xlsx"),
            name: "two.xlsx".into(),
            ..Default::default()
        };
        let first = dir.path().join("first.xlsx");
        let make = json!({"sheet":"Data","edits":[{"row":1,"column":1,"kind":"number","value":"4"}],
            "steps":[{"op":"copySheet","name":"Other"}]});
        edit::run(&blank, "two.xlsx", &make, Some(&first)).unwrap();
        let formula = |row: usize, value: &str| json!({"sheet":"Other","edits":[{"row":row,"column":1,"kind":"formula","value":value}]});
        edit::run(&first, "two.xlsx", &formula(1, "=Data!A1+1"), Some(&file.path)).unwrap();
        let mut session = Window::default();
        let mut run = |kind: &str, p: Value| {
            session
                .run(kind, &file, &p, None)
                .unwrap_or_else(|e| panic!("{kind} {p}: {e:?}"))
        };
        let cell = |row: usize| json!({"sheet":"Other","row":row,"column":1});
        run(
            "table.change",
            json!({"sheet":"Data","operation":"layout","step":{"op":"renameSheet","name":"Spring visits"}}),
        );
        assert_eq!(run("table.cell", cell(1))["cell"]["formula"], "'Spring visits'!A1+1");
        run("table.change", formula(2, "='Spring visits'!A1*3"));
        let seen = run("table.cell", cell(2))["cell"].clone();
        assert_eq!(
            (&seen["formula"], &seen["raw"]),
            (&json!("'Spring visits'!A1*3"), &json!("12"))
        );
        run(
            "table.change",
            json!({"sheet":"Data","operation":"layout","step":{"op":"insertRow","at":1}}),
        );
        assert_eq!(run("table.cell", cell(2))["cell"]["formula"], "'Spring visits'!A2*3");
        run("table.history", json!({"sheet":"Data","act":"undo"}));
        run("table.history", json!({"sheet":"Data","act":"undo"}));
        assert_eq!(run("table.cell", cell(2))["cell"]["formula"], "Data!A1*3");
        run("table.history", json!({"sheet":"Data","act":"redo"}));
        run("table.cell", cell(2));
        let out = dir.path().join("saved.xlsx");
        session
            .run("table.save", &file, &json!({"sheet":"Other"}), Some(&out))
            .unwrap();
        let saved = Store::open(File::open(&out).unwrap(), "saved.xlsx", "Other", &Default::default()).unwrap();
        for (row, formula, value) in [(0, "'Spring visits'!A1+1", "5"), (1, "'Spring visits'!A1*3", "12")] {
            assert_eq!(saved.details(row, 0).formula.as_deref(), Some(formula));
            assert_eq!(saved.raw(row, 0), value);
        }
    }
    #[test]
    fn a_hidden_or_duplicated_sheet_is_saved_with_its_edits() {
        use ff_convert::workbook::{edit, save};
        let dir = tempfile::tempdir().unwrap();
        let blank = dir.path().join("blank.xlsx");
        save::blank(File::create(&blank).unwrap()).unwrap();
        let file = Input {
            path: dir.path().join("two.xlsx"),
            name: "two.xlsx".into(),
            ..Default::default()
        };
        let make = json!({"sheet":"Data","edits":[{"row":1,"column":1,"kind":"text","value":"Item"}],
            "steps":[{"op":"copySheet","name":"Other"}]});
        edit::run(&blank, "two.xlsx", &make, Some(&file.path)).unwrap();
        for (step, sheet, hidden) in [
            (json!({"op":"hideSheet"}), "Data", true),
            (json!({"op":"copySheet","name":"Data 2"}), "Data 2", false),
        ] {
            let mut session = Window::default();
            let edit = json!({"sheet":"Data","edits":[{"row":2,"column":1,"kind":"text","value":"kept"}]});
            session.run("table.change", &file, &edit, None).unwrap();
            let layout = json!({"sheet":"Data","operation":"layout","step":step});
            session.run("table.change", &file, &layout, None).unwrap();
            let out = dir.path().join("saved.xlsx");
            session
                .run("table.save", &file, &json!({"sheet":"Data"}), Some(&out))
                .unwrap();
            let saved = Store::open(File::open(&out).unwrap(), "saved.xlsx", sheet, &Default::default()).unwrap();
            assert_eq!(saved.raw(1, 0), "kept");
            let sheets = saved.summary().sheets;
            assert_eq!(sheets.iter().find(|s| s.name == sheet).unwrap().hidden, hidden);
        }
    }
    #[test]
    fn saved_rows_match_the_importer_in_display_order_without_blank_padding() {
        use ff_convert::workbook::{edit, save};
        let dir = tempfile::tempdir().unwrap();
        let blank = dir.path().join("blank.xlsx");
        save::blank(File::create(&blank).unwrap()).unwrap();
        let file = Input {
            path: dir.path().join("orders.xlsx"),
            name: "orders.xlsx".into(),
            ..Default::default()
        };
        let make = json!({"sheet":"Data","edits":[
            {"row":1,"column":1,"kind":"text","value":"Name"},
            {"row":1,"column":2,"kind":"text","value":"Code"},
            {"row":2,"column":1,"kind":"text","value":"Beta"},
            {"row":4,"column":1,"kind":"text","value":"Alpha"},
            {"row":6,"column":2,"kind":"text","value":"Hidden column"},
            {"row":9,"column":1,"kind":"text","value":"Hidden row"},
            {"row":1000,"column":52,"style":{"bold":true}}
        ],"steps":[{"op":"hideColumn","at":2},{"op":"hideRow","at":9}]});
        edit::run(&blank, &file.name, &make, Some(&file.path)).unwrap();
        let mut session = Window::default();
        let mut ask = |p: Value| session.run("table.view", &file, &p, None).unwrap();
        let saved = ask(json!({"saved":true}));
        assert_eq!(saved["all"], 4);
        assert_eq!(saved["visible"], json!([[2, 2], [4, 4], [6, 6]]));
        let filtered = ask(json!({"saved":true,"query":{
            "filters":[{"col":1,"op":"contains","value":"a"}],"sort":[{"col":1,"number":false}]
        }}));
        assert_eq!(filtered["all"], 4);
        assert_eq!(filtered["visible"], json!([[2, 4], [3, 2]]));
    }
    #[test]
    fn projected_calculations_follow_source_lines_and_the_chosen_separator() {
        let dir = tempfile::tempdir().unwrap();
        let file = Input {
            path: dir.path().join("lists.csv"),
            name: "lists.csv".into(),
            password: Default::default(),
        };
        std::fs::write(
            &file.path,
            "Name;Qty;Price;CCY\n\"Class\nvisit\";4;3;USD\nTrip;3;5;EUR\n",
        )
        .unwrap();
        let mut session = Window::default();
        let mut p = json!({"sourceRows":[4,2],"calculated":{"name":"Cost","expression":"=B2*C2"},
            "options":{"delimiter":";","headerRow":0},
            "config":{"rows":1,"columns":0,"values":-1,"period":"display","calc":"sum","currencyColumn":4}});
        let summary = session.run("table.summary", &file, &p, None).unwrap();
        assert_eq!(summary["total"], 27.0);
        assert_eq!(summary["mixedCurrencies"], true);
        assert_eq!(summary["sample"][0]["row"], 4);
        assert_eq!(summary["sample"][0]["value"], 15.0);
        p["sourceRows"] = json!([2, 3]);
        assert!(session.run("table.summary", &file, &p, None).is_err());
    }
    #[test]
    fn windows_filter_and_restore_source_rows_without_serializing_the_table() {
        let dir = tempfile::tempdir().unwrap();
        let file = Input {
            path: dir.path().join("classes.csv"),
            name: "classes.csv".into(),
            password: Default::default(),
        };
        let mut csv = "Id,Campus,Count\n".to_string();
        for i in 1..=1000 {
            csv.push_str(&format!(
                "{i:06},{},{}\n",
                if i % 2 == 0 { "Cork" } else { "Dublin" },
                1001 - i
            ));
        }
        std::fs::write(&file.path, &csv).unwrap();
        let mut session = Window::default();
        let call = |s: &mut Window, a: &str, p: Value| s.run(a, &file, &p, None).unwrap();
        let meta = call(&mut session, "table.open", json!({}));
        assert_eq!(meta["rows"], 1001);
        let linked = call(
            &mut session,
            "table.link",
            json!({"row":2,"column":1,"width":2,"height":2}),
        );
        assert_eq!(linked["rows"], json!([["000001", "Dublin"], ["000002", "Cork"]]));
        assert!(session
            .run(
                "table.link",
                &file,
                &json!({"row":1001,"column":1,"width":2,"height":2}),
                None
            )
            .is_err());
        assert!(!meta.to_string().contains("Dublin"));
        let p = json!({"rows":[1,500,501],"columns":[1,2],"version":2});
        let portion = call(&mut session, "table.window", p);
        assert_eq!(portion["data"][2]["values"][0], "000500");
        assert_eq!(portion["version"], 2);
        assert!(!portion.to_string().contains("000501"));
        let query = json!({"filters":[{"col":2,"op":"equals","value":"Cork"}],"sort":[{"col":3,"number":true}]});
        let p = json!({"query":query,"rows":[1,2,501],"columns":[1,2],"version":3});
        let loaded = call(&mut session, "table.view", p.clone());
        assert_eq!(loaded["rows"], 501);
        let result = call(&mut session, "table.window", p.clone());
        assert_eq!(result["data"][1]["source"], 1001);
        assert_eq!(result["data"][2]["source"], 3);
        let mut restored = Window::default();
        assert_eq!(call(&mut restored, "table.window", p), result);
        assert_eq!(
            call(&mut restored, "table.find", json!({"query":query,"needle":"000998"}))["row"],
            3
        );
        assert_eq!(
            call(
                &mut restored,
                "table.selection",
                json!({"query":query,"range":{"firstRow":2,"lastRow":501,"firstColumn":3,"lastColumn":3}})
            )["sum"],
            250000.0
        );
        let ids = call(
            &mut restored,
            "table.selection",
            json!({"query":query,"range":{"firstRow":2,"lastRow":501,"firstColumn":1,"lastColumn":1}}),
        );
        assert_eq!(ids["count"], 500);
        assert!(ids["sum"].is_null() && ids["average"].is_null());
        assert_eq!(call(&mut session, "table.view", json!({}))["rows"], 1001);
        assert_eq!(std::fs::read_to_string(file.path).unwrap(), csv);
    }
    #[test]
    fn summary_currencies_follow_visible_rows_without_grouping_by_currency() {
        let dir = tempfile::tempdir().unwrap();
        let file = Input {
            path: dir.path().join("ledger.csv"),
            name: "ledger.csv".into(),
            ..Default::default()
        };
        std::fs::write(&file.path, "ID,Currency,Amount\n0001,USD,2\n0002,EUR,3\n0003,USD,5\n").unwrap();
        let mut session = Window::default();
        let mut p =
            json!({"config":{"rows":1,"columns":0,"values":3,"calc":"sum","period":"display","currencyColumn":2}});
        let all = session.run("table.summary", &file, &p, None).unwrap();
        assert_eq!(all["mixedCurrencies"], true);
        p["query"] = json!({"filters":[{"col":2,"op":"equals","value":"USD"}]});
        for rows in [1, 0] {
            p["config"]["rows"] = json!(rows);
            let usd = session.run("table.summary", &file, &p, None).unwrap();
            assert_eq!(usd["mixedCurrencies"], false);
            assert_eq!(usd["total"], 7.0);
        }
        p["config"]["currencyColumn"] = json!(4);
        assert!(session.run("table.summary", &file, &p, None).is_err());
    }
    #[test]
    fn summaries_respect_the_view_and_drill_back_to_original_records() {
        let dir = tempfile::tempdir().unwrap();
        let file = Input {
            path: dir.path().join("sales.csv"),
            name: "sales.csv".into(),
            password: Default::default(),
        };
        std::fs::write(&file.path, "Day,Place,Amount,State\n2025-01-01,Cork,2,paid\n2025-03-01,Cork,7,open\n2025-02-01,Limerick,4,paid\n2025-04-04,Cork,6,paid\n2025-01-03,Cork,3,paid\n").unwrap();
        let mut session = Window::default();
        let mut p = json!({"query":{"filters":[{"col":4,"op":"equals","value":"paid"}],"sort":[]},
            "config":{"rows":1,"columns":2,"values":3,"calc":"sum","period":"quarter"}});
        let answer = session.run("table.summary", &file, &p, None).unwrap();
        assert_eq!(answer["count"], 4);
        assert_eq!(answer["rows"][0]["label"], "2025 Q1");
        assert_eq!(answer["rows"][0]["values"], json!([5.0, 4.0]));
        assert_eq!(answer["totals"], json!([11.0, 4.0]));
        assert_eq!(answer["total"], 15.0);
        let filters = p["query"]["filters"].as_array_mut().unwrap();
        filters.push(json!({"col":1,"op":"quarter","value":"2025 Q1"}));
        filters.push(json!({"col":2,"op":"display","value":"Cork"}));
        p["rows"] = json!([2, 3]);
        p["columns"] = json!([3]);
        let detail = session.run("table.window", &file, &p, None).unwrap();
        assert_eq!(detail["data"][0]["source"], 2);
        assert_eq!(detail["data"][1]["source"], 6);
        p["config"]["values"] = json!(0);
        assert!(session.run("table.summary", &file, &p, None).is_err());
    }
    #[test]
    fn the_end_of_a_sheet_is_its_last_filled_row_and_column() {
        let dir = tempfile::tempdir().unwrap();
        let file = Input {
            path: dir.path().join("new.xlsx"),
            name: "new.xlsx".into(),
            password: Default::default(),
        };
        ff_convert::workbook::save::blank(File::create(&file.path).unwrap()).unwrap();
        let mut session = Window::default();
        let mut run = |kind: &str, p: Value| session.run(kind, &file, &p, None).unwrap();
        let end = |run: &mut dyn FnMut(&str, Value) -> Value| {
            let reply = run("table.position", json!({"end":true}));
            [reply["row"].clone(), reply["column"].clone()]
        };
        assert_eq!(end(&mut run), [0, 0]);
        for (row, column) in [(9, 2), (4, 5)] {
            let edit = json!({"edits":[{"row":row,"column":column,"kind":"text","value":"x"}]});
            run("table.change", edit);
        }
        assert_eq!(end(&mut run), [9, 5]);
    }
    #[test]
    fn directed_jumps_use_filtered_positions_and_stop_at_sheet_edges() {
        let dir = tempfile::tempdir().unwrap();
        let file = Input {
            path: dir.path().join("notes.csv"),
            name: "notes.csv".into(),
            password: Default::default(),
        };
        std::fs::write(&file.path, "Flag,Note,Id\nyes,,1\nno,Skip,2\nyes,,3\nyes,0,4\nyes,,5\n").unwrap();
        let mut session = Window::default();
        let mut jump = |row: usize, column: usize, direction: &str| {
            session.run(
                "table.position",
                &file,
                &json!({"query":{"filters":[{"col":1,"op":"equals","value":"yes"}],"sort":[]},
                "row":row,"column":column,"direction":direction}),
                None,
            )
        };
        assert_eq!(jump(1, 2, "down").unwrap()["row"], 4);
        assert_eq!(jump(4, 2, "down").unwrap()["row"], 5);
        assert_eq!(jump(4, 2, "up").unwrap()["row"], 1);
        assert_eq!(jump(2, 1, "right").unwrap()["column"], 3);
        assert_eq!(jump(2, 3, "left").unwrap()["column"], 1);
        assert_eq!(jump(1, 1, "down").unwrap()["row"], 5);
        assert_eq!(jump(1, 1, "right").unwrap()["column"], 3);
        assert_eq!(jump(3, 3, "left").unwrap()["column"], 1);
        assert_eq!(jump(4, 3, "up").unwrap()["row"], 1);
        assert!(jump(0, 2, "up").is_err());
        assert!(jump(1, 2, "sideways").is_err());
    }
    #[test]
    fn complete_cells_say_which_day_they_hold() {
        let dir = tempfile::tempdir().unwrap();
        let file = Input {
            path: dir.path().join("days.xlsx"),
            name: "days.xlsx".into(),
            password: Default::default(),
        };
        std::fs::write(
            dir.path().join("days.csv"),
            "Day\n45296\n45296.4375\n0.5\n45296.123456789\n7\n",
        )
        .unwrap();
        let source = Input {
            path: dir.path().join("days.csv"),
            name: "days.csv".into(),
            password: Default::default(),
        };
        let edits: Vec<_> = (2..=5)
            .chain([7])
            .map(|row| json!({"row":row,"column":1,"style":{"format":"date"}}))
            .collect();
        ff_convert::workbook::edit::run(&source.path, &source.name, &json!({"edits":edits}), Some(&file.path)).unwrap();
        let p = json!({"rows":[1,2,3,4,5,6,7],"columns":[1],"copy":true,"full":true});
        let found = Window::default().run("table.window", &file, &p, None).unwrap();
        let cells: Vec<_> = (0..7).map(|i| found["data"][i]["cells"][0].clone()).collect();
        assert_eq!(cells[1], json!(["date", "45296", null, "2024-01-05"]));
        assert_eq!(cells[2], json!(["date", "45296.4375", null, "2024-01-05T10:30:00"]));
        assert_eq!(cells[3], json!(["date", "0.5", null, ""]));
        assert_eq!(cells[4], json!(["date", "45296.123456789", null, ""]));
        assert_eq!(cells[5], json!(["number", "7", null]));
        // An empty cell only says that it shows days.
        assert_eq!(cells[6], json!(["date", "", null, ""]));
    }
    #[test]
    fn copying_takes_complete_values_or_refuses_the_range() {
        let dir = tempfile::tempdir().unwrap();
        let file = Input {
            path: dir.path().join("notes.csv"),
            name: "notes.csv".into(),
            password: Default::default(),
        };
        let text = "林".repeat(2000);
        std::fs::write(&file.path, format!("Note,Id\n{text},1\n{},2\n", "x".repeat(MAX_REPLY))).unwrap();
        let mut session = Window::default();
        let mut p = json!({"rows":[2],"columns":[1]});
        let displayed = session.run("table.window", &file, &p, None).unwrap();
        assert!(displayed["data"][0]["values"][0].as_str().unwrap().ends_with('…'));
        p["copy"] = json!(true);
        let copied = session.run("table.window", &file, &p, None).unwrap();
        assert_eq!(copied["data"][0]["values"][0], text);
        p["rows"] = json!([3]);
        assert!(session.run("table.window", &file, &p, None).is_err());
    }
    #[test]
    fn a_huge_window_or_unbounded_reply_is_declined() {
        assert!(bounded(json!({"text":"x".repeat(1_048_576)})).is_err());
        assert!(bounded(json!({"text":"x".repeat(200)})).is_ok());
    }
}
