//! A workbook that is calculated only when a person asks for it. Until then a formula shows what it showed before.
use super::*;
use ff_core::SheetCell;
use std::collections::HashMap;

type Key = (usize, usize);
#[derive(Default)]
pub(super) struct Held {
    /// What the formulas of each sheet show, by their row and column in the file.
    sheets: HashMap<String, HashMap<Key, SheetCell>>,
    /// Sheets that are calculated when they are opened next.
    due: HashSet<String>,
    /// How many formulas of the open sheet show an older result.
    pub waiting: usize,
}
impl Held {
    /// Every sheet is calculated again: the open one now, and the others once they are opened.
    pub fn calculate(&mut self, s: &mut Store) {
        self.due = s.summary().sheets.iter().map(|i| i.name.clone()).collect();
        self.keep(s, false);
    }
    /// Called when the cells of a sheet were calculated. Puts the older results back unless the sheet is `fresh`.
    pub fn keep(&mut self, s: &mut Store, fresh: bool) {
        let name = s.source_name().to_owned();
        let before = self.sheets.remove(&name).unwrap_or_default();
        let fresh = self.due.remove(&name) || fresh;
        self.waiting = 0;
        if !s.manual() {
            return;
        }
        let mut cells = s.changes(HashMap::new());
        let mut held = HashMap::new();
        for (&(row, col), cell) in cells.iter_mut().filter(|(_, c)| c.formula.is_some()) {
            let at = (s.source_row(row), col + 1);
            // A formula that is new or was just typed has no older result. The cells of an array belong together.
            let older = before.get(&at).cloned().or_else(|| {
                let own = s.details(row, col);
                (!own.doubtful).then_some(own)
            });
            let older = older.filter(|o| !fresh && o.formula == cell.formula && !s.spill_ends.contains_key(&at));
            if let Some(o) = older.filter(|o| o.kind != cell.kind || o.raw != cell.raw) {
                (cell.kind, cell.raw, cell.text) = (o.kind, o.raw, o.text);
                cell.doubtful = true;
                self.waiting += 1;
            }
            held.insert(at, cell.clone());
        }
        s.changes(cells);
        self.sheets.insert(name, held);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use ff_convert::workbook::{edit, save};

    struct Trial {
        dir: tempfile::TempDir,
        file: Input,
        window: Window,
    }
    impl Trial {
        /// One in A1, and a formula in B1 that adds one to it. The second sheet is the same.
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let blank = dir.path().join("blank.xlsx");
            save::blank(File::create(&blank).unwrap()).unwrap();
            let path = dir.path().join("book.xlsx");
            let edits = json!([{"row":1,"column":1,"kind":"number","value":"1"},
                {"row":1,"column":2,"kind":"formula","value":"=A1+1"}]);
            let first = dir.path().join("first.xlsx");
            edit::run(
                &blank,
                "blank.xlsx",
                &json!({"sheet":"Data","edits":edits}),
                Some(&first),
            )
            .unwrap();
            let add = json!({"sheet":"Data","edits":[],"steps":[{"op":"addSheet","name":"Other"}]});
            edit::run(&first, "first.xlsx", &add, Some(&path)).unwrap();
            let file = Input {
                path,
                name: "book.xlsx".into(),
                ..Default::default()
            };
            let mut trial = Self {
                dir,
                file,
                window: Window::default(),
            };
            trial.ask("table.open", json!({"sheet":"Other"}));
            trial.put("Other", 1, 1, "number", "1");
            trial.put("Other", 1, 2, "formula", "=A1+1");
            trial
        }
        fn ask(&mut self, kind: &str, p: Value) -> Value {
            self.window
                .run(kind, &self.file, &p, None)
                .unwrap_or_else(|e| panic!("{kind} {p}: {e:?}"))
        }
        fn put(&mut self, sheet: &str, row: usize, column: usize, kind: &str, value: &str) -> Value {
            let edits = json!([{"row":row,"column":column,"kind":kind,"value":value}]);
            self.ask("table.change", json!({"sheet":sheet,"edits":edits}))
        }
        fn mode(&mut self, manual: bool) -> Value {
            let step = json!({"op":"calcMode","manual":manual});
            self.ask("table.change", json!({"sheet":"Data","operation":"layout","step":step}))
        }
        /// What a cell shows, and whether it waits.
        fn cell(&mut self, sheet: &str, row: usize, column: usize) -> (String, bool) {
            let cell = self.ask("table.cell", json!({"sheet":sheet,"row":row,"column":column}))["cell"].clone();
            (
                cell["text"].as_str().unwrap().into(),
                cell["doubtful"].as_bool().unwrap(),
            )
        }
        fn save(&mut self, name: &str) -> Store {
            let out = self.dir.path().join(name);
            let p = json!({"sheet":"Data"});
            self.window.run("table.save", &self.file, &p, Some(&out)).unwrap();
            Store::open(File::open(out).unwrap(), name, "Data", &Default::default()).unwrap()
        }
    }
    fn shows(text: &str, waits: bool) -> (String, bool) {
        (text.into(), waits)
    }
    #[test]
    fn a_formula_waits_until_a_person_calculates_the_workbook() {
        let mut t = Trial::new();
        t.ask("table.open", json!({"sheet":"Data"}));
        t.mode(true);
        assert_eq!(t.ask("table.open", json!({"sheet":"Data"}))["aside"]["manual"], true);
        assert_eq!(t.cell("Data", 1, 2), shows("2", false));
        assert_eq!(t.put("Data", 1, 1, "number", "5")["waiting"], 1);
        assert_eq!(t.cell("Data", 1, 2), shows("2", true));
        assert_eq!(t.put("Data", 1, 1, "number", "7")["waiting"], 1);
        assert_eq!(t.cell("Data", 1, 2), shows("2", true));
        assert_eq!(t.put("Other", 1, 1, "number", "3")["waiting"], 1);
        assert_eq!(t.cell("Other", 1, 2), shows("2", true));
        assert_eq!(t.cell("Data", 1, 2), shows("2", true));
        // A new formula is calculated once, with the numbers of now.
        t.put("Data", 1, 3, "formula", "=A1*10");
        assert_eq!(t.cell("Data", 1, 3), shows("70", false));
        let state = t.ask("table.change", json!({"sheet":"Data","operation":"calculate"}));
        assert_eq!((&state["waiting"], &state["canUndo"]), (&json!(0), &json!(true)));
        assert_eq!(t.cell("Data", 1, 2), shows("8", false));
        assert_eq!(t.cell("Other", 1, 2), shows("4", false));
        // The next change waits again, and shows what was calculated last.
        t.put("Data", 1, 1, "number", "2");
        assert_eq!(t.cell("Data", 1, 2), shows("8", true));
        assert_eq!(t.cell("Data", 1, 3), shows("70", true));
        assert_eq!(t.cell("Other", 1, 2), shows("4", false));
    }
    #[test]
    fn a_saved_copy_has_new_results_and_keeps_how_it_is_calculated() {
        let mut t = Trial::new();
        t.ask("table.open", json!({"sheet":"Data"}));
        t.mode(true);
        t.put("Data", 1, 1, "number", "5");
        let saved = t.save("manual.xlsx");
        assert!(saved.manual());
        assert_eq!(saved.value(0, 1), "6");
        t.mode(false);
        assert_eq!(t.ask("table.open", json!({"sheet":"Data"}))["aside"]["manual"], false);
        assert_eq!(t.cell("Data", 1, 2), shows("6", false));
        assert_eq!(t.put("Data", 1, 1, "number", "8")["waiting"], 0);
        assert_eq!(t.cell("Data", 1, 2), shows("9", false));
        assert!(!t.save("auto.xlsx").manual());
    }
    #[test]
    fn undo_and_moved_cells_never_show_a_result_of_another_place() {
        let mut t = Trial::new();
        t.ask("table.open", json!({"sheet":"Data"}));
        t.mode(true);
        t.put("Data", 1, 1, "number", "5");
        t.ask("table.history", json!({"sheet":"Data","act":"undo"}));
        assert_eq!(t.cell("Data", 1, 2), shows("2", false));
        t.ask("table.history", json!({"sheet":"Data","act":"redo"}));
        assert_eq!(t.cell("Data", 1, 2), shows("2", true));
        let step = json!({"op":"insertRow","at":1});
        t.ask("table.change", json!({"sheet":"Data","operation":"layout","step":step}));
        assert_eq!(t.cell("Data", 2, 2), shows("6", false));
    }
}
