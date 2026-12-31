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
mod tests {
    use super::*;
    mod documents;
    mod growth;
    mod results;
    #[test]
    fn sorted_edits_remain_on_their_source_rows_and_save_all_data_even_when_filtered() {
        let dir = tempfile::tempdir().unwrap();
        let file = Input {
            path: dir.path().join("sale.csv"),
            name: "sale.csv".into(),
            ..Default::default()
        };
        let source = "Id,Count\n0001,2\n0002,8\n0003,5\n";
        std::fs::write(&file.path, source).unwrap();
        let mut session = Window::default();
        let p = json!({"view":true,"edits":[{"row":2,"column":2,"kind":"number","value":"1","style":{"bold":true,"format":"number"}}],
            "query":{"sort":[{"col":2,"desc":true,"number":true}]}});
        let state = session.run("table.change", &file, &p, None).unwrap();
        assert_eq!(state["dirty"], true);
        let draft = session.run("table.draft", &file, &json!({}), None).unwrap();
        assert_eq!(draft["edits"][0]["row"], 3);
        let cell =
            |s: &mut Window| s.run("table.cell", &file, &json!({"row":3,"column":2}), None).unwrap()["cell"].clone();
        assert_eq!(cell(&mut session)["raw"], "1");
        let bad_batch =
            json!({"edits":[{"row":2,"column":2,"kind":"text","value":"wrong"},{"row":0,"column":0,"kind":"clear"}]});
        assert!(session.run("table.change", &file, &bad_batch, None).is_err());
        assert_eq!(cell(&mut session)["raw"], "1");
        let state = session
            .run("table.history", &file, &json!({"act":"undo"}), None)
            .unwrap();
        assert_eq!(state["dirty"], false);
        assert_eq!(cell(&mut session)["raw"], "8");
        session
            .run("table.history", &file, &json!({"act":"redo"}), None)
            .unwrap();
        let out = dir.path().join("edited.xlsx");
        session
            .run(
                "table.save",
                &file,
                &json!({"query":{"filters":[{"col":2,"op":"equals","value":"5"}]}}),
                Some(&out),
            )
            .unwrap();
        let saved = Store::open(File::open(out).unwrap(), "copy.xlsx", "", &Default::default()).unwrap();
        assert_eq!(saved.rows(), 4);
        assert_eq!(saved.raw(2, 1), "1");
        assert!(saved.looks()[saved.details(2, 1).look].bold);
        assert_eq!(saved.raw(2, 0), "0002");
        assert_eq!(std::fs::read_to_string(file.path).unwrap(), source);
    }
    #[test]
    fn converted_formulas_keep_physical_rows_and_their_array_ranges() {
        let dir = tempfile::tempdir().unwrap();
        let file = Input {
            path: dir.path().join("notes.csv"),
            name: "notes.csv".into(),
            ..Default::default()
        };
        let src = "Label,Qty,Double,Series\n\"two\nlines\",4,,\nOther,8,,\nLast,3,,\n";
        std::fs::write(&file.path, src).unwrap();
        let mut session = Window::default();
        let edits = json!({"edits":[
            {"row":4,"column":3,"kind":"formula","value":"=B4*2"},
            {"row":4,"column":4,"kind":"formula","value":"=SEQUENCE(2)"}
        ]});
        session.run("table.change", &file, &edits, None).unwrap();
        let out = dir.path().join("copy.xlsx");
        session.run("table.save", &file, &json!({}), Some(&out)).unwrap();
        let copy = Store::open(File::open(&out).unwrap(), "copy.xlsx", "", &Default::default()).unwrap();
        assert_eq!(copy.rows(), 5);
        assert_eq!(copy.raw(3, 1), "8");
        assert_eq!(copy.details(3, 2).formula.as_deref(), Some("B4*2"));
        assert_eq!(copy.raw(3, 2), "16");
        assert_eq!(copy.raw(4, 3), "2");
        // The entire array, including its non-formula cells, must remain protected.
        assert!(edit::run(
            &out,
            "copy.xlsx",
            &json!({"sheet":"Data","edits":[
            {"row":5,"column":4,"kind":"number","value":"99"}]}),
            None
        )
        .is_err());
        assert_eq!(std::fs::read_to_string(&file.path).unwrap(), src);
    }
    #[test]
    fn a_range_formula_is_one_recoverable_step_and_cancel_discards_every_partial_value() {
        let dir = tempfile::tempdir().unwrap();
        let file = Input {
            path: dir.path().join("fill.csv"),
            name: "fill.csv".into(),
            ..Default::default()
        };
        std::fs::write(&file.path, format!("Price,Tax,Total\n{}", "4,3,\n".repeat(20000))).unwrap();
        let mut s = Window::default();
        s.run(
            "table.change",
            &file,
            &json!({"edits":[{"row":2,"column":3,"kind":"formula","value":"=A2*B2"}]}),
            None,
        )
        .unwrap();
        let range = json!({"operation":"fill","range":{"firstRow":2,"lastRow":20001,"firstColumn":3,"lastColumn":3}});
        let partial = s.run("table.change", &file, &range, None).unwrap();
        assert!(partial["progress"].as_u64().unwrap() > 0);
        s.run("table.change", &file, &json!({"operation":"cancelFill"}), None)
            .unwrap();
        let cell = |s: &mut Window| {
            s.run("table.cell", &file, &json!({"row":20001,"column":3}), None)
                .unwrap()["cell"]
                .clone()
        };
        assert_eq!(cell(&mut s)["raw"], "");
        let mut result = s.run("table.change", &file, &range, None).unwrap();
        while result.get("progress").is_some() {
            result = s
                .run("table.change", &file, &json!({"operation":"continueFill"}), None)
                .unwrap();
        }
        assert_eq!(cell(&mut s)["raw"], "12");
        assert_eq!(cell(&mut s)["formula"], "A20001*B20001");
        let draft = s.run("table.draft", &file, &json!({}), None).unwrap();
        assert_eq!(draft["edits"].as_array().unwrap().len(), 1);
        assert_eq!(draft["steps"].as_array().unwrap().len(), 1);
        let mut restored = Window::default();
        let mut p = draft;
        p["act"] = json!("restore");
        restored.run("table.history", &file, &p, None).unwrap();
        let out = dir.path().join("filled.xlsx");
        restored.run("table.save", &file, &json!({}), Some(&out)).unwrap();
        let copy = Store::open(File::open(out).unwrap(), "filled.xlsx", "", &Default::default()).unwrap();
        assert_eq!(copy.raw(20000, 2), "12");
        assert_eq!(copy.details(20000, 2).formula.as_deref(), Some("A20001*B20001"));
        s.run("table.history", &file, &json!({"act":"undo"}), None).unwrap();
        assert_eq!(cell(&mut s)["raw"], "");
    }
    #[test]
    fn preview_and_replace_never_change_filtered_out_rows_or_execute_pasted_text() {
        let dir = tempfile::tempdir().unwrap();
        let file = Input {
            path: dir.path().join("text.csv"),
            name: "text.csv".into(),
            ..Default::default()
        };
        std::fs::write(&file.path, "Name,Id\nAlex   Bell,1\nAlex   Bell,2\n").unwrap();
        let mut s = Window::default();
        let mut params = json!({"operation":"previewClean","action":"spaces","column":1,"query":{"filters":[{"col":2,"op":"equals","value":"1"}]}});
        assert_eq!(s.run("table.change", &file, &params, None).unwrap()["count"], 1);
        assert!(s.run("table.draft", &file, &json!({}), None).unwrap()["edits"]
            .as_array()
            .unwrap()
            .is_empty());
        params["operation"] = json!("clean");
        s.run("table.change", &file, &params, None).unwrap();
        let response = s
            .run("table.window", &file, &json!({"rows":[2,3],"columns":[1]}), None)
            .unwrap();
        assert_eq!(response["data"][0]["values"][0], "Alex Bell");
        assert_eq!(response["data"][1]["values"][0], "Alex   Bell");
        s.run(
            "table.change",
            &file,
            &json!({"operation":"replace","needle":"Alex Bell","replace":"=A1"}),
            None,
        )
        .unwrap();
        let answer = s.run("table.cell", &file, &json!({"row":2,"column":1}), None).unwrap();
        assert_eq!(answer["cell"]["text"], "=A1");
        assert_eq!(answer["cell"]["formula"], Value::Null);
    }
    #[test]
    fn sheet_steps_share_the_same_history_and_save_as_cell_changes() {
        let dir = tempfile::tempdir().unwrap();
        let file = Input {
            path: dir.path().join("blank.xlsx"),
            name: "blank.xlsx".into(),
            ..Default::default()
        };
        save::blank(File::create(&file.path).unwrap()).unwrap();
        let mut s = Window::default();
        let first = json!({"edits":[{"row":2,"column":3,"kind":"text","value":"Sell"}]});
        s.run("table.change", &file, &first, None).unwrap();
        let p = json!({"operation":"layout","step":{"op":"freeze","rows":1,"columns":2}});
        let state = s.run("table.change", &file, &p, None).unwrap();
        assert_eq!(state["steps"][0]["columns"], 2);
        s.run("table.history", &file, &json!({"act":"undo"}), None).unwrap();
        let draft = s.run("table.draft", &file, &json!({}), None).unwrap();
        assert_eq!(draft["steps"], json!([]));
        assert_eq!(draft["edits"], first["edits"]);
        s.run("table.history", &file, &json!({"act":"redo"}), None).unwrap();
        let out = dir.path().join("layout.xlsx");
        s.run("table.save", &file, &json!({}), Some(&out)).unwrap();
        let copy = Store::open(File::open(out).unwrap(), "layout.xlsx", "", &Default::default()).unwrap();
        assert_eq!(copy.raw(1, 2), "Sell");
        assert_eq!(copy.frozen_columns(), 2);
    }
    #[test]
    fn links_and_comments_are_seen_moved_undone_and_saved() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("base.xlsx");
        save::blank(File::create(&base).unwrap()).unwrap();
        let file = Input {
            path: base,
            name: "base.xlsx".into(),
            ..Default::default()
        };
        let mut s = Window::default();
        s.run("table.open", &file, &json!({}), None).unwrap();
        let step = |op: &str, row: usize, key: &str, text: &str| json!({"operation":"layout","step":{"op":op,"firstRow":row,"lastRow":row,"firstColumn":2,"lastColumn":2,key:text}});
        let mut link = step("link", 3, "address", "#Data!B9");
        link["edits"] =
            json!([{"row":3,"column":2,"kind":"text","value":"Go","style":{"underline":true,"colour":"#0563c1"}}]);
        s.run("table.change", &file, &link, None).unwrap();
        s.run("table.change", &file, &step("note", 3, "text", "Ask Kim"), None)
            .unwrap();
        let bad_link = step("link", 4, "address", "javascript:alert(1)");
        assert!(s.run("table.change", &file, &bad_link, None).is_err());
        let insert = json!({"operation":"layout","step":{"op":"insertRow","at":2}});
        s.run("table.change", &file, &insert, None).unwrap();
        let cell = |s: &mut Window, row: usize| {
            s.run("table.cell", &file, &json!({"row":row,"column":2}), None)
                .unwrap()
        };
        let seen = cell(&mut s, 4);
        assert_eq!(
            (&seen["link"], &seen["comment"]),
            (&json!("#Data!B10"), &json!("Ask Kim"))
        );
        assert_eq!(seen["style"]["underline"], true);
        let window = json!({"rows":[3,4],"columns":[1,2]});
        let data = s.run("table.window", &file, &window, None).unwrap();
        assert_eq!(
            (&data["data"][0]["notes"], &data["data"][1]["notes"]),
            (&json!([]), &json!([2]))
        );
        let window = json!({"rows":[4],"columns":[1,2],"remarks":true});
        let data = s.run("table.window", &file, &window, None).unwrap();
        assert_eq!(data["data"][0]["remarks"], json!({"2":"Ask Kim"}));
        let out = dir.path().join("out.xlsx");
        s.run("table.save", &file, &json!({}), Some(&out)).unwrap();
        let copy = Store::open(File::open(&out).unwrap(), "out.xlsx", "", &Default::default()).unwrap();
        assert_eq!(
            (copy.link(3, 1), copy.comment(3, 1)),
            (Some("#Data!B10"), Some("Ask Kim"))
        );
        assert_eq!(copy.raw(3, 1), "Go");
        // The link and the look of its words go in one step.
        for _ in 0..3 {
            s.run("table.history", &file, &json!({"act":"undo"}), None).unwrap();
        }
        let clear = cell(&mut s, 3);
        assert!(clear["link"].is_null() && clear["comment"].is_null() && clear["style"].is_null());
        assert_eq!(clear["cell"]["text"], "");
    }
    #[test]
    fn rules_checks_and_protection_count_at_once_and_go_back_with_undo() {
        let dir = tempfile::tempdir().unwrap();
        let file = Input {
            path: dir.path().join("plan.xlsx"),
            name: "plan.xlsx".into(),
            ..Default::default()
        };
        save::blank(File::create(&file.path).unwrap()).unwrap();
        let mut s = Window::default();
        s.run("table.open", &file, &json!({}), None).unwrap();
        let change = |s: &mut Window, p: Value| s.run("table.change", &file, &p, None);
        let typed = |row: usize, column: usize, value: &str| json!({"edits":[{"row":row,"column":column,"kind":"number","value":value}]});
        let step = |op: &str, more: Value| {
            let mut step = json!({"op":op,"firstRow":1,"lastRow":4,"firstColumn":1,"lastColumn":1});
            for (k, v) in more.as_object().unwrap() {
                step[k] = v.clone();
            }
            json!({"operation":"layout","step":step})
        };
        for row in 1..=4 {
            change(&mut s, typed(row, 1, &(row * 10).to_string())).unwrap();
        }
        change(
            &mut s,
            step("colourRule", json!({"kind":"top","value":"1","fill":"#ff0000"})),
        )
        .unwrap();
        let tones = |s: &mut Window| {
            let window = json!({"rows":[1,2,3,4],"columns":[1]});
            let data = s.run("table.window", &file, &window, None).unwrap()["data"].clone();
            let list = data.as_array().unwrap().iter().map(|r| r["tones"]["1"]["fill"].clone());
            list.collect::<Vec<_>>()
        };
        assert_eq!(tones(&mut s), [json!(null), json!(null), json!(null), json!("#ff0000")]);
        // The colours follow the values at once.
        change(&mut s, typed(2, 1, "99")).unwrap();
        assert_eq!(tones(&mut s)[1], "#ff0000");
        assert_eq!(tones(&mut s)[3], json!(null));

        let check = json!({"kind":"whole","how":"between","from":"1","to":"100","message":"Up to 100"});
        change(&mut s, step("dataCheck", check)).unwrap();
        let said = change(&mut s, typed(1, 1, "500")).unwrap_err().to_string();
        assert!(said.contains("Up to 100"), "{said}");
        change(&mut s, typed(1, 1, "50")).unwrap();
        change(&mut s, typed(1, 2, "500")).unwrap();

        let open = json!({"edits":[{"row":1,"column":2,"style":{"locked":false}}]});
        change(&mut s, open).unwrap();
        let on = json!({"operation":"layout","step":{"op":"protect","on":true}});
        change(&mut s, on).unwrap();
        let guarded =
            |s: &mut Window| s.run("table.open", &file, &json!({}), None).unwrap()["aside"]["protected"] == true;
        assert!(guarded(&mut s));
        assert!(change(&mut s, typed(2, 1, "5"))
            .unwrap_err()
            .to_string()
            .contains("protected"));
        for refused in [
            json!({"operation":"layout","step":{"op":"insertRow","at":1}}),
            json!({"operation":"paste","row":1,"column":2,"text":"1\t2","formulas":false}),
            json!({"operation":"clean","action":"spaces","column":1}),
            json!({"operation":"replace","needle":"50","replace":"60"}),
        ] {
            assert!(change(&mut s, refused.clone()).is_err(), "{refused}");
        }
        change(&mut s, typed(1, 2, "7")).unwrap();
        let cell = |s: &mut Window, row: usize, column: usize| {
            s.run("table.cell", &file, &json!({"row":row,"column":column}), None)
                .unwrap()
        };
        assert_eq!(
            (&cell(&mut s, 1, 2)["open"], &cell(&mut s, 1, 1)["open"]),
            (&json!(true), &json!(false))
        );

        let draft = s.run("table.draft", &file, &json!({}), None).unwrap();
        let out = dir.path().join("out.xlsx");
        s.run("table.save", &file, &json!({}), Some(&out)).unwrap();
        let copy = Store::open(File::open(&out).unwrap(), "out.xlsx", "", &Default::default()).unwrap();
        assert!(copy.protected() && copy.unlocked(0, 1) && !copy.unlocked(0, 0));
        assert_eq!((copy.raw(1, 0), copy.raw(0, 1)), ("99", "7"));
        assert_eq!(copy.tones().len(), 1);
        assert!(copy.check_typed(0, 0, "number", "101").is_err());

        // A recovered workbook has the same rules again.
        let mut back = Window::default();
        let mut p = draft;
        p["act"] = json!("restore");
        back.run("table.history", &file, &p, None).unwrap();
        assert!(change(&mut back, typed(2, 1, "5")).is_err());
        assert_eq!(cell(&mut back, 1, 2)["cell"]["raw"], "7");

        let undo = |s: &mut Window| s.run("table.history", &file, &json!({"act":"undo"}), None).unwrap();
        undo(&mut s);
        undo(&mut s);
        assert!(!guarded(&mut s));
        change(&mut s, typed(2, 1, "5")).unwrap();
        while guarded(&mut s) || s.run("table.open", &file, &json!({}), None).unwrap()["state"]["canUndo"] == true {
            undo(&mut s);
        }
        assert_eq!(cell(&mut s, 4, 1)["cell"]["raw"], "");
        assert!(tones(&mut s).iter().all(Value::is_null));
        change(&mut s, typed(1, 1, "500")).unwrap();
    }
    /// A workbook on the disk and a window that shows it.
    fn shown_book(dir: &Path, bytes: Option<Vec<u8>>) -> (Input, Window) {
        let file = Input {
            path: dir.join("plan.xlsx"),
            name: "plan.xlsx".into(),
            ..Default::default()
        };
        match bytes {
            Some(bytes) => std::fs::write(&file.path, bytes).unwrap(),
            None => save::blank(File::create(&file.path).unwrap()).unwrap(),
        }
        let mut s = Window::default();
        s.run("table.open", &file, &json!({}), None).unwrap();
        (file, s)
    }
    #[test]
    fn everything_after_a_working_copy_can_be_done_again() {
        let dir = tempfile::tempdir().unwrap();
        let (file, mut s) = shown_book(dir.path(), None);
        let typed = |row: usize, value: &str| json!({"edits":[{"row":row,"column":1,"kind":"number","value":value}]});
        let name = |name: &str| json!({"operation":"layout","step":{"op":"name","name":name,"area":[1,1,2,1]}});
        let changes = [
            typed(1, "1"),
            name("One"),
            typed(2, "2"),
            typed(3, "3"),
            name("Two"),
            typed(4, "4"),
        ];
        for p in &changes {
            s.run("table.change", &file, p, None).unwrap();
        }
        let act = |s: &mut Window, act: &str| s.run("table.history", &file, &json!({"act":act}), None).unwrap();
        let state = |s: &mut Window| {
            let open = s.run("table.open", &file, &json!({}), None).unwrap();
            let cell = |row: usize| json!({"row":row,"column":1});
            let raw = |row: usize| s.run("table.cell", &file, &cell(row), None).unwrap()["cell"]["raw"].clone();
            let cells: Vec<_> = (1..=4).map(raw).collect();
            (
                cells,
                open["aside"]["names"].as_array().unwrap().len(),
                open["state"]["canRedo"] == true,
            )
        };
        let full = (vec![json!("1"), json!("2"), json!("3"), json!("4")], 2, false);
        assert_eq!(state(&mut s), full);
        for _ in 0..2 {
            for _ in &changes {
                act(&mut s, "undo");
            }
            assert_eq!(state(&mut s), (vec![json!(""); 4], 0, true));
            for _ in &changes {
                act(&mut s, "redo");
            }
            assert_eq!(state(&mut s), full);
        }
        // A new change takes the place of what could be done again.
        for _ in 0..5 {
            act(&mut s, "undo");
        }
        s.run("table.change", &file, &typed(1, "9"), None).unwrap();
        assert!(!state(&mut s).2);
    }
    #[test]
    fn an_edit_that_is_too_old_to_be_undone_is_not_lost_with_a_working_copy() {
        let dir = tempfile::tempdir().unwrap();
        let (file, mut s) = shown_book(dir.path(), None);
        let name = json!({"operation":"layout","step":{"op":"name","name":"One","area":[1,1,2,1]}});
        s.run("table.change", &file, &name, None).unwrap();
        for row in 1..=201 {
            let p = json!({"edits":[{"row":row,"column":1,"kind":"number","value":"7"}]});
            s.run("table.change", &file, &p, None).unwrap();
        }
        let mut left = json!({"canUndo":true});
        while left["canUndo"] == true {
            left = s.run("table.history", &file, &json!({"act":"undo"}), None).unwrap();
        }
        let cell = s.run("table.cell", &file, &json!({"row":1,"column":1}), None).unwrap();
        assert_eq!((&left["stages"], &cell["cell"]["raw"]), (&json!(1), &json!("7")));
    }
    #[test]
    fn the_last_working_copy_that_fits_can_still_be_restored() {
        let dir = tempfile::tempdir().unwrap();
        let (file, mut s) = shown_book(dir.path(), None);
        let name =
            |n: usize| json!({"operation":"layout","step":{"op":"name","name":format!("Name_{n}"),"area":[1,1,2,1]}});
        let mut made = 0;
        let said = loop {
            match s.run("table.change", &file, &name(made), None) {
                Ok(_) => made += 1,
                Err(e) => break e.to_string(),
            }
            assert!(made <= STAGES);
        };
        assert!(said.contains("Save a copy"), "{said}");
        assert!(made >= STAGES - 1);
        // Other changes go on.
        let p = json!({"edits":[{"row":1,"column":1,"kind":"number","value":"7"}]});
        s.run("table.change", &file, &p, None).unwrap();
        let mut draft = s.run("table.draft", &file, &json!({}), None).unwrap();
        draft["act"] = json!("restore");
        let mut back = Window::default();
        back.run("table.history", &file, &draft, None).unwrap();
        let open = back.run("table.open", &file, &json!({}), None).unwrap();
        assert_eq!(open["aside"]["names"].as_array().unwrap().len(), made);
    }
    const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    /// Two sheets and a drawing with a picture on the first.
    fn drawn_book(second: &str) -> Vec<u8> {
        made_book(
            r#"<drawing r:id="d"/>"#,
            &format!("<sheetData>{second}</sheetData>"),
            "",
        )
    }
    /// Two sheets, with what comes after the cells of the first one, the second one, and the names of the workbook.
    fn made_book(first: &str, second: &str, names: &str) -> Vec<u8> {
        let cells = r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><v>2</v></c></row><row r="2"><c r="A2"><v>3</v></c><c r="B2"><v>4</v></c></row></sheetData>"#;
        made_sheets(cells.to_owned() + first, second, names)
    }
    fn made_sheets(first: String, second: &str, names: &str) -> Vec<u8> {
        let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        let rels = |list: &[(&str, &str, &str)]| {
            let one = |(id, kind, to): &(&str, &str, &str)| {
                format!(r#"<Relationship Id="{id}" Type="{rel}/{kind}" Target="{to}"/>"#)
            };
            format!(
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{}</Relationships>"#,
                list.iter().map(one).collect::<String>()
            )
        };
        let drawing = r#"<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing"><xdr:oneCellAnchor><xdr:pic><xdr:nvPicPr><xdr:cNvPr id="90" name="Logo"/></xdr:nvPicPr></xdr:pic></xdr:oneCellAnchor></xdr:wsDr>"#;
        let styles = r#"<fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="1"><fill><patternFill patternType="none"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/></cellXfs>"#;
        let kind = "application/vnd.openxmlformats-officedocument";
        let types = format!(
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="{kind}.spreadsheetml.sheet.main+xml"/></Types>"#
        );
        let part = |name: &str, text: String| (name.to_owned(), text.into_bytes());
        ff_convert::ooxml::package(&[
            part("[Content_Types].xml", types),
            part("_rels/.rels", rels(&[("a", "officeDocument", "xl/workbook.xml")])),
            part(
                "xl/workbook.xml",
                format!(r#"<workbook xmlns="{MAIN}" xmlns:r="{rel}"><sheets><sheet name="Data" sheetId="1" r:id="a"/><sheet name="More" sheetId="2" r:id="b"/></sheets>{names}</workbook>"#),
            ),
            part(
                "xl/_rels/workbook.xml.rels",
                rels(&[
                    ("a", "worksheet", "worksheets/sheet1.xml"),
                    ("b", "worksheet", "worksheets/sheet2.xml"),
                    ("c", "styles", "styles.xml"),
                ]),
            ),
            part("xl/styles.xml", format!(r#"<styleSheet xmlns="{MAIN}">{styles}</styleSheet>"#)),
            part(
                "xl/worksheets/sheet1.xml",
                format!(r#"<worksheet xmlns="{MAIN}" xmlns:r="{rel}">{first}</worksheet>"#),
            ),
            part("xl/worksheets/_rels/sheet1.xml.rels", rels(&[("d", "drawing", "../drawings/drawing1.xml")])),
            part("xl/drawings/drawing1.xml", drawing.to_owned()),
            part("xl/drawings/_rels/drawing1.xml.rels", rels(&[])),
            part(
                "xl/worksheets/sheet2.xml",
                format!(r#"<worksheet xmlns="{MAIN}">{second}</worksheet>"#),
            ),
        ])
        .unwrap()
    }
    #[test]
    fn a_new_chart_gets_a_number_after_the_pictures_of_the_sheet() {
        let dir = tempfile::tempdir().unwrap();
        let (file, mut s) = shown_book(dir.path(), Some(drawn_book("")));
        let range = json!({"firstRow":1,"firstColumn":1,"lastRow":2,"lastColumn":2});
        let p = json!({"rows":[],"columns":[],"suggest":range});
        let made = s.run("table.window", &file, &p, None).unwrap();
        assert_eq!(made["suggested"]["id"], 91);
    }
    #[test]
    fn a_workbook_that_is_written_while_it_is_read_refuses_what_it_cannot_save() {
        let dir = tempfile::tempdir().unwrap();
        let (file, mut s) = shown_book(dir.path(), Some(drawn_book(&" ".repeat(33 << 20))));
        let one = |op: &str, more: Value| {
            let mut step = json!({"op":op,"firstRow":1,"lastRow":1,"firstColumn":1,"lastColumn":1});
            for (k, v) in more.as_object().unwrap() {
                step[k] = v.clone();
            }
            json!({"operation":"layout","step":step})
        };
        let look = json!({"kind":"Column","title":"","firstRow":1,"lastRow":2,"firstColumn":1,"lastColumn":2,"names":false,"labels":false});
        let place = json!({"row":4,"column":1,"width":300,"height":200});
        for refused in [
            one("link", json!({"address":"https://example.com"})),
            one("note", json!({"text":"Hello"})),
            json!({"operation":"layout","step":{"op":"chart","id":91,"place":place,"look":look}}),
            json!({"operation":"layout","step":{"op":"insertColumn","at":1}}),
            json!({"operation":"layout","step":{"op":"renameSheet","name":"New"}}),
            one("dataCheck", json!({"kind":"whole","how":"equal","from":"1"})),
        ] {
            let said = s.run("table.change", &file, &refused, None).unwrap_err().to_string();
            assert!(said.contains("ordinary size"), "{said}");
        }
        let p = json!({"edits":[{"row":1,"column":1,"kind":"number","value":"7"}]});
        assert_eq!(s.run("table.change", &file, &p, None).unwrap()["large"], true);
        // The picture on this sheet would stay where it is while the rows below it move.
        let row = json!({"operation":"layout","step":{"op":"insertRow","at":2}});
        let said = s.run("table.change", &file, &row, None).unwrap_err().to_string();
        assert!(said.contains("other parts of it"), "{said}");
        let row = json!({"operation":"layout","step":{"op":"hideRow","at":2}});
        s.run("table.change", &file, &row, None).unwrap();
        let out = dir.path().join("out.xlsx");
        s.run("table.save", &file, &json!({}), Some(&out)).unwrap();
        let copy = Store::open(File::open(&out).unwrap(), "out.xlsx", "Data", &Default::default()).unwrap();
        assert_eq!((copy.raw(0, 0), copy.raw(1, 1)), ("7", "4"));
        assert_eq!(copy.hidden_rows(), [2]);
    }
    #[test]
    fn a_suggested_chart_fits_the_cells_it_is_for() {
        let look = |text: &str, area: [usize; 4]| {
            let dir = tempfile::tempdir().unwrap();
            let file = Input {
                path: dir.path().join("a.xlsx"),
                name: "a.xlsx".into(),
                ..Default::default()
            };
            save::blank(File::create(&file.path).unwrap()).unwrap();
            let mut s = Window::default();
            s.run("table.open", &file, &json!({}), None).unwrap();
            let paste = json!({"operation":"paste","row":1,"column":1,"text":text,"formulas":false});
            s.run("table.change", &file, &paste, None).unwrap();
            let [a, b, c, d] = area;
            let range = json!({"firstRow":a,"firstColumn":b,"lastRow":c,"lastColumn":d});
            let p = json!({"rows":[],"columns":[],"suggest":range});
            s.run("table.window", &file, &p, None)
                .map(|r| r["suggested"]["look"].clone())
        };
        let text = "City\tVisits\nCork\t10\nGalway\t20\nTotal\t30";
        // One cell stands for the table around it, and the sum stays out.
        let one = look(text, [2, 1, 2, 1]).unwrap();
        assert_eq!(one["kind"], "Column");
        assert_eq!(one["title"], "Visits");
        assert_eq!((&one["firstRow"], &one["lastRow"]), (&json!(1), &json!(3)));
        assert_eq!((&one["firstColumn"], &one["lastColumn"]), (&json!(1), &json!(2)));
        let years = "Year\tVisits\n2021\t10\n2022\t20\n2023\t30";
        assert_eq!(look(years, [1, 1, 4, 2]).unwrap()["kind"], "Line");
        let points = "x\ty\n1\t2\n2\t4\n3\t5\n4\t9\n5\t11";
        assert_eq!(look(points, [1, 1, 6, 2]).unwrap()["kind"], "Scatter");
        let long = "Name\tn\nA rather long name here\t1\nShort\t2";
        assert_eq!(look(long, [1, 1, 3, 2]).unwrap()["kind"], "Bar");
        assert!(look("a\tb\nc\td", [1, 1, 2, 2]).is_err());
    }
    #[test]
    fn unsaved_changes_feed_formulas_on_a_second_sheet() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("base.xlsx");
        save::blank(File::create(&base).unwrap()).unwrap();
        let file = Input {
            path: dir.path().join("two.xlsx"),
            name: "two.xlsx".into(),
            ..Default::default()
        };
        edit::run(
            &base,
            "base.xlsx",
            &json!({"sheet":"Data","edits":[],"steps":[{"op":"copySheet","name":"Other"}]}),
            Some(&file.path),
        )
        .unwrap();
        let mut s = Window::default();
        s.run(
            "table.change",
            &file,
            &json!({"sheet":"Data","edits":[{"row":2,"column":1,"kind":"number","value":"7"}]}),
            None,
        )
        .unwrap();
        s.run(
            "table.change",
            &file,
            &json!({"sheet":"Other","edits":[{"row":2,"column":2,"kind":"formula","value":"=Data!A2*3"}]}),
            None,
        )
        .unwrap();
        let cell = |s: &mut Window| {
            s.run("table.cell", &file, &json!({"sheet":"Other","row":2,"column":2}), None)
                .unwrap()["cell"]["text"]
                .clone()
        };
        assert_eq!(cell(&mut s), "21");
        s.run(
            "table.change",
            &file,
            &json!({"sheet":"Data","edits":[{"row":2,"column":1,"kind":"number","value":"4"}]}),
            None,
        )
        .unwrap();
        assert_eq!(cell(&mut s), "12");
    }
    #[test]
    fn two_hundred_steps_and_closed_worker_never_silently_save_an_unedited_copy() {
        let dir = tempfile::tempdir().unwrap();
        let file = Input {
            path: dir.path().join("ids.csv"),
            name: "ids.csv".into(),
            ..Default::default()
        };
        std::fs::write(&file.path, "Code\n001\n").unwrap();
        let mut s = Window::default();
        for n in 1..=201 {
            let p = json!({"edits":[{"row":2,"column":1,"kind":"text","value":format!("n{n}")}]});
            s.run("table.change", &file, &p, None).unwrap();
        }
        for _ in 0..200 {
            s.run("table.history", &file, &json!({"act":"undo"}), None).unwrap();
        }
        assert_eq!(
            s.run("table.cell", &file, &json!({"row":2,"column":1}), None).unwrap()["cell"]["text"],
            "n1"
        );
        assert!(s.run("table.history", &file, &json!({"act":"undo"}), None).is_err());
        assert!(Window::default()
            .run(
                "table.save",
                &file,
                &json!({"revision":1}),
                Some(&dir.path().join("copy.xlsx"))
            )
            .is_err());
    }

    #[test]
    fn p1_insert_row_then_type_newrow_matches_screen_and_saved_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = Input {
            path: dir.path().join("customers.xlsx"),
            name: "customers.xlsx".into(),
            ..Default::default()
        };
        save::blank(File::create(&file.path).unwrap()).unwrap();
        // Seed customers via edit::run into the original file.
        let seeded = dir.path().join("seeded.xlsx");
        edit::run(
            &file.path,
            "customers.xlsx",
            &json!({"sheet":"Data","edits":[
                {"row":1,"column":1,"kind":"text","value":"Id"},
                {"row":1,"column":2,"kind":"text","value":"Customer"},
                {"row":2,"column":1,"kind":"text","value":"1"},
                {"row":2,"column":2,"kind":"text","value":"Alice"},
                {"row":3,"column":1,"kind":"text","value":"2"},
                {"row":3,"column":2,"kind":"text","value":"Bob"},
                {"row":4,"column":1,"kind":"text","value":"3"},
                {"row":4,"column":2,"kind":"text","value":"Carol"},
                {"row":5,"column":1,"kind":"text","value":"4"},
                {"row":5,"column":2,"kind":"text","value":"Dave"},
            ]}),
            Some(&seeded),
        )
        .unwrap();
        let input = Input {
            path: seeded,
            name: "customers.xlsx".into(),
            ..Default::default()
        };
        let mut s = Window::default();
        s.run(
            "table.change",
            &input,
            &json!({"operation":"layout","step":{"op":"insertRow","at":3}}),
            None,
        )
        .unwrap();
        s.run(
            "table.change",
            &input,
            &json!({"edits":[{"row":3,"column":2,"kind":"text","value":"NEWROW"}]}),
            None,
        )
        .unwrap();
        let cell = |s: &mut Window, r, c| {
            s.run("table.cell", &input, &json!({"row":r,"column":c}), None).unwrap()["cell"]["raw"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        assert_eq!(cell(&mut s, 2, 2), "Alice");
        assert_eq!(cell(&mut s, 3, 2), "NEWROW");
        assert_eq!(cell(&mut s, 4, 2), "Bob");
        assert_eq!(cell(&mut s, 5, 2), "Carol");
        assert_eq!(cell(&mut s, 6, 2), "Dave");

        let out = dir.path().join("copy1.xlsx");
        s.run("table.save", &input, &json!({}), Some(&out)).unwrap();
        let saved = Store::open(File::open(&out).unwrap(), "copy1.xlsx", "", &Default::default()).unwrap();
        assert_eq!(saved.raw(1, 1), "Alice");
        assert_eq!(saved.raw(2, 1), "NEWROW");
        assert_eq!(saved.raw(3, 1), "Bob");
        assert_eq!(saved.raw(4, 1), "Carol");
        assert_eq!(saved.raw(5, 1), "Dave");
    }

    #[test]
    fn p1_edit_b5_then_insert_row_above_3_moves_edit_to_b6_on_screen_and_file() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("base.xlsx");
        save::blank(File::create(&base).unwrap()).unwrap();
        let seeded = dir.path().join("seeded.xlsx");
        edit::run(
            &base,
            "customers.xlsx",
            &json!({"sheet":"Data","edits":[
                {"row":1,"column":1,"kind":"text","value":"Id"},
                {"row":1,"column":2,"kind":"text","value":"Customer"},
                {"row":2,"column":2,"kind":"text","value":"Alice"},
                {"row":3,"column":2,"kind":"text","value":"Bob"},
                {"row":4,"column":2,"kind":"text","value":"Carol"},
                {"row":5,"column":2,"kind":"text","value":"Dave"},
            ]}),
            Some(&seeded),
        )
        .unwrap();
        let input = Input {
            path: seeded,
            name: "customers.xlsx".into(),
            ..Default::default()
        };
        let mut s = Window::default();
        s.run(
            "table.change",
            &input,
            &json!({"edits":[{"row":5,"column":2,"kind":"text","value":"EDITED"}]}),
            None,
        )
        .unwrap();
        s.run(
            "table.change",
            &input,
            &json!({"operation":"layout","step":{"op":"insertRow","at":3}}),
            None,
        )
        .unwrap();
        let cell = |s: &mut Window, r, c| {
            s.run("table.cell", &input, &json!({"row":r,"column":c}), None).unwrap()["cell"]["raw"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        assert_eq!(cell(&mut s, 2, 2), "Alice");
        assert_eq!(cell(&mut s, 3, 2), "");
        assert_eq!(cell(&mut s, 4, 2), "Bob");
        assert_eq!(cell(&mut s, 5, 2), "Carol");
        assert_eq!(cell(&mut s, 6, 2), "EDITED");

        let out = dir.path().join("copy2.xlsx");
        s.run("table.save", &input, &json!({}), Some(&out)).unwrap();
        let saved = Store::open(File::open(&out).unwrap(), "copy2.xlsx", "", &Default::default()).unwrap();
        assert_eq!(saved.raw(1, 1), "Alice");
        assert_eq!(saved.raw(2, 1), "");
        assert_eq!(saved.raw(3, 1), "Bob");
        assert_eq!(saved.raw(4, 1), "Carol");
        assert_eq!(saved.raw(5, 1), "EDITED");

        // Undo insertRow: EDITED returns to row 5.
        s.run("table.history", &input, &json!({"act":"undo"}), None).unwrap();
        assert_eq!(cell(&mut s, 5, 2), "EDITED");
        assert_eq!(cell(&mut s, 4, 2), "Carol");
        // Redo insertRow: EDITED moves back to row 6.
        s.run("table.history", &input, &json!({"act":"redo"}), None).unwrap();
        assert_eq!(cell(&mut s, 6, 2), "EDITED");
        assert_eq!(cell(&mut s, 5, 2), "Carol");
    }

    #[test]
    fn p1_new_spreadsheet_type_table_then_insert_delete_row_and_column() {
        let dir = tempfile::tempdir().unwrap();
        let file = Input {
            path: dir.path().join("Untitled.xlsx"),
            name: "Untitled.xlsx".into(),
            ..Default::default()
        };
        save::blank(File::create(&file.path).unwrap()).unwrap();
        let mut s = Window::default();
        s.run(
            "table.change",
            &file,
            &json!({"edits":[
                {"row":1,"column":1,"kind":"text","value":"Item"},
                {"row":1,"column":2,"kind":"text","value":"Price"},
                {"row":2,"column":1,"kind":"text","value":"Pen"},
                {"row":2,"column":2,"kind":"number","value":"10"},
                {"row":3,"column":1,"kind":"text","value":"Book"},
                {"row":3,"column":2,"kind":"number","value":"25"},
            ]}),
            None,
        )
        .unwrap();
        s.run(
            "table.change",
            &file,
            &json!({"operation":"layout","step":{"op":"insertRow","at":2}}),
            None,
        )
        .unwrap();
        let cell = |s: &mut Window, r, c| {
            s.run("table.cell", &file, &json!({"row":r,"column":c}), None).unwrap()["cell"]["raw"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        assert_eq!(cell(&mut s, 1, 1), "Item");
        assert_eq!(cell(&mut s, 2, 1), "");
        assert_eq!(cell(&mut s, 3, 1), "Pen");
        assert_eq!(cell(&mut s, 4, 1), "Book");
        assert_eq!(cell(&mut s, 4, 2), "25");

        s.run(
            "table.change",
            &file,
            &json!({"operation":"layout","step":{"op":"insertColumn","at":2}}),
            None,
        )
        .unwrap();
        assert_eq!(cell(&mut s, 1, 1), "Item");
        assert_eq!(cell(&mut s, 1, 2), "");
        assert_eq!(cell(&mut s, 1, 3), "Price");
        assert_eq!(cell(&mut s, 3, 1), "Pen");
        assert_eq!(cell(&mut s, 3, 3), "10");

        let out = dir.path().join("new-saved.xlsx");
        s.run("table.save", &file, &json!({}), Some(&out)).unwrap();
        let saved = Store::open(File::open(&out).unwrap(), "new-saved.xlsx", "", &Default::default()).unwrap();
        assert_eq!(saved.raw(0, 0), "Item");
        assert_eq!(saved.raw(0, 1), "");
        assert_eq!(saved.raw(0, 2), "Price");
        assert_eq!(saved.raw(2, 0), "Pen");
        assert_eq!(saved.raw(2, 2), "10");
        assert_eq!(saved.raw(3, 0), "Book");
        assert_eq!(saved.raw(3, 2), "25");
    }

    #[derive(Clone)]
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }
        fn pick(&mut self, n: usize) -> usize {
            (self.next() as usize) % n
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct Model {
        rows: Vec<Vec<String>>,
        hidden_rows: Vec<bool>,
        hidden_cols: Vec<bool>,
    }
    impl Model {
        fn from_rows(rows: Vec<Vec<String>>) -> Self {
            let h = rows.len();
            let w = rows.first().map_or(0, Vec::len);
            Self {
                rows,
                hidden_rows: vec![false; h],
                hidden_cols: vec![false; w],
            }
        }
        fn visible_rows(&self) -> Vec<usize> {
            self.hidden_rows
                .iter()
                .enumerate()
                .filter_map(|(i, &h)| (!h).then_some(i))
                .collect()
        }
        fn visible_cols(&self) -> Vec<usize> {
            self.hidden_cols
                .iter()
                .enumerate()
                .filter_map(|(i, &h)| (!h).then_some(i))
                .collect()
        }
        fn set(&mut self, r1: usize, c1: usize, val: String) {
            if let Some(row) = self.rows.get_mut(r1 - 1) {
                if let Some(cell) = row.get_mut(c1 - 1) {
                    *cell = val;
                }
            }
        }
        fn insert_row(&mut self, at1: usize) {
            let w = self.rows.first().map_or(0, Vec::len);
            self.rows.insert(at1 - 1, vec![String::new(); w]);
            self.hidden_rows.insert(at1 - 1, false);
        }
        fn delete_row(&mut self, at1: usize) {
            self.rows.remove(at1 - 1);
            self.hidden_rows.remove(at1 - 1);
        }
        fn move_row(&mut self, at1: usize, to1: usize) {
            let r = self.rows.remove(at1 - 1);
            let h = self.hidden_rows.remove(at1 - 1);
            self.rows.insert(to1 - 1, r);
            self.hidden_rows.insert(to1 - 1, h);
        }
        fn insert_col(&mut self, at1: usize) {
            for row in &mut self.rows {
                row.insert(at1 - 1, String::new());
            }
            self.hidden_cols.insert(at1 - 1, false);
        }
        fn delete_col(&mut self, at1: usize) {
            for row in &mut self.rows {
                row.remove(at1 - 1);
            }
            self.hidden_cols.remove(at1 - 1);
        }
        fn move_col(&mut self, at1: usize, to1: usize) {
            for row in &mut self.rows {
                let v = row.remove(at1 - 1);
                row.insert(to1 - 1, v);
            }
            let h = self.hidden_cols.remove(at1 - 1);
            self.hidden_cols.insert(to1 - 1, h);
        }
    }

    fn seed_xlsx(path: &Path, sheets: &[(&str, &[Vec<String>])]) {
        let base = path.with_extension("base.xlsx");
        save::blank(File::create(&base).unwrap()).unwrap();
        let mut cur = base.clone();
        if sheets.len() > 1 {
            let mut steps = Vec::new();
            for (name, _) in &sheets[1..] {
                steps.push(json!({"op":"addSheet","name":name}));
            }
            let next = path.with_extension("sheets.xlsx");
            edit::run(
                &cur,
                "seed.xlsx",
                &json!({"sheet":"Data","edits":[],"steps":steps}),
                Some(&next),
            )
            .unwrap();
            cur = next;
        }
        let mut batch = Vec::new();
        for (name, rows) in sheets {
            let mut edits = Vec::new();
            for (r, row) in rows.iter().enumerate() {
                for (c, val) in row.iter().enumerate() {
                    if !val.is_empty() {
                        edits.push(json!({"row":r+1,"column":c+1,"kind":"text","value":val}));
                    }
                }
            }
            batch.push(json!({"sheet":name,"edits":edits}));
        }
        let params = if batch.len() == 1 {
            batch.remove(0)
        } else {
            json!({"sheets":batch})
        };
        edit::run(&cur, "seed.xlsx", &params, Some(path)).unwrap();
    }

    fn check_matches(
        what: &str,
        session: &mut Window,
        input: &Input,
        sheet: &str,
        model: &Model,
        save_to: Option<&Path>,
    ) {
        let vr = model.visible_rows();
        let vc = model.visible_cols();
        // Compare visible grid cell by cell (using view coordinates!).
        for (vi, &mr) in vr.iter().enumerate() {
            for (vj, &mc) in vc.iter().enumerate() {
                let got = session
                    .run(
                        "table.window",
                        input,
                        &json!({"sheet":sheet,"rows":[vi+1],"columns":[vj+1]}),
                        None,
                    )
                    .unwrap_or_else(|e| panic!("{what} window fail: {e}"));
                let cell = got["data"][0]["values"][0].as_str().unwrap_or("");
                let want = &model.rows[mr][mc];
                assert_eq!(
                    cell,
                    want,
                    "{what} GRID mismatch at sheet={sheet} view=({},{}) src=({},{})",
                    vi + 1,
                    vj + 1,
                    mr + 1,
                    mc + 1
                );
            }
        }
        if let Some(out) = save_to {
            match session.run("table.save", input, &json!({}), Some(out)) {
                Ok(_) => {}
                Err(e) if e.to_string().contains("Make an edit before saving a workbook.") => {
                    // All earlier steps were undone, leaving no unsaved edits or layout steps.
                    return;
                }
                Err(e) => panic!("{what} save unexpectedly refused: {e}"),
            }
            let saved = Store::open(File::open(out).unwrap(), "save.xlsx", sheet, &Default::default())
                .unwrap_or_else(|e| panic!("{what} reopen fail: {e}"));
            for (mr, row) in model.rows.iter().enumerate() {
                for (mc, want) in row.iter().enumerate() {
                    let got = saved.raw(mr, mc);
                    assert_eq!(
                        got,
                        want,
                        "{what} SAVED mismatch at sheet={sheet} cell=({},{})",
                        mr + 1,
                        mc + 1
                    );
                }
            }
            let mut want_hr: Vec<usize> = model
                .hidden_rows
                .iter()
                .enumerate()
                .filter_map(|(i, &h)| h.then_some(i + 1))
                .collect();
            let mut got_hr = saved.hidden_rows().to_vec();
            want_hr.sort_unstable();
            got_hr.sort_unstable();
            assert_eq!(got_hr, want_hr, "{what} hidden_rows mismatch");
            let mut want_hc: Vec<usize> = model
                .hidden_cols
                .iter()
                .enumerate()
                .filter_map(|(i, &h)| h.then_some(i + 1))
                .collect();
            let mut got_hc = saved.hidden_columns().to_vec();
            want_hc.sort_unstable();
            got_hc.sort_unstable();
            assert_eq!(got_hc, want_hc, "{what} hidden_cols mismatch");
            let _ = std::fs::remove_file(out);
        }
    }

    #[test]
    fn p1_five_hundred_random_sequences_match_model_grid_and_saved_file() {
        let dir = tempfile::tempdir().unwrap();
        let small_path = dir.path().join("small.xlsx");
        let small_rows = vec![
            vec!["Id".into(), "Name".into(), "City".into(), "Note".into()],
            vec!["1".into(), "Alice".into(), "Cork".into(), "a".into()],
            vec!["2".into(), "Bob".into(), "Dublin".into(), "b".into()],
            vec!["3".into(), "Carol".into(), "Galway".into(), "c".into()],
            vec!["4".into(), "Dave".into(), "Athens".into(), "d".into()],
            vec!["5".into(), "Eve".into(), "Limerick".into(), "e".into()],
        ];
        seed_xlsx(&small_path, &[("Data", &small_rows)]);

        let two_path = dir.path().join("two.xlsx");
        let second_rows = vec![
            vec!["Key".into(), "Val".into()],
            vec!["X".into(), "10".into()],
            vec!["Y".into(), "20".into()],
            vec!["Z".into(), "30".into()],
        ];
        seed_xlsx(&two_path, &[("Data", &small_rows), ("Other", &second_rows)]);

        let blank_path = dir.path().join("Untitled.xlsx");
        save::blank(File::create(&blank_path).unwrap()).unwrap();

        let master_seed: u64 = std::env::var("P1_SEED")
            .ok()
            .and_then(|s| {
                let t = s.trim();
                t.strip_prefix("0x")
                    .map_or_else(|| t.parse().ok(), |hex| u64::from_str_radix(hex, 16).ok())
            })
            .unwrap_or(0x5EED_0001_u64);
        // Full 500 sequences in CI; lighter default locally unless P1_SEQS overrides it.
        let in_ci = std::env::var("CI")
            .ok()
            .is_some_and(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "" | "0" | "false"));
        let default_seqs = if in_ci { 500 } else { 50 };
        let total_seqs: usize = std::env::var("P1_SEQS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(default_seqs);
        let mut master = Rng(master_seed);
        let mut ok_sequences = 0usize;
        let mut saved_checks = 0usize;
        let mut refused_expected = 0usize;

        for seq in 0..total_seqs {
            let seq_seed = master.next();
            let mut rng = Rng(seq_seed);
            let mode = seq % 3;
            let (label, input, sheets_init): (&str, Input, Vec<(&str, Model)>) = match mode {
                0 => (
                    "small",
                    Input {
                        path: small_path.clone(),
                        name: "small.xlsx".into(),
                        ..Default::default()
                    },
                    vec![("Data", Model::from_rows(small_rows.clone()))],
                ),
                1 => {
                    let blank_rows = vec![vec![String::new(); 6]; 1000];
                    (
                        "new",
                        Input {
                            path: blank_path.clone(),
                            name: "Untitled.xlsx".into(),
                            ..Default::default()
                        },
                        vec![("Data", Model::from_rows(blank_rows))],
                    )
                }
                _ => (
                    "two",
                    Input {
                        path: two_path.clone(),
                        name: "two.xlsx".into(),
                        ..Default::default()
                    },
                    vec![
                        ("Data", Model::from_rows(small_rows.clone())),
                        ("Other", Model::from_rows(second_rows.clone())),
                    ],
                ),
            };
            let mut models: BTreeMap<String, Model> = sheets_init.into_iter().map(|(n, m)| (n.to_owned(), m)).collect();
            let mut history: BTreeMap<String, Vec<Model>> = BTreeMap::new();
            let mut future: BTreeMap<String, Vec<Model>> = BTreeMap::new();
            for name in models.keys() {
                history.insert(name.clone(), Vec::new());
                future.insert(name.clone(), Vec::new());
            }
            let mut session = Window::default();
            let sheet_names: Vec<String> = models.keys().cloned().collect();
            let mut changed = false;

            let steps = 8 + rng.pick(7);
            for step in 0..steps {
                let sname = sheet_names[rng.pick(sheet_names.len())].clone();
                let model = models.get_mut(&sname).unwrap();
                let vr = model.visible_rows();
                let vc = model.visible_cols();
                let active_h = if mode == 1 { 8.min(vr.len()) } else { vr.len() };
                let active_w = if mode == 1 { 5.min(vc.len()) } else { vc.len() };
                if active_h == 0 || active_w == 0 {
                    continue;
                }
                let op = rng.pick(13);
                match op {
                    0 | 1 => {
                        // Type text, number, date, or formatted value at a visible cell.
                        let vr_i = rng.pick(active_h);
                        let vc_j = rng.pick(active_w);
                        let (kind, val, want, style) = match rng.pick(4) {
                            0 => {
                                let v = format!("v{seq}_{step}");
                                ("text", v.clone(), v, json!(null))
                            }
                            1 => {
                                let v = format!("{}", 10 + (rng.next() % 900));
                                ("number", v.clone(), v, json!({"bold":true}))
                            }
                            2 => {
                                let v = format!("2024-0{}-{:02}", 1 + (rng.next() % 9), 1 + (rng.next() % 28));
                                ("date", v.clone(), v, json!(null))
                            }
                            _ => {
                                let v = format!("fmt{seq}_{step}");
                                ("text", v.clone(), v, json!({"fill":"#ffeebb","italic":true}))
                            }
                        };
                        let mut edit = json!({"row":vr_i+1,"column":vc_j+1,"kind":kind,"value":val});
                        if !style.is_null() {
                            edit["style"] = style;
                        }
                        let req = json!({"sheet":sname,"view":true,"edits":[edit]});
                        match session.run("table.change", &input, &req, None) {
                            Ok(_) => {
                                history.get_mut(&sname).unwrap().push(model.clone());
                                future.get_mut(&sname).unwrap().clear();
                                model.set(vr[vr_i] + 1, vc[vc_j] + 1, want);
                                changed = true;
                            }
                            Err(e) => {
                                let msg = e.to_string();
                                if msg.contains("list") || msg.contains("merged") || msg.contains("protected") {
                                    refused_expected += 1;
                                } else {
                                    panic!("seed={seq_seed} step={step} {label} type unexpectedly refused: {msg}");
                                }
                            }
                        }
                    }
                    2 => {
                        // Paste a small 2x2 block of visible cells.
                        if active_h >= 2 && active_w >= 2 {
                            let r0 = rng.pick(active_h - 1);
                            let c0 = rng.pick(active_w - 1);
                            let mut edits = Vec::new();
                            let mut updates = Vec::new();
                            for dr in 0..2 {
                                for dc in 0..2 {
                                    let val = format!("p{seq}_{step}_{dr}{dc}");
                                    edits.push(json!({"row":r0+dr+1,"column":c0+dc+1,"kind":"text","value":val}));
                                    updates.push((vr[r0 + dr] + 1, vc[c0 + dc] + 1, val));
                                }
                            }
                            if session
                                .run(
                                    "table.change",
                                    &input,
                                    &json!({"sheet":sname,"view":true,"edits":edits}),
                                    None,
                                )
                                .is_ok()
                            {
                                history.get_mut(&sname).unwrap().push(model.clone());
                                future.get_mut(&sname).unwrap().clear();
                                for (r1, c1, val) in updates {
                                    model.set(r1, c1, val);
                                }
                                changed = true;
                            }
                        }
                    }
                    3 => {
                        // Insert row.
                        let at = 1 + rng.pick(active_h);
                        let src_at = vr[at - 1] + 1;
                        let req = json!({"sheet":sname,"operation":"layout","step":{"op":"insertRow","at":src_at}});
                        if session.run("table.change", &input, &req, None).is_ok() {
                            history.get_mut(&sname).unwrap().push(model.clone());
                            future.get_mut(&sname).unwrap().clear();
                            model.insert_row(src_at);
                            changed = true;
                        }
                    }
                    4 => {
                        // Delete row (keep >= 2 rows).
                        if model.rows.len() > 2 && active_h >= 2 {
                            let at = 2 + rng.pick(active_h - 1);
                            let src_at = vr[at - 1] + 1;
                            let req = json!({"sheet":sname,"operation":"layout","step":{"op":"deleteRow","at":src_at}});
                            if session.run("table.change", &input, &req, None).is_ok() {
                                history.get_mut(&sname).unwrap().push(model.clone());
                                future.get_mut(&sname).unwrap().clear();
                                model.delete_row(src_at);
                                changed = true;
                            }
                        }
                    }
                    5 => {
                        // Move row.
                        if model.rows.len() > 2 && active_h >= 2 {
                            let a = 1 + rng.pick(active_h);
                            let b = 1 + rng.pick(active_h);
                            if a != b {
                                let src_a = vr[a - 1] + 1;
                                let src_b = vr[b - 1] + 1;
                                let req = json!({"sheet":sname,"operation":"layout","step":{"op":"moveRow","at":src_a,"to":src_b}});
                                if session.run("table.change", &input, &req, None).is_ok() {
                                    history.get_mut(&sname).unwrap().push(model.clone());
                                    future.get_mut(&sname).unwrap().clear();
                                    model.move_row(src_a, src_b);
                                    changed = true;
                                }
                            }
                        }
                    }
                    6 => {
                        // Insert or delete column (keep >= 2 cols).
                        if mode != 1 && rng.pick(2) == 0 && model.rows[0].len() < 8 {
                            let at = 1 + rng.pick(active_w);
                            let src_at = vc[at - 1] + 1;
                            let req =
                                json!({"sheet":sname,"operation":"layout","step":{"op":"insertColumn","at":src_at}});
                            if session.run("table.change", &input, &req, None).is_ok() {
                                history.get_mut(&sname).unwrap().push(model.clone());
                                future.get_mut(&sname).unwrap().clear();
                                model.insert_col(src_at);
                                changed = true;
                            }
                        } else if mode != 1 && rng.pick(2) == 0 && model.rows[0].len() >= 2 && active_w >= 2 {
                            let a = 1 + rng.pick(active_w);
                            let b = 1 + rng.pick(active_w);
                            if a != b {
                                let src_a = vc[a - 1] + 1;
                                let src_b = vc[b - 1] + 1;
                                let req = json!({"sheet":sname,"operation":"layout","step":{"op":"moveColumn","at":src_a,"to":src_b}});
                                if session.run("table.change", &input, &req, None).is_ok() {
                                    history.get_mut(&sname).unwrap().push(model.clone());
                                    future.get_mut(&sname).unwrap().clear();
                                    model.move_col(src_a, src_b);
                                    changed = true;
                                }
                            }
                        } else if mode != 1 && model.rows[0].len() > 2 && active_w >= 2 {
                            let at = 1 + rng.pick(active_w);
                            let src_at = vc[at - 1] + 1;
                            let req =
                                json!({"sheet":sname,"operation":"layout","step":{"op":"deleteColumn","at":src_at}});
                            if session.run("table.change", &input, &req, None).is_ok() {
                                history.get_mut(&sname).unwrap().push(model.clone());
                                future.get_mut(&sname).unwrap().clear();
                                model.delete_col(src_at);
                                changed = true;
                            }
                        }
                    }
                    7 => {
                        // Hide / unhide row.
                        if rng.pick(2) == 0 && active_h >= 2 {
                            let at = 2 + rng.pick(active_h - 1);
                            let src_at = vr[at - 1] + 1;
                            let req = json!({"sheet":sname,"operation":"layout","step":{"op":"hideRow","at":src_at}});
                            if session.run("table.change", &input, &req, None).is_ok() {
                                history.get_mut(&sname).unwrap().push(model.clone());
                                future.get_mut(&sname).unwrap().clear();
                                model.hidden_rows[src_at - 1] = true;
                                changed = true;
                            }
                        } else if model.hidden_rows.iter().any(|&h| h) {
                            let req = json!({"sheet":sname,"operation":"layout","step":{"op":"unhideRow"}});
                            if session.run("table.change", &input, &req, None).is_ok() {
                                history.get_mut(&sname).unwrap().push(model.clone());
                                future.get_mut(&sname).unwrap().clear();
                                model.hidden_rows.fill(false);
                                changed = true;
                            }
                        }
                    }
                    8 => {
                        // Undo.
                        if let Some(prev) = history.get_mut(&sname).unwrap().pop() {
                            session
                                .run("table.history", &input, &json!({"sheet":sname,"act":"undo"}), None)
                                .unwrap_or_else(|e| panic!("seed={seq_seed} step={step} {label} undo fail: {e}"));
                            future.get_mut(&sname).unwrap().push(model.clone());
                            *model = prev;
                        }
                    }
                    9 => {
                        // Redo.
                        if let Some(next) = future.get_mut(&sname).unwrap().pop() {
                            session
                                .run("table.history", &input, &json!({"sheet":sname,"act":"redo"}), None)
                                .unwrap_or_else(|e| panic!("seed={seq_seed} step={step} {label} redo fail: {e}"));
                            history.get_mut(&sname).unwrap().push(model.clone());
                            *model = next;
                        }
                    }
                    10 => {
                        // Colour rule on a visible 2-row range (must always succeed and not alter cell text).
                        if active_h >= 2 {
                            let r0 = rng.pick(active_h - 1);
                            let c0 = rng.pick(active_w);
                            let sr1 = vr[r0] + 1;
                            let sr2 = vr[r0 + 1] + 1;
                            let sc = vc[c0] + 1;
                            if sr2 >= sr1 {
                                let req = json!({
                                    "sheet": sname,
                                    "operation": "layout",
                                    "step": {
                                        "op": "colourRule",
                                        "firstRow": sr1,
                                        "lastRow": sr2,
                                        "firstColumn": sc,
                                        "lastColumn": sc,
                                        "kind": "greater",
                                        "value": "5",
                                        "fill": "#ffeebb"
                                    }
                                });
                                match session.run("table.change", &input, &req, None) {
                                    Ok(_) => {
                                        history.get_mut(&sname).unwrap().push(model.clone());
                                        future.get_mut(&sname).unwrap().clear();
                                        changed = true;
                                    }
                                    Err(e) => {
                                        panic!("seed={seq_seed} step={step} {label} colourRule refused: {e}");
                                    }
                                }
                            }
                        }
                    }
                    11 => {
                        // Dropdown list on a single visible cell (does not alter existing cell text).
                        let r0 = rng.pick(active_h);
                        let c0 = rng.pick(active_w);
                        let sr = vr[r0] + 1;
                        let sc = vc[c0] + 1;
                        let req = json!({
                            "sheet": sname,
                            "operation": "layout",
                            "step": {
                                "op": "choiceList",
                                "firstRow": sr,
                                "lastRow": sr,
                                "firstColumn": sc,
                                "lastColumn": sc,
                                "values": ["Yes", "No"]
                            }
                        });
                        match session.run("table.change", &input, &req, None) {
                            Ok(_) => {
                                history.get_mut(&sname).unwrap().push(model.clone());
                                future.get_mut(&sname).unwrap().clear();
                                changed = true;
                            }
                            Err(e) => {
                                let msg = e.to_string();
                                if msg.contains("already has a validation rule") {
                                    refused_expected += 1;
                                } else {
                                    panic!("seed={seq_seed} step={step} {label} choiceList refused: {msg}");
                                }
                            }
                        }
                    }
                    _ => {
                        // Freeze pane at a safe row/column (does not alter cell text).
                        let fr = rng.pick(2);
                        let fc = rng.pick(2);
                        let req =
                            json!({"sheet":sname,"operation":"layout","step":{"op":"freeze","rows":fr,"columns":fc}});
                        match session.run("table.change", &input, &req, None) {
                            Ok(_) => {
                                history.get_mut(&sname).unwrap().push(model.clone());
                                future.get_mut(&sname).unwrap().clear();
                                changed = true;
                            }
                            Err(e) => {
                                panic!("seed={seq_seed} step={step} {label} freeze refused: {e}");
                            }
                        }
                    }
                }
                if mode != 1 {
                    let check_save = changed && step == steps - 1;
                    check_matches(
                        &format!("seed={seq_seed} step={step} {label}"),
                        &mut session,
                        &input,
                        &sname,
                        model,
                        check_save
                            .then(|| dir.path().join(format!("save-{seq_seed}-{step}.xlsx")))
                            .as_deref(),
                    );
                    if check_save {
                        saved_checks += 1;
                    }
                }
            }
            if mode == 1 && changed {
                let model = models.get("Data").unwrap();
                let mut trimmed = model.clone();
                trimmed.rows.truncate(12);
                trimmed.hidden_rows.truncate(12);
                for r in &mut trimmed.rows {
                    r.truncate(6);
                }
                trimmed.hidden_cols.truncate(6);
                check_matches(
                    &format!("seed={seq_seed} step={steps} {label}"),
                    &mut session,
                    &input,
                    "Data",
                    &trimmed,
                    Some(&dir.path().join(format!("save-{seq_seed}-{steps}.xlsx"))),
                );
                saved_checks += 1;
            }
            ok_sequences += 1;
        }
        println!(
            "P1 random sequences passed: {ok_sequences}/{total_seqs} (master_seed={master_seed:#x}, saved_checks={saved_checks}, expected_refusals={refused_expected})"
        );
    }

    #[test]
    fn groups_on_the_screen_are_the_groups_of_the_saved_file() {
        let dir = tempfile::tempdir().unwrap();
        let text = (1..13).fold(String::new(), |all, i| all + &format!("a{i},{i},c{i},d{i},e{i},f{i}\n"));
        let input = |name: &str| Input {
            path: dir.path().join(name),
            name: name.into(),
            ..Default::default()
        };
        let (csv, file, out) = (input("a.csv"), input("a.xlsx"), input("b.xlsx"));
        std::fs::write(&csv.path, text).unwrap();
        let mut first = Window::default();
        let p = json!({"edits":[{"row":1,"column":1,"kind":"text","value":"a"}]});
        first.run("table.change", &csv, &p, None).unwrap();
        first.run("table.save", &csv, &json!({}), Some(&file.path)).unwrap();
        // What a person sees: the groups, and which rows and columns are there.
        let seen = |of: &Input, s: &mut Window| {
            let open = s.run("table.open", of, &json!({}), None).unwrap();
            let text = |r: usize, s: &mut Window| {
                let p = json!({"rows":[r],"columns":[1],"full":true});
                s.run("table.window", of, &p, None).unwrap()["data"][0]["source"].clone()
            };
            let rows: Vec<_> = (1..=open["rows"].as_u64().unwrap() as usize)
                .map(|r| text(r, s))
                .collect();
            (open["aside"]["groups"].clone(), rows, open["sourceColumns"].clone())
        };
        let mut n = 7u64;
        let mut pick = |most: usize| {
            n = n
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (n >> 33) as usize % most
        };
        let (mut done, mut folded) = (0, 0);
        for _ in 0..60 {
            let mut s = Window::default();
            let mut before = vec![];
            for _ in 0..12 {
                let (groups, ..) = seen(&file, &mut s);
                let rows = pick(2) == 0;
                let list = groups[if rows { "rows" } else { "columns" }]
                    .as_array()
                    .unwrap()
                    .clone();
                let (a, b) = (pick(6) + 1, pick(6) + 1);
                let name = |op: &str| format!("{op}{}", if rows { "Row" } else { "Column" });
                let step = match pick(8) {
                    0 => json!({"op":name("insert"),"at":a}),
                    1 => json!({"op":name("delete"),"at":a}),
                    2 => json!({"op":name("move"),"at":a,"to":b}),
                    3 => json!({"op":"group","rows":rows,"first":a.min(b),"last":a.max(b),"off":true}),
                    4 | 5 => json!({"op":"group","rows":rows,"first":a.min(b),"last":a.max(b)}),
                    _ if list.is_empty() => continue,
                    _ => {
                        let g = &list[pick(list.len())];
                        folded += 1;
                        json!({"op":"fold","rows":rows,"first":g["first"],"last":g["last"],"closed":g["folded"] != true})
                    }
                };
                let state = seen(&file, &mut s);
                // Some are refused, such as a row that is moved out of a folded group. Then nothing changes.
                match s.run("table.change", &file, &json!({"operation":"layout","step":step}), None) {
                    Ok(_) => {
                        before.push(state);
                        done += 1;
                    }
                    Err(_) => {
                        assert_eq!(seen(&file, &mut s), state, "{step}");
                        continue;
                    }
                }
                s.run("table.save", &file, &json!({}), Some(&out.path)).unwrap();
                // An empty last row or column is not counted any more in the copy.
                let (copy, here) = (seen(&out, &mut Window::default()), seen(&file, &mut s));
                assert_eq!(copy.0, here.0, "{step}");
                let both = |a: &[Value], b: &[Value]| {
                    let most = a.last().and_then(Value::as_u64).min(b.last().and_then(Value::as_u64));
                    let upto = |l: &[Value]| l.iter().filter(|n| n.as_u64() <= most).cloned().collect::<Vec<_>>();
                    assert_eq!(upto(a), upto(b), "{step}");
                };
                both(&copy.1, &here.1);
                both(copy.2.as_array().unwrap(), here.2.as_array().unwrap());
            }
            for state in before.iter().rev() {
                s.run("table.history", &file, &json!({"act":"undo"}), None).unwrap();
                assert_eq!(&seen(&file, &mut s), state);
            }
        }
        assert!(done > 300 && folded > 50, "{done} {folded}");
    }
    #[test]
    fn tables_on_the_screen_are_the_tables_of_the_saved_file() {
        let dir = tempfile::tempdir().unwrap();
        let input = |name: &str| Input {
            path: dir.path().join(name),
            name: name.into(),
            ..Default::default()
        };
        let (csv, file, out) = (input("a.csv"), input("a.xlsx"), input("b.xlsx"));
        std::fs::write(
            &csv.path,
            "Title,,,,\nMore,,,,\nName,Day,2026,,Sum\nAnn,2,3,4,5\nBen,2,3,4,5\nCara,2,3,4,5\n",
        )
        .unwrap();
        let mut first = Window::default();
        let p = json!({"edits":[{"row":1,"column":1,"kind":"text","value":"Title"}]});
        first.run("table.change", &csv, &p, None).unwrap();
        first.run("table.save", &csv, &json!({}), Some(&file.path)).unwrap();
        // The tables with the words that the cells of their headings show.
        let seen = |of: &Input, s: &mut Window| {
            let open = s.run("table.open", of, &json!({}), None).unwrap();
            let list = open["aside"]["tables"]["list"].clone();
            let mut heads = vec![];
            for t in list.as_array().unwrap() {
                let n = |i: usize| t["area"][i].as_u64().unwrap();
                let columns: Vec<u64> = (n(1)..=n(3)).collect();
                let p = json!({"rows":[n(0)],"columns":columns});
                let row = s.run("table.window", of, &p, None).unwrap()["data"][0].clone();
                assert_eq!(row["values"], t["columns"]);
                heads.push(row["values"].clone());
            }
            (list, heads)
        };
        let layout = |s: &mut Window, step: Value| {
            s.run("table.change", &file, &json!({"operation":"layout","step":step}), None)
        };
        let kind = |s: &mut Window, kind: &str, value: &str, column: usize| {
            let p = json!({"edits":[{"row":3,"column":column,"kind":kind,"value":value}]});
            s.run("table.change", &file, &p, None)
        };
        let mut s = Window::default();
        s.run("table.open", &file, &json!({}), None).unwrap();
        // One cell stands for all filled cells around it.
        let one = json!({"op":"table","firstRow":5,"firstColumn":3,"lastRow":5,"lastColumn":3});
        layout(&mut s, one).unwrap();
        let (list, heads) = seen(&file, &mut s);
        assert_eq!(list[0]["area"], json!([3, 1, 6, 5]));
        assert_eq!(heads[0], json!(["Name", "Day", "2026", "Column4", "Sum"]));
        let p = json!({"rows":[3, 4, 1],"columns":[1]});
        let under = s.run("table.window", &file, &p, None).unwrap()["data"].clone();
        assert_eq!(under[0]["under"]["1"]["bold"], true);
        assert!(under[1]["under"]["1"]["fill"].is_string() && under[2]["under"]["1"].is_null());
        // A heading is a word, there is one for each column, and no two are the same.
        kind(&mut s, "number", "2027", 3).unwrap();
        for (k, v) in [("text", "NAME"), ("text", ""), ("clear", ""), ("formula", "=1+1")] {
            assert!(kind(&mut s, k, v, 2).is_err(), "{k} {v}");
        }
        let merge = json!({"op":"merge","firstRow":4,"firstColumn":1,"lastRow":4,"lastColumn":2});
        assert!(layout(&mut s, merge).is_err());
        s.run("table.save", &file, &json!({}), Some(&out.path)).unwrap();
        assert_eq!(seen(&out, &mut Window::default()).1[0][2], "2027");
        // Whatever is changed after that, the copy has the tables that are on the screen.
        let mut n = 11u64;
        let mut pick = |most: usize| {
            n = n
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (n >> 33) as usize % most
        };
        let mut done = 0;
        for _ in 0..12 {
            let mut s = Window::default();
            let mut before = vec![];
            for _ in 0..12 {
                let (list, _) = seen(&file, &mut s);
                let (a, b, c, d) = (pick(8) + 1, pick(6) + 1, pick(8) + 1, pick(6) + 1);
                let area = json!([a.min(c), b.min(d), a.max(c), b.max(d)]);
                let name = list[pick(2)]["name"].clone();
                let step = match pick(10) {
                    0 => json!({"op":"insertRow","at":a}),
                    1 => json!({"op":"deleteRow","at":a}),
                    2 => json!({"op":"insertColumn","at":b}),
                    3 => json!({"op":"deleteColumn","at":b}),
                    4 => json!({"op":"moveColumn","at":b,"to":d}),
                    5 => json!({"op":"moveRow","at":a,"to":c}),
                    6 if name.is_string() => json!({"op":"changeTable","table":name,"area":area}),
                    7 if name.is_string() => json!({"op":"dropTable","table":name}),
                    _ => json!({"op":"table","firstRow":area[0],"firstColumn":area[1],"lastRow":area[2],
                        "lastColumn":area[3]}),
                };
                let state = seen(&file, &mut s);
                if layout(&mut s, step.clone()).is_err() {
                    assert_eq!(seen(&file, &mut s), state, "{step}");
                    continue;
                }
                before.push(state);
                done += 1;
                s.run("table.save", &file, &json!({}), Some(&out.path)).unwrap();
                assert_eq!(seen(&out, &mut Window::default()), seen(&file, &mut s), "{step}");
            }
            for state in before.iter().rev() {
                s.run("table.history", &file, &json!({"act":"undo"}), None).unwrap();
                assert_eq!(&seen(&file, &mut s), state);
            }
        }
        assert!(done > 50, "{done}");
    }
    #[test]
    fn a_new_row_in_a_group_of_a_very_large_sheet_belongs_to_it() {
        let dir = tempfile::tempdir().unwrap();
        let row = |n: usize| {
            let level = if (5..=8).contains(&n) {
                r#" outlineLevel="1""#
            } else {
                ""
            };
            format!(r#"<row r="{n}"{level}><c r="A{n}"><v>{n}</v></c></row>"#)
        };
        let data: String = (1..12).map(row).collect();
        let input = Input {
            path: dir.path().join("big.xlsx"),
            name: "big.xlsx".into(),
            ..Default::default()
        };
        // The other sheet makes the file so large that it is written while it is read.
        let much = format!("<sheetData>{}</sheetData>", " ".repeat(33 << 20));
        let book = made_sheets(format!("<sheetData>{data}</sheetData>"), &much, "");
        std::fs::write(&input.path, book).unwrap();
        let out = dir.path().join("out.xlsx");
        let mut s = Window::default();
        s.run("table.open", &input, &json!({}), None).unwrap();
        let step = json!({"operation":"layout","step":{"op":"insertRow","at":6}});
        s.run("table.change", &input, &step, None).unwrap();
        s.run("table.save", &input, &json!({}), Some(&out)).unwrap();
        let copy = Store::open(File::open(&out).unwrap(), "out.xlsx", "", &Default::default()).unwrap();
        let groups: Vec<_> = copy.groups(true).iter().map(|g| (g.first, g.last)).collect();
        assert_eq!(groups, [(5, 9)]);
        let fold = json!({"operation":"layout","step":{"op":"fold","rows":true,"first":5,"last":9,"closed":true}});
        let said = s.run("table.change", &input, &fold, None).unwrap_err().to_string();
        assert!(said.contains("ordinary size"), "{said}");
    }
    #[test]
    fn tick_boxes_are_kept_by_every_way_to_save() {
        let dir = tempfile::tempdir().unwrap();
        let input = |name: &str| Input {
            path: dir.path().join(name),
            name: name.into(),
            ..Default::default()
        };
        let change = |from: &Input, to: &Input, edits: Value| {
            let mut s = Window::default();
            s.run("table.change", from, &json!({"edits":edits}), None).unwrap();
            let drawn = s.run("table.window", from, &json!({"rows":[2],"columns":[2]}), None);
            s.run("table.save", from, &json!({}), Some(&to.path)).unwrap();
            drawn.unwrap()["data"][0].clone()
        };
        let boxes = |of: &Input| {
            let store = Store::open(File::open(&of.path).unwrap(), &of.name, "", &Default::default()).unwrap();
            let looks = store.looks();
            let cells = (1..4).map(|r| store.details(r, 1));
            cells
                .map(|c| (c.kind == ff_core::SheetKind::Boolean && looks[c.look].tick).then_some(c.text))
                .collect::<Vec<_>>()
        };
        let [on, off] = ["TRUE", "FALSE"].map(|s| Some(s.to_owned()));
        let tick = |row: usize, value: &str| json!({"row":row,"column":2,"kind":"boolean","value":value,"style":{"tick":true}});
        // A sheet of more than 50,000 rows is written while it is read.
        for rows in [4, 50_005] {
            let (csv, plain, first, second) = (
                input("list.csv"),
                input("plain.xlsx"),
                input("first.xlsx"),
                input("second.xlsx"),
            );
            let text = (1..rows).fold("Task,Done\n".to_owned(), |all, i| all + &format!("{i},\n"));
            std::fs::write(&csv.path, text).unwrap();
            let drawn = change(&csv, &first, json!([tick(2, "TRUE")]));
            assert_eq!(drawn["extra"]["2"]["tick"], true);
            assert_eq!(boxes(&first), [on.clone(), None, None]);
            // The second file says already what a tick box is, and this one does not.
            change(
                &first,
                &second,
                json!([tick(3, "FALSE"), {"row":4,"column":2,"kind":"boolean","value":"TRUE"}]),
            );
            assert_eq!(boxes(&second), [on.clone(), off.clone(), None]);
            change(
                &csv,
                &plain,
                json!([{"row":3,"column":2,"kind":"boolean","value":"TRUE","style":{"bold":true}}]),
            );
            change(
                &plain,
                &first,
                json!([tick(2, "FALSE"), {"row":3,"column":2,"style":{"tick":true}}]),
            );
            assert_eq!(boxes(&first), [off.clone(), on.clone(), None]);
            // Without its box a cell shows its value again.
            change(&first, &second, json!([{"row":2,"column":2,"style":{"tick":false}}]));
            assert_eq!(boxes(&second), [None, on.clone(), None]);
            change(&first, &second, json!([{"row":3,"column":2,"style":{"reset":true}}]));
            assert_eq!(boxes(&second), [off.clone(), None, None]);
        }
    }
    #[test]
    fn p1b_large_streaming_workbook_edits_layout_undo_redo_save_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("huge.csv");
        let mut csv = String::from("Id,Name,Amount\n");
        for i in 1..=50_005 {
            csv.push_str(&format!("{i},User{i},{}\n", i % 100));
        }
        std::fs::write(&src, csv).unwrap();
        let base_xlsx = dir.path().join("huge.xlsx");
        let mut converter = Window::default();
        let src_in = Input {
            path: src,
            name: "huge.csv".into(),
            ..Default::default()
        };
        converter
            .run(
                "table.change",
                &src_in,
                &json!({"edits":[{"row":2,"column":3,"kind":"number","value":"1"}]}),
                None,
            )
            .unwrap();
        converter
            .run("table.save", &src_in, &json!({}), Some(&base_xlsx))
            .unwrap();

        let huge_in = Input {
            path: base_xlsx,
            name: "huge.xlsx".into(),
            ..Default::default()
        };
        let mut s = Window::default();
        // Edit row 5 before inserting row 3 -> must shift to row 6 on screen and in saved file.
        s.run(
            "table.change",
            &huge_in,
            &json!({"edits":[{"row":5,"column":2,"kind":"text","value":"SHIFTED"}]}),
            None,
        )
        .unwrap();
        // Insert row above row 3.
        s.run(
            "table.change",
            &huge_in,
            &json!({"operation":"layout","step":{"op":"insertRow","at":3}}),
            None,
        )
        .unwrap();
        // Type NEWROW into the newly inserted row 3.
        s.run(
            "table.change",
            &huge_in,
            &json!({"edits":[{"row":3,"column":2,"kind":"text","value":"NEWROW"}]}),
            None,
        )
        .unwrap();
        let cell = |s: &mut Window, r, c| {
            s.run("table.cell", &huge_in, &json!({"row":r,"column":c}), None)
                .unwrap()["cell"]["raw"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        assert_eq!(cell(&mut s, 2, 2), "User1");
        assert_eq!(cell(&mut s, 3, 2), "NEWROW");
        assert_eq!(cell(&mut s, 4, 2), "User2");
        assert_eq!(cell(&mut s, 6, 2), "SHIFTED");

        let out = dir.path().join("huge-saved.xlsx");
        s.run("table.save", &huge_in, &json!({}), Some(&out)).unwrap();
        let saved = Store::open(File::open(&out).unwrap(), "huge-saved.xlsx", "", &Default::default()).unwrap();
        assert_eq!(saved.rows(), 50_007);
        assert_eq!(saved.raw(1, 1), "User1");
        assert_eq!(saved.raw(2, 1), "NEWROW");
        assert_eq!(saved.raw(3, 1), "User2");
        assert_eq!(saved.raw(5, 1), "SHIFTED");

        // Undo typing NEWROW and undo insertRow -> SHIFTED returns to row 5.
        s.run("table.history", &huge_in, &json!({"act":"undo"}), None).unwrap();
        s.run("table.history", &huge_in, &json!({"act":"undo"}), None).unwrap();
        assert_eq!(cell(&mut s, 5, 2), "SHIFTED");
        assert_eq!(cell(&mut s, 4, 2), "User3");
    }

    #[test]
    fn p2_heading_row_survives_insert_above_below_delete_undo_and_summary_filter_sort() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("orders.xlsx");
        let rows = vec![
            vec!["Campus".into(), "Status".into(), "Amount".into()],
            vec!["Cork".into(), "paid".into(), "10".into()],
            vec!["Dublin".into(), "open".into(), "20".into()],
            vec!["Cork".into(), "open".into(), "30".into()],
        ];
        seed_xlsx(&path, &[("Data", &rows)]);
        let input = Input {
            path,
            name: "orders.xlsx".into(),
            ..Default::default()
        };
        let mut s = Window::default();
        // Insert an empty row inside data (below heading, at row 3).
        let st = s
            .run(
                "table.change",
                &input,
                &json!({"operation":"layout","step":{"op":"insertRow","at":3}}),
                None,
            )
            .unwrap();
        assert_eq!(
            st["heading"], 1,
            "heading row count must remain 1 after inserting below heading"
        );
        // Summary must NOT count heading or empty inserted row as orders.
        let sum = s
            .run(
                "table.summary",
                &input,
                &json!({"config":{"rows":1,"columns":2,"values":3,"calc":"count","period":"display"}}),
                None,
            )
            .unwrap();
        assert_eq!(sum["count"], 3, "empty row and heading must not be counted: {sum}");
        assert_eq!(sum["total"], 3.0);
        // Undo empty row, then insert ABOVE heading (at row 1) -> heading shifts to row 2 (count 2).
        s.run("table.history", &input, &json!({"act":"undo"}), None).unwrap();
        let st2 = s
            .run(
                "table.change",
                &input,
                &json!({"operation":"layout","step":{"op":"insertRow","at":1}}),
                None,
            )
            .unwrap();
        assert_eq!(st2["heading"], 2, "heading row count must follow insert above heading");
        // Filter + sort with shifted heading must keep heading row out of data.
        let view = s
            .run(
                "table.view",
                &input,
                &json!({"query":{"filters":[{"col":1,"op":"equals","value":"Cork"}],"sort":[{"col":3,"number":true,"desc":true}]}}),
                None,
            )
            .unwrap();
        assert_eq!(view["heading"], 2);
        assert_eq!(view["rows"], 4); // blank row 1 + heading row 2 + 2 Cork rows
        let sum2 = s
            .run(
                "table.summary",
                &input,
                &json!({"query":{"filters":[{"col":1,"op":"equals","value":"Cork"}]},"config":{"rows":1,"columns":0,"values":3,"calc":"sum","period":"display"}}),
                None,
            )
            .unwrap();
        assert_eq!(sum2["total"], 40.0);
        // Restore order, delete blank row 1, heading returns to 1.
        let st3 = s
            .run(
                "table.change",
                &input,
                &json!({"operation":"layout","step":{"op":"deleteRow","at":1}}),
                None,
            )
            .unwrap();
        assert_eq!(st3["heading"], 1);
    }

    #[test]
    fn p1b_deleting_or_moving_referenced_rows_columns_and_cross_sheet_refs_matches_excel() {
        let dir = tempfile::tempdir().unwrap();
        let file = Input {
            path: dir.path().join("Untitled.xlsx"),
            name: "Untitled.xlsx".into(),
            ..Default::default()
        };
        save::blank(File::create(&file.path).unwrap()).unwrap();
        let mut s = Window::default();
        s.run(
            "table.change",
            &file,
            &json!({"edits":[
                {"row":2,"column":2,"kind":"number","value":"10"},
                {"row":8,"column":2,"kind":"formula","value":"=B2/0"},
                {"row":8,"column":3,"kind":"formula","value":"=B2/0"}
            ]}),
            None,
        )
        .unwrap();
        let cell = |s: &mut Window, sheet: &str, r, c| {
            s.run("table.cell", &file, &json!({"sheet":sheet,"row":r,"column":c}), None)
                .unwrap()["cell"]
                .clone()
        };
        assert_eq!(cell(&mut s, "Data", 8, 2)["raw"], "#DIV/0!");

        // Delete row 2: =B2/0 moves to B7 and becomes =#REF!/0 showing #REF!.
        s.run(
            "table.change",
            &file,
            &json!({"operation":"layout","step":{"op":"deleteRow","at":2}}),
            None,
        )
        .unwrap();
        assert_eq!(cell(&mut s, "Data", 7, 2)["raw"], "#REF!");
        assert_eq!(cell(&mut s, "Data", 7, 2)["formula"], "#REF!/0");

        let out = dir.path().join("ref-row.xlsx");
        s.run("table.save", &file, &json!({}), Some(&out)).unwrap();
        let saved = Store::open(File::open(&out).unwrap(), "ref-row.xlsx", "Data", &Default::default()).unwrap();
        assert_eq!(saved.raw(6, 1), "#REF!");
        assert_eq!(saved.details(6, 1).formula.as_deref(), Some("#REF!/0"));

        // Undo restores row 2 and =B2/0 in B8.
        s.run("table.history", &file, &json!({"act":"undo"}), None).unwrap();
        assert_eq!(cell(&mut s, "Data", 2, 2)["raw"], "10");
        assert_eq!(cell(&mut s, "Data", 8, 2)["raw"], "#DIV/0!");
        assert_eq!(cell(&mut s, "Data", 8, 2)["formula"], "B2/0");

        // Delete column B: B8 itself is deleted, while C8 (=B2/0) shifts to B8 and becomes =#REF!/0.
        s.run(
            "table.change",
            &file,
            &json!({"operation":"layout","step":{"op":"deleteColumn","at":2}}),
            None,
        )
        .unwrap();
        assert_eq!(cell(&mut s, "Data", 8, 2)["raw"], "#REF!");
        assert_eq!(cell(&mut s, "Data", 8, 2)["formula"], "#REF!/0");
        s.run("table.history", &file, &json!({"act":"undo"}), None).unwrap();
        assert_eq!(cell(&mut s, "Data", 8, 2)["raw"], "#DIV/0!");
        assert_eq!(cell(&mut s, "Data", 8, 3)["raw"], "#DIV/0!");

        // Move row 2 to row 5: formula follows B2 -> B5.
        s.run(
            "table.change",
            &file,
            &json!({"operation":"layout","step":{"op":"moveRow","at":2,"to":5}}),
            None,
        )
        .unwrap();
        assert_eq!(cell(&mut s, "Data", 5, 2)["raw"], "10");
        assert_eq!(cell(&mut s, "Data", 8, 2)["formula"], "B5/0");
        s.run("table.history", &file, &json!({"act":"undo"}), None).unwrap();

        // Cross-sheet formula =Data!B2/0 on Other becomes =#REF!/0 when row 2 deleted on Data.
        let two = dir.path().join("two-ref.xlsx");
        let base = dir.path().join("two-base.xlsx");
        save::blank(File::create(&base).unwrap()).unwrap();
        edit::run(
            &base,
            "two-ref.xlsx",
            &json!({"sheet":"Data","edits":[{"row":2,"column":2,"kind":"number","value":"10"}],"steps":[{"op":"copySheet","name":"Other"}]}),
            Some(&two),
        )
        .unwrap();
        let two_in = Input {
            path: two,
            name: "two-ref.xlsx".into(),
            ..Default::default()
        };
        let mut s2 = Window::default();
        s2.run(
            "table.change",
            &two_in,
            &json!({"sheet":"Other","edits":[{"row":2,"column":1,"kind":"formula","value":"=Data!B2/0"}]}),
            None,
        )
        .unwrap();
        s2.run(
            "table.change",
            &two_in,
            &json!({"sheet":"Data","operation":"layout","step":{"op":"deleteRow","at":2}}),
            None,
        )
        .unwrap();
        let got_other = s2
            .run(
                "table.cell",
                &two_in,
                &json!({"sheet":"Other","row":2,"column":1}),
                None,
            )
            .unwrap()["cell"]
            .clone();
        assert_eq!(got_other["formula"], "#REF!/0");
        assert_eq!(got_other["raw"], "#REF!");
        let out2 = dir.path().join("two-ref-saved.xlsx");
        s2.run("table.save", &two_in, &json!({}), Some(&out2)).unwrap();
        let saved2 = Store::open(
            File::open(&out2).unwrap(),
            "two-ref-saved.xlsx",
            "Other",
            &Default::default(),
        )
        .unwrap();
        assert_eq!(saved2.raw(1, 0), "#REF!");
        assert_eq!(saved2.details(1, 0).formula.as_deref(), Some("#REF!/0"));
        s2.run("table.history", &two_in, &json!({"sheet":"Data","act":"undo"}), None)
            .unwrap();
        let restored_other = s2
            .run(
                "table.cell",
                &two_in,
                &json!({"sheet":"Other","row":2,"column":1}),
                None,
            )
            .unwrap()["cell"]
            .clone();
        assert_eq!(restored_other["formula"], "Data!B2/0");
    }

    #[test]
    fn reviewer_regressions_saved_xml_formulas_whole_rows_moves_and_heading() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("base.xlsx");
        save::blank(File::create(&base).unwrap()).unwrap();

        // Seed a workbook with saved XML formulas, a whole-row sum, a multi-row range, and 2 sheets.
        let seeded = dir.path().join("seeded.xlsx");
        edit::run(
            &base,
            "base.xlsx",
            &json!({"sheet":"Data","edits":[
                {"row":1,"column":1,"kind":"text","value":"Item"},
                {"row":1,"column":2,"kind":"text","value":"Val"},
                {"row":2,"column":1,"kind":"text","value":"Alpha"},
                {"row":2,"column":2,"kind":"number","value":"10"},
                {"row":3,"column":1,"kind":"text","value":"Beta"},
                {"row":3,"column":2,"kind":"number","value":"20"},
                {"row":4,"column":1,"kind":"text","value":"Gamma"},
                {"row":4,"column":2,"kind":"number","value":"30"},
                {"row":5,"column":1,"kind":"text","value":"Delta"},
                {"row":5,"column":2,"kind":"number","value":"40"},
                {"row":6,"column":1,"kind":"text","value":"ErrSaved"},
                {"row":6,"column":2,"kind":"formula","value":"=B2/0"},
                {"row":7,"column":1,"kind":"text","value":"RangeSum"},
                {"row":7,"column":2,"kind":"formula","value":"=SUM(B2:B4)"},
                {"row":8,"column":1,"kind":"text","value":"WholeRow"},
                {"row":8,"column":2,"kind":"formula","value":"=SUM(2:2)"},
                {"row":10,"column":1,"kind":"text","value":"TailA"},
                {"row":11,"column":1,"kind":"text","value":"TailB"},
                {"row":12,"column":1,"kind":"text","value":"TailC"}
            ],"steps":[{"op":"copySheet","name":"Other"}]}),
            Some(&seeded),
        )
        .unwrap();
        let src_path = dir.path().join("src.xlsx");
        edit::run(
            &seeded,
            "seeded.xlsx",
            &json!({"sheet":"Other","edits":[
                {"row":2,"column":3,"kind":"formula","value":"=Data!B2/0"}
            ]}),
            Some(&src_path),
        )
        .unwrap();
        let input = Input {
            path: src_path,
            name: "src.xlsx".into(),
            ..Default::default()
        };

        // (a) Moving rows outside SUM(B2:B4) succeeds; splitting SUM(B2:B4) is refused cleanly.
        let mut s = Window::default();
        s.run(
            "table.change",
            &input,
            &json!({"sheet":"Data","operation":"layout","step":{"op":"moveRow","at":10,"to":12}}),
            None,
        )
        .unwrap();
        let err = s
            .run(
                "table.change",
                &input,
                &json!({"sheet":"Data","operation":"layout","step":{"op":"moveRow","at":3,"to":9}}),
                None,
            )
            .unwrap_err();
        assert!(
            err.to_string().contains("row 3") || err.to_string().contains("range"),
            "unexpected error: {err}"
        );

        // (b) Moving the heading row on a clean table keeps heading at row 1 so earlier data stays data.
        let h_path = dir.path().join("heading-move.xlsx");
        edit::run(
            &base,
            "base.xlsx",
            &json!({"sheet":"Data","edits":[
                {"row":1,"column":1,"kind":"text","value":"Name"},
                {"row":2,"column":1,"kind":"text","value":"Alice"},
                {"row":3,"column":1,"kind":"text","value":"Bob"},
                {"row":4,"column":1,"kind":"text","value":"Carol"}
            ]}),
            Some(&h_path),
        )
        .unwrap();
        let h_in = Input {
            path: h_path,
            name: "heading-move.xlsx".into(),
            ..Default::default()
        };
        let mut hs = Window::default();
        let st = hs
            .run(
                "table.change",
                &h_in,
                &json!({"sheet":"Data","operation":"layout","step":{"op":"moveRow","at":1,"to":3}}),
                None,
            )
            .unwrap();
        assert_eq!(st["heading"], 1);
        hs.run("table.history", &h_in, &json!({"sheet":"Data","act":"undo"}), None)
            .unwrap();
        s.run("table.history", &input, &json!({"sheet":"Data","act":"undo"}), None)
            .unwrap();

        // (c) Pre-existing saved XML formula =B2/0 and cross-sheet =Data!B2/0 and whole-row =SUM(2:2)
        //     all turn into #REF! after deleteRow(2) with zero typed edits in this session.
        s.run(
            "table.change",
            &input,
            &json!({"sheet":"Data","operation":"layout","step":{"op":"deleteRow","at":2}}),
            None,
        )
        .unwrap();
        let err_cell = s
            .run("table.cell", &input, &json!({"sheet":"Data","row":5,"column":2}), None)
            .unwrap()["cell"]
            .clone();
        assert_eq!(err_cell["formula"], "#REF!/0");
        assert_eq!(err_cell["raw"], "#REF!");
        let whole_row_cell = s
            .run("table.cell", &input, &json!({"sheet":"Data","row":7,"column":2}), None)
            .unwrap()["cell"]
            .clone();
        assert_eq!(whole_row_cell["formula"], "SUM(#REF!)");
        assert_eq!(whole_row_cell["raw"], "#REF!");
        let range_sum = s
            .run("table.cell", &input, &json!({"sheet":"Data","row":6,"column":2}), None)
            .unwrap()["cell"]
            .clone();
        assert_eq!(range_sum["formula"], "SUM(B2:B3)");
        assert_eq!(range_sum["raw"], "50");

        let out = dir.path().join("saved-after-delete.xlsx");
        s.run("table.save", &input, &json!({}), Some(&out)).unwrap();
        let saved_data = Store::open(File::open(&out).unwrap(), "saved.xlsx", "Data", &Default::default()).unwrap();
        assert_eq!(saved_data.details(4, 1).formula.as_deref(), Some("#REF!/0"));
        assert_eq!(saved_data.raw(4, 1), "#REF!");
        assert_eq!(saved_data.details(5, 1).formula.as_deref(), Some("SUM(B2:B3)"));
        assert_eq!(saved_data.raw(5, 1), "50");
        assert_eq!(saved_data.details(6, 1).formula.as_deref(), Some("SUM(#REF!)"));
        assert_eq!(saved_data.raw(6, 1), "#REF!");

        let saved_other = Store::open(File::open(&out).unwrap(), "saved.xlsx", "Other", &Default::default()).unwrap();
        assert_eq!(saved_other.details(1, 2).formula.as_deref(), Some("#REF!/0"));
        assert_eq!(saved_other.raw(1, 2), "#REF!");
    }

    #[test]
    fn rename_sheet_saves_and_reloads_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("months.xlsx");
        save::blank(File::create(&src).unwrap()).unwrap();
        let input = Input {
            path: src,
            name: "months.xlsx".into(),
            ..Default::default()
        };
        let mut s = Window::default();
        let st = s
            .run(
                "table.change",
                &input,
                &json!({"sheet":"","operation":"layout","step":{"op":"renameSheet","name":"Spring visits"}}),
                None,
            )
            .unwrap();
        assert_eq!(st["name"], "Spring visits");
        let out = dir.path().join("seasons.xlsx");
        s.run("table.save", &input, &json!({}), Some(&out)).unwrap();
        let saved = Store::open(
            File::open(&out).unwrap(),
            "seasons.xlsx",
            "Spring visits",
            &Default::default(),
        )
        .unwrap();
        assert_eq!(saved.name(), "Spring visits");
    }
    /// Sheets named Data and Other with a few numbers.
    fn two_sheets() -> Vec<u8> {
        let dir = tempfile::tempdir().unwrap();
        let blank = dir.path().join("blank.xlsx");
        save::blank(File::create(&blank).unwrap()).unwrap();
        let out = dir.path().join("two.xlsx");
        let make = json!({"sheet":"Data","edits":[
            {"row":1,"column":1,"kind":"text","value":"Item"},{"row":1,"column":2,"kind":"text","value":"Count"},
            {"row":2,"column":1,"kind":"text","value":"Seeds"},{"row":2,"column":2,"kind":"number","value":"4"}],
            "steps":[{"op":"copySheet","name":"Other"}]});
        edit::run(&blank, "two.xlsx", &make, Some(&out)).unwrap();
        std::fs::read(out).unwrap()
    }
    #[test]
    fn a_new_sheet_is_used_undone_recovered_and_saved_like_any_other() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("book.xlsx");
        std::fs::write(&path, two_sheets()).unwrap();
        let before = std::fs::read(&path).unwrap();
        let file = Input {
            path: path.clone(),
            name: "book.xlsx".into(),
            ..Default::default()
        };
        let mut s = Window::default();
        let on = |s: &mut Window, sheet: &str, kind: &str, mut p: Value| {
            p["sheet"] = json!(sheet);
            s.run(kind, &file, &p, None)
        };
        let add = |op: &str, name: &str| json!({"operation":"layout","step":{"op":op,"name":name}});
        let put = |value: &str| json!({"edits":[{"row":2,"column":2,"kind":"number","value":value}]});
        let raw = |s: &mut Window, sheet: &str, row: usize| {
            on(s, sheet, "table.cell", json!({"row":row,"column":2})).unwrap()["cell"]["raw"].clone()
        };
        on(&mut s, "Data", "table.change", put("40")).unwrap();
        // The copy has the change that was not saved yet, and can be edited at once.
        let reply = on(&mut s, "Data", "table.change", add("copySheet", "Data copy")).unwrap();
        assert_eq!(reply["reopen"], "Data copy");
        let opened = on(&mut s, "Data copy", "table.open", json!({})).unwrap();
        assert_eq!(opened["state"]["dirty"], true);
        assert_eq!(opened["state"]["canUndo"], true);
        assert_eq!(raw(&mut s, "Data copy", 2), "40");
        on(&mut s, "Data copy", "table.change", put("41")).unwrap();
        // A second new sheet, with a formula that uses the first one.
        on(&mut s, "Data copy", "table.change", add("addSheet", "Notes")).unwrap();
        on(
            &mut s,
            "Notes",
            "table.change",
            json!({"edits":[{"row":1,"column":1,"kind":"formula","value":"='Data copy'!B2+1"}]}),
        )
        .unwrap();
        let cell = on(&mut s, "Notes", "table.cell", json!({"row":1,"column":1})).unwrap();
        assert_eq!(cell["cell"]["raw"], "42");
        // The recovery copy makes the same workbook again.
        let mut draft = on(&mut s, "Notes", "table.draft", json!({})).unwrap();
        draft["act"] = json!("restore");
        let mut again = Window::default();
        assert_eq!(
            on(&mut again, "Data", "table.history", draft.clone()).unwrap()["reopen"],
            "Notes"
        );
        let out = dir.path().join("copy.xlsx");
        for session in [&mut s, &mut again] {
            session
                .run("table.save", &file, &json!({"sheet":"Notes"}), Some(&out))
                .unwrap();
            let sheet =
                |name: &str| Store::open(File::open(&out).unwrap(), "copy.xlsx", name, &Default::default()).unwrap();
            assert_eq!(sheet("Data").raw(1, 1), "40");
            assert_eq!(sheet("Data copy").raw(1, 1), "41");
            assert_eq!(sheet("Notes").raw(0, 0), "42");
        }
        assert!(on(&mut again, "Notes", "table.history", draft).is_err());
        // Undo goes back over both new sheets, and Redo makes them again.
        let act = |s: &mut Window, sheet: &str, act: &str| on(s, sheet, "table.history", json!({"act":act})).unwrap();
        act(&mut s, "Notes", "undo");
        assert_eq!(act(&mut s, "Notes", "undo")["reopen"], "Data copy");
        assert_eq!(raw(&mut s, "Data copy", 2), "41");
        act(&mut s, "Data copy", "undo");
        assert_eq!(raw(&mut s, "Data copy", 2), "40");
        assert_eq!(act(&mut s, "Data copy", "undo")["reopen"], "Data");
        assert_eq!(raw(&mut s, "Data", 2), "40");
        assert_eq!(act(&mut s, "Data", "redo")["reopen"], "Data copy");
        assert_eq!(act(&mut s, "Data copy", "undo")["reopen"], "Data");
        let last = act(&mut s, "Data", "undo");
        assert_eq!(last["dirty"], false);
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }
    #[test]
    fn a_new_link_on_another_sheet_follows_the_row_it_leads_to() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("book.xlsx");
        std::fs::write(&path, two_sheets()).unwrap();
        let file = Input {
            path,
            name: "book.xlsx".into(),
            ..Default::default()
        };
        let mut s = Window::default();
        let sheets = s.run("table.open", &file, &json!({}), None).unwrap()["book"]["sheets"].clone();
        let other = sheets[1]["name"].as_str().unwrap();
        let link = json!({"sheet":other,"operation":"layout","step":{"op":"link","firstRow":1,"lastRow":1,
            "firstColumn":1,"lastColumn":1,"address":"#Data!A2"}});
        s.run("table.change", &file, &link, None).unwrap();
        let step = json!({"sheet":"Data","operation":"layout","step":{"op":"insertRow","at":1}});
        assert_eq!(s.run("table.change", &file, &step, None).unwrap()["reopen"], "Data");
        let cell = json!({"sheet":other,"row":1,"column":1});
        assert_eq!(s.run("table.cell", &file, &cell, None).unwrap()["link"], "#Data!A3");
        // Both working copies go with one undo.
        s.run("table.open", &file, &json!({"sheet":"Data"}), None).unwrap();
        s.run("table.history", &file, &json!({"sheet":"Data","act":"undo"}), None)
            .unwrap();
        assert_eq!(s.run("table.cell", &file, &cell, None).unwrap()["link"], "#Data!A2");
    }
    #[test]
    fn a_large_paste_is_one_step_and_rows_can_be_inserted_after_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("book.xlsx");
        std::fs::write(&path, two_sheets()).unwrap();
        let file = Input {
            path,
            name: "book.xlsx".into(),
            ..Default::default()
        };
        let mut s = Window::default();
        let on = |s: &mut Window, kind: &str, p: Value| s.run(kind, &file, &p, None);
        let raw = |s: &mut Window, row: usize, column: usize| {
            on(s, "table.cell", json!({"row":row,"column":column})).unwrap()["cell"]["raw"].clone()
        };
        let edit = json!({"edits":[{"row":1,"column":1,"kind":"text","value":"Mine"}]});
        on(&mut s, "table.change", edit).unwrap();
        // More rows than the sheet has, with a formula, an empty cell and a number that is text.
        let mut text = String::from("=1+1\t\n");
        for i in 0..6000 {
            text.push_str(&format!("{i}\t00{i}\n"));
        }
        let paste = json!({"operation":"paste","row":3,"column":4,"text":text,"formulas":true});
        let reply = on(&mut s, "table.change", paste).unwrap();
        assert_eq!(reply["reopen"], "Data");
        let open = on(&mut s, "table.open", json!({})).unwrap();
        assert!(open["rows"].as_u64().unwrap() >= 6003 && open["state"]["dirty"] == true);
        assert_eq!((raw(&mut s, 3, 4), raw(&mut s, 1, 1)), (json!("2"), json!("Mine")));
        assert_eq!(
            (raw(&mut s, 6003, 4), raw(&mut s, 6003, 5)),
            (json!("5999"), json!("005999"))
        );
        let step = json!({"operation":"layout","step":{"op":"insertRow","at":3}});
        on(&mut s, "table.change", step).unwrap();
        assert_eq!(raw(&mut s, 6004, 4), "5999");
        // The recovery copy does the same again.
        let mut draft = on(&mut s, "table.draft", json!({})).unwrap();
        draft["act"] = json!("restore");
        let mut again = Window::default();
        on(&mut again, "table.history", draft).unwrap();
        let out = dir.path().join("out.xlsx");
        for session in [&mut s, &mut again] {
            session.run("table.save", &file, &json!({}), Some(&out)).unwrap();
            let copy = Store::open(File::open(&out).unwrap(), "out.xlsx", "Data", &Default::default()).unwrap();
            assert_eq!(
                (copy.raw(6003, 3), copy.raw(0, 0), copy.raw(3, 3)),
                ("5999", "Mine", "2")
            );
        }
        let act = |s: &mut Window, act: &str| on(s, "table.history", json!({"act":act})).unwrap();
        act(&mut s, "undo");
        assert_eq!(act(&mut s, "undo")["reopen"], "Data");
        assert_eq!((raw(&mut s, 3, 4), raw(&mut s, 1, 1)), (json!(""), json!("Mine")));
        act(&mut s, "redo");
        assert_eq!(raw(&mut s, 6003, 4), "5999");
        act(&mut s, "undo");
        assert_eq!(act(&mut s, "undo")["dirty"], false);
    }
    #[test]
    fn an_edit_after_a_new_sheet_is_never_lost_by_undo_on_another_sheet() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("book.xlsx");
        std::fs::write(&path, two_sheets()).unwrap();
        let file = Input {
            path,
            name: "book.xlsx".into(),
            ..Default::default()
        };
        let mut s = Window::default();
        let step = json!({"sheet":"Data","operation":"layout","step":{"op":"addSheet","name":"New"}});
        s.run("table.change", &file, &step, None).unwrap();
        let edit = json!({"sheet":"Data","edits":[{"row":2,"column":2,"kind":"number","value":"7"}]});
        s.run("table.change", &file, &edit, None).unwrap();
        let state = s.run("table.open", &file, &json!({"sheet":"New"}), None).unwrap();
        assert_eq!(state["state"]["canUndo"], false);
        assert!(s
            .run("table.history", &file, &json!({"sheet":"New","act":"undo"}), None)
            .is_err());
        // A name that is taken leaves everything as it was.
        let step = json!({"sheet":"New","operation":"layout","step":{"op":"addSheet","name":"data"}});
        assert!(s.run("table.change", &file, &step, None).is_err());
        let cell = s
            .run("table.cell", &file, &json!({"sheet":"Data","row":2,"column":2}), None)
            .unwrap();
        assert_eq!(cell["cell"]["raw"], "7");
    }
    /// A sheet of six rows whose second column has a check, and a second sheet with a formula that leads there.
    fn leading() -> Vec<u8> {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("a.xlsx");
        let out = dir.path().join("b.xlsx");
        std::fs::write(&from, two_sheets()).unwrap();
        let number = |row: usize| json!({"row":row,"column":3,"kind":"number","value":row.to_string()});
        let page = Store::open(File::open(&from).unwrap(), "a.xlsx", "Data", &Default::default()).unwrap();
        let mut page = page.aside_summary(&[])["page"].clone();
        page["area"] = json!([1, 1, 5, 3]);
        page["titleRows"] = json!([1, 1]);
        page["breaks"] = json!([3]);
        let list = json!({"op":"dataCheck","firstRow":2,"lastRow":6,"firstColumn":2,"lastColumn":2,"kind":"list","from":"$C$4:$C$6"});
        let make = json!({"sheets":[
            {"sheet":"Data","edits":(1..=6).map(number).collect::<Vec<_>>(),"steps":[{"op":"pageSetup","page":page},list]},
            {"sheet":"Other","edits":[{"row":1,"column":4,"kind":"formula","value":"=Data!C5"}],"steps":[]}]});
        edit::run(&from, "b.xlsx", &make, Some(&out)).unwrap();
        std::fs::read(out).unwrap()
    }
    fn at(sheet: &str, row: usize, column: usize) -> Value {
        json!({"sheet":sheet,"row":row,"column":column})
    }
    fn put(sheet: &str, row: usize, column: usize, kind: &str, value: &str) -> Value {
        json!({"sheet":sheet,"edits":[{"row":row,"column":column,"kind":kind,"value":value}]})
    }
    fn step(sheet: &str, step: Value) -> Value {
        json!({"sheet":sheet,"operation":"layout","step":step})
    }
    #[test]
    fn edits_that_moved_are_restored_after_a_crash() {
        let dir = tempfile::tempdir().unwrap();
        for changes in [
            // The last row and column move past the end of the original sheet.
            vec![
                put("Data", 6, 3, "number", "60"),
                step("Data", json!({"op":"insertRow","at":1})),
                step("Data", json!({"op":"insertColumn","at":1})),
            ],
            // A value of the list that was only typed, a row that was hidden and cells that were merged afterwards.
            vec![
                put("Data", 6, 3, "text", "New"),
                put("Data", 2, 2, "text", "New"),
                put("Data", 5, 1, "text", "Below"),
                step("Data", json!({"op":"hideRow","at":2})),
                step("Data", json!({"op":"insertRow","at":1})),
            ],
        ] {
            let (file, mut s) = shown_book(dir.path(), Some(leading()));
            for p in &changes {
                s.run("table.change", &file, p, None).unwrap();
            }
            let draft = s.run("table.draft", &file, &json!({"sheet":"Data"}), None).unwrap();
            let saved = |s: &mut Window, name: &str| {
                let out = dir.path().join(name);
                s.run("table.save", &file, &json!({"sheet":"Data"}), Some(&out))
                    .unwrap();
                let copy = Store::open(File::open(&out).unwrap(), name, "Data", &Default::default()).unwrap();
                let row = |r: usize| {
                    (0..copy.columns())
                        .map(|c| copy.raw(r, c).to_owned())
                        .collect::<Vec<_>>()
                };
                (0..copy.rows()).map(row).collect::<Vec<_>>()
            };
            let before = saved(&mut s, "one.xlsx");
            let mut fresh = Window::default();
            fresh.run("table.open", &file, &json!({"sheet":"Data"}), None).unwrap();
            let p = json!({"sheet":"Data","act":"restore","edits":draft["edits"],"steps":draft["steps"]});
            fresh.run("table.history", &file, &p, None).unwrap();
            assert_eq!(saved(&mut fresh, "two.xlsx"), before);
            // A recovery copy still can't write over a formula or a place that is not there.
            let mut bad = Window::default();
            bad.run("table.open", &file, &json!({"sheet":"Data"}), None).unwrap();
            for (sheet, row, column) in [("Other", 1, 4), ("Data", 1_048_577, 1)] {
                let edits = json!([{"row":row,"column":column,"kind":"number","value":"1"}]);
                let steps = json!([{"op":"hideRow","at":3}]);
                let p = json!({"sheet":sheet,"act":"restore","edits":edits,"steps":steps});
                assert!(bad.run("table.history", &file, &p, None).is_err());
                let open = bad.run("table.open", &file, &json!({"sheet":sheet}), None).unwrap();
                assert_eq!(open["state"]["dirty"], false);
            }
        }
    }
    #[test]
    fn the_page_and_the_checks_follow_a_row_before_it_is_saved() {
        let dir = tempfile::tempdir().unwrap();
        let (file, mut s) = shown_book(dir.path(), Some(leading()));
        let insert = step("Data", json!({"op":"insertRow","at":1}));
        let state = s.run("table.change", &file, &insert, None).unwrap();
        let mut page = state["aside"]["page"].clone();
        assert_eq!(page["area"], json!([2, 1, 6, 3]));
        assert_eq!((&page["titleRows"], &page["breaks"]), (&json!([2, 2]), &json!([4])));
        let cell = s.run("table.cell", &file, &at("Data", 4, 2), None).unwrap();
        assert_eq!(cell["check"]["from"], "$C$5:$C$7");
        assert_eq!(cell["check"]["choices"][0]["value"], "4");
        assert!(s
            .run("table.change", &file, &put("Data", 4, 2, "number", "1"), None)
            .is_err());
        // Keeping the page with one change moves nothing back.
        page["landscape"] = json!(true);
        s.run(
            "table.change",
            &file,
            &step("Data", json!({"op":"pageSetup","page":page})),
            None,
        )
        .unwrap();
        let open = s.run("table.open", &file, &json!({"sheet":"Data"}), None).unwrap();
        assert_eq!(open["aside"]["page"], page);
    }
    #[test]
    fn undo_on_one_sheet_keeps_the_later_work_on_another() {
        let dir = tempfile::tempdir().unwrap();
        let (file, mut s) = shown_book(dir.path(), Some(leading()));
        let act = |s: &mut Window, sheet: &str, act: &str| {
            s.run("table.history", &file, &json!({"sheet":sheet,"act":act}), None)
                .unwrap()
        };
        let read = |s: &mut Window, row: usize, column: usize| {
            let cell = s.run("table.cell", &file, &at("Other", row, column), None).unwrap();
            (cell["cell"]["raw"].clone(), cell["cell"]["formula"].clone())
        };
        s.run(
            "table.change",
            &file,
            &put("Other", 2, 4, "formula", "=Data!C2*2"),
            None,
        )
        .unwrap();
        s.run("table.change", &file, &put("Other", 1, 2, "formula", "=Data!C6"), None)
            .unwrap();
        act(&mut s, "Other", "undo");
        s.run(
            "table.change",
            &file,
            &step("Data", json!({"op":"deleteRow","at":2})),
            None,
        )
        .unwrap();
        s.run("table.change", &file, &put("Other", 3, 1, "number", "777"), None)
            .unwrap();
        act(&mut s, "Other", "undo");
        act(&mut s, "Other", "redo");
        s.run(
            "table.change",
            &file,
            &put("Other", 3, 2, "formula", "=Data!C5+1"),
            None,
        )
        .unwrap();
        assert!(read(&mut s, 2, 4).1.as_str().unwrap().contains("#REF!"));
        assert_eq!(read(&mut s, 3, 2).0, "7");
        act(&mut s, "Data", "undo");
        assert_eq!(read(&mut s, 3, 1).0, "777");
        assert_eq!(read(&mut s, 3, 2), (json!("7"), json!("Data!C6+1")));
        assert_eq!(read(&mut s, 2, 4), (json!("4"), json!("Data!C2*2")));
        act(&mut s, "Data", "redo");
        assert_eq!(read(&mut s, 3, 2), (json!("7"), json!("Data!C5+1")));
        assert_eq!(read(&mut s, 3, 1).0, "777");
        assert!(read(&mut s, 2, 4).1.as_str().unwrap().contains("#REF!"));
        // The old formula is found again although it stands elsewhere now.
        s.run(
            "table.change",
            &file,
            &step("Other", json!({"op":"insertRow","at":1})),
            None,
        )
        .unwrap();
        act(&mut s, "Data", "undo");
        assert_eq!(read(&mut s, 3, 4), (json!("4"), json!("Data!C2*2")));
    }
    #[test]
    fn doing_a_row_again_brings_back_the_formulas_that_lost_it() {
        let dir = tempfile::tempdir().unwrap();
        let (file, mut s) = shown_book(dir.path(), Some(leading()));
        let act = |s: &mut Window, sheet: &str, act: &str| {
            s.run("table.history", &file, &json!({"sheet":sheet,"act":act}), None)
        };
        let insert = |at: usize| step("Data", json!({"op":"insertRow","at":at}));
        let read = |s: &mut Window| {
            let cell = s.run("table.cell", &file, &at("Other", 2, 4), None).unwrap();
            cell["cell"]["formula"].as_str().unwrap().to_owned()
        };
        s.run("table.change", &file, &insert(2), None).unwrap();
        s.run(
            "table.change",
            &file,
            &put("Other", 2, 4, "formula", "=Data!C2+1"),
            None,
        )
        .unwrap();
        for _ in 0..2 {
            act(&mut s, "Data", "undo").unwrap();
            assert_eq!(read(&mut s), "#REF!+1");
            act(&mut s, "Data", "redo").unwrap();
            assert_eq!(read(&mut s), "Data!C2+1");
        }
        // A formula that lost its cell and waits to be done again stops nobody else.
        act(&mut s, "Data", "undo").unwrap();
        act(&mut s, "Other", "undo").unwrap();
        s.run("table.change", &file, &insert(1), None).unwrap();
        act(&mut s, "Other", "redo").unwrap();
        assert_eq!(read(&mut s), "#REF!+1");
        let out = dir.path().join("out.xlsx");
        s.run("table.save", &file, &json!({"sheet":"Data"}), Some(&out))
            .unwrap();
    }
    #[test]
    fn a_row_moves_on_a_sheet_whose_formulas_lost_a_cell_before() {
        let dir = tempfile::tempdir().unwrap();
        let (file, mut s) = shown_book(dir.path(), Some(leading()));
        s.run(
            "table.change",
            &file,
            &put("Other", 6, 6, "formula", "=Data!C5*2+B2"),
            None,
        )
        .unwrap();
        s.run(
            "table.change",
            &file,
            &step("Other", json!({"op":"insertRow","at":2})),
            None,
        )
        .unwrap();
        s.run(
            "table.change",
            &file,
            &step("Data", json!({"op":"deleteRow","at":5})),
            None,
        )
        .unwrap();
        let out = dir.path().join("out.xlsx");
        s.run("table.save", &file, &json!({"sheet":"Data"}), Some(&out))
            .unwrap();
        let next = Input {
            path: out,
            name: "out.xlsx".into(),
            ..Default::default()
        };
        let mut s = Window::default();
        s.run("table.open", &next, &json!({"sheet":"Other"}), None).unwrap();
        s.run(
            "table.change",
            &next,
            &step("Other", json!({"op":"insertRow","at":1})),
            None,
        )
        .unwrap();
        let cell = s.run("table.cell", &next, &at("Other", 8, 6), None).unwrap();
        assert_eq!(cell["cell"]["formula"], "#REF!*2+B4");
        let last = dir.path().join("last.xlsx");
        s.run("table.save", &next, &json!({"sheet":"Other"}), Some(&last))
            .unwrap();
    }
    #[test]
    fn a_recovery_copy_of_two_sheets_restores_both_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let empty = |row: usize| format!(r#"<row r="{row}"/>{}"#, " ".repeat(1 << 20));
        let much: String = (5..38).map(empty).collect();
        let large = made_book(
            "",
            &format!(
                r#"<sheetData><row r="1"><c r="A1"><v>7</v></c><c r="D1"><f>1+1</f><v>2</v></c></row>{much}</sheetData>"#
            ),
            "",
        );
        for (bytes, other, large) in [(leading(), "Other", false), (large, "More", true)] {
            let (file, mut s) = shown_book(dir.path(), Some(bytes));
            let leads = put(other, 1, 1, "formula", "=Data!A2");
            if !large {
                s.run("table.change", &file, &leads, None).unwrap();
            }
            for p in [
                put("Data", 2, 1, "number", "4711"),
                step("Data", json!({"op":"insertRow","at":1})),
                step(other, json!({"op":"insertRow","at":1})),
                put(other, 1, 4, "number", "5"),
            ] {
                s.run("table.change", &file, &p, None).unwrap();
            }
            let draft = s.run("table.draft", &file, &json!({"sheet":other}), None).unwrap();
            assert_eq!(draft["steps"][0]["op"], "book");
            let mut fresh = Window::default();
            fresh.run("table.open", &file, &json!({"sheet":"Data"}), None).unwrap();
            let p = json!({"sheet":"Data","act":"restore","edits":[],"steps":draft["steps"]});
            assert_eq!(fresh.run("table.history", &file, &p, None).unwrap()["reopen"], "Data");
            let open = fresh.run("table.open", &file, &json!({"sheet":"Data"}), None).unwrap();
            assert_eq!(
                (&open["state"]["dirty"], &open["state"]["canUndo"]),
                (&json!(true), &json!(false))
            );
            assert_eq!(open["state"]["large"], large);
            let mut saved = vec![];
            for (s, name) in [(&mut s, "one.xlsx"), (&mut fresh, "two.xlsx")] {
                let out = dir.path().join(name);
                s.run("table.save", &file, &json!({"sheet":"Data"}), Some(&out))
                    .unwrap();
                let read =
                    |sheet: &str| Store::open(File::open(&out).unwrap(), name, sheet, &Default::default()).unwrap();
                let (data, more) = (read("Data"), read(other));
                assert_eq!((data.raw(2, 0), more.raw(0, 3)), ("4711", "5"));
                saved.push((more.details(1, 0).formula, more.details(1, 3).formula));
            }
            assert_eq!(saved[0], saved[1]);
            if !large {
                assert_eq!(saved[0].0.as_deref(), Some("Data!A3"));
            }
        }
    }
    #[test]
    fn undoing_a_recovery_copy_takes_later_formulas_of_other_sheets_back_too() {
        let dir = tempfile::tempdir().unwrap();
        let (file, mut s) = shown_book(dir.path(), Some(leading()));
        s.run(
            "table.change",
            &file,
            &step("Data", json!({"op":"insertRow","at":1})),
            None,
        )
        .unwrap();
        let draft = s.run("table.draft", &file, &json!({"sheet":"Data"}), None).unwrap();
        let mut s = Window::default();
        s.run("table.open", &file, &json!({"sheet":"Other"}), None).unwrap();
        let read = |s: &mut Window, row: usize| {
            s.run("table.cell", &file, &at("Other", row, 4), None).unwrap()["cell"]["formula"].clone()
        };
        s.run("table.change", &file, &put("Other", 2, 4, "formula", "=Data!C4"), None)
            .unwrap();
        let p = json!({"sheet":"Data","act":"restore","edits":draft["edits"],"steps":draft["steps"]});
        s.run("table.history", &file, &p, None).unwrap();
        assert_eq!(read(&mut s, 2), "Data!C5");
        s.run("table.change", &file, &put("Other", 3, 4, "formula", "=Data!C6"), None)
            .unwrap();
        s.run("table.history", &file, &json!({"sheet":"Data","act":"undo"}), None)
            .unwrap();
        assert_eq!((read(&mut s, 2), read(&mut s, 3)), (json!("Data!C4"), json!("Data!C5")));
    }
    #[test]
    fn what_can_be_done_again_follows_a_row_of_another_sheet() {
        let dir = tempfile::tempdir().unwrap();
        let (file, mut s) = shown_book(dir.path(), Some(leading()));
        let act = |s: &mut Window, sheet: &str, act: &str| {
            s.run("table.history", &file, &json!({"sheet":sheet,"act":act}), None)
        };
        s.run("table.change", &file, &put("Other", 2, 4, "formula", "=Data!C5"), None)
            .unwrap();
        act(&mut s, "Other", "undo").unwrap();
        s.run(
            "table.change",
            &file,
            &step("Data", json!({"op":"insertRow","at":1})),
            None,
        )
        .unwrap();
        act(&mut s, "Other", "redo").unwrap();
        let cell = s.run("table.cell", &file, &at("Other", 2, 4), None).unwrap();
        assert_eq!(
            (&cell["cell"]["raw"], &cell["cell"]["formula"]),
            (&json!("5"), &json!("Data!C6"))
        );
    }
    #[test]
    fn a_sheet_that_changed_since_cannot_go_on_with_old_places() {
        let dir = tempfile::tempdir().unwrap();
        let (file, mut s) = shown_book(dir.path(), Some(leading()));
        let act = |s: &mut Window, sheet: &str, act: &str| {
            s.run("table.history", &file, &json!({"sheet":sheet,"act":act}), None)
        };
        let name = step("Data", json!({"op":"name","name":"One","area":[1,1,2,1]}));
        s.run("table.change", &file, &name, None).unwrap();
        s.run("table.change", &file, &put("Other", 2, 1, "number", "222"), None)
            .unwrap();
        act(&mut s, "Other", "undo").unwrap();
        act(&mut s, "Data", "undo").unwrap();
        s.run(
            "table.change",
            &file,
            &step("Other", json!({"op":"insertRow","at":1})),
            None,
        )
        .unwrap();
        act(&mut s, "Data", "redo").unwrap();
        assert!(act(&mut s, "Other", "redo").is_err());
        let cell = s.run("table.cell", &file, &at("Other", 3, 1), None).unwrap();
        assert_eq!(cell["cell"]["raw"], "Seeds");
    }
    #[test]
    fn a_very_large_workbook_moves_rows_only_when_nothing_is_left_behind() {
        let dir = tempfile::tempdir().unwrap();
        let parts = |first: &str, second: &str, names: &str| {
            let much = " ".repeat(33 << 20);
            made_book(first, &format!("<sheetData>{much}</sheetData>{second}"), names)
        };
        let rule = |f: &str| {
            format!(
                r#"<conditionalFormatting sqref="B1"><cfRule type="expression" priority="1"><formula>{f}</formula></cfRule></conditionalFormatting>"#
            )
        };
        let list = r#"<dataValidations count="1"><dataValidation type="list" sqref="B2"><formula1>$A$1:$A$2</formula1></dataValidation></dataValidations>"#;
        let named = r#"<definedNames><definedName name="N">'data'!$A$1</definedName></definedNames>"#;
        let insert = step("Data", json!({"op":"insertRow","at":1}));
        for (first, second, names) in [
            (
                r#"<hyperlinks><hyperlink ref="A1" location="More!A1"/></hyperlinks>"#,
                "",
                "",
            ),
            (r#"<rowBreaks count="1"><brk id="1"/></rowBreaks>"#, "", ""),
            ("<extLst/>", "", ""),
            ("", rule("Data!A1=1").as_str(), ""),
            ("", "", named),
            ("", rule("SUM(Another:Last!A1)&gt;1").as_str(), ""),
            ("", rule("SUM('An other:La st'!A1)&gt;1").as_str(), ""),
        ] {
            let (file, mut s) = shown_book(dir.path(), Some(parts(first, second, names)));
            let said = s.run("table.change", &file, &insert, None).unwrap_err().to_string();
            assert!(said.contains("other parts of it"), "{first}{second}{names}: {said}");
        }
        // The sheet itself can have a formula that goes over several sheets too.
        let formula = |f: &str| {
            let much = " ".repeat(33 << 20);
            let cells = format!(r#"<sheetData><row r="1"><c r="A1"><f>{f}</f><v>1</v></c></row></sheetData>"#);
            made_sheets(cells, &format!("<sheetData>{much}</sheetData>"), "")
        };
        let (file, mut s) = shown_book(dir.path(), Some(formula("SUM(Data:More!A1)")));
        let said = s.run("table.change", &file, &insert, None).unwrap_err().to_string();
        assert!(said.contains("other parts of it"), "{said}");
        let (file, mut s) = shown_book(dir.path(), Some(formula("Data!#REF!+SUM(More!A1:A3)")));
        s.run("table.change", &file, &insert, None).unwrap();
        // Neither a text nor a cell that is already lost holds a row back.
        let harmless = rule("OR(Data!#REF!=1,B1=\"Note:Ready!\")");
        let (file, mut s) = shown_book(dir.path(), Some(parts("", &harmless, "")));
        s.run("table.change", &file, &insert, None).unwrap();
        let (file, mut s) = shown_book(dir.path(), Some(parts(list, &rule("Mydata!A1=1"), "")));
        s.run("table.change", &file, &insert, None).unwrap();
        let out = dir.path().join("out.xlsx");
        s.run("table.save", &file, &json!({"sheet":"Data"}), Some(&out))
            .unwrap();
        let copy = Store::open(File::open(&out).unwrap(), "out.xlsx", "Data", &Default::default()).unwrap();
        assert_eq!(copy.check_shown(2, 1, &[])["from"], "$A$2:$A$3");
    }
    #[test]
    fn a_formula_comes_back_after_its_own_row_was_deleted_and_brought_back() {
        let dir = tempfile::tempdir().unwrap();
        let (file, mut s) = shown_book(dir.path(), Some(leading()));
        let act = |s: &mut Window, sheet: &str, act: &str| {
            s.run("table.history", &file, &json!({"sheet":sheet,"act":act}), None)
                .unwrap()
        };
        let layout = |s: &mut Window, sheet: &str, op: &str, at: usize| {
            s.run("table.change", &file, &step(sheet, json!({"op":op,"at":at})), None)
                .unwrap()
        };
        let read = |s: &mut Window, row: usize| {
            let cell = s.run("table.cell", &file, &at("Other", row, 6), None).unwrap();
            cell["cell"]["formula"].as_str().unwrap_or("").to_owned()
        };
        let typed = put("Other", 6, 6, "formula", "=Data!C5*2+B2");
        s.run("table.change", &file, &typed, None).unwrap();
        layout(&mut s, "Data", "deleteRow", 5);
        assert_eq!(read(&mut s, 6), "#REF!*2+B2");
        // The row of the formula goes and comes back, and others move while the cell is lost.
        layout(&mut s, "Other", "deleteRow", 6);
        act(&mut s, "Other", "undo");
        act(&mut s, "Data", "undo");
        assert_eq!(read(&mut s, 6), "Data!C5*2+B2");
        act(&mut s, "Data", "redo");
        layout(&mut s, "Other", "insertRow", 1);
        assert_eq!(read(&mut s, 7), "#REF!*2+B3");
        act(&mut s, "Data", "undo");
        assert_eq!(read(&mut s, 7), "Data!C5*2+B3");
        act(&mut s, "Other", "undo");
        assert_eq!(read(&mut s, 6), "Data!C5*2+B2");
        // Two rows of one sheet are lost and come back in turn.
        let typed = put("Other", 6, 6, "formula", "=Data!C5+Data!C2");
        s.run("table.change", &file, &typed, None).unwrap();
        layout(&mut s, "Data", "deleteRow", 5);
        layout(&mut s, "Data", "deleteRow", 2);
        assert_eq!(read(&mut s, 6), "#REF!+#REF!");
        let draft = s.run("table.draft", &file, &json!({"whole":true}), None).unwrap();
        assert!(!draft.to_string().contains("kept"), "{draft}");
        act(&mut s, "Data", "undo");
        assert_eq!(read(&mut s, 6), "#REF!+Data!C2");
        act(&mut s, "Data", "undo");
        assert_eq!(read(&mut s, 6), "Data!C5+Data!C2");
        // A formula that is typed again has nothing to go back to.
        act(&mut s, "Data", "redo");
        let typed = put("Other", 6, 6, "formula", "=#REF!+Data!C2");
        s.run("table.change", &file, &typed, None).unwrap();
        act(&mut s, "Data", "undo");
        assert_eq!(read(&mut s, 6), "#REF!+Data!C2");
    }
    #[test]
    fn very_many_deleted_rows_of_two_sheets_come_back_into_one_sum() {
        let dir = tempfile::tempdir().unwrap();
        let (file, mut s) = shown_book(dir.path(), Some(leading()));
        let act = |s: &mut Window, sheet: &str, act: &str| {
            s.run("table.history", &file, &json!({"sheet":sheet,"act":act}), None)
                .unwrap()
        };
        let read = |s: &mut Window| {
            let cell = s.run("table.cell", &file, &at("Third", 3, 1), None).unwrap();
            cell["cell"]["formula"].as_str().unwrap().to_owned()
        };
        s.run(
            "table.change",
            &file,
            &step("Data", json!({"op":"addSheet","name":"Third"})),
            None,
        )
        .unwrap();
        let sum = "SUM(Data!A2:A60)+IF(B3=\"Data!A2\",SUM(Other!A2:A60),B4)";
        s.run(
            "table.change",
            &file,
            &put("Third", 3, 1, "formula", &format!("={sum}")),
            None,
        )
        .unwrap();
        for _ in 0..25 {
            for sheet in ["Data", "Other"] {
                let first = step(sheet, json!({"op":"deleteRow","at":60}));
                s.run("table.change", &file, &first, None)
                    .unwrap_or_else(|e| panic!("{e}"));
                let first = step(sheet, json!({"op":"insertRow","at":2}));
                s.run("table.change", &file, &first, None).unwrap();
            }
        }
        s.run(
            "table.change",
            &file,
            &step("Third", json!({"op":"insertRow","at":1})),
            None,
        )
        .unwrap();
        act(&mut s, "Third", "undo");
        for _ in 0..50 {
            act(&mut s, "Other", "undo");
        }
        for _ in 0..50 {
            act(&mut s, "Data", "undo");
        }
        assert_eq!(read(&mut s), sum);
    }
    #[test]
    fn a_very_large_workbook_saves_lists_colours_merges_and_shown_rows() {
        let dir = tempfile::tempdir().unwrap();
        let first = r#"<sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="1" width="12" customWidth="1"/></cols><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><v>2</v></c></row><row r="2" hidden="1"><c r="A2"><v>30</v></c></row><row r="5"><c r="A5"><v>4</v></c></row></sheetData><conditionalFormatting sqref="B1"><cfRule type="expression" priority="1"><formula>B1=9</formula></cfRule></conditionalFormatting><dataValidations count="1"><dataValidation type="whole" operator="lessThan" showErrorMessage="1" sqref="A5"><formula1>9</formula1></dataValidation></dataValidations><pageMargins left="1" right="1" top="1" bottom="1" header="0" footer="0"/>"#;
        let much = " ".repeat(33 << 20);
        let parts = made_sheets(first.into(), &format!("<sheetData>{much}</sheetData>"), "");
        let (file, mut s) = shown_book(dir.path(), Some(parts));
        let over = |op: &str, area: [usize; 4], more: Value| {
            let [a, b, c, d] = area;
            let mut one = json!({"op":op,"firstRow":a,"firstColumn":b,"lastRow":c,"lastColumn":d});
            one.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            step("Data", one)
        };
        let words = json!({"values":["Yes","No"]});
        for p in [
            over("choiceList", [1, 4, 3, 4], words.clone()),
            over("merge", [3, 1, 3, 2], json!({})),
            over(
                "colourRule",
                [1, 1, 5, 1],
                json!({"kind":"greater","value":"20","fill":"#ff0000"}),
            ),
            step("Data", json!({"op":"unhideRow"})),
            step("Data", json!({"op":"hideRow","at":4})),
            step("Data", json!({"op":"freeze","rows":1,"columns":0})),
        ] {
            let state = s.run("table.change", &file, &p, None).unwrap();
            assert_eq!(state["large"], true);
        }
        // What can't be written is refused at once and not when the work is done.
        for (p, why) in [
            (
                over("choiceList", [4, 1, 6, 1], words.clone()),
                "already has a validation",
            ),
            (over("choiceList", [3, 4, 3, 5], words), "already has a validation"),
            (over("merge", [1, 1, 1, 2], json!({})), "Only the first cell"),
        ] {
            let said = s.run("table.change", &file, &p, None).unwrap_err().to_string();
            assert!(said.contains(why), "{said}");
        }
        let out = dir.path().join("out.xlsx");
        s.run("table.save", &file, &json!({"sheet":"Data"}), Some(&out))
            .unwrap();
        let copy = Store::open(File::open(&out).unwrap(), "out.xlsx", "Data", &Default::default()).unwrap();
        assert_eq!(copy.hidden_rows(), &[4]);
        assert_eq!(copy.merged(), &[[3, 1, 3, 2]]);
        assert_eq!((copy.frozen_rows(), copy.raw(1, 0)), (1, "30"));
        assert_eq!(copy.check_shown(2, 3, &[])["from"], "\"Yes,No\"");
        assert_eq!(copy.check_shown(4, 0, &[])["kind"], "whole");
        assert_eq!(copy.tones().into_keys().collect::<Vec<_>>(), [(1, 0)]);
    }
    #[test]
    fn a_workbook_that_cannot_be_saved_refuses_its_first_change() {
        let dir = tempfile::tempdir().unwrap();
        let typed = put("Data", 1, 1, "number", "7");
        for (names, signed, why) in [
            (r#"<workbookProtection lockStructure="1"/>"#, false, "structure"),
            ("", true, "signed"),
        ] {
            let mut parts = made_book("", "<sheetData/>", names);
            if signed {
                // The name of a part is told in two places of the package.
                let old = b"xl/drawings/drawing1.xml";
                let new = b"_xmlsignatures/sig12.xml";
                let places: Vec<_> = (0..parts.len()).filter(|&i| parts[i..].starts_with(old)).collect();
                assert!(places.len() >= 2);
                places
                    .iter()
                    .for_each(|&i| parts[i..i + old.len()].copy_from_slice(new));
            }
            let (file, mut s) = shown_book(dir.path(), Some(parts));
            let said = s.run("table.change", &file, &typed, None).unwrap_err().to_string();
            assert!(said.contains(why), "{said}");
            assert_eq!(
                s.run("table.open", &file, &json!({}), None).unwrap()["state"]["dirty"],
                false
            );
        }
    }
    #[test]
    fn a_hidden_sheet_is_shown_by_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let (file, mut s) = shown_book(dir.path(), Some(made_book("", "<sheetData/>", "")));
        let out = dir.path().join("out.xlsx");
        for (op, hidden) in [("hideSheet", true), ("showSheet", false)] {
            let p = step("Data", json!({"op":op,"name":"More"}));
            s.run("table.change", &file, &p, None).unwrap();
            s.run("table.save", &file, &json!({"sheet":"Data"}), Some(&out))
                .unwrap();
            let copy = Store::open(File::open(&out).unwrap(), "out.xlsx", "", &Default::default()).unwrap();
            let sheets = &copy.summary().sheets;
            assert_eq!((sheets[0].hidden, sheets[1].hidden), (false, hidden), "{op}");
            std::fs::remove_file(&out).unwrap();
        }
    }
    #[test]
    fn a_copy_of_an_open_document_sheet_keeps_what_is_hidden() {
        let dir = tempfile::tempdir().unwrap();
        let cell = |text: &str| format!("<table-cell><p>{text}</p></table-cell>");
        let xml = format!(
            r#"<document-content><body><spreadsheet><table name="Orders"><table-column/><table-column visibility="collapse"/><table-row>{}{}</table-row><table-row visibility="collapse">{}{}</table-row><table-row>{}</table-row></table></spreadsheet></body></document-content>"#,
            cell("ID"),
            cell("Cost"),
            cell("a"),
            cell("b"),
            cell("c")
        );
        let file = Input {
            path: dir.path().join("orders.ods"),
            name: "orders.ods".into(),
            ..Default::default()
        };
        let bytes = ff_convert::ooxml::package(&[("content.xml".into(), xml.into_bytes())]).unwrap();
        std::fs::write(&file.path, bytes).unwrap();
        let mut s = Window::default();
        s.run("table.open", &file, &json!({}), None).unwrap();
        s.run("table.change", &file, &put("Orders", 3, 1, "text", "new"), None)
            .unwrap();
        let out = dir.path().join("out.xlsx");
        s.run("table.save", &file, &json!({"sheet":"Orders"}), Some(&out))
            .unwrap();
        let copy = Store::open(File::open(&out).unwrap(), "out.xlsx", "", &Default::default()).unwrap();
        assert_eq!((copy.hidden_rows(), copy.hidden_columns()), (&[2][..], &[2][..]));
        assert_eq!((copy.raw(1, 1), copy.raw(2, 0)), ("b", "new"));
    }
    #[test]
    fn a_very_large_workbook_saves_and_restores_an_edited_row_that_was_hidden() {
        let dir = tempfile::tempdir().unwrap();
        let much = " ".repeat(33 << 20);
        let parts = made_book("", &format!("<sheetData>{much}</sheetData>"), "");
        let (file, mut s) = shown_book(dir.path(), Some(parts));
        for p in [
            step("Data", json!({"op":"insertRow","at":2})),
            put("Data", 3, 1, "text", "Pears"),
            put("Data", 2, 1, "text", "New"),
            step("Data", json!({"op":"hideRow","at":3})),
            step("Data", json!({"op":"hideRow","at":2})),
        ] {
            let state = s.run("table.change", &file, &p, None).unwrap();
            assert_eq!(state["large"], true);
        }
        let draft = s
            .run("table.draft", &file, &json!({"sheet":"Data","whole":true}), None)
            .unwrap();
        let out = dir.path().join("out.xlsx");
        let mut restored = Window::default();
        restored
            .run("table.open", &file, &json!({"sheet":"Data"}), None)
            .unwrap();
        let p = json!({"act":"restore","sheet":"Data","edits":[],"steps":draft["steps"]});
        restored.run("table.history", &file, &p, None).unwrap();
        for s in [&mut s, &mut restored] {
            s.run("table.save", &file, &json!({"sheet":"Data"}), Some(&out))
                .unwrap();
            let copy = Store::open(File::open(&out).unwrap(), "out.xlsx", "Data", &Default::default()).unwrap();
            assert_eq!(copy.hidden_rows(), &[2, 3]);
            assert_eq!(copy.value(copy.source_index(3).unwrap(), 0), "Pears");
            assert_eq!(copy.value(copy.source_index(2).unwrap(), 0), "New");
            std::fs::remove_file(&out).unwrap();
        }
    }
}
