//! Single numbers of cells for a large figure, over the rows that are shown.
use super::{bad, changes, number, Active};
use ff_core::{error::Result, SheetKind};
use serde_json::{json, Value};

/// How many cells a figure takes when it is put into the sheet: its name, the number and the comparison.
const ROOM: [usize; 2] = [4, 2];
impl Active {
    /// The numbers of up to two groups of cells, a free place beside the table, and whether the chosen one is taken.
    pub(super) fn figures(&self, areas: &Value, place: &Value) -> Result<Value> {
        let areas: Vec<[usize; 4]> = serde_json::from_value(areas.clone()).map_err(|_| bad())?;
        let wrong = |[a, b, c, d]: &[usize; 4]| *a == 0 || *b == 0 || a > c || b > d || *c > 1_048_576 || *d > 16_384;
        if areas.len() > 2 || areas.iter().any(wrong) {
            return Err(bad());
        }
        let s = &self.store;
        let excel = changes::excel(self);
        let one = |[top, left, bottom, right]: &[usize; 4]| {
            let (mut count, mut numbers, mut dates) = (0u64, 0u64, 0u64);
            let (mut sum, mut lost, mut min, mut max) = (0., 0., f64::INFINITY, f64::NEG_INFINITY);
            let mut text = String::new();
            for &r in &self.order {
                let row = r as usize;
                if !(*top..=*bottom).contains(&s.source_row(row)) {
                    continue;
                }
                for &c in self.cols.iter().filter(|&&c| (*left..=*right).contains(&(c + 1))) {
                    let raw = s.raw(row, c);
                    if raw.is_empty() {
                        continue;
                    }
                    if count == 0 {
                        text = s.value(row, c).chars().take(200).collect();
                    }
                    count += 1;
                    // A formula in Excel adds up numbers and leaves texts with digits out.
                    let kind = if excel {
                        s.details(row, c).kind
                    } else {
                        SheetKind::Number
                    };
                    if !matches!(kind, SheetKind::Number | SheetKind::Date) {
                        continue;
                    }
                    let Some(n) = number(raw) else { continue };
                    let next = n - lost;
                    let total = sum + next;
                    lost = (total - sum) - next;
                    sum = total;
                    numbers += 1;
                    dates += u64::from(kind == SheetKind::Date);
                    min = min.min(n);
                    max = max.max(n);
                }
            }
            // A formula counts hidden cells too.
            let all: usize = (0..s.rows())
                .filter(|&r| (*top..=*bottom).contains(&s.source_row(r)))
                .map(|r| {
                    (*left..=(*right).min(s.columns()))
                        .filter(|&c| !s.raw(r, c - 1).is_empty())
                        .count()
                })
                .sum();
            let some = |n: f64| (numbers > 0 && n.is_finite()).then_some(n);
            json!({"count":count,"numbers":numbers,"dates":dates > 0 && dates == numbers,"text":text,"sum":some(sum),
                "average":some(sum / numbers as f64),"smallest":some(min),"largest":some(max),
                "hidden":all as u64 > count})
        };
        let mut reply = json!({"figures":areas.iter().map(one).collect::<Vec<_>>()});
        let top = self.order.first().map_or(1, |&r| s.source_row(r as usize));
        // The screen adds empty columns behind the table.
        let filled = |c: &usize| (0..s.rows()).any(|r| !s.raw(r, *c).is_empty());
        let last = (0..s.columns()).rev().find(filled).map_or(0, |c| c + 1);
        reply["free"] = json!([top, last + 2]);
        if !place.is_null() {
            let [row, column]: [usize; 2] = serde_json::from_value(place.clone()).map_err(|_| bad())?;
            let mut cells = (row..row.saturating_add(ROOM[0]))
                .flat_map(|r| (column..column.saturating_add(ROOM[1])).map(move |c| (r, c)));
            // What stands in a hidden row or column would not be seen.
            let filled = |(r, c): (usize, usize)| {
                if s.hidden_rows().contains(&r) || s.hidden_columns().contains(&c) {
                    return true;
                }
                let at = s.source_index(r).filter(|_| (1..=s.columns()).contains(&c));
                at.is_some_and(|i| !s.raw(i, c - 1).is_empty() || s.details(i, c - 1).formula.is_some())
            };
            reply["taken"] = json!(row == 0 || column == 0 || cells.any(filled));
        }
        Ok(reply)
    }
}
#[cfg(test)]
mod tests {
    use super::super::Window;
    use ff_core::protocol::Input;
    use serde_json::{json, Value};

    fn ask(p: Value) -> ff_core::error::Result<Value> {
        let dir = tempfile::tempdir().unwrap();
        let file = Input {
            path: dir.path().join("list.csv"),
            name: "list.csv".into(),
            ..Default::default()
        };
        std::fs::write(&file.path, "City,Size\nRome,10\nBerlin,0.1\nRome,0.2\nCork,\n").unwrap();
        Window::default().run("table.view", &file, &p, None)
    }
    #[test]
    fn a_figure_counts_the_rows_that_are_shown() {
        let all = ask(json!({"figures":[[2, 2, 5, 2], [1, 1, 1, 1]]})).unwrap();
        assert_eq!(all["figures"][0]["count"], 3);
        assert_eq!(all["figures"][0]["sum"], 10.3);
        assert_eq!(all["figures"][0]["smallest"], 0.1);
        assert_eq!(all["figures"][1]["text"], "City");
        assert!(all["figures"][1]["sum"].is_null());
        let query = json!({"filters":[{"col":1,"op":"any","values":["rome"]}]});
        let rome = ask(json!({"query":query,"figures":[[2, 2, 5, 2]]})).unwrap();
        assert_eq!(rome["figures"][0]["sum"], 10.2);
        assert_eq!(rome["figures"][0]["largest"], 10.);
        assert_eq!(
            [&all["figures"][0]["hidden"], &rome["figures"][0]["hidden"]],
            [false, true]
        );
    }
    #[test]
    fn a_place_for_a_figure_is_free_only_without_anything_in_it() {
        let taken = |r: usize, c: usize| ask(json!({"figures":[],"place":[r, c]})).unwrap()["taken"].clone();
        assert_eq!(
            [taken(1, 4), taken(2, 2), taken(5, 2), taken(0, 1)],
            [false, true, false, true]
        );
        assert_eq!(ask(json!({"figures":[]})).unwrap()["free"], json!([1, 4]));
    }
    #[test]
    fn figures_of_impossible_cells_are_refused() {
        for areas in [
            json!([[0, 1, 1, 1]]),
            json!([[2, 1, 1, 1]]),
            json!([[1, 1, 1, 99999]]),
            json!("A1"),
            json!([[1, 1, 1, 1], [1, 1, 1, 1], [1, 1, 1, 1]]),
        ] {
            assert!(ask(json!({"figures":areas})).is_err());
        }
    }
}
