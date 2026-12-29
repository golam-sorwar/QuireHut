//! The values of columns for slicers, each with the rows that the other filters leave.
use super::{bad, heading_rows, number, Active};
use ff_convert::workbook::views::{word, VALUES};
use ff_core::error::Result;
use serde_json::{json, Value};
use std::cmp::Ordering;
use std::collections::HashMap;

const COLUMNS: usize = 8;
struct Entry {
    shown: String,
    number: Option<f64>,
    day: Option<String>,
    rows: usize,
}
impl Active {
    /// For each column its values in order, or `null` when there are too many to choose from.
    pub(super) fn slices(&self, columns: &Value) -> Result<Value> {
        let columns: Vec<usize> = serde_json::from_value(columns.clone()).map_err(|_| bad())?;
        if columns.len() > COLUMNS || columns.iter().any(|&c| c == 0 || c > self.cols.len()) {
            return Err(bad());
        }
        let all = self.unhidden();
        let head = heading_rows(&all, self.store.heading());
        let lists = columns.iter().map(|&c| self.slice(c, &all, head));
        Ok(json!({"slices": lists.collect::<Result<Vec<_>>>()?}))
    }
    fn slice(&self, column: usize, all: &[u32], head: usize) -> Result<Value> {
        let s = &self.store;
        let c = self.cols[column - 1];
        let mut entries: HashMap<String, Entry> = HashMap::new();
        // Rows without anything below a list are no part of it.
        let blank = |row: usize| self.cols.iter().all(|&c| s.raw(row, c).trim().is_empty());
        for &r in &all[head..] {
            let row = r as usize;
            let shown = s.value(row, c);
            if shown.is_empty() && blank(row) {
                continue;
            }
            let key = word(&shown);
            if !entries.contains_key(&key) {
                if entries.len() == VALUES || shown.len() > 1024 {
                    return Ok(Value::Null);
                }
                let entry = Entry {
                    number: number(s.raw(row, c)),
                    day: s.day(row, c),
                    shown: shown.into_owned(),
                    rows: 0,
                };
                entries.insert(key, entry);
            }
        }
        let mut rows = all.to_vec();
        let filters = self.query.iter().flat_map(|q| &q.filters);
        for f in filters.filter(|f| f.col != column || f.op != "any") {
            self.keep(&mut rows, head, f)?;
        }
        for &r in &rows[head..] {
            let row = r as usize;
            let shown = s.value(row, c);
            if shown.is_empty() && blank(row) {
                continue;
            }
            if let Some(e) = entries.get_mut(&word(&shown)) {
                e.rows += 1;
            }
        }
        let mut list: Vec<_> = entries.into_iter().collect();
        let filled = || list.iter().filter(|(key, _)| !key.is_empty()).map(|(_, e)| e);
        let numbers = filled().all(|e| e.number.is_some());
        let days = filled().all(|e| e.day.is_some());
        list.sort_by(|(a, x), (b, y)| {
            let order = if days {
                x.day.cmp(&y.day)
            } else if numbers {
                x.number.partial_cmp(&y.number).unwrap_or(Ordering::Equal)
            } else {
                Ordering::Equal
            };
            a.is_empty().cmp(&b.is_empty()).then(order).then_with(|| a.cmp(b))
        });
        Ok(list.into_iter().map(|(_, e)| json!([e.shown, e.rows])).collect())
    }
}
#[cfg(test)]
mod tests {
    use super::super::Window;
    use ff_core::protocol::Input;
    use serde_json::{json, Value};

    fn slices(text: &str, query: Value, columns: Value) -> ff_core::error::Result<Value> {
        let dir = tempfile::tempdir().unwrap();
        let file = Input {
            path: dir.path().join("list.csv"),
            name: "list.csv".into(),
            ..Default::default()
        };
        std::fs::write(&file.path, text).unwrap();
        let p = json!({"query":query,"slices":columns});
        Ok(Window::default().run("table.view", &file, &p, None)?["slices"].clone())
    }
    const LIST: &str = "City,Size\nRome,10\nBerlin,9\nrome,10\n,9\nCork,100\n";
    #[test]
    fn a_slicer_counts_what_the_other_filters_leave_and_keeps_its_own_values() {
        let query = json!({"filters":[{"col":1,"op":"any","values":["Rome"]},{"col":2,"op":"less","value":"50"}]});
        let found = slices(LIST, query, json!([1, 2])).unwrap();
        assert_eq!(found[0], json!([["Berlin", 1], ["Cork", 0], ["Rome", 2], ["", 1]]));
        assert_eq!(found[1], json!([["9", 0], ["10", 2], ["100", 0]]));
    }
    #[test]
    fn a_column_with_too_many_values_has_no_slicer() {
        let list = |n: usize| (0..n).fold("Order\n".to_owned(), |all, i| all + &format!("{i}\n"));
        assert_eq!(
            slices(&list(1000), json!({}), json!([1])).unwrap()[0]
                .as_array()
                .unwrap()
                .len(),
            1000
        );
        assert!(slices(&list(1001), json!({}), json!([1])).unwrap()[0].is_null());
    }
    #[test]
    fn a_slicer_for_a_missing_column_is_refused() {
        for columns in [json!([0]), json!([3]), json!("1"), json!([1, 1, 1, 1, 1, 1, 1, 1, 1])] {
            assert!(slices(LIST, json!({}), columns).is_err());
        }
    }
}
