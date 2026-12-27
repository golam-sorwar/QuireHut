use super::*;
use ff_convert::workbook::{edit, save, store::Fill};
use ff_core::{SheetCell, SheetKind};
use std::collections::{BTreeMap, HashMap, VecDeque};

type Key = (usize, usize);
type Entries = BTreeMap<Key, Value>;
#[derive(Default)]
pub(super) struct Book {
    sheets: BTreeMap<String, Layer>,
    revision: u64,
    filling: Option<Fill>,
}
#[derive(Default)]
struct Layer {
    entries: Entries,
    steps: Vec<Value>,
    undo: VecDeque<Delta>,
    redo: Vec<Delta>,
    current: u64,
    saved: u64,
}
struct Delta {
    replacements: Vec<(Key, Option<Value>)>,
    entries_swap: Option<Entries>,
    version: u64,
    steps: Option<Vec<Value>>,
    other_sheets_swap: Vec<(String, Entries)>,
}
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
    fn swap_others(&mut self, sheets: &mut BTreeMap<String, Layer>) {
        for (name, prev) in &mut self.other_sheets_swap {
            if let Some(other) = sheets.get_mut(name) {
                std::mem::swap(prev, &mut other.entries);
            }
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
    fn edits(&self) -> Value {
        Value::Array(self.entries.values().cloned().collect())
    }
    fn build(
        &self,
        s: &Store,
        input: &Input,
        others: &[Value],
        spill_ends: &mut HashMap<Key, Key>,
    ) -> Result<HashMap<Key, SheetCell>> {
        let mut next = HashMap::new();
        let has_movement = self.steps.iter().any(edit::is_movement_step);
        let needs_recalc = has_movement && (s.has_formulas() || !others.is_empty());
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
        let result = (|| -> Result<()> {
            let mut spill_ends = HashMap::new();
            s.changes(self.build(s, input, others, &mut spill_ends)?);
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
        }
        result
    }
    fn with_steps(&self, steps: Vec<Value>, version: u64) -> Result<Delta> {
        if steps.len() > 200 || steps.iter().filter(|s| s["op"] == "fill").count() > 1 {
            return Err(size());
        }
        ff_convert::data::reconcile::check_message(&steps, 64_000).map_err(|_| size())?;
        Ok(Delta {
            version,
            replacements: vec![],
            entries_swap: None,
            steps: Some(steps),
            other_sheets_swap: vec![],
        })
    }
    fn merge(&self, a: &Active, p: &Value, version: u64) -> Result<Delta> {
        let edits = p["edits"]
            .as_array()
            .filter(|e| !e.is_empty() && e.len() <= 10_000)
            .ok_or_else(size)?;
        let view = p["view"] == true;
        let mut replacements = Vec::with_capacity(edits.len());
        let mut seen = HashSet::new();
        for change in edits {
            let (r, c) = coord(change)?;
            let key = if view {
                (
                    a.store.source_row(*a.order.get(r - 1).ok_or_else(bad)? as usize),
                    a.cols.get(c - 1).ok_or_else(bad)? + 1,
                )
            } else {
                (r, c)
            };
            let at = index(&a.store, key)?;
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
            if !seen.insert(key) || a.store.hidden_rows().contains(&key.0) || a.store.hidden_columns().contains(&key.1)
            {
                return Err(bad());
            }
            if a.store
                .merged()
                .iter()
                .any(|&[r1, c1, r2, c2]| (r1..=r2).contains(&key.0) && (c1..=c2).contains(&key.1) && key != (r1, c1))
            {
                return Err(FfError::invalid("Edit the first cell of a merged range."));
            }
            let mut entry = self
                .entries
                .get(&key)
                .cloned()
                .unwrap_or_else(|| json!({"row":key.0,"column":key.1}));
            if !change["kind"].is_null() {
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
            replacements.push((key, Some(entry)));
        }
        Ok(Delta {
            version,
            replacements,
            entries_swap: None,
            steps: None,
            other_sheets_swap: vec![],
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
    a.cols = (0..a.store.columns())
        .filter(|c| !a.store.hidden_columns().contains(&(c + 1)))
        .collect();
    a.order = (0..a.store.rows() as u32)
        .filter(|&r| !a.store.hidden_rows().contains(&(r as usize + 1)))
        .collect();
    a.heading = heading_rows(&a.order, a.store.heading());
    Ok(())
}
impl Book {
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
    fn others(&self, s: &Store) -> Vec<Value> {
        self.sheets
            .iter()
            .filter(|(name, l)| name.as_str() != s.source_name() && (!l.entries.is_empty() || !l.steps.is_empty()))
            .map(|(name, l)| json!({"sheet":name,"edits":l.edits(),"steps":l.steps}))
            .collect()
    }
    pub(super) fn load(&self, a: &mut Active, input: &Input) -> Result<()> {
        if !a.preview {
            let others = self.others(&a.store);
            if let Some(layer) = self.sheets.get(a.store.source_name()) {
                if layer.steps.iter().any(|s| s["op"] != "fill") {
                    sync_active_layout(a, &layer.steps)?;
                }
                layer.rebuild(&mut a.store, None, input, &others)?
            } else if !others.is_empty()
                && a.store
                    .summary()
                    .sheets
                    .iter()
                    .any(|info| info.name == a.store.name() && !info.hidden)
            {
                Layer::default().rebuild(&mut a.store, None, input, &others)?
            }
        }
        Ok(())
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
        let used_rows = if rows <= 5000 {
            a.order[a.heading.min(rows)..]
                .iter()
                .filter(|&&r| a.cols.iter().any(|&c| !s.raw(r as usize, c).is_empty()))
                .count()
        } else {
            rows.saturating_sub(a.heading)
        };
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
        json!({"revision":self.revision,"canUndo":layer.is_some_and(|s|!s.undo.is_empty()),"canRedo":layer.is_some_and(|s|!s.redo.is_empty()),
        "dirty":self.sheets.values().any(|s|s.current!=s.saved),"changes":self.sheets.values().map(|s|s.entries.len()+s.steps.len()).sum::<usize>(),
        "editedSheets":self.sheets.iter().filter(|(_,l)|l.current!=l.saved).map(|(n,_)|n).collect::<Vec<_>>(),
        "rows":rows,"usedRows":used_rows,"heading":a.heading,"columns":a.cols.len(),
        "sourceColumns":a.cols.iter().map(|&c|c+1).collect::<Vec<_>>(),
        "widths":a.cols.iter().map(|&c|s.widths().get(c).copied().unwrap_or_default()).collect::<Vec<_>>(),
        "headings":headings,"frozen":s.frozen_columns(),"frozenRows":s.frozen_rows(),
        "name":s.name(),"book":s.summary(),"merged":s.merged(),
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
            let sheets = self
                .sheets
                .iter()
                .filter(|(_, l)| !l.entries.is_empty() || !l.steps.is_empty())
                .map(|(name, l)| json!({"sheet":name,"edits":l.edits(),"steps":l.steps}))
                .collect::<Vec<_>>();
            if sheets.is_empty() {
                return Err(FfError::invalid("Make an edit before saving a workbook."));
            }
            let stream_ok = |steps: &Value| {
                steps.as_array().is_some_and(|list| {
                    list.iter().all(|st| {
                        matches!(
                            st["op"].as_str(),
                            Some(
                                "insertRow"
                                    | "deleteRow"
                                    | "hideRow"
                                    | "unhideRow"
                                    | "freeze"
                                    | "unfreeze"
                                    | "merge"
                                    | "unmerge"
                                    | "choiceList"
                                    | "colourRule"
                            )
                        )
                    })
                })
            };
            if a.store.needs_stream_save() && sheets.iter().all(|s| stream_ok(&s["steps"])) {
                if sheets.len() > 32 {
                    return Err(size());
                }
                ff_convert::data::reconcile::check_message(&sheets, 900_000).map_err(|_| size())?;
                return ff_convert::workbook::stream_save::export_sheets(
                    &input.path,
                    path,
                    &a.store,
                    &sheets,
                    |name| {
                        let mut store = Store::open(File::open(&input.path)?, &input.name, name, &a.options)?;
                        self.sheets
                            .get(name)
                            .ok_or_else(bad)?
                            .rebuild(&mut store, None, input, &[])?;
                        Ok(store)
                    },
                );
            }
            if matches!(a.store.summary().kind.as_str(), "csv" | "tsv" | "ods") {
                if sheets.len() != 1 || sheets[0]["sheet"] != a.store.source_name() {
                    return Err(FfError::invalid("Return to the edited sheet before saving this copy."));
                }
                let edits = &sheets[0]["edits"];
                save::edited(path, &a.store, edits)?;
                return Ok(json!({"bytes":path.metadata()?.len()}));
            }
            let params = if sheets.len() == 1 {
                let mut one = sheets[0].clone();
                one["editsAfterLayout"] = json!(true);
                one
            } else {
                json!({"sheets":sheets,"editsAfterLayout":true})
            };
            return edit::run(&input.path, &input.name, &params, out);
        }
        if kind == "table.history" && p["act"] == "saved" {
            for layer in self.sheets.values_mut() {
                layer.saved = layer.current;
            }
            return Ok(self.status(a));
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
        } else if kind == "table.change" && op == "layout" {
            if a.query
                .as_ref()
                .is_some_and(|q| !q.filters.is_empty() || !q.sort.is_empty())
            {
                return Err(FfError::invalid(
                    "Clear filters and restore the original order before changing the layout.",
                ));
            }
            let step = p.get("step").filter(|v| v.is_object()).ok_or_else(bad)?;
            let is_move = edit::is_movement_step(step);
            if is_move && !a.store.bulk().is_empty() {
                return Err(FfError::invalid(
                    "Save or undo the large paste or fill before changing rows or columns.",
                ));
            }
            let mut steps = Vec::with_capacity(layer.steps.len() + 1);
            if is_move {
                for existing in &layer.steps {
                    if let Some(shifted) = edit::shift_overlay_step(existing, step)? {
                        steps.push(shifted);
                    }
                }
            } else {
                steps.extend(layer.steps.iter().cloned());
            }
            if step["op"] == "freeze" {
                steps.retain(|v| v["op"] != "freeze");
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
            steps.push(step.clone());
            let mut delta = layer.with_steps(steps, version)?;
            if is_move && !layer.entries.is_empty() {
                let shifted = edit::shift_entries(&layer.entries, step, a.store.source_name())?;
                delta.entries_swap = Some(shifted);
            }
            if is_move {
                let current_name = a.store.source_name().to_owned();
                for (other_name, other_layer) in &self.sheets {
                    if other_name == a.store.source_name() || other_layer.entries.is_empty() {
                        continue;
                    }
                    let (shifted, touched) = edit::shift_foreign_entries(&other_layer.entries, step, &current_name)?;
                    if touched {
                        delta.other_sheets_swap.push((other_name.clone(), shifted));
                    }
                }
            }
            delta
        } else if kind == "table.history" && p["act"] == "restore" {
            let steps = p["steps"].as_array().cloned().unwrap_or_default();
            let mut step = layer.with_steps(steps, version)?;
            if p["edits"].as_array().is_some_and(|v| !v.is_empty()) {
                step.replacements = layer.merge(a, p, version)?.replacements;
            }
            step
        } else if kind == "table.change" {
            layer.merge(a, p, version)?
        } else {
            return Err(bad());
        };
        let layer = self.sheets.entry(a.store.source_name().to_owned()).or_default();
        step.swap(layer);
        step.swap_others(&mut self.sheets);
        let others = self.others(&a.store);
        let layer = self.sheets.entry(a.store.source_name().to_owned()).or_default();
        let layout_touched = step.steps.is_some();
        let has_layout = layer.steps.iter().any(|s| s["op"] != "fill");
        let apply = (|| -> Result<()> {
            if !layer.steps.is_empty() {
                if matches!(a.store.summary().kind.as_str(), "csv" | "tsv") {
                    if has_layout {
                        return Err(FfError::invalid("Use an Excel workbook to change the sheet layout."));
                    }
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
            if layout_touched {
                sync_active_layout(a, &layer.steps)?;
            }
            layer.rebuild(&mut a.store, candidate, input, &others)
        })();
        if let Err(e) = apply {
            let layer = self.sheets.entry(a.store.source_name().to_owned()).or_default();
            step.swap(layer);
            step.swap_others(&mut self.sheets);
            let layer = self.sheets.entry(a.store.source_name().to_owned()).or_default();
            if layout_touched {
                let _ = sync_active_layout(a, &layer.steps);
            }
            if undo {
                layer.undo.push_back(step)
            } else if redo {
                layer.redo.push(step)
            }
            return Err(e);
        }
        if undo {
            layer.redo.push(step)
        } else {
            if !redo {
                layer.redo.clear()
            }
            layer.undo.push_back(step);
            if layer.undo.len() > 200 {
                layer.undo.pop_front();
            }
        }
        self.revision += 1;
        if let Some(q) = a.query.take() {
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
        let total_seqs: usize = std::env::var("P1_SEQS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(500);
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
}
