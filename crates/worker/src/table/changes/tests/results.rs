//! Results that were calculated for formulas of a large workbook, after the cells they count on have changed.
use super::*;

/// A running total without a saved result on each row, in a file that is too large to be read as a whole.
fn totals(count: usize) -> Vec<u8> {
    let next = |r: usize| {
        format!(
            r#"<row r="{r}"><c r="A{r}"><v>1</v></c><c r="B{r}"><f>B{}+A{r}</f></c></row>"#,
            r - 1
        )
    };
    let rows: String = (2..=count).map(next).collect();
    let first = r#"<row r="1"><c r="A1"><v>1</v></c><c r="B1"><f>A1</f></c></row>"#;
    let much = " ".repeat(33 << 20);
    made_sheets(
        format!("<sheetData>{first}{rows}</sheetData>"),
        &format!("<sheetData>{much}</sheetData>"),
        "",
    )
}

#[test]
fn a_result_that_was_made_on_opening_never_stays_in_the_copy_after_a_change_it_counts_on() {
    for (count, sure) in [(100, true), (10_050, false)] {
        let dir = tempfile::tempdir().unwrap();
        let (file, mut s) = shown_book(dir.path(), Some(totals(count)));
        let cell = |s: &mut Window, row: usize| {
            let p = json!({"row":row,"column":2});
            s.run("table.cell", &file, &p, None).unwrap()
        };
        let before = cell(&mut s, 40);
        assert_eq!(
            (&before["cell"]["raw"], &before["cell"]["doubtful"]),
            (&json!("40"), &json!(false))
        );
        let edit = json!({"edits":[{"row":2,"column":1,"kind":"number","value":"1001"}]});
        s.run("table.change", &file, &edit, None).unwrap();
        let after = cell(&mut s, 40);
        assert_eq!(after["made"], true);
        if sure {
            assert_eq!(
                (&after["cell"]["raw"], &after["cell"]["doubtful"]),
                (&json!("1040"), &json!(false))
            );
        } else {
            assert_eq!(after["cell"]["doubtful"], true, "{count}");
        }
        let out = dir.path().join("copy.xlsx");
        s.run("table.save", &file, &json!({}), Some(&out)).unwrap();
        let copy = Store::open(File::open(&out).unwrap(), "copy.xlsx", "", &Default::default()).unwrap();
        // Either way the copy opens with the right result. Only a sure one is written.
        assert_eq!((copy.raw(39, 1), copy.solved_here(39, 1)), ("1040", !sure), "{count}");
        // Without the change the results are right again.
        s.run("table.history", &file, &json!({"act":"undo"}), None).unwrap();
        let back = cell(&mut s, 40);
        assert_eq!(
            (&back["cell"]["raw"], &back["cell"]["doubtful"]),
            (&json!("40"), &json!(false))
        );
    }
}
