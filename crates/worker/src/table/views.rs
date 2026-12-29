//! What is on the screen as a view that can be kept in the workbook, and the values of a column as buttons.
use super::{number, Active, Sort};
use ff_convert::workbook::views::{Filter, Order};
use serde_json::{json, Value};
use std::borrow::Cow;

impl Active {
    /// Whether a column is sorted by its numbers.
    pub(super) fn numeric(&self, sort: &Sort, rows: &[u32]) -> bool {
        sort.number.unwrap_or_else(|| {
            let c = self.cols[sort.col - 1];
            let mut texts = rows
                .iter()
                .map(|r| self.store.raw(*r as usize, c))
                .filter(|t| !t.is_empty())
                .peekable();
            texts.peek().is_some() && texts.all(|t| number(t).is_some())
        })
    }
    /// The text of a cell for a group. Months and years come from the day itself, as a cell can show it in any form.
    pub(super) fn dated(&self, row: usize, c: usize, period: &str) -> Cow<'_, str> {
        let day = (period != "display").then(|| self.store.day(row, c)).flatten();
        day.map_or_else(|| self.store.value(row, c), Cow::Owned)
    }
    /// The view for the workbook, or why Excel has no words for it.
    pub(super) fn say(&self) -> Value {
        let Some(q) = &self.query else { return json!({"why":""}) };
        let filters: Vec<_> = q
            .filters
            .iter()
            .map(|f| Filter {
                col: self.cols[f.col - 1] + 1,
                ..f.clone()
            })
            .collect();
        let sort: Vec<_> = q
            .sort
            .iter()
            .map(|s| {
                let order = Order {
                    col: self.cols[s.col - 1] + 1,
                    desc: s.desc,
                };
                (order, self.numeric(s, &self.order[self.heading..]))
            })
            .collect();
        match self.store.say_view(&filters, &sort, &self.order, self.heading) {
            Ok(view) => json!({"view":view}),
            Err(why) => json!({"why":why}),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::super::Window;
    use ff_convert::workbook::{edit, save, store::Store};
    use ff_core::protocol::Input;
    use serde_json::{json, Value};
    use std::fs::File;

    const ID: &str = "{0A1B2C3D-1111-4222-8333-ABCDEF012345}";
    fn input(dir: &std::path::Path, name: &str) -> Input {
        Input {
            path: dir.join(name),
            name: name.into(),
            ..Default::default()
        }
    }
    /// City, Amount, Day and Code, where the last one has a number and a text.
    fn book(dir: &std::path::Path) -> Input {
        let blank = dir.join("blank.xlsx");
        save::blank(File::create(&blank).unwrap()).unwrap();
        let rows = [
            ["City", "Amount", "Day", "Code"],
            ["Rome", "10", "2024-03-15", "5"],
            ["Berlin", "20", "2024-03-20", "a5"],
            ["rome", "30", "2024-04-01", "b"],
            ["", "40", "2025-03-15", "c"],
        ];
        let mut edits = vec![];
        for (r, row) in rows.iter().enumerate() {
            for (c, value) in row.iter().enumerate().filter(|v| !v.1.is_empty()) {
                let kind = match c {
                    _ if r == 0 => "text",
                    1 => "number",
                    2 => "date",
                    3 if r == 1 => "number",
                    _ => "text",
                };
                edits.push(json!({"row":r + 1,"column":c + 1,"kind":kind,"value":value}));
            }
        }
        let file = input(dir, "book.xlsx");
        edit::run(
            &blank,
            "blank.xlsx",
            &json!({"sheet":"Data","edits":edits}),
            Some(&file.path),
        )
        .unwrap();
        file
    }
    fn ask(w: &mut Window, file: &Input, kind: &str, p: Value) -> Value {
        w.run(kind, file, &p, None)
            .unwrap_or_else(|e| panic!("{kind} {p}: {e:?}"))
    }
    #[test]
    fn several_values_and_days_are_chosen_as_excel_does_it() {
        let dir = tempfile::tempdir().unwrap();
        let file = book(dir.path());
        let mut w = Window::default();
        // Empty rows below the table are shown too, but don't count.
        let mut rows = |filter: Value| {
            let query = json!({"filters":[filter]});
            ask(&mut w, &file, "table.view", json!({"sheet":"Data","query":query}))["usedRows"]
                .as_u64()
                .unwrap()
        };
        assert_eq!(rows(json!({"col":1,"op":"any","values":["ROME"]})), 2);
        assert_eq!(rows(json!({"col":1,"op":"any","values":["Berlin",""]})), 2);
        assert_eq!(rows(json!({"col":3,"op":"any","days":["2024-03"]})), 2);
        assert_eq!(rows(json!({"col":3,"op":"any","days":["2025","2024-04-01"]})), 2);
        let long: Vec<_> = (0..1001).map(|n| n.to_string()).collect();
        let query = json!({"filters":[{"col":1,"op":"any","values":long}]});
        assert!(w
            .run("table.view", &file, &json!({"sheet":"Data","query":query}), None)
            .is_err());
    }
    #[test]
    fn only_a_view_that_shows_the_same_rows_in_excel_goes_into_the_workbook() {
        let dir = tempfile::tempdir().unwrap();
        let file = book(dir.path());
        let mut w = Window::default();
        let config = json!({"rows":3,"columns":0,"values":2,"calc":"sum","period":"month"});
        let months = ask(&mut w, &file, "table.summary", json!({"sheet":"Data","config":config}));
        let first = &months["rows"][0];
        assert_eq!((&first["label"], &first["total"]), (&json!("2024-03"), &json!(30.0)));
        let mut say = |filters: Value, sort: Value| {
            let query = json!({"filters":filters,"sort":sort});
            ask(
                &mut w,
                &file,
                "table.view",
                json!({"sheet":"Data","say":true,"query":query}),
            )
        };
        let none = json!([]);
        let berlin = say(
            json!([{"col":1,"op":"equals","value":"Berlin"}]),
            json!([{"col":2,"desc":true}]),
        );
        assert_eq!(berlin["view"]["area"], json!([1, 1, 5, 4]));
        assert_eq!(
            berlin["view"]["filters"],
            json!([{"col":1,"op":"any","values":["Berlin"]}])
        );
        let day = say(json!([{"col":3,"op":"month","value":"2024-03"}]), none.clone());
        assert_eq!(
            day["view"]["filters"],
            json!([{"col":3,"op":"any","days":["2024-03"]}]),
            "{day}"
        );
        let both = json!([{"col":2,"op":"greater","value":"15"},{"col":2,"op":"less","value":"35"}]);
        assert_eq!(say(both.clone(), none.clone())["view"]["filters"], both);
        // Excel does not tell these two apart, and looks for a part of a text only in texts.
        for (filters, sort) in [
            (json!([{"col":1,"op":"equals","value":"Rome"}]), none.clone()),
            (json!([{"col":4,"op":"contains","value":"5"}]), none.clone()),
            (json!([{"col":1,"op":"duplicate"}]), none.clone()),
            (
                json!([{"col":1,"op":"filled"},{"col":1,"op":"any","values":["Berlin"]}]),
                none.clone(),
            ),
            (none.clone(), json!([{"col":4,"number":false}])),
            (none.clone(), json!([{"col":2,"number":false}])),
        ] {
            let said = say(filters.clone(), sort);
            assert!(
                said["view"].is_null() && said["why"].as_str().is_some_and(|w| !w.is_empty()),
                "{filters} {said}"
            );
        }
        let list = input(dir.path(), "list.csv");
        std::fs::write(&list.path, "City\nRome\n").unwrap();
        let query = json!({"filters":[{"col":1,"op":"filled"}]});
        let said = ask(
            &mut Window::default(),
            &list,
            "table.view",
            json!({"say":true,"query":query}),
        );
        assert_eq!(said["why"], "this kind of file has no place for views");
    }
    #[test]
    fn a_view_is_saved_while_it_is_shown_and_undone_without_a_trace() {
        let dir = tempfile::tempdir().unwrap();
        let file = book(dir.path());
        let mut w = Window::default();
        ask(
            &mut w,
            &file,
            "table.change",
            json!({"sheet":"Data","edits":[{"row":3,"column":2,"kind":"number","value":"25"}]}),
        );
        let query = json!({"filters":[{"col":2,"op":"greater","value":"22"}],"sort":[{"col":2,"desc":true}]});
        let view = ask(
            &mut w,
            &file,
            "table.view",
            json!({"sheet":"Data","say":true,"query":query}),
        )["view"]
            .clone();
        let step = json!({"op":"view","id":ID,"name":"Large","view":view});
        let change = json!({"sheet":"Data","query":query,"operation":"layout","step":step});
        assert_eq!(ask(&mut w, &file, "table.change", change)["reopen"], "Data");
        let open = json!({"sheet":"Data","query":query});
        let seen = ask(&mut w, &file, "table.open", open.clone());
        assert_eq!(seen["aside"]["views"]["list"][0]["name"], "Large");
        assert_eq!(seen["rows"], 4);
        let out = dir.path().join("saved.xlsx");
        w.run("table.save", &file, &open, Some(&out)).unwrap();
        let saved = Store::open(File::open(&out).unwrap(), "saved.xlsx", "Data", &Default::default()).unwrap();
        assert_eq!(saved.aside_summary(&[])["views"], seen["aside"]["views"]);
        // All rows are there in their own order, and nothing is hidden.
        assert_eq!(
            (saved.raw(2, 1), saved.raw(4, 1), saved.hidden_rows().len()),
            ("25", "40", 0)
        );
        ask(&mut w, &file, "table.history", json!({"sheet":"Data","act":"undo"}));
        let back = ask(&mut w, &file, "table.open", open);
        assert_eq!(back["aside"]["views"]["list"], json!([]));
    }
}
