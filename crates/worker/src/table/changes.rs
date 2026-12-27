use super::*;
use ff_convert::workbook::{edit, save, store::Fill};
use ff_core::{SheetCell, SheetKind};
use std::collections::{BTreeMap, HashMap, VecDeque};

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
}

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
    version: u64,
    steps: Option<Vec<Value>>,
}
impl Delta {
    // Invert the step in place. History holds just the changed keys and their
    // prior values, never snapshots of the store or of the whole worksheet.
    fn swap(&mut self, layer: &mut Layer) {
        for (k, v) in &mut self.replacements {
            *v = match v.take() {
                Some(after) => layer.entries.insert(*k, after),
                None => layer.entries.remove(k),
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
        if self.entries.is_empty() && others.is_empty() {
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
        let calc = if (external || !others.is_empty()) && s.summary().kind.starts_with("xls") && !s.needs_stream_save()
        {
            let here = json!({"sheet":s.name(),"edits":edits});
            if others.is_empty() {
                edit::run(&input.path, &input.name, &here, None)?
            } else {
                let mut all = others.to_vec();
                all.push(here);
                let mut response = edit::run(&input.path, &input.name, &json!({"sheets":all}), None)?;
                let item = response["sheets"]
                    .as_array_mut()
                    .and_then(|list| list.iter_mut().find(|r| r["sheet"] == s.name()))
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
            if let Some(code) = e["style"]["format"].as_str() {
                cell.text = s.format_value(cell, code)?;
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
            steps: Some(steps),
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
                for (prop, v) in style.as_object().ok_or_else(bad)? {
                    entry["style"][prop] = v.clone();
                }
            }
            replacements.push((key, Some(entry)));
        }
        Ok(Delta {
            version,
            replacements,
            steps: None,
        })
    }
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
    fn others(&self, s: &Store) -> Vec<Value> {
        self.sheets
            .iter()
            .filter(|(name, l)| name.as_str() != s.name() && !l.entries.is_empty())
            .map(|(name, l)| json!({"sheet":name,"edits":l.edits()}))
            .collect()
    }
    pub(super) fn load(&self, a: &mut Active, input: &Input) -> Result<()> {
        if !a.preview {
            let others = self.others(&a.store);
            if let Some(layer) = self.sheets.get(a.store.name()) {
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
            .get(s.name())?
            .entries
            .get(&(s.source_row(row), col + 1))?
            .get("style")
    }
    pub(super) fn status(&self, a: &Active) -> Value {
        let s = &a.store;
        let layer = self.sheets.get(s.name());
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
                if sheets.len() != 1 || sheets[0]["sheet"] != a.store.name() {
                    return Err(FfError::invalid("Return to the edited sheet before saving this copy."));
                }
                let edits = &sheets[0]["edits"];
                save::edited(path, &a.store, edits)?;
                return Ok(json!({"bytes":path.metadata()?.len()}));
            }
            let params = if sheets.len() == 1 {
                sheets[0].clone()
            } else {
                json!({"sheets":sheets})
            };
            return edit::run(&input.path, &input.name, &params, out);
        }
        if kind == "table.history" && p["act"] == "saved" {
            for layer in self.sheets.values_mut() {
                layer.saved = layer.current;
            }
            return Ok(self.status(a));
        }
        let others = self.others(&a.store);
        if kind == "table.change" && a.store.summary().kind == "ods" && !others.is_empty() {
            return Err(FfError::invalid(
                "Each Excel copy contains one OpenDocument sheet. Open this sheet separately to edit it.",
            ));
        }
        let layer = self.sheets.entry(a.store.name().to_owned()).or_default();
        if kind == "table.draft" {
            return Ok(json!({"edits":layer.edits(),"steps":layer.steps}));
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
            let mut steps = layer.steps.clone();
            let step = p.get("step").filter(|v| v.is_object()).ok_or_else(bad)?;
            if step["op"] == "freeze" {
                steps.retain(|v| v["op"] != "freeze");
            }
            steps.push(step.clone());
            layer.with_steps(steps, version)?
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
        step.swap(layer);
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
                        &json!({"sheet":a.store.name(),"steps":layer.steps,"edits":layer.edits()}),
                        None,
                    )?;
                }
            }
            if layout_touched {
                if !has_layout {
                    a.store.clear_layout();
                } else {
                    a.store.apply_layout(&layer.steps)?;
                }
                a.cols = (0..a.store.columns())
                    .filter(|c| !a.store.hidden_columns().contains(&(c + 1)))
                    .collect();
                a.order = (0..a.store.rows() as u32)
                    .filter(|&r| !a.store.hidden_rows().contains(&(r as usize + 1)))
                    .collect();
                a.heading = a.store.heading().min(a.order.len());
            }
            layer.rebuild(&mut a.store, candidate, input, &others)
        })();
        if let Err(e) = apply {
            step.swap(layer);
            if layout_touched {
                let prev_layout = layer.steps.iter().any(|s| s["op"] != "fill");
                if !prev_layout {
                    a.store.clear_layout();
                } else {
                    let _ = a.store.apply_layout(&layer.steps);
                }
                a.cols = (0..a.store.columns())
                    .filter(|c| !a.store.hidden_columns().contains(&(c + 1)))
                    .collect();
                a.order = (0..a.store.rows() as u32)
                    .filter(|&r| !a.store.hidden_rows().contains(&(r as usize + 1)))
                    .collect();
                a.heading = a.store.heading().min(a.order.len());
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
