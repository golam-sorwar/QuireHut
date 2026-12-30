//! Independent spans of the visible row order can be scanned concurrently.
//! Combine results in sheet order, including when a search wraps.
use super::{contains, Active};
use ff_convert::workbook::formula::Formula;
use ff_core::{FfError, Result};
use serde_json::{json, Value};

fn pieces<T: Send>(order: &[u32], work: impl Fn(usize, &[u32]) -> Result<T> + Sync) -> Result<Vec<T>> {
    let count = order
        .len()
        .div_ceil(65_536)
        .min(8)
        .min(std::thread::available_parallelism().map_or(1, usize::from));
    if count < 2 {
        return Ok(vec![work(0, order)?]);
    }
    let length = order.len().div_ceil(count);
    std::thread::scope(|scope| {
        let mut handles = vec![];
        let work = &work;
        for (i, chunk) in order.chunks(length).enumerate() {
            handles.push(std::thread::Builder::new().spawn_scoped(scope, move || work(i * length, chunk))?);
        }
        handles
            .into_iter()
            .map(|h| h.join().map_err(|_| FfError::WorkerCrashed)?)
            .collect()
    })
}

impl Active {
    pub(super) fn find(&self, key: &str, start: usize) -> Result<Value> {
        let columns = self.cols.len();
        // Non-letter ASCII searches, such as a product code, need no case conversion.
        let literal = key.is_ascii() && !key.bytes().any(|b| b.is_ascii_alphabetic());
        let blocks = pieces(&self.order, |offset, rows| {
            let (mut first, mut next, mut count) = (None, None, 0u64);
            for (local, &r) in rows.iter().enumerate() {
                let i = local + offset;
                for (j, &c) in self.cols.iter().enumerate() {
                    let cell = self.store.value(r as usize, c);
                    let hit = if literal {
                        cell.len() >= key.len() && cell.contains(key)
                    } else {
                        contains(&cell, key)
                    };
                    if hit {
                        count += 1;
                        let pos = (i + 1, j + 1);
                        first.get_or_insert(pos);
                        if i.saturating_mul(columns).saturating_add(j) >= start {
                            next.get_or_insert(pos);
                        }
                    }
                }
            }
            Ok((first, next, count))
        })?;
        let (r, c) = blocks
            .iter()
            .find_map(|b| b.1)
            .or_else(|| blocks.iter().find_map(|b| b.0))
            .unwrap_or_default();
        let count = blocks.iter().map(|b| b.2).sum::<u64>();
        Ok(json!({"count":count,"row":r,"column":c}))
    }
    pub(super) fn calculate(&self, order: &[u32], formula: &Formula) -> Result<Vec<Vec<f64>>> {
        pieces(order, |_, rows| {
            rows.iter().map(|&r| formula.value(&self.store, r as usize)).collect()
        })
    }
}
#[cfg(test)]
mod tests {
    use crate::table::Window;
    use ff_core::protocol::Input;
    use serde_json::json;

    #[test]
    fn dependent_search_reads_edits_once_per_visible_formula_and_returns_source_addresses() {
        let dir = tempfile::tempdir().unwrap();
        let file = Input {
            path: dir.path().join("orders.csv"),
            name: "orders.csv".into(),
            ..Default::default()
        };
        std::fs::write(&file.path, "Price,Total\n4,0\n1,0\n2,0\n3,0\n").unwrap();
        let mut window = Window::default();
        window.run("table.open", &file, &json!({}), None).unwrap();
        let store = &mut window.0.as_mut().unwrap().store;
        let edits = ["A2+$A$2", "A2", "SUM(A1:A3)", "Table[A2]"]
            .into_iter()
            .enumerate()
            .map(|(i, formula)| {
                let mut cell = store.details(i + 1, 1);
                cell.formula = Some(formula.to_owned());
                ((i + 1, 1), cell)
            })
            .collect();
        store.changes(edits);
        let mut params = json!({"dependentOf":"A2","after":0,"query":{
            "filters":[{"col":1,"op":"greater","value":"1"}],"sort":[{"col":1,"number":true}]
        }});
        let mut hits = vec![];
        let mut skipped = 0u64;
        // The search walks what the view hides after the visible rows: 5 stored
        // rows across 2 columns. The plain reference hidden by the filter is
        // found where the visible-only scan used to miss it.
        while params["after"].as_u64().unwrap() < 10 {
            let page = window.run("table.find", &file, &params, None).unwrap();
            assert_eq!(page["total"], 10);
            assert!(page["checked"].as_u64() > params["after"].as_u64());
            hits.extend(page["hits"].as_array().unwrap().iter().cloned());
            skipped += page["skipped"].as_u64().unwrap();
            params["after"] = page["checked"].clone();
        }
        assert_eq!(json!(hits), json!(["B4", "B2", "B3"]));
        assert_eq!(skipped, 1);
        assert!(window.run("table.find", &file, &params, None).is_err());
        params["after"] = json!(0);
        params["dependentOf"] = json!("A2:A3");
        assert!(window.run("table.find", &file, &params, None).is_err());
    }

    #[test]
    fn chunks_keep_every_row_in_source_order() {
        let order: Vec<u32> = (0..200_000).rev().collect();
        let parts = super::pieces(&order, |at, rows| {
            assert_eq!(rows[0], order[at]);
            Ok(rows.to_vec())
        })
        .unwrap();
        assert_eq!(parts.concat(), order);
    }
}
