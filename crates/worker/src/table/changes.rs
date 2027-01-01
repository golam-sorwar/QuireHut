mod pictures;
use super::*;
use ff_convert::workbook::{
    edit::{self, Figure},
    save,
    store::{block, Fill},
};
use ff_core::{SheetCell, SheetKind};
use std::collections::{BTreeMap, HashMap, VecDeque};

type Key = (usize, usize);
type Entries = BTreeMap<Key, Value>;
#[derive(Default)]
pub(super) struct Book {
    sheets: BTreeMap<String, Layer>,
    revision: u64,
    filling: Option<Fill>,
    stages: Vec<Stage>,
    /// What formulas show in a workbook that is calculated by hand.
    held: held::Held,
    /// How many stages the last saved copy had.
    saved_stages: usize,
    /// The bytes of new pictures, which the steps only name.
    media: edit::Media,
}
/// A working copy with every change up to a new sheet. The new sheet is a real one in it, so it can be used like
/// any other. Undo goes back to the copy before.
struct Stage {
    file: tempfile::TempPath,
    /// What the copy was made from, for the recovery copy.
    applied: Vec<Value>,
    /// The changes before, and the sheet that had the last step. A recovered stage has none to go back to.
    before: Option<(BTreeMap<String, Layer>, String)>,
    /// It was made together with the one before, and goes with it.
    joined: bool,
}
#[derive(Default, Clone)]
struct Layer {
    entries: Entries,
    steps: Vec<Value>,
    undo: VecDeque<Delta>,
    redo: Vec<Delta>,
    current: u64,
    saved: u64,
}
#[derive(Clone)]
struct Delta {
    replacements: Vec<(Key, Option<Value>)>,
    entries_swap: Option<Entries>,
    version: u64,
    steps: Option<Vec<Value>>,
    /// A row or column that moved. The formulas of other sheets follow it, there and back.
    movement: Option<Movement>,
    /// A last step that needs all the others in a file first.
    staged: Option<Value>,
    /// The sheets after a working copy was taken back. Their changes were undone before and can be done again.
    after: Option<After>,
}
type Layers = BTreeMap<String, Layer>;
#[derive(Clone)]
struct After {
    sheets: Layers,
    /// How the sheets were then. A sheet that was changed since has other cells in the places it could go on with.
    seen: BTreeMap<String, u64>,
}
/// How the sheets are, without those that were never changed.
fn versions(sheets: &Layers) -> BTreeMap<String, u64> {
    let some = sheets.iter().filter(|(_, l)| l.current != 0);
    some.map(|(name, l)| (name.clone(), l.current)).collect()
}
/// A row or column that moved on one sheet, or all those of a recovery copy.
#[derive(Clone)]
struct Movement {
    id: u64,
    steps: Vec<Value>,
}
#[derive(Clone, Copy, PartialEq)]
enum Way {
    New,
    Back,
    Again,
}
/// Earlier forms of one reference. More steps than this can't be undone, see `undo`.
const KEPT: usize = 200;
/// A formula that lost a cell is kept in parts: each reference to another sheet, and what stands between them. A
/// reference has what it was before each step that took something from it.
fn take_kept(formula: &mut Value) -> Vec<Value> {
    match formula.as_object_mut().and_then(|f| f.remove("kept")) {
        Some(Value::Array(list)) => list,
        _ => vec![],
    }
}
fn joined(parts: &[Value]) -> Value {
    let text: String = parts.iter().filter_map(|p| p["text"].as_str()).collect();
    format!("={text}").into()
}
/// A part of a formula after a step, which is given and taken without the sign in front.
fn plain(formula: Value) -> Value {
    match formula.as_str().and_then(|f| f.strip_prefix('=')) {
        Some(text) => text.into(),
        None => formula,
    }
}
/// Lets the edits of a sheet follow its own row or column, together with what their formulas were before.
fn shifted(entries: &Entries, step: &Value, sheet: &str) -> Result<Entries> {
    let mut next = edit::shift_entries(entries, step, sheet)?;
    for entry in next.values_mut() {
        for part in entry
            .get_mut("kept")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            part["text"] = plain(edit::shift_own(&part["text"], step, sheet)?);
        }
    }
    Ok(next)
}
impl Movement {
    fn shift(&self, from: &Value, here: &str, back: bool) -> Result<Value> {
        let mut at = from.clone();
        for i in 0..self.steps.len() {
            let step = match back {
                true => edit::reversed(&self.steps[self.steps.len() - 1 - i]),
                false => self.steps[i].clone(),
            };
            if let Some(next) = edit::shift_foreign(&at, &step, here)? {
                at = next;
            }
        }
        Ok(at)
    }
    /// Lets one formula of another sheet follow. A cell that is deleted leaves #REF!, which nothing but the reference
    /// before can take back, so that stays with the cell wherever it goes.
    fn lead(&self, formula: &mut Value, here: &str, way: Way) -> Result<()> {
        let back = way == Way::Back;
        let mut parts = take_kept(formula);
        if parts.is_empty() {
            let to = self.shift(&formula["value"], here, back)?;
            if self.shift(&to, here, !back)? == formula["value"] {
                formula["value"] = to;
                return Ok(());
            }
            let text = formula["value"].as_str().ok_or_else(bad)?;
            parts = edit::pieces(text)?
                .into_iter()
                .map(|text| json!({"text":text}))
                .collect();
        }
        for part in &mut parts {
            let mut was = match part["was"].take() {
                Value::Array(list) => list,
                _ => vec![],
            };
            if let Some(i) = was.iter().position(|w| w["id"] == self.id) {
                part["text"] = was.remove(i)["text"].take();
            } else {
                // What was undone before a new step can't be done again.
                was.retain(|w| way != Way::New || w["sheet"] != here || w["back"] != true);
                let to = plain(self.shift(&part["text"], here, back)?);
                if plain(self.shift(&to, here, !back)?) != part["text"] {
                    was.push(json!({"id":self.id,"sheet":here,"back":back,"text":part["text"]}));
                    let many = was.len().saturating_sub(KEPT);
                    was.drain(..many);
                }
                part["text"] = to;
            }
            part["was"] = was.into();
        }
        formula["value"] = joined(&parts);
        if parts.iter().any(|p| p["was"].as_array().is_some_and(|w| !w.is_empty())) {
            formula["kept"] = parts.into();
        }
        Ok(())
    }
    /// Lets every formula of the other sheets follow, also in what they can undo and do again. Gives back the
    /// sheets as they were, in case the change is refused.
    fn follow(&self, sheets: &mut Layers, here: &str, way: Way) -> Result<Vec<(String, Layer)>> {
        let mut before = vec![];
        let result = (|| {
            for (name, layer) in sheets.iter_mut().filter(|(name, _)| *name != here) {
                if layer.leads_away() {
                    before.push((name.clone(), layer.clone()));
                    layer.each(&mut |formula| self.lead(formula, here, way))?;
                }
            }
            Ok(())
        })();
        if let Err(e) = result {
            sheets.extend(before);
            return Err(e);
        }
        Ok(before)
    }
}
/// Working copies that a workbook can have, and their bytes together. Each one is a whole file on the disk, and a
/// recovery copy has to make all of them again.
const STAGES: usize = 200;
const STAGED: u64 = 1 << 30;
impl Delta {
    // Invert the step in place. Layout steps swap the full entry map so moves
    // and deletes never collide or lose prior values on undo or redo.
    fn swap(&mut self, layer: &mut Layer) {
        if let Some(prev) = self.entries_swap.as_mut() {
            std::mem::swap(prev, &mut layer.entries);
        } else {
            for (k, v) in &mut self.replacements {
                *v = match v.take() {
                    Some(after) => layer.entries.insert(*k, after),
                    None => layer.entries.remove(k),
                }
            }
        }
        std::mem::swap(&mut self.version, &mut layer.current);
        if let Some(steps) = self.steps.as_mut() {
            std::mem::swap(steps, &mut layer.steps)
        }
    }
}
fn coord(e: &Value) -> Result<Key> {
    let field = |k: &str| {
        e[k].as_u64()
            .and_then(|i| usize::try_from(i).ok())
            .filter(|&i| i != 0)
            .ok_or_else(bad)
    };
    Ok((field("row")?, field("column")?))
}
fn size() -> FfError {
    FfError::invalid("Use a smaller selection. Keep the changes within 10,000 cells and 900 KB per sheet.")
}
fn index(s: &Store, (r, c): Key) -> Result<Key> {
    if c == 0 || c > s.columns() {
        return Err(bad());
    }
    Ok((s.source_index(r).ok_or_else(bad)?, c - 1))
}
/// The same for a cell that can be after the last row or column.
fn beyond(s: &Store, (r, c): Key) -> Result<Key> {
    if c == 0 || c > 16_384 {
        return Err(bad());
    }
    Ok((s.reach(r).ok_or_else(bad)?, c - 1))
}
fn set_value(cell: &mut SheetCell, kind: &str, value: &Value) -> Result<()> {
    cell.kind = match kind {
        "text" | "clear" | "empty" => SheetKind::Text,
        "boolean" | "bool" => SheetKind::Boolean,
        "date" => SheetKind::Date,
        "number" => SheetKind::Number,
        "error" => SheetKind::Error,
        _ => return Err(bad()),
    };
    let text = match value {
        Value::String(s) => s.clone(),
        Value::Bool(v) => if *v { "TRUE" } else { "FALSE" }.into(),
        Value::Number(n) => n.as_f64().filter(|n| n.is_finite()).ok_or_else(bad)?.to_string(),
        Value::Null => String::new(),
        _ => return Err(bad()),
    };
    cell.raw = text.clone();
    cell.text = text;
    cell.doubtful = false;
    Ok(())
}
impl Layer {
    /// Goes through every formula of the sheet, also those that can be undone or done again.
    fn each(&mut self, visit: &mut impl FnMut(&mut Value) -> Result<()>) -> Result<()> {
        let mut one = |entry: &mut Value| match entry["kind"] == "formula" {
            true => visit(entry),
            false => Ok(()),
        };
        for entry in self.entries.values_mut() {
            one(entry)?;
        }
        for delta in self.undo.iter_mut().chain(&mut self.redo) {
            for (_, entry) in &mut delta.replacements {
                if let Some(entry) = entry {
                    one(entry)?;
                }
            }
            for (_, entry) in delta.entries_swap.iter_mut().flatten() {
                one(entry)?;
            }
        }
        Ok(())
    }
    /// Whether a formula of this sheet names another one.
    fn leads_away(&self) -> bool {
        let leads = |e: &Value| e["kind"] == "formula" && e["value"].as_str().is_some_and(|v| v.contains('!'));
        let step = |d: &Delta| {
            d.replacements.iter().filter_map(|r| r.1.as_ref()).any(leads)
                || d.entries_swap.iter().flat_map(|m| m.values()).any(leads)
        };
        self.entries.values().any(leads) || self.undo.iter().chain(&self.redo).any(step)
    }
    fn edits(&self) -> Value {
        let bare = |entry: &Value| {
            let mut entry = entry.clone();
            take_kept(&mut entry);
            entry
        };
        Value::Array(self.entries.values().map(bare).collect())
    }
    fn build(
        &self,
        s: &Store,
        input: &Input,
        others: &[Value],
        spill_ends: &mut HashMap<Key, Key>,
        reach: &mut Key,
    ) -> Result<HashMap<Key, SheetCell>> {
        let mut next = HashMap::new();
        let has_movement = self.steps.iter().any(edit::is_movement_step);
        // A name still has its old place in the open sheet, so a new formula needs the moved workbook too.
        let formula = self.entries.values().any(|e| e["kind"] == "formula");
        let hides = |step: &Value| match step["op"].as_str() {
            Some("hideRow" | "unhideRow") => true,
            Some("fold" | "group") => step["rows"] == true,
            _ => false,
        };
        let needs_recalc = has_movement && (s.has_formulas() || formula || !others.is_empty())
            || self.steps.iter().any(hides) && s.counts_hidden_rows();
        if self.entries.is_empty() && others.is_empty() && !needs_recalc {
            return Ok(next);
        }
        if self.entries.len() > 10000 {
            return Err(size());
        }
        let edits = self.edits();
        ff_convert::data::reconcile::check_message(&edits, 898_000).map_err(|_| size())?;
        let external = self
            .entries
            .values()
            .any(|e| e["kind"] == "formula" && e["value"].as_str().is_some_and(|v| v.contains('!')));
        let calc = if (external || !others.is_empty() || needs_recalc)
            && s.summary().kind.starts_with("xls")
            && !s.needs_stream_save()
        {
            let here = json!({"sheet":s.source_name(),"edits":edits,"steps":self.steps});
            if others.is_empty() {
                let mut req = here;
                req["editsAfterLayout"] = json!(true);
                let mut response = edit::run(&input.path, &input.name, &req, None)?;
                if let Some(item) = response["sheets"]
                    .as_array_mut()
                    .and_then(|list| list.iter_mut().find(|r| r["sheet"] == s.source_name()))
                {
                    item["result"].take()
                } else {
                    response
                }
            } else {
                let mut all = others.to_vec();
                all.push(here);
                let mut response = edit::run(
                    &input.path,
                    &input.name,
                    &json!({"sheets":all,"editsAfterLayout":true}),
                    None,
                )?;
                let item = response["sheets"]
                    .as_array_mut()
                    .and_then(|list| list.iter_mut().find(|r| r["sheet"] == s.source_name()))
                    .ok_or_else(bad)?;
                item["result"].take()
            }
        } else if self.entries.is_empty() {
            return Ok(next);
        } else {
            edit::calculate_store(s, &edits)?
        };
        for (&key, e) in &self.entries {
            let at = index(s, key)?;
            let mut cell = s.details(at.0, at.1);
            if let Some(kind) = e["kind"].as_str() {
                if kind == "formula" {
                    cell.formula = Some(e["value"].as_str().ok_or_else(bad)?.trim_start_matches('=').to_owned());
                    cell.raw.clear();
                    cell.text.clear();
                    cell.doubtful = true;
                } else {
                    cell.formula = None;
                    set_value(&mut cell, kind, &e["value"])?;
                }
            }
            next.insert(at, cell);
        }
        // The cells of an array can go further than the formula itself. A streamed copy has no row for them.
        let mut index = |s: &Store, key: Key| match s.needs_stream_save() {
            true => index(s, key),
            false => {
                let at = beyond(s, key)?;
                *reach = (reach.0.max(at.0 + 1), reach.1.max(at.1 + 1));
                Ok(at)
            }
        };
        for field in ["results", "updated"] {
            for e in calc[field].as_array().into_iter().flatten() {
                let root = coord(e)?;
                let at = index(s, root)?;
                if let Some(end) = e.get("spillEnd") {
                    let end: Key = serde_json::from_value(end.clone()).map_err(|_| bad())?;
                    index(s, end)?;
                    spill_ends.insert(root, end);
                }
                let cell = next.entry(at).or_insert_with(|| s.details(at.0, at.1));
                if let Some(formula) = e["formula"].as_str() {
                    cell.formula = Some(formula.to_owned());
                }
                if field == "updated" && cell.formula.is_none() && e["spill"] != true {
                    continue;
                }
                set_value(cell, e["kind"].as_str().unwrap_or("number"), &e["value"])?;
            }
        }
        for e in calc["marked"].as_array().into_iter().flatten() {
            let at = index(s, coord(e)?)?;
            next.entry(at).or_insert_with(|| s.details(at.0, at.1)).doubtful = true;
        }
        for key in calc["stale"].as_array().into_iter().flatten() {
            let at = index(s, serde_json::from_value(key.clone()).map_err(|_| bad())?)?;
            next.entry(at).or_insert_with(|| s.details(at.0, at.1)).doubtful = true;
        }
        if calc["partly"] == true && self.entries.values().any(|e| e["kind"].is_string()) {
            for at in s.solved_cells() {
                next.entry(at).or_insert_with(|| SheetCell {
                    doubtful: true,
                    ..s.details(at.0, at.1)
                });
            }
        }
        for (&key, e) in &self.entries {
            let at = index(s, key)?;
            let Some(cell) = next.get_mut(&at) else { continue };
            let style = &e["style"];
            if let Some(code) = style["format"].as_str() {
                let decimals = match style["decimals"].as_u64() {
                    Some(n) => Some(u8::try_from(n).map_err(|_| bad())?),
                    None => None,
                };
                cell.text = s.format_value(cell, code, decimals, style["symbol"].as_str())?;
            }
        }
        Ok(next)
    }
    fn rebuild(&self, s: &mut Store, candidate: Option<Fill>, input: &Input, others: &[Value]) -> Result<()> {
        let old = s.changes(HashMap::new());
        let prior = s.fill.take();
        let before = (s.rows(), s.columns());
        let result = (|| -> Result<()> {
            let mut spill_ends = HashMap::new();
            let mut reach = self.grow(s)?;
            let next = self.build(s, input, others, &mut spill_ends, &mut reach)?;
            s.changes(next);
            s.grow(reach.0, reach.1);
            if let Some(step) = self.steps.iter().find(|p| p["op"] == "fill") {
                s.fill = Some(
                    if let Some(fill) = candidate.filter(|f| f.matches(s) && f.step() == *step) {
                        fill
                    } else {
                        let mut fill = Fill::from_step(s, step)?;
                        while fill.progress(s)?.is_some() {}
                        fill
                    },
                );
            }
            s.spill_ends = spill_ends;
            Ok(())
        })();
        if result.is_err() {
            s.changes(old);
            s.fill = prior;
            s.grow(before.0, before.1);
        }
        result
    }
    /// Lets the sheet go on until its last typed cell, and says where that is.
    fn grow(&self, s: &mut Store) -> Result<Key> {
        let mut end = (0, 0);
        for &key in self.entries.keys() {
            let at = beyond(s, key)?;
            end = (end.0.max(at.0 + 1), end.1.max(at.1 + 1));
        }
        if !s.holds(end.0, end.1) {
            return Err(FfError::invalid(
                "This cell is too far from the data of the sheet. Choose one closer to it.",
            ));
        }
        s.grow(end.0, end.1);
        Ok(end)
    }
    fn with_steps(&self, steps: Vec<Value>, version: u64) -> Result<Delta> {
        if steps.iter().filter(|s| s["op"] == "fill").count() > 1 {
            return Err(size());
        }
        ff_convert::data::reconcile::check_message(&steps, 256_000).map_err(|_| size())?;
        Ok(Delta {
            version,
            replacements: vec![],
            entries_swap: None,
            steps: Some(steps),
            movement: None,
            staged: None,
            after: None,
        })
    }
    /// `again` is for edits of a recovery copy, which were checked when they were typed. Lists, hidden rows and merged
    /// cells can have changed since then.
    fn merge(&self, a: &Active, p: &Value, version: u64, again: bool) -> Result<Delta> {
        let edits = p["edits"]
            .as_array()
            .filter(|e| !e.is_empty() && e.len() <= 10_000)
            .ok_or_else(size)?;
        let view = p["view"] == true;
        let mut replacements = Vec::with_capacity(edits.len());
        let mut seen = HashSet::new();
        let mut typed = vec![];
        for change in edits {
            let (r, c) = coord(change)?;
            let key = if view {
                let row = a.row_at(r - 1).ok_or_else(|| match a.open_ended() {
                    true => bad(),
                    false => FfError::invalid(
                        "Clear filters and restore the original order before typing below the last row.",
                    ),
                })?;
                (a.store.source_row(row), a.col_at(c - 1).ok_or_else(bad)? + 1)
            } else {
                (r, c)
            };
            let at = beyond(&a.store, key)?;
            if a.store.protected() && (change["style"].is_object() || !a.store.unlocked(at.0, at.1)) {
                return Err(edit::protected());
            }
            if let (Some(kind), value) = (change["kind"].as_str(), change["value"].as_str().unwrap_or("")) {
                if !again {
                    a.store.check_typed(at.0, at.1, kind, value)?;
                    typed.push(((at.0 + 1, at.1 + 1), kind, value, replacements.len()));
                }
            }
            if change["kind"].is_string() {
                if self.entries.get(&key).is_none_or(|entry| entry["kind"].is_null())
                    && a.store.details(at.0, at.1).formula.is_some()
                {
                    return Err(FfError::invalid(
                        "An existing formula is protected. Choose another cell.",
                    ));
                }
                for rule in self.steps.iter().filter(|s| s["op"] == "choiceList") {
                    let bound = |k: &str| rule[k].as_u64().unwrap_or(0) as usize;
                    if (bound("firstRow")..=bound("lastRow")).contains(&key.0)
                        && (bound("firstColumn")..=bound("lastColumn")).contains(&key.1)
                        && change["kind"] != "clear"
                        && rule["values"]
                            .as_array()
                            .is_none_or(|list| !list.contains(&change["value"]))
                    {
                        return Err(FfError::invalid("Choose a value from the list for this cell."));
                    }
                }
            }
            let hidden = a.store.hides_row(key.0) || a.store.hidden_columns().contains(&key.1);
            if !seen.insert(key) || hidden && !again {
                return Err(bad());
            }
            if !again
                && a.store.merged().iter().any(|&[r1, c1, r2, c2]| {
                    (r1..=r2).contains(&key.0) && (c1..=c2).contains(&key.1) && key != (r1, c1)
                })
            {
                return Err(FfError::invalid("Edit the first cell of a merged range."));
            }
            let mut entry = self
                .entries
                .get(&key)
                .cloned()
                .unwrap_or_else(|| json!({"row":key.0,"column":key.1}));
            if !change["kind"].is_null() {
                take_kept(&mut entry);
                entry["kind"] = change["kind"].clone();
                entry["value"] = change.get("value").cloned().unwrap_or(json!(""));
            }
            if let Some(style) = change.get("style") {
                let style = style.as_object().ok_or_else(bad)?;
                if style.get("reset") == Some(&json!(true)) {
                    entry["style"] = json!({});
                }
                for (prop, v) in style {
                    entry["style"][prop] = v.clone();
                }
            }
            let own = a.store.own();
            let past = at.0 >= own.0 || at.1 >= own.1;
            let bare = entry["style"].as_object().is_none_or(serde_json::Map::is_empty);
            if past && bare && matches!(entry["kind"].as_str(), None | Some("clear")) {
                // An empty cell after the data is not kept, so the sheet ends where it did.
                if self.entries.contains_key(&key) {
                    replacements.push((key, None));
                }
                continue;
            }
            replacements.push((key, Some(entry)));
        }
        let headings: Vec<_> = typed.iter().map(|&(at, kind, value, _)| (at, kind, value)).collect();
        for i in a.store.headings_typed(&headings)? {
            if let Some(entry) = &mut replacements[typed[i].3].1 {
                entry["kind"] = json!("text");
            }
        }
        Ok(Delta {
            version,
            replacements,
            entries_swap: None,
            steps: None,
            movement: None,
            staged: None,
            after: None,
        })
    }
}
fn sync_active_layout(a: &mut Active, steps: &[Value]) -> Result<()> {
    let has_layout = steps.iter().any(|s| s["op"] != "fill");
    if !has_layout {
        a.store.clear_layout();
    } else {
        a.store.apply_live_layout(steps)?;
    }
    a.measure();
    Ok(())
}
pub(super) fn excel(a: &Active) -> bool {
    matches!(a.store.summary().kind.as_str(), "xlsx" | "xlsm")
}
/// The chart that fits the chosen cells best, or the filled cells around a single one.
fn suggested(a: &Active, range: &Range) -> Result<Figure> {
    let s = &a.store;
    let none = || FfError::invalid("Select the cells with the names and numbers for the chart first.");
    let cell = |r: usize, c: usize| {
        a.order
            .get(r)
            .zip(a.cols.get(c))
            .map(|(&r, &c)| s.details(r as usize, c))
    };
    let filled = |r: usize, c: usize| cell(r, c).is_some_and(|v| !v.raw.trim().is_empty());
    let number =
        |r: usize, c: usize| cell(r, c).is_some_and(|v| v.kind == SheetKind::Number && v.raw.parse::<f64>().is_ok());
    let (mut top, mut left) = (range.first_row - 1, range.first_column - 1);
    let (mut bottom, mut right) = (
        range.last_row.min(a.order.len()) - 1,
        range.last_column.min(a.cols.len()) - 1,
    );
    if (top, left) == (bottom, right) {
        loop {
            let before = (top, bottom, left, right);
            let row = |r: usize| (left.saturating_sub(1)..=right + 1).any(|c| filled(r, c));
            if top > 0 && row(top - 1) {
                top -= 1;
            }
            if bottom - top < edit::POINTS && row(bottom + 1) {
                bottom += 1;
            }
            let column = |c: usize| (top.saturating_sub(1)..=bottom + 1).any(|r| filled(r, c));
            if left > 0 && column(left - 1) {
                left -= 1;
            }
            if right - left < 64 && column(right + 1) {
                right += 1;
            }
            if before == (top, bottom, left, right) {
                break;
            }
        }
    }
    bottom = bottom.min(top + edit::POINTS);
    let words = |r: usize, c: usize| filled(r, c) && !number(r, c);
    let mut names = bottom > top && (left..=right).any(|c| words(top, c) && number(top + 1, c));
    let start = top + usize::from(names);
    // A row with the sum of the others would dwarf them.
    let sum = cell(bottom, left)
        .map(|v| v.raw.trim().to_lowercase())
        .unwrap_or_default();
    if bottom > start && matches!(sum.as_str(), "total" | "sum" | "grand total" | "gesamt" | "summe") {
        bottom -= 1;
    }
    let share = |c: usize, test: &dyn Fn(usize, usize) -> bool| {
        let some: Vec<_> = (start..=bottom).filter(|&r| filled(r, c)).collect();
        !some.is_empty() && some.iter().filter(|&&r| test(r, c)).count() * 2 > some.len()
    };
    let year = |r: usize, c: usize| {
        cell(r, c).is_some_and(|v| {
            v.raw
                .parse::<f64>()
                .is_ok_and(|n| n.fract() == 0. && (1900. ..=2100.).contains(&n))
        })
    };
    let years = right > left && (start..=bottom).all(|r| year(r, left));
    let first = (left + usize::from(years)..=right)
        .find(|&c| share(c, &number))
        .ok_or_else(none)?;
    let last = (first..=right)
        .take_while(|&c| share(c, &number))
        .take(edit::SERIES)
        .last()
        .ok_or_else(none)?;
    let mut labels = first > left;
    let scatter = !labels && last > first && bottom - start >= 4 && first == left;
    labels |= scatter;
    let left = if labels && !scatter { first - 1 } else { first };
    let points = bottom - start + 1;
    let series = last + 1 - left - usize::from(labels);
    // A short list with many columns reads better the other way round.
    let across = names && labels && !scatter && points < series && points <= edit::SERIES;
    let dates = labels && (years || share(left, &|r, c| cell(r, c).is_some_and(|v| v.kind == SheetKind::Date)));
    let long = labels
        && (start..=bottom)
            .take(12)
            .any(|r| cell(r, left).is_some_and(|v| v.text.chars().count() > 14));
    let kind = match () {
        _ if scatter => "Scatter",
        _ if dates || points.max(if across { series } else { 0 }) > 24 => "Line",
        _ if long && !across => "Bar",
        _ => "Column",
    };
    let shown = if across { points } else { series };
    let title = if shown == 1 && names {
        cell(top, last)
            .map(|v| v.text.chars().filter(|c| !c.is_control()).take(120).collect())
            .unwrap_or_default()
    } else {
        String::new()
    };
    let at = |r: usize| s.source_row(a.order[r] as usize);
    if across {
        std::mem::swap(&mut names, &mut labels);
    }
    let colours = [
        "#257de0", "#f47230", "#00b894", "#f2a600", "#ee7fac", "#008a17", "#6a4ce2", "#ec4647",
    ];
    Ok(Figure {
        kind: kind.into(),
        title,
        first_row: at(top),
        last_row: at(bottom),
        first_column: a.cols[left] + 1,
        last_column: a.cols[last] + 1,
        across,
        names,
        labels,
        colours: colours.iter().take(shown).map(|c| (*c).to_owned()).collect(),
        values: shown == 1 && points <= 12,
        legend: shown > 1,
        ..Default::default()
    })
}
/// The labels and numbers a chart takes from the sheet. Hidden rows and columns are left out, as in Excel.
fn shown(s: &Store, look: &Figure, budget: &mut usize) -> Value {
    let cells = |[a, b, c, d]: [usize; 4]| -> Vec<(usize, usize)> {
        (a..=c)
            .flat_map(|r| (b..=d).map(move |c| (r, c)))
            .filter(|(r, c)| !s.hides_row(*r) && !s.hidden_columns().contains(c))
            .collect()
    };
    let text = |(r, c): (usize, usize)| match s.source_index(r) {
        Some(i) if c <= s.columns() => s.value(i, c - 1).chars().take(120).collect::<String>(),
        _ => String::new(),
    };
    let number = |(r, c): (usize, usize)| {
        let i = s.source_index(r).filter(|_| c <= s.columns())?;
        let raw = s.raw(i, c - 1);
        raw.trim().parse::<f64>().ok().filter(|n| n.is_finite())
    };
    let (labels, lines) = look.cells();
    let mut series = Vec::new();
    for line in lines {
        let list = cells(line.values);
        let Some(left) = budget.checked_sub(list.len()) else {
            return Value::Null;
        };
        *budget = left;
        let name = line.name.map(|n| text((n[0], n[1]))).unwrap_or_default();
        series.push(json!({"name":name,"values":list.into_iter().map(number).collect::<Vec<_>>()}));
    }
    let list = labels.map(cells).unwrap_or_default();
    let places: Vec<_> = list.iter().map(|&at| number(at)).collect();
    json!({"labels":list.into_iter().map(text).collect::<Vec<_>>(),"places":places,"series":series})
}
/// A large workbook is not written before it is saved, so what a merge would cover is looked for here.
fn only_first_filled(s: &Store, step: &Value) -> Result<()> {
    let at = |key: &str| index_of(&step[key]);
    let (top, left, bottom, right) = (at("firstRow")?, at("firstColumn")?, at("lastRow")?, at("lastColumn")?);
    if bottom < top || right < left || (bottom - top + 1).saturating_mul(right - left + 1) > 100_000 {
        return Err(FfError::invalid("Merge up to 100,000 cells at a time."));
    }
    let (rows, columns) = (s.rows().min(bottom + 1), s.columns().min(right + 1));
    let filled = |r: usize, c: usize| !s.raw(r, c).is_empty() || s.details(r, c).formula.is_some();
    if (top..rows).any(|r| (left..columns).any(|c| (r, c) != (top, left) && filled(r, c))) {
        return Err(FfError::invalid(
            "Only the first cell of a merged range can contain a value. Move the other values first.",
        ));
    }
    Ok(())
}
/// Like the merge above: a large workbook would say only when it is saved that these cells have a check.
fn no_check_yet(s: &Store, steps: &[Value], step: &Value) -> Result<()> {
    let area = |step: &Value| -> Result<[usize; 4]> {
        let at = |key: &str| index_of(&step[key]).map(|n| n + 1);
        Ok([at("firstRow")?, at("firstColumn")?, at("lastRow")?, at("lastColumn")?])
    };
    let [top, left, bottom, right] = area(step)?;
    let lists = steps.iter().filter(|s| s["op"] == "choiceList").map(area);
    let over = |[a, b, c, d]: [usize; 4]| a <= bottom && top <= c && b <= right && left <= d;
    if s.has_check([top, left, bottom, right]) || lists.flatten().any(over) {
        return Err(FfError::invalid("This range already has a validation rule."));
    }
    Ok(())
}
fn index_of(n: &Value) -> Result<usize> {
    n.as_u64().and_then(|n| (n as usize).checked_sub(1)).ok_or_else(bad)
}
fn adds(step: &Value) -> bool {
    matches!(step["op"].as_str(), Some("addSheet" | "copySheet"))
}
/// Steps that are written into the working copy at once, so the screen shows what the file says.
fn settles(step: &Value) -> bool {
    match step["op"].as_str() {
        Some(
            "dataCheck" | "clearRules" | "name" | "columnWidths" | "pageSetup" | "protect" | "group" | "view"
            | "calcMode",
        ) => true,
        Some("table" | "changeTable" | "dropTable") => true,
        Some("colourRule") => !matches!(step["kind"].as_str(), Some("less" | "greater" | "contains")),
        _ => false,
    }
}
/// The filled cells around one, up to the next empty row and column, without the titles above them. Rows and columns are counted from one.
fn filled_around(s: &Store, row: usize, column: usize) -> (usize, usize, usize, usize) {
    let filled = |r: usize, c: usize| r <= s.rows() && c <= s.columns() && !s.raw(r - 1, c - 1).trim().is_empty();
    let (mut a, mut b, mut c, mut d) = (row, column, row, column);
    loop {
        let before = (a, b, c, d);
        let line = |r: usize| (b.saturating_sub(1).max(1)..=d + 1).any(|k| filled(r, k));
        while a > 1 && line(a - 1) {
            a -= 1;
        }
        while line(c + 1) {
            c += 1;
        }
        let side = |k: usize| (a.saturating_sub(1).max(1)..=c + 1).any(|r| filled(r, k));
        while b > 1 && side(b - 1) {
            b -= 1;
        }
        while side(d + 1) {
            d += 1;
        }
        if before == (a, b, c, d) {
            // Titles above the headings stand alone in their rows.
            let lone = |r: &usize| (b..=d).filter(|&k| filled(*r, k)).count() == 1;
            a = (a..=row).find(|r| !lone(r)).unwrap_or(a);
            return (a, b, c, d);
        }
    }
}
/// A step for a table with the words that the screen shows in its first row, so that a day stays a day.
fn with_headings(s: &Store, step: &Value) -> Result<Value> {
    let at = |v: &Value| v.as_u64().map(|n| n as usize).filter(|n| *n > 0).ok_or_else(bad);
    let (row, first, last) = if step["op"] == "table" {
        (
            at(&step["firstRow"])?,
            at(&step["firstColumn"])?,
            at(&step["lastColumn"])?,
        )
    } else if step["area"].is_null() {
        return Ok(step.clone());
    } else {
        (at(&step["area"][0])?, at(&step["area"][1])?, at(&step["area"][3])?)
    };
    if last < first || last > 16_384 {
        return Err(bad());
    }
    let mut step = step.clone();
    let mut area = (row, first, at(&step["lastRow"]).unwrap_or(row), last);
    if step["op"] == "table" && (area.0, area.1) == (area.2, area.3) {
        area = filled_around(s, row, first);
        (step["firstRow"], step["firstColumn"]) = (json!(area.0), json!(area.1));
        (step["lastRow"], step["lastColumn"]) = (json!(area.2), json!(area.3));
    }
    let (row, first, _, last) = area;
    let shown = |c: usize| {
        if row <= s.rows() && c <= s.columns() {
            s.value(row - 1, c - 1).chars().take(256).collect()
        } else {
            String::new()
        }
    };
    step["shown"] = json!((first..=last).map(shown).collect::<Vec<String>>());
    Ok(step)
}
/// Steps that a very large workbook can take. It is written while it is read, so nothing else can change in it.
fn streams(step: &Value) -> bool {
    match step["op"].as_str() {
        Some("insertRow" | "deleteRow" | "hideRow" | "unhideRow" | "freeze" | "unfreeze") => true,
        Some("merge" | "unmerge" | "choiceList") => true,
        Some("colourRule") => !settles(step),
        _ => false,
    }
}
fn streamed(sheet: &Value) -> bool {
    sheet["steps"].as_array().is_some_and(|list| list.iter().all(streams))
}
fn request(sheets: &[Value]) -> Value {
    if let [one] = sheets {
        let mut one = one.clone();
        one["editsAfterLayout"] = json!(true);
        one
    } else {
        json!({"sheets":sheets,"editsAfterLayout":true})
    }
}
impl Book {
    /// Counts up with every change of the workbook.
    pub(super) fn revision(&self) -> u64 {
        self.revision
    }
    /// Whether rows or columns of any sheet have other places than in the file.
    pub(super) fn moved(&self) -> bool {
        let moves = |op: &str| {
            ["insert", "delete", "move"].iter().any(|s| op.starts_with(s))
                && (op.ends_with("Row") || op.ends_with("Column"))
        };
        let steps = self.sheets.values().flat_map(|l| &l.steps);
        steps.filter_map(|s| s["op"].as_str()).any(moves)
    }
    /// The file to read: the original, or the working copy with the newest sheet.
    pub(super) fn input(&self, original: &Input) -> Input {
        let mut input = original.clone();
        if let Some(stage) = self.stages.last() {
            input.path = stage.file.to_path_buf();
        }
        input
    }
    fn changed(&self) -> Vec<Value> {
        self.sheets
            .iter()
            .filter(|(_, l)| !l.entries.is_empty() || !l.steps.is_empty())
            .map(|(name, l)| json!({"sheet":name,"edits":l.edits(),"steps":l.steps}))
            .collect()
    }
    fn stage(input: &Input, applied: Vec<Value>, media: &edit::Media) -> Result<Stage> {
        let file = tempfile::Builder::new()
            .prefix("sheet-stage-")
            .tempfile()?
            .into_temp_path();
        if let Some(p) = applied[0].get("paste") {
            let sheet = applied[0]["sheet"].as_str().ok_or_else(bad)?;
            let store = Store::open(File::open(&input.path)?, &input.name, sheet, &Default::default())?;
            let text = p["text"].as_str().ok_or_else(bad)?;
            let cells = block(
                &store,
                index_of(&p["row"])?,
                index_of(&p["column"])?,
                text,
                p["formulas"] == true,
            )?;
            edit::paste(&input.path, &input.name, sheet, cells, &file)?;
        } else {
            edit::run_with(&input.path, &input.name, &request(&applied), media.clone(), Some(&file))?;
        }
        if file.metadata()?.len() > 32 << 20 {
            return Err(FfError::invalid(
                "The workbook would be too large to go on with here. Save a copy without the largest changes.",
            ));
        }
        Ok(Stage {
            file,
            applied,
            before: None,
            joined: false,
        })
    }
    /// A working copy with all changes but the last, and one with that change too.
    fn two_stages(
        input: &Input,
        mut applied: Vec<Value>,
        sheet: &str,
        named: &str,
        last: Value,
        media: &edit::Media,
    ) -> Result<Vec<Stage>> {
        let paste = matches!(last["op"].as_str(), Some("paste" | "putBack"));
        for own in applied.iter_mut().filter(|s| !paste && s["sheet"] == sheet) {
            own["steps"].as_array_mut().and_then(Vec::pop);
        }
        applied.retain(|s| {
            let some = |key: &str| s[key].as_array().is_some_and(|l| !l.is_empty());
            some("steps") || some("edits")
        });
        let last = match last["op"].as_str() {
            Some("putBack") => last["sheets"].as_array().cloned().ok_or_else(bad)?,
            Some("paste") => vec![json!({"sheet":named,"paste":last})],
            _ => vec![json!({"sheet":named,"edits":[],"steps":[last]})],
        };
        if applied.is_empty() {
            return Ok(vec![Self::stage(input, last, media)?]);
        }
        let first = Self::stage(input, applied, media)?;
        let next = Input {
            path: first.file.to_path_buf(),
            ..input.clone()
        };
        let mut second = Self::stage(&next, last, media)?;
        second.joined = true;
        Ok(vec![first, second])
    }
    /// Only while nothing was changed since, so that no other edit is lost on the way. An edit can be too old to be
    /// undone and still be there.
    fn can_unstage(&self) -> bool {
        let still = |l: &Layer| l.undo.is_empty() && l.entries.is_empty() && l.steps.is_empty();
        self.stages.last().is_some_and(|s| s.before.is_some()) && self.sheets.values().all(still)
    }
    /// Says it before the limit is reached, while everything can still be saved and restored. The last change before
    /// the limit can go over it, so a recovery copy may be larger.
    fn room(&self, more: usize, most: u64) -> Result<()> {
        let sizes = self.stages.iter().filter_map(|s| s.file.metadata().ok());
        if self.stages.len() + more > STAGES || sizes.map(|m| m.len()).sum::<u64>() > most {
            return Err(FfError::invalid(
                "This workbook holds as many changes of this kind as it can. Save a copy, open it and go on there.",
            ));
        }
        Ok(())
    }
    fn unstage(&mut self) -> Result<Value> {
        let last = self.stages.pop().ok_or_else(bad)?;
        self.held = Default::default();
        if last.joined {
            self.stages.pop();
        }
        let (sheets, at) = last.before.ok_or_else(bad)?;
        let after = std::mem::replace(&mut self.sheets, sheets);
        let layer = self.sheets.get_mut(&at).ok_or_else(bad)?;
        let mut step = layer.undo.pop_back().ok_or_else(bad)?;
        step.swap(layer);
        step.after = Some(After {
            sheets: after,
            seen: versions(&self.sheets),
        });
        self.sheets.get_mut(&at).ok_or_else(bad)?.redo.push(step);
        self.revision += 1;
        Ok(json!({"revision":self.revision,"reopen":at}))
    }
    fn push(&mut self, stage: Stage) {
        self.stages.push(stage);
        self.held = Default::default();
        if self.saved_stages >= self.stages.len() {
            self.saved_stages = usize::MAX;
        }
        self.revision += 1;
    }
    /// Makes every step of a recovery copy again. It is checked like any other change.
    fn restore(&mut self, a: &Active, input: &Input, book: &Value) -> Result<Value> {
        if !self.stages.is_empty() || !self.changed().is_empty() {
            return Err(FfError::invalid(
                "Undo or save the changes before restoring the recovery copy.",
            ));
        }
        let lists = book["stages"]
            .as_array()
            .filter(|l| l.len() <= STAGES)
            .ok_or_else(bad)?;
        let mut next = Book {
            revision: self.revision,
            media: self.media.clone(),
            ..Default::default()
        };
        let mut reopen = a.store.source_name().to_owned();
        for list in lists {
            let applied = list.as_array().filter(|l| !l.is_empty()).ok_or_else(bad)?;
            if let Some(name) = applied
                .iter()
                .flat_map(|s| s["steps"].as_array().into_iter().flatten())
                .rfind(|s| adds(s))
                .and_then(|s| s["name"].as_str())
            {
                name.clone_into(&mut reopen);
            } else if let Some(name) = applied[0]["sheet"].as_str() {
                name.clone_into(&mut reopen);
            }
            next.room(1, 2 * STAGED)?;
            let stage = Self::stage(&next.input(input), applied.clone(), &next.media)?;
            next.push(stage);
        }
        for sheet in book["sheets"].as_array().into_iter().flatten() {
            let mut entries = Entries::new();
            for e in sheet["edits"].as_array().into_iter().flatten() {
                entries.insert(coord(e)?, e.clone());
            }
            let layer = Layer {
                entries,
                steps: sheet["steps"].as_array().cloned().unwrap_or_default(),
                current: 1,
                ..Default::default()
            };
            if layer.steps.iter().any(|s| adds(s) || settles(s)) {
                return Err(bad());
            }
            next.sheets
                .insert(sheet["sheet"].as_str().ok_or_else(bad)?.to_owned(), layer);
        }
        // The changes since the last new sheet have to fit too, before the recovery copy counts as restored.
        let rest = next.changed();
        if !rest.is_empty() && next.stages.is_empty() && a.store.needs_stream_save() {
            let trial = tempfile::NamedTempFile::new()?;
            next.stream(a, input, &rest, trial.path(), true)?;
        } else if !rest.is_empty() {
            let at = next.input(input);
            edit::run(&at.path, &at.name, &request(&rest), None)?;
        }
        next.revision += 1;
        let revision = next.revision;
        *self = next;
        Ok(json!({"revision":revision,"reopen":reopen}))
    }
    /// Writes the changes of a workbook that is only read once.
    fn stream(&self, a: &Active, input: &Input, sheets: &[Value], path: &Path, again: bool) -> Result<Value> {
        if sheets.len() > 32 || !sheets.iter().all(streamed) {
            return Err(size());
        }
        ff_convert::data::reconcile::check_message(&sheets, 900_000).map_err(|_| size())?;
        let open = |name: &str| {
            let mut store = Store::open(File::open(&input.path)?, &input.name, name, &a.options)?;
            if let Some(layer) = self.sheets.get(name) {
                layer.grow(&mut store)?;
                if layer.steps.iter().any(|s| s["op"] != "fill") {
                    store.apply_live_layout(&layer.steps)?;
                }
                layer.rebuild(&mut store, None, input, &[])?;
            }
            Ok(store)
        };
        // The open sheet has its changes already, unless they come from a recovery copy.
        let fresh = if again { Some(open(a.store.name())?) } else { None };
        let shown = fresh.as_ref().unwrap_or(&a.store);
        ff_convert::workbook::stream_save::export_sheets(&input.path, path, shown, sheets, open)
    }
    pub(super) fn guard(&self, p: &Value) -> Result<()> {
        if p.get("revision").is_some_and(|x| x.as_u64() != Some(self.revision)) {
            return Err(FfError::invalid(
                "The workbook session changed. Reopen this file and restore your recovery copy.",
            ));
        }
        Ok(())
    }
    /// Sheets with a new name that is not saved yet: the name in the file, then the new one.
    fn names(&self) -> Vec<(String, String)> {
        self.sheets
            .iter()
            .filter_map(|(source, l)| {
                let step = l.steps.iter().rev().find(|s| s["op"] == "renameSheet")?;
                Some((source.clone(), step["name"].as_str()?.to_owned()))
            })
            .collect()
    }
    /// Formulas are kept with the names in the file. A person sees and types the new ones.
    pub(super) fn show_names(&self, reply: &mut Value) {
        fn walk(v: &mut Value, names: &[(String, String)]) {
            match v {
                Value::Array(list) => list.iter_mut().for_each(|v| walk(v, names)),
                Value::Object(map) => {
                    for (key, v) in map {
                        match v {
                            Value::String(s) if key == "formula" => *s = edit::rename_sheets(s, names),
                            _ => walk(v, names),
                        }
                    }
                }
                _ => {}
            }
        }
        let names = self.names();
        if !names.is_empty() {
            walk(reply, &names);
        }
    }
    /// The rows and columns of other sheets that moved and are not in the file yet.
    pub(super) fn moves(&self, s: &Store) -> Vec<(String, Value)> {
        let others = self.sheets.iter().filter(|(name, _)| name.as_str() != s.source_name());
        let steps = others.flat_map(|(name, l)| l.steps.iter().map(move |step| (name, step)));
        let moved = steps.filter(|(_, step)| edit::is_movement_step(step));
        moved.map(|(name, step)| (name.clone(), step.clone())).collect()
    }
    fn others(&self, s: &Store) -> Vec<Value> {
        self.sheets
            .iter()
            .filter(|(name, l)| name.as_str() != s.source_name() && (!l.entries.is_empty() || !l.steps.is_empty()))
            .map(|(name, l)| json!({"sheet":name,"edits":l.edits(),"steps":l.steps}))
            .collect()
    }
    pub(super) fn load(&mut self, a: &mut Active, input: &Input) -> Result<()> {
        if !a.preview {
            let others = self.others(&a.store);
            if let Some(layer) = self.sheets.get(a.store.source_name()) {
                layer.grow(&mut a.store)?;
                if layer.steps.iter().any(|s| s["op"] != "fill") {
                    sync_active_layout(a, &layer.steps)?;
                }
                layer.rebuild(&mut a.store, None, input, &others)?;
                a.measure();
            } else if !others.is_empty()
                && a.store
                    .summary()
                    .sheets
                    .iter()
                    .any(|info| info.name == a.store.name() && !info.hidden)
            {
                Layer::default().rebuild(&mut a.store, None, input, &others)?;
            }
            self.held.keep(&mut a.store, false);
        }
        Ok(())
    }
    /// Every sheet of the workbook, in the order of the tabs.
    pub(super) fn tabs(&self, a: &Active) -> Vec<whole::Tab> {
        let names = self.names();
        let tab = |info: ff_core::SheetInfo| {
            // The open sheet can list itself with its new name already.
            let own = names
                .iter()
                .find(|(source, new)| *new == info.name || *source == info.name);
            whole::Tab {
                source: own.map_or_else(|| info.name.clone(), |n| n.0.clone()),
                name: own.map_or(info.name, |n| n.1.clone()),
                hidden: info.hidden,
            }
        };
        a.store.summary().sheets.into_iter().map(tab).collect()
    }
    /// Another sheet with its changes, without leaving the open one.
    pub(super) fn other(&self, input: &Input, name: &str, options: &DataImportOptions) -> Result<Store> {
        let mut store = Store::open(File::open(&input.path)?, &input.name, name, options)?;
        let others = self.others(&store);
        if let Some(layer) = self.sheets.get(name) {
            layer.grow(&mut store)?;
            if layer.steps.iter().any(|s| s["op"] != "fill") {
                store.apply_live_layout(&layer.steps)?;
            }
            layer.rebuild(&mut store, None, input, &others)?;
        } else if !others.is_empty() && !store.summary().sheets.iter().any(|i| i.name == name && i.hidden) {
            Layer::default().rebuild(&mut store, None, input, &others)?;
        }
        Ok(store)
    }
    /// The comment or link that was given to a cell and is not saved yet. An empty one takes away what the file has.
    pub(super) fn attached(&self, s: &Store, op: &str, row: usize, col: usize) -> Option<&str> {
        let (row, col) = (s.source_row(row), col + 1);
        let steps = &self.sheets.get(s.source_name())?.steps;
        let step = steps
            .iter()
            .rfind(|p| p["op"] == op && p["firstRow"] == row && p["firstColumn"] == col)?;
        step[if op == "link" { "address" } else { "text" }].as_str()
    }
    /// The charts of the sheet as they are now, each with the numbers it shows.
    pub(super) fn charts(&self, a: &Active) -> Result<Value> {
        let s = &a.store;
        let steps = self.sheets.get(s.source_name()).map_or(&[][..], |l| &l.steps);
        let mut list = Vec::new();
        for chart in s.charts() {
            let mut chart = Some(chart.clone());
            for step in steps.iter().filter(|p| edit::is_movement_step(p)) {
                if let Some(old) = chart {
                    // The file refuses the same move when it can't be followed, so this only guards the picture.
                    chart = edit::shift_overlay_step(&old, step, s.source_name()).ok().flatten();
                }
            }
            list.extend(chart);
        }
        for step in steps.iter().filter(|p| p["op"] == "chart") {
            let at = list.iter().position(|c| c["id"] == step["id"]);
            if step["place"].is_null() && step["look"].is_null() {
                if let Some(i) = at {
                    list.remove(i);
                }
            } else if let Some(i) = at {
                for key in ["place", "look"] {
                    if !step[key].is_null() {
                        list[i][key] = step[key].clone();
                    }
                }
            } else {
                let mut new = step.clone();
                new["own"] = json!(true);
                list.push(new);
            }
        }
        let mut budget = 20_000usize;
        for chart in &mut list {
            chart.as_object_mut().ok_or_else(bad)?.remove("op");
            // Where the corner is among the rows and columns that are shown, or how far past the last of them.
            let at = |key: &str| chart["place"][key].as_u64().map(|n| n as usize - 1).ok_or_else(bad);
            let (row, column) = (at("row")?, at("column")?);
            let far = |at: Option<usize>, count: usize, last: usize, own: usize| {
                at.map_or(count + own.saturating_sub(last).max(1), |i| i + 1)
            };
            let last = a.order.iter().max().map_or(0, |r| *r as usize);
            chart["row"] = json!(far(
                a.order.iter().position(|&r| r as usize >= row),
                a.order.len(),
                last,
                row
            ));
            let last = a.cols.last().copied().unwrap_or(0);
            chart["column"] = json!(far(
                a.cols.iter().position(|&c| c >= column),
                a.cols.len(),
                last,
                column
            ));
            if !chart["look"].is_null() {
                let look: Figure = serde_json::from_value(chart["look"].clone()).map_err(|_| bad())?;
                chart["data"] = shown(s, &look, &mut budget);
            }
        }
        Ok(json!(list))
    }
    /// A new chart for the chosen cells, beside them and below the charts that are there.
    pub(super) fn suggest(&self, a: &Active, p: &Value) -> Result<Value> {
        let range: Range = serde_json::from_value(p.clone()).map_err(|_| bad())?;
        if range.first_row == 0
            || range.first_column == 0
            || range.first_row > a.order.len()
            || range.first_column > a.cols.len()
        {
            return Err(bad());
        }
        let look = suggested(a, &range)?;
        let there = self.charts(a)?;
        let there = there.as_array().ok_or_else(bad)?;
        let steps = self.sheets.get(a.store.source_name()).map_or(&[][..], |l| &l.steps);
        let used = there
            .iter()
            .chain(a.store.charts())
            .chain(steps)
            .filter_map(|c| c["id"].as_u64());
        // Pictures and the charts that are too many to be listed have numbers too.
        let id = used.max().unwrap_or(0).max(a.store.drawn()) + 1;
        // Past every hidden column. A chart is about ten rows of the screen high.
        let column = (look.last_column + 2).min(16_384);
        let row = (look.first_row + there.len() * 12).min(1_048_576);
        Ok(json!({"id":id,"place":{"row":row,"column":column,"x":0,"y":0,"width":480,"height":288},"look":look}))
    }
    pub(super) fn style(&self, s: &Store, row: usize, col: usize) -> Option<&Value> {
        self.sheets
            .get(s.source_name())?
            .entries
            .get(&(s.source_row(row), col + 1))?
            .get("style")
    }
    pub(super) fn status(&self, a: &Active) -> Value {
        let s = &a.store;
        let layer = self.sheets.get(s.source_name());
        let rows = a.order.len();
        let used_rows = used_rows(s, &a.order, &a.cols, a.heading);
        let mut remaining = 64 * 1024usize;
        let headings = a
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
        json!({"revision":self.revision,"canUndo":layer.is_some_and(|s|!s.undo.is_empty())||self.can_unstage(),"canRedo":layer.is_some_and(|s|!s.redo.is_empty()),
        "dirty":self.stages.len()!=self.saved_stages||self.sheets.values().any(|s|s.current!=s.saved),
        "large":s.needs_stream_save(),
        "changes":self.stages.len()+self.sheets.values().map(|s|s.entries.len()+s.steps.len()).sum::<usize>(),"stages":self.stages.len(),
        "changedSheets":self.sheets.iter().filter(|(_,l)|!l.entries.is_empty()||!l.steps.is_empty()).map(|(n,_)|n).collect::<Vec<_>>(),
        "rows":rows,"usedRows":used_rows,"heading":a.heading,"columns":a.cols.len(),"after":a.after(),
        "sourceColumns":a.cols.iter().map(|&c|c+1).collect::<Vec<_>>(),
        "widths":a.cols.iter().map(|&c|s.widths().get(c).copied().unwrap_or_default()).collect::<Vec<_>>(),
        "headings":headings,"frozen":s.frozen_columns(),"frozenRows":s.frozen_rows(),
        "name":s.name(),"book":s.summary(),"merged":s.merged(),"aside":s.aside_summary(&self.moves(s)),"waiting":self.held.waiting,
        "steps":layer.map(|l|&l.steps)})
    }
    pub(super) fn handle(
        &mut self,
        kind: &str,
        a: &mut Active,
        input: &Input,
        p: &Value,
        out: Option<&Path>,
    ) -> Result<Value> {
        if a.preview || (kind == "table.save") != out.is_some() {
            return Err(FfError::PermissionDenied);
        }
        if kind == "table.save" {
            let path = out.ok_or(FfError::PermissionDenied)?;
            if path == input.path {
                return Err(FfError::PermissionDenied);
            }
            let sheets = self.changed();
            if sheets.is_empty() {
                if let Some(stage) = self.stages.last() {
                    // It was checked when it was made.
                    return Ok(json!({"bytes":std::fs::copy(&stage.file, path)?}));
                }
                return Err(FfError::invalid("Make an edit before saving a workbook."));
            }
            if a.store.needs_stream_save() && sheets.iter().all(streamed) {
                return self.stream(a, input, &sheets, path, false);
            }
            if matches!(a.store.summary().kind.as_str(), "csv" | "tsv" | "ods") {
                if sheets.len() != 1 || sheets[0]["sheet"] != a.store.source_name() {
                    return Err(FfError::invalid("Return to the edited sheet before saving this copy."));
                }
                let edits = &sheets[0]["edits"];
                save::edited(path, &a.store, edits)?;
                return Ok(json!({"bytes":path.metadata()?.len()}));
            }
            return edit::run_with(&input.path, &input.name, &request(&sheets), self.media.clone(), out);
        }
        if kind == "table.history" && p["act"] == "saved" {
            for layer in self.sheets.values_mut() {
                layer.saved = layer.current;
            }
            self.saved_stages = self.stages.len();
            return Ok(self.status(a));
        }
        // One copy for the whole workbook, as the formulas of one sheet can count on what moved on another.
        let several = p["whole"] == true || self.changed().iter().any(|s| s["sheet"] != a.store.source_name());
        if kind == "table.draft" && (several || !self.stages.is_empty()) {
            let stages: Vec<_> = self.stages.iter().map(|s| &s.applied).collect();
            return Ok(json!({"edits":[],"steps":[{"op":"book","stages":stages,"sheets":self.changed()}]}));
        }
        if kind == "table.history" && p["act"] == "restore" && p["steps"][0]["op"] == "book" {
            return self.restore(a, input, &p["steps"][0]);
        }
        if kind == "table.history"
            && p["act"] == "undo"
            && self.sheets.get(a.store.source_name()).is_none_or(|l| l.undo.is_empty())
            && self.can_unstage()
        {
            return self.unstage();
        }
        let mut names = self.names();
        let typed;
        let p = if kind == "table.change" && !names.is_empty() && p["edits"].is_array() {
            for (source, new) in &mut names {
                std::mem::swap(source, new);
            }
            let mut next = p.clone();
            for e in next["edits"].as_array_mut().into_iter().flatten() {
                if let Some(value) = e["value"].as_str().filter(|_| e["kind"] == "formula") {
                    e["value"] = json!(edit::rename_sheets(value, &names));
                }
            }
            typed = next;
            &typed
        } else {
            p
        };
        let others = self.others(&a.store);
        if kind == "table.change" && a.store.summary().kind == "ods" && !others.is_empty() {
            return Err(FfError::invalid(
                "Each Excel copy contains one OpenDocument sheet. Open this sheet separately to edit it.",
            ));
        }
        let mut elsewhere = edit::StepCount::default();
        for step in self
            .sheets
            .iter()
            .filter(|(name, _)| *name != a.store.source_name())
            .flat_map(|(_, l)| &l.steps)
        {
            elsewhere.add(step)?;
        }
        // Whether another sheet has a new link to a place in this workbook.
        let leads = self
            .sheets
            .iter()
            .filter(|(name, _)| *name != a.store.source_name())
            .flat_map(|(_, l)| &l.steps)
            .any(|s| s["address"].as_str().is_some_and(|to| to.starts_with('#')));
        let layer = self.sheets.entry(a.store.source_name().to_owned()).or_default();
        if kind == "table.draft" {
            return Ok(json!({"edits":layer.edits(),"steps":layer.steps,"editsAfterLayout":true}));
        }
        let undo = kind == "table.history" && p["act"] == "undo";
        let redo = kind == "table.history" && p["act"] == "redo";
        let op = p["operation"].as_str().unwrap_or("");
        let rewritten;
        let p = if kind == "table.change" && matches!(op, "previewClean" | "clean" | "replace") {
            let edits = a.rewrite(p, op == "replace")?;
            if op == "previewClean" {
                return Ok(json!({"count":edits.len(),"examples":edits.iter().take(3).collect::<Vec<_>>() }));
            }
            if edits.is_empty() {
                return Err(FfError::invalid(
                    "No editable values match. Check the spelling and case.",
                ));
            }
            rewritten = json!({"edits":edits});
            &rewritten
        } else {
            p
        };
        if kind == "table.change" || p["act"] == "restore" {
            a.store.changeable()?;
        }
        if kind == "table.change" && op == "calculate" {
            layer.rebuild(&mut a.store, None, input, &others)?;
            self.held.calculate(&mut a.store);
            return self.settle(a);
        }
        let mut candidate = None;
        let version = self.revision + 1;
        if op != "continueFill" {
            self.filling = None;
        }
        let mut step = if undo {
            layer.undo.pop_back().ok_or_else(bad)?
        } else if redo {
            layer.redo.pop().ok_or_else(bad)?
        } else if kind == "table.change" && op == "cancelFill" {
            return Ok(self.status(a));
        } else if kind == "table.change" && matches!(op, "fill" | "continueFill") {
            if a.store.protected() {
                return Err(edit::protected());
            }
            let mut fill = if op == "fill" {
                let range: Range = serde_json::from_value(p["range"].clone()).map_err(|_| bad())?;
                if !layer.steps.is_empty()
                    || range.first_column != range.last_column
                    || a.query
                        .as_ref()
                        .is_some_and(|q| !q.filters.is_empty() || !q.sort.is_empty())
                {
                    return Err(FfError::invalid(
                        "Choose one column and restore the original order before filling.",
                    ));
                }
                Fill::new(
                    &a.store,
                    range.first_row.checked_sub(1).ok_or_else(bad)?,
                    range.last_row.checked_sub(1).ok_or_else(bad)?,
                    range.first_column.checked_sub(1).ok_or_else(bad)?,
                )?
            } else {
                self.filling.take().ok_or_else(bad)?
            };
            if let Some(progress) = fill.progress(&a.store)? {
                self.filling = Some(fill);
                return Ok(json!({"progress":progress}));
            }
            let step = layer.with_steps(vec![fill.step()], version)?;
            candidate = Some(fill);
            step
        } else if kind == "table.change" && op == "paste" {
            if a.store.protected() {
                return Err(edit::protected());
            }
            if a.query
                .as_ref()
                .is_some_and(|q| !q.filters.is_empty() || !q.sort.is_empty())
            {
                return Err(FfError::invalid(
                    "Clear filters and restore the original order before pasting this many cells.",
                ));
            }
            if !excel(a) || a.store.needs_stream_save() {
                return Err(FfError::invalid(
                    "Paste up to 10,000 cells at a time into this file. An Excel file of ordinary size takes more.",
                ));
            }
            let row = index_of(&p["row"])?;
            let column = index_of(&p["column"])?;
            // The place in the file, also where rows or columns are hidden.
            let row = a.row_at(row).unwrap_or(row);
            let column = a.col_at(column).unwrap_or(column);
            Delta {
                version,
                replacements: vec![],
                entries_swap: None,
                steps: None,
                movement: None,
                staged: Some(json!({"op":"paste","row":row + 1,"column":column + 1,
                    "text":p["text"],"formulas":p["formulas"]})),
                after: None,
            }
        } else if kind == "table.change" && op == "putBack" {
            // The cells of all sheets go into one working copy, so one Undo takes all of them away again.
            Delta {
                version,
                replacements: vec![],
                entries_swap: None,
                steps: None,
                movement: None,
                staged: Some(json!({"op":"putBack","sheets":p["sheets"]})),
                after: None,
            }
        } else if kind == "table.change" && op == "layout" {
            let step = p.get("step").filter(|v| v.is_object()).ok_or_else(bad)?;
            let headed;
            let step = match step["op"].as_str() {
                Some("table" | "changeTable") => {
                    headed = with_headings(&a.store, step)?;
                    &headed
                }
                _ => step,
            };
            if step["op"] == "merge" {
                let at = |k: &str| step[k].as_u64().map(|n| n as usize).ok_or_else(bad);
                let area = [at("firstRow")?, at("firstColumn")?, at("lastRow")?, at("lastColumn")?];
                if a.store.in_table(area) {
                    return Err(FfError::invalid("The cells of a table can't be merged."));
                }
            }
            let beside = matches!(
                step["op"].as_str(),
                Some("chart" | "picture" | "link" | "note" | "view" | "calcMode")
            );
            if a.store.protected()
                && !matches!(step["op"].as_str(), Some("protect" | "pageSetup" | "name" | "calcMode"))
            {
                return Err(edit::protected());
            }
            if settles(step) && !excel(a) || a.store.needs_stream_save() && !streams(step) {
                return Err(FfError::invalid(
                    "Use an Excel workbook of ordinary size for this. Save a smaller copy of this file first.",
                ));
            }
            if a.query
                .as_ref()
                .is_some_and(|q| !beside && (!q.filters.is_empty() || !q.sort.is_empty()))
            {
                return Err(FfError::invalid(
                    "Clear filters and restore the original order before changing the layout.",
                ));
            }
            a.store.check_step(step)?;
            let is_move = edit::is_movement_step(step);
            // What was typed after the data is only a change until a file has it.
            let own = a.store.own();
            let (end, most) = if step["op"].as_str().is_some_and(|op| op.ends_with("Row")) {
                (own.0, a.store.rows())
            } else {
                (own.1, a.store.columns())
            };
            let last = end + usize::from(step["op"].as_str().is_some_and(|op| op.starts_with("insert")));
            let past = |k: &str| step[k].as_u64().is_some_and(|at| at > last as u64);
            let typed = is_move && most > end && (past("at") || past("to"));
            if typed && !excel(a) || typed && a.store.needs_stream_save() {
                return Err(FfError::invalid(
                    "Save a copy first. Rows and columns that were typed after the data can be moved in that copy.",
                ));
            }
            if is_move && a.store.needs_stream_save() {
                ff_convert::workbook::stream_save::movable(&input.path, &a.store)?;
            }
            if step["op"] == "merge" && a.store.needs_stream_save() {
                only_first_filled(&a.store, step)?;
            }
            if step["op"] == "choiceList" && a.store.needs_stream_save() {
                no_check_yet(&a.store, &layer.steps, step)?;
            }
            let mut count = elsewhere;
            for step in layer.steps.iter().chain([step]) {
                count.add(step)?;
            }
            // Neither a large paste nor a link on another sheet can be moved while it is only a change. A table gets
            // a new heading with a new column.
            let staged = is_move && (typed || leads || !a.store.bulk().is_empty() || a.store.has_tables());
            let mut steps = Vec::with_capacity(layer.steps.len() + 1);
            if is_move && !staged {
                for existing in &layer.steps {
                    if let Some(shifted) = edit::shift_overlay_step(existing, step, a.store.source_name())? {
                        steps.push(shifted);
                    }
                }
            } else {
                steps.extend(layer.steps.iter().cloned());
            }
            let mut last = Some(step.clone());
            if step["op"] == "freeze" {
                steps.retain(|v| v["op"] != "freeze");
            } else if step["op"] == "link" || step["op"] == "note" {
                if step["op"] == "link" {
                    let to = step["address"].as_str().ok_or_else(bad)?;
                    if !to.is_empty() {
                        edit::link_checked(to)?;
                    }
                } else if step["text"].as_str().ok_or_else(bad)?.encode_utf16().count() > 8000 {
                    return Err(FfError::invalid("A comment can have up to 8,000 characters."));
                }
                let same = |v: &Value| ["op", "firstRow", "firstColumn"].iter().all(|k| v[*k] == step[*k]);
                steps.retain(|v| !same(v));
            } else if step["op"] == "fold" {
                // Only how a group is now counts, however often it was opened and closed.
                let same = |v: &Value| ["op", "rows", "first", "last"].iter().all(|k| v[*k] == step[*k]);
                steps.retain(|v| !same(v));
            } else if step["op"] == "picture" {
                last = pictures::joined(&mut steps, step);
            } else if step["op"] == "chart" {
                edit::chart_checked(step)?;
                let old = steps.iter().position(|v| v["op"] == "chart" && v["id"] == step["id"]);
                let mut next = step.clone();
                let gone = step["place"].is_null() && step["look"].is_null();
                if let Some(old) = old.map(|i| steps.remove(i)) {
                    for key in ["place", "look"] {
                        if !gone && next[key].is_null() {
                            next[key] = old[key].clone();
                        }
                    }
                }
                // Dragging a chart for a long time is one change. One that never was in the file leaves no trace.
                if !gone || a.store.charts().iter().any(|c| c["id"] == step["id"]) {
                    last = Some(next);
                } else {
                    last = None;
                }
            } else if step["op"] == "unfreeze" {
                steps.retain(|v| v["op"] != "freeze" && v["op"] != "unfreeze");
            } else if step["op"] == "unhideRow" {
                if let Some(at) = step.get("at").and_then(Value::as_u64) {
                    steps.retain(|v| !(v["op"] == "hideRow" && v.get("at").and_then(Value::as_u64) == Some(at)));
                } else {
                    steps.retain(|v| v["op"] != "hideRow");
                }
            } else if step["op"] == "unhideColumn" {
                if let Some(at) = step.get("at").and_then(Value::as_u64) {
                    steps.retain(|v| !(v["op"] == "hideColumn" && v.get("at").and_then(Value::as_u64) == Some(at)));
                } else {
                    steps.retain(|v| v["op"] != "hideColumn");
                }
            }
            steps.extend(last);
            let mut delta = layer.with_steps(steps, version)?;
            if staged {
                delta.staged = Some(step.clone());
            }
            let is_move = is_move && !staged;
            // A new link and the look of its words are one change.
            if step["op"] == "link" && p["edits"].as_array().is_some_and(|v| !v.is_empty()) {
                delta.replacements = layer.merge(a, p, version, false)?.replacements;
            }
            if is_move && !layer.entries.is_empty() {
                delta.entries_swap = Some(shifted(&layer.entries, step, a.store.source_name())?);
            }
            if is_move {
                delta.movement = Some(Movement {
                    id: version,
                    steps: vec![step.clone()],
                });
            }
            delta
        } else if kind == "table.history" && p["act"] == "restore" {
            let steps = p["steps"].as_array().cloned().unwrap_or_default();
            let moves: Vec<_> = steps.iter().filter(|s| edit::is_movement_step(s)).cloned().collect();
            let mut step = layer.with_steps(steps, version)?;
            if !moves.is_empty() {
                // This copy was made while no other sheet had changes, so what is there now does not know the moves.
                step.movement = Some(Movement {
                    id: version,
                    steps: moves,
                });
            }
            if p["edits"].as_array().is_some_and(|v| !v.is_empty()) {
                // The edits are where the cells are after these steps. Formulas that were calculated again for other
                // sheets are still where they were before.
                let shown = a.store.changes(HashMap::new());
                let merged = sync_active_layout(a, step.steps.as_deref().unwrap_or(&[]))
                    .and_then(|()| layer.merge(a, p, version, true));
                let back = sync_active_layout(a, &layer.steps);
                a.store.changes(shown);
                back?;
                step.replacements = merged?.replacements;
            }
            step
        } else if kind == "table.change" {
            let step = layer.merge(a, p, version, false)?;
            if step.replacements.is_empty() {
                // Only empty cells after the data were cleared.
                return Ok(self.status(a));
            }
            step
        } else {
            return Err(bad());
        };
        let here = a.store.source_name().to_owned();
        let seen = versions(&self.sheets);
        let way = match (undo, redo) {
            (true, _) => Way::Back,
            (_, true) => Way::Again,
            _ => Way::New,
        };
        let followed = match &step.movement {
            Some(m) => m.follow(&mut self.sheets, &here, way),
            None => Ok(vec![]),
        };
        let layer = self.sheets.entry(here.clone()).or_default();
        let followed = match followed {
            Ok(before) => before,
            Err(e) => {
                if undo {
                    layer.undo.push_back(step)
                } else if redo {
                    layer.redo.push(step)
                }
                return Err(e);
            }
        };
        step.swap(layer);
        let others = self.others(&a.store);
        let layer = self.sheets.entry(a.store.source_name().to_owned()).or_default();
        let (layout_touched, moved) = (step.steps.is_some(), step.movement.is_some());
        let has_layout = layer.steps.iter().any(|s| s["op"] != "fill");
        let adding = layout_touched && layer.steps.iter().any(|s| adds(s) || settles(s));
        let staged = step.staged.clone();
        let (applied, room) = if adding || staged.is_some() {
            (self.changed(), self.room(2, STAGED))
        } else {
            (vec![], Ok(()))
        };
        let named = self.names().into_iter().find(|n| n.0 == here).map_or(here, |n| n.1);
        let layer = self.sheets.entry(a.store.source_name().to_owned()).or_default();
        let apply = (|| -> Result<Vec<Stage>> {
            if let Some(last) = staged.filter(|_| excel(a)) {
                room?;
                return Self::two_stages(input, applied, a.store.source_name(), &named, last, &self.media);
            }
            if !layer.steps.is_empty() {
                if matches!(a.store.summary().kind.as_str(), "csv" | "tsv") {
                    if has_layout {
                        return Err(FfError::invalid("Use an Excel workbook to change the sheet layout."));
                    }
                } else if adding {
                    room?;
                    return Ok(vec![Self::stage(input, applied, &self.media)?]);
                } else if layout_touched && has_layout && !a.store.needs_stream_save() {
                    // Validate against the same protected parts and relationships as Save.
                    edit::run(
                        &input.path,
                        &input.name,
                        &json!({"sheet":a.store.source_name(),"steps":layer.steps,"edits":layer.edits(),"editsAfterLayout":true}),
                        None,
                    )?;
                }
            }
            let before = (a.store.rows(), a.store.columns());
            if layout_touched {
                layer.grow(&mut a.store)?;
                sync_active_layout(a, &layer.steps)?;
            }
            layer.rebuild(&mut a.store, candidate, input, &others)?;
            if before != (a.store.rows(), a.store.columns()) {
                a.measure();
            }
            Ok(vec![])
        })();
        let stages = match apply {
            Ok(stages) => stages,
            Err(e) => {
                let layer = self.sheets.entry(a.store.source_name().to_owned()).or_default();
                step.swap(layer);
                self.sheets.extend(followed);
                let layer = self.sheets.entry(a.store.source_name().to_owned()).or_default();
                if layout_touched {
                    let _ = layer.grow(&mut a.store);
                    let _ = sync_active_layout(a, &layer.steps);
                }
                if undo {
                    layer.undo.push_back(step)
                } else if redo {
                    layer.redo.push(step)
                }
                return Err(e);
            }
        };
        let mut after = None;
        if undo {
            layer.redo.push(step)
        } else {
            if !redo {
                layer.redo.clear()
            }
            after = step.after.take();
            layer.undo.push_back(step);
            if layer.undo.len() > KEPT {
                layer.undo.pop_front();
            }
        }
        if !stages.is_empty() {
            let at = a.store.source_name().to_owned();
            let added = layer.steps.iter().rfind(|s| adding && adds(s));
            let name = added.and_then(|s| s["name"].as_str()).unwrap_or(&named).to_owned();
            let mut before = Some((std::mem::take(&mut self.sheets), at));
            let last = stages.len() - 1;
            for (i, mut stage) in stages.into_iter().enumerate() {
                if i == last {
                    stage.before = before.take();
                }
                self.push(stage);
            }
            // What another sheet could do again counts on the cells it had then.
            let same = after.filter(|a: &After| a.seen == seen);
            self.sheets = same.map(|a| a.sheets).unwrap_or_default();
            return Ok(json!({"revision":self.revision,"reopen":name}));
        }
        // The results of cells that moved are somewhere else now, so all are new.
        self.held.keep(&mut a.store, moved);
        self.settle(a)
    }
    /// The cells are other ones now, and the filter is asked again.
    fn settle(&mut self, a: &mut Active) -> Result<Value> {
        self.revision += 1;
        if let Some(q) = a.query.take() {
            // A filter goes with its column.
            let q = a.still(q);
            if q.sort.is_empty() && q.filters.is_empty() {
                a.query = Some(q)
            } else {
                a.update(q)?
            }
        }
        Ok(self.status(a))
    }
}

