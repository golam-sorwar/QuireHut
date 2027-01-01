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
    fn the_search_for_uses_reads_edits_and_hidden_rows_of_every_sheet() {
        use ff_convert::workbook::{edit, save};
        let dir = tempfile::tempdir().unwrap();
        let blank = dir.path().join("blank.xlsx");
        save::blank(std::fs::File::create(&blank).unwrap()).unwrap();
        let file = Input {
            path: dir.path().join("orders.xlsx"),
            name: "orders.xlsx".into(),
            ..Default::default()
        };
        let cell = |row: u32, column: u32, kind: &str, value: &str| json!({"row":row,"column":column,"kind":kind,"value":value});
        let make = json!({"sheet":"Data","edits":[cell(1,1,"text","Price"),cell(2,1,"number","4"),cell(3,1,"number","1"),
            cell(2,2,"formula","=A2*2"),cell(3,2,"formula","=SUM($A$1:A3)")],
            "steps":[{"op":"name","name":"Cost","area":[2,1,2,1]},{"op":"copySheet","name":"Other"}]});
        edit::run(&blank, "orders.xlsx", &make, Some(&file.path)).unwrap();
        let mut window = Window::default();
        let on_other =
            json!({"sheet":"Other","edits":[cell(5,3,"formula","=Data!A2+1"),cell(6,3,"formula","=Cost*2")]});
        window.run("table.change", &file, &on_other, None).unwrap();
        // The filter hides row 3, and its formula is found all the same.
        let query = json!({"filters":[{"col":1,"op":"greater","value":"2"}]});
        let mut ask = |address: &str, sheet: u64, after: u64| {
            let p = json!({"sheet":"Data","query":query,"uses":{"address":address,"sheet":sheet,"after":after}});
            window.run("table.find", &file, &p, None)
        };
        let first = ask("A2", 0, 0).unwrap();
        assert_eq!(first["hits"], json!(["B2", "B3"]));
        assert_eq!(first["next"], json!({"sheet":1,"after":0}));
        // The copy of the sheet uses its own A2, and only the new formulas read this one.
        let second = ask("A2", 1, 0).unwrap();
        assert_eq!(
            (&second["hits"], &second["sheet"]),
            (&json!(["C5", "C6"]), &json!("Other"))
        );
        assert_eq!((&second["total"], &second["next"]), (&json!(4), &json!(null)));
        // A place in a search that has ended, more than one cell and a sheet that is not there are refused.
        assert!(ask("A2", 0, 1).is_err());
        assert!(ask("A2:A3", 0, 0).is_err());
        assert!(ask("A2", 2, 0).is_err());

        // A row moves the cell. The name still says A2, so its formula counts as one that could not be read.
        let insert = json!({"sheet":"Data","operation":"layout","step":{"op":"insertRow","at":1}});
        window.run("table.change", &file, &insert, None).unwrap();
        for (address, hits) in [("A3", json!(["C5"])), ("A2", json!([]))] {
            let p = json!({"sheet":"Data","uses":{"address":address,"sheet":1,"after":0}});
            let found = window.run("table.find", &file, &p, None).unwrap();
            assert_eq!((&found["hits"], &found["skipped"]), (&hits, &json!(1)), "{address}");
        }
    }

    #[test]
    fn the_workbook_check_tells_codes_numbers_errors_and_blanks_apart_on_every_sheet() {
        use ff_convert::workbook::{edit, save};
        let dir = tempfile::tempdir().unwrap();
        let blank = dir.path().join("blank.xlsx");
        save::blank(std::fs::File::create(&blank).unwrap()).unwrap();
        let file = Input {
            path: dir.path().join("orders.xlsx"),
            name: "orders.xlsx".into(),
            ..Default::default()
        };
        let cell = |row: u32, column: u32, kind: &str, value: &str| json!({"row":row,"column":column,"kind":kind,"value":value});
        let make = json!({"sheet":"Data","edits":[
            cell(1,1,"text","Code"),cell(2,1,"text","001"),cell(3,1,"text","12"),cell(4,1,"number","12"),
            cell(5,1,"text","x "),cell(6,1,"text","x "),
            cell(1,2,"text","Total"),cell(2,2,"formula","=1/0"),cell(3,2,"formula","=IF(1=1,\"\",\"x\")"),
            cell(4,2,"number","5"),cell(6,2,"number","7")],"steps":[{"op":"copySheet","name":"Other"}]});
        edit::run(&blank, "orders.xlsx", &make, Some(&file.path)).unwrap();
        let mut window = Window::default();
        // The filter leaves one row on the screen, and the check still counts all of them.
        let query = json!({"filters":[{"col":2,"op":"greater","value":"6"}]});
        let mut ask = |sheet: u64, row: u64| {
            let p = json!({"sheet":"Data","query":query,"audit":{"sheet":sheet,"column":0,"row":row}});
            window.run("table.view", &file, &p, None)
        };
        for (sheet, name, next) in [
            (0, "Data", json!({"sheet":1,"column":0,"row":0})),
            (1, "Other", json!(null)),
        ] {
            let page = ask(sheet, 0).unwrap();
            assert_eq!((&page["name"], &page["next"]), (&json!(name), &next));
            let (code, total) = (&page["done"][0], &page["done"][1]);
            // The text 12 and the number 12 are two values.
            assert_eq!(
                (&code["text"], &code["numbers"], &code["distinct"]),
                (&json!(4), &json!(1), &json!(4))
            );
            for (what, row, count) in [
                ("codes", 2, 1),
                ("textNumbers", 3, 1),
                ("spaces", 5, 2),
                ("repeats", 6, 1),
            ] {
                assert_eq!(code["found"][what], json!({"row":row,"count":count}), "{name} {what}");
            }
            assert_eq!((&total["formulas"], &total["numbers"]), (&json!(2), &json!(2)));
            assert_eq!(
                [&total["min"], &total["max"], &total["average"]].map(|v| v.as_f64()),
                [Some(5.0), Some(7.0), Some(6.0)]
            );
            for (what, row) in [("errors", 2), ("blankResult", 3), ("empty", 5)] {
                assert_eq!(total["found"][what], json!({"row":row,"count":1}), "{name} {what}");
            }
        }
        // A place in a column that nobody began, and a sheet that is not there, are refused.
        assert!(ask(0, 3).is_err());
        assert!(ask(2, 0).is_err());

        // A formula whose value cannot be trusted is named, and its value counts as no number.
        let store = &mut window.0.as_mut().unwrap().store;
        let mut old = store.details(3, 1);
        old.formula = Some("UNSUPPORTED(9)".to_owned());
        old.doubtful = true;
        store.changes(std::collections::HashMap::from([((3, 1), old)]));
        let p = json!({"sheet":"Data","query":query,"audit":{"sheet":0,"column":0,"row":0}});
        let page = window.run("table.view", &file, &p, None).unwrap();
        let total = &page["done"][1];
        assert_eq!(total["found"]["doubtful"], json!({"row":4,"count":1}));
        assert_eq!((&total["formulas"], &total["numbers"]), (&json!(3), &json!(1)));
    }

    #[test]
    fn a_new_formula_follows_a_name_after_a_row_moved_its_cell() {
        use ff_convert::workbook::{edit, save};
        let dir = tempfile::tempdir().unwrap();
        let blank = dir.path().join("blank.xlsx");
        save::blank(std::fs::File::create(&blank).unwrap()).unwrap();
        let file = Input {
            path: dir.path().join("tax.xlsx"),
            name: "tax.xlsx".into(),
            ..Default::default()
        };
        let make = json!({"sheet":"Data","edits":[{"row":1,"column":1,"kind":"number","value":"1"},
            {"row":2,"column":1,"kind":"number","value":"9"}],"steps":[{"op":"name","name":"Tax","area":[1,1,1,1]}]});
        edit::run(&blank, "tax.xlsx", &make, Some(&file.path)).unwrap();
        let mut window = Window::default();
        let insert = json!({"sheet":"Data","operation":"layout","step":{"op":"insertRow","at":1}});
        window.run("table.change", &file, &insert, None).unwrap();
        let typed = json!({"sheet":"Data","edits":[{"row":3,"column":2,"kind":"formula","value":"=Tax+5"}]});
        window.run("table.change", &file, &typed, None).unwrap();
        let ask = json!({"sheet":"Data","rows":[3],"columns":[2]});
        let shown = window.run("table.window", &file, &ask, None).unwrap();
        assert_eq!(shown["data"][0]["values"][0], "6");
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