impl Active {
    /// Build a small, all-or-nothing textual change set without sending the
    /// matched cells, or any of the other rows in the source, to the page.
    fn rewrite(&self, p: &Value, replace: bool) -> Result<Vec<Value>> {
        let action = if replace {
            "replace"
        } else {
            p["action"].as_str().ok_or_else(bad)?
        };
        let col = if replace {
            None
        } else {
            Some(
                p["column"]
                    .as_u64()
                    .and_then(|n| n.checked_sub(1))
                    .and_then(|n| self.cols.get(n as usize))
                    .ok_or_else(bad)?,
            )
        };
        let needle = p["needle"].as_str().unwrap_or("");
        let replacement = p["replace"].as_str().unwrap_or("");
        if action == "replace" && (needle.is_empty() || needle.len() > 1024 || replacement.len() > 4096) {
            return Err(bad());
        }
        let mut edits = vec![];
        let mut bytes = 0;
        for &r in &self.order[if replace { 0 } else { self.heading }..] {
            for &c in &self.cols {
                if col.is_some_and(|target| *target != c) {
                    continue;
                }
                let text = self.store.raw(r as usize, c);
                if text.is_empty() {
                    continue;
                }
                let next = match action {
                    "spaces" => text.split_ascii_whitespace().collect::<Vec<_>>().join(" "),
                    "trim" => text.trim().to_owned(),
                    "upper" => text.to_uppercase(),
                    "lower" => text.to_lowercase(),
                    "replace" => {
                        if !text.contains(needle) {
                            continue;
                        }
                        if text.len()
                            + text
                                .matches(needle)
                                .count()
                                .saturating_mul(replacement.len().saturating_sub(needle.len()))
                            > 131_068
                        {
                            return Err(size());
                        }
                        text.replace(needle, replacement)
                    }
                    _ => return Err(bad()),
                };
                if text == next || self.store.details(r as usize, c).formula.is_some() {
                    continue;
                }
                bytes += next.len() + 64;
                if edits.len() >= 10_000 || bytes > 898_000 {
                    return Err(size());
                }
                let kind = if next.is_empty() { "clear" } else { "text" };
                edits.push(json!({"row":self.store.source_row(r as usize),"column":c+1,"kind":kind,"value":next}));
            }
        }
        Ok(edits)
    }
}

#[cfg(test)]
mod tests;
