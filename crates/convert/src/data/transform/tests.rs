use super::*;
use ff_core::DataSourceKind;

fn make_table(name: &str, headers: &[&str], rows: &[&[&str]]) -> DataTable {
    let headers: Vec<String> = headers.iter().map(|h| (*h).to_owned()).collect();
    let data_rows: Vec<DataRow> = rows
        .iter()
        .enumerate()
        .map(|(idx, r)| DataRow {
            source_row: idx + 2,
            cells: r.iter().map(|c| (*c).to_owned()).collect(),
            formulas: Vec::new(),
            doubtful: Vec::new(),
        })
        .collect();
    let columns = infer_columns(&headers, &data_rows, "ymd");
    DataTable {
        source_name: name.to_owned(),
        source_kind: DataSourceKind::Csv,
        sheet_name: None,
        available_sheets: Vec::new(),
        delimiter: Some(','),
        encoding: "utf-8".to_owned(),
        date_convention: "ymd".to_owned(),
        headers,
        columns,
        rows: data_rows,
        warnings: Vec::new(),
    }
}

#[test]
fn undoing_a_join_restores_exact_original_headers_rows_and_order() {
    let left = make_table(
        "orders.csv",
        &["id", "customer", "amount"],
        &[
            &["102", "Bina", "40.00"],
            &["101", "Asha", "12.50"],
            &["103", "Ciro", "99.95"],
        ],
    );
    let right = make_table(
        "payments.csv",
        &["id", "status", "amount"],
        &[&["101", "paid", "12.50"], &["104", "refunded", "5.00"]],
    );
    let original = left.clone();

    let mut history = TransformHistory::new(left);
    let joined = history
        .apply_step(
            TransformStep::Join {
                left_key: "id".into(),
                right_key: "id".into(),
                kind: JoinKind::Full,
                prefix: "pay_".into(),
            },
            Some(&right),
        )
        .unwrap();

    assert_eq!(
        joined.headers,
        vec!["id", "customer", "amount", "pay_id", "status", "pay_amount"]
    );
    assert_eq!(joined.rows.len(), 4);
    assert_eq!(joined.rows[3].cells, vec!["", "", "", "104", "refunded", "5.00"]);

    let undone = history.undo();
    assert!(undone.is_some());
    assert!(!history.can_undo());
    assert_eq!(history.current().headers, original.headers);
    assert_eq!(history.current().rows, original.rows);
    assert_eq!(history.current(), &original);
}

#[test]
fn stable_sort_supports_numeric_descending_and_preserves_ties() {
    let table = make_table(
        "scores.csv",
        &["name", "score"],
        &[
            &["first_10", "10"],
            &["two", "2"],
            &["second_10", "10.00"],
            &["negative", "-3.5"],
            &["blank", ""],
        ],
    );

    let asc = apply_transform(
        &table,
        &TransformStep::Sort {
            column: "score".into(),
            descending: false,
            numeric: true,
        },
        None,
    )
    .unwrap();
    let names_asc: Vec<&str> = asc.rows.iter().map(|r| r.cells[0].as_str()).collect();
    assert_eq!(names_asc, vec!["negative", "two", "first_10", "second_10", "blank"]);

    let desc = apply_transform(
        &table,
        &TransformStep::Sort {
            column: "score".into(),
            descending: true,
            numeric: true,
        },
        None,
    )
    .unwrap();
    let names_desc: Vec<&str> = desc.rows.iter().map(|r| r.cells[0].as_str()).collect();
    assert_eq!(names_desc, vec!["first_10", "second_10", "two", "negative", "blank"]);
}

#[test]
fn multi_filter_evaluates_all_ops_with_match_all_and_match_any() {
    let table = make_table(
        "items.csv",
        &["code", "label", "qty", "note"],
        &[
            &["INV-01", "Alpha Pro", "15", "urgent"],
            &["INV-02", "Beta", "5", ""],
            &["QUO-03", "Alpha Lite", "25", "review"],
            &["INV-04", "Gamma Pro", "8", "ok"],
        ],
    );

    let all_match = apply_transform(
        &table,
        &TransformStep::Filter {
            conditions: vec![
                FilterCondition {
                    column: "code".into(),
                    op: FilterOp::StartsWith,
                    value: "INV-".into(),
                },
                FilterCondition {
                    column: "label".into(),
                    op: FilterOp::EndsWith,
                    value: "Pro".into(),
                },
                FilterCondition {
                    column: "qty".into(),
                    op: FilterOp::GreaterThan,
                    value: "10".into(),
                },
                FilterCondition {
                    column: "note".into(),
                    op: FilterOp::NotEmpty,
                    value: String::new(),
                },
            ],
            match_all: true,
        },
        None,
    )
    .unwrap();
    assert_eq!(all_match.rows.len(), 1);
    assert_eq!(all_match.rows[0].cells[0], "INV-01");

    let any_match = apply_transform(
        &table,
        &TransformStep::Filter {
            conditions: vec![
                FilterCondition {
                    column: "note".into(),
                    op: FilterOp::Empty,
                    value: String::new(),
                },
                FilterCondition {
                    column: "label".into(),
                    op: FilterOp::Contains,
                    value: "Lite".into(),
                },
                FilterCondition {
                    column: "qty".into(),
                    op: FilterOp::LessThan,
                    value: "6".into(),
                },
            ],
            match_all: false,
        },
        None,
    )
    .unwrap();
    let codes: Vec<&str> = any_match.rows.iter().map(|r| r.cells[0].as_str()).collect();
    assert_eq!(codes, vec!["INV-02", "QUO-03"]);

    let eq_neq = apply_transform(
        &table,
        &TransformStep::Filter {
            conditions: vec![
                FilterCondition {
                    column: "code".into(),
                    op: FilterOp::NotEquals,
                    value: "INV-01".into(),
                },
                FilterCondition {
                    column: "qty".into(),
                    op: FilterOp::Equals,
                    value: "8".into(),
                },
            ],
            match_all: true,
        },
        None,
    )
    .unwrap();
    assert_eq!(eq_neq.rows.len(), 1);
    assert_eq!(eq_neq.rows[0].cells[0], "INV-04");
}

#[test]
fn duplicate_groups_and_removal_honor_keep_first_and_keep_last() {
    let table = make_table(
        "dups.csv",
        &["email", "version"],
        &[
            &["a@example.test", "1"],
            &["b@example.test", "1"],
            &["a@example.test", "2"],
            &["c@example.test", "1"],
            &["a@example.test", "3"],
        ],
    );

    let groups = find_duplicate_groups(&table, &["email".into()]).unwrap();
    assert_eq!(groups, vec![vec![0, 2, 4]]);

    let keep_first = apply_transform(
        &table,
        &TransformStep::RemoveDuplicates {
            columns: vec!["email".into()],
            keep_last: false,
        },
        None,
    )
    .unwrap();
    assert_eq!(
        keep_first
            .rows
            .iter()
            .map(|r| (r.cells[0].as_str(), r.cells[1].as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("a@example.test", "1"),
            ("b@example.test", "1"),
            ("c@example.test", "1")
        ]
    );

    let keep_last = apply_transform(
        &table,
        &TransformStep::RemoveDuplicates {
            columns: vec!["email".into()],
            keep_last: true,
        },
        None,
    )
    .unwrap();
    assert_eq!(
        keep_last
            .rows
            .iter()
            .map(|r| (r.cells[0].as_str(), r.cells[1].as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("b@example.test", "1"),
            ("c@example.test", "1"),
            ("a@example.test", "3")
        ]
    );
}

#[test]
fn split_and_merge_columns_preserve_data_cleanly() {
    let table = make_table(
        "people.csv",
        &["full_name", "city"],
        &[&["Ada Byron Lovelace", "London"], &["Grace", "New York"]],
    );

    let split = apply_transform(
        &table,
        &TransformStep::SplitColumn {
            column: "full_name".into(),
            delimiter: " ".into(),
            into: vec!["first".into(), "rest".into()],
        },
        None,
    )
    .unwrap();
    assert_eq!(split.headers, vec!["full_name", "city", "first", "rest"]);
    assert_eq!(split.rows[0].cells[2], "Ada");
    assert_eq!(split.rows[0].cells[3], "Byron Lovelace");
    assert_eq!(split.rows[1].cells[2], "Grace");
    assert_eq!(split.rows[1].cells[3], "");

    let merged = apply_transform(
        &split,
        &TransformStep::MergeColumns {
            columns: vec!["first".into(), "city".into()],
            separator: " - ".into(),
            into: "badge".into(),
        },
        None,
    )
    .unwrap();
    assert_eq!(merged.headers.last().map(String::as_str), Some("badge"));
    assert_eq!(merged.rows[0].cells[4], "Ada - London");
    assert_eq!(merged.rows[1].cells[4], "Grace - New York");
}

#[test]
fn find_replace_supports_literal_case_insensitive_and_bounded_regex() {
    let table = make_table(
        "notes.csv",
        &["ref", "note"],
        &[
            &["INV-001", "Order inv-001 paid"],
            &["INV-002", "Order INV-002 pending"],
        ],
    );

    let regex_res = apply_transform(
        &table,
        &TransformStep::FindReplace {
            column: Some("note".into()),
            find: r"inv-(\d+)".into(),
            replace: "REF#$1".into(),
            case_sensitive: false,
            regex: true,
        },
        None,
    )
    .unwrap();
    assert_eq!(regex_res.rows[0].cells[0], "INV-001");
    assert_eq!(regex_res.rows[0].cells[1], "Order REF#001 paid");
    assert_eq!(regex_res.rows[1].cells[1], "Order REF#002 pending");

    let all_cols = apply_transform(
        &table,
        &TransformStep::FindReplace {
            column: None,
            find: "inv".into(),
            replace: "$0_DOC".into(),
            case_sensitive: false,
            regex: false,
        },
        None,
    )
    .unwrap();
    assert_eq!(all_cols.rows[0].cells[0], "$0_DOC-001");
    assert_eq!(all_cols.rows[0].cells[1], "Order $0_DOC-001 paid");

    let invalid_regex = apply_transform(
        &table,
        &TransformStep::FindReplace {
            column: None,
            find: "[unclosed".into(),
            replace: "x".into(),
            case_sensitive: true,
            regex: true,
        },
        None,
    );
    assert!(invalid_regex.is_err());
}

#[test]
fn normalize_date_converts_conventions_and_flags_unparseable_cells() {
    let table = make_table(
        "dates.csv",
        &["id", "when"],
        &[
            &["1", "14/03/2025"],
            &["2", "2025-04-01T12:00:00Z"],
            &["3", "31/02/2025"],
            &["4", "not-a-date"],
            &["5", ""],
        ],
    );

    let out = apply_transform(
        &table,
        &TransformStep::NormalizeDate {
            column: "when".into(),
            input_convention: "dmy".into(),
        },
        None,
    )
    .unwrap();

    assert_eq!(out.rows[0].cells[1], "2025-03-14");
    assert!(out.rows[0].doubtful.is_empty());
    assert_eq!(out.rows[1].cells[1], "2025-04-01");
    assert!(out.rows[1].doubtful.is_empty());
    assert_eq!(out.rows[2].cells[1], "31/02/2025");
    assert_eq!(out.rows[2].doubtful, vec![1]);
    assert_eq!(out.rows[3].cells[1], "not-a-date");
    assert_eq!(out.rows[3].doubtful, vec![1]);
    assert_eq!(out.rows[4].cells[1], "");
    assert!(out.rows[4].doubtful.is_empty());
    assert!(out.warnings.iter().any(|w| w.code == "date_normalize_unparseable"));
}

#[test]
fn normalize_date_respects_day_first_cells_and_updates_table_metadata() {
    let mut table = make_table(
        "dates.csv",
        &["id", "when"],
        &[&["1", "25/04/2026"], &["2", "03/04/2026"]],
    );
    table.date_convention = "dmy".into();
    let out = apply_transform(
        &table,
        &TransformStep::NormalizeDate {
            column: "when".into(),
            input_convention: "dmy".into(),
        },
        None,
    )
    .unwrap();
    assert_eq!(out.rows[0].cells[1], "2026-04-25");
    assert_eq!(out.rows[1].cells[1], "2026-04-03");
    assert!(out.rows.iter().all(|r| r.doubtful.is_empty()));
    assert_eq!(out.date_convention, "ymd");
    assert_eq!(out.columns[1].inferred, DataCellType::Date);
    assert!(out.warnings.is_empty());
}

#[test]
fn normalize_date_does_not_guess_ambiguous_or_strict_invalid_dates() {
    let table = make_table(
        "dates.csv",
        &["id", "when"],
        &[&["1", "03/04/2026"], &["2", "25/04/2026"], &["3", "31/02/2026"]],
    );

    let auto = apply_transform(
        &table,
        &TransformStep::NormalizeDate {
            column: "when".into(),
            input_convention: "auto".into(),
        },
        None,
    )
    .unwrap();
    assert_eq!(auto.rows[0].cells[1], "03/04/2026");
    assert_eq!(auto.rows[0].doubtful, vec![1]);
    assert_eq!(auto.rows[1].cells[1], "2026-04-25");
    assert!(auto.rows[1].doubtful.is_empty());
    assert_eq!(auto.rows[2].cells[1], "31/02/2026");
    assert_eq!(auto.rows[2].doubtful, vec![1]);
    let auto_note = auto
        .warnings
        .iter()
        .find(|w| w.code == "date_normalize_unparseable")
        .unwrap();
    assert!(auto_note.detail.starts_with("2 cell(s)"), "{}", auto_note.detail);

    let strict = apply_transform(
        &table,
        &TransformStep::NormalizeDate {
            column: "when".into(),
            input_convention: "ymd".into(),
        },
        None,
    )
    .unwrap();
    assert_eq!(strict.rows[0].cells[1], "03/04/2026");
    assert_eq!(strict.rows[1].cells[1], "25/04/2026");
    assert_eq!(strict.rows[2].cells[1], "31/02/2026");
    assert!(strict.rows.iter().all(|r| r.doubtful == vec![1]));
    let strict_note = strict
        .warnings
        .iter()
        .find(|w| w.code == "date_normalize_unparseable")
        .unwrap();
    assert!(strict_note.detail.starts_with("3 cell(s)"), "{}", strict_note.detail);
}

#[test]
fn normalize_phone_strips_formatting_and_applies_country_code() {
    let table = make_table(
        "contacts.csv",
        &["name", "phone"],
        &[
            &["A", "(07700) 900-123"],
            &["B", "+1 (415) 555-0199"],
            &["C", "0049 30 123456"],
            &["D", "call-desk"],
        ],
    );

    let out = apply_transform(
        &table,
        &TransformStep::NormalizePhone {
            column: "phone".into(),
            default_country_code: "+44".into(),
        },
        None,
    )
    .unwrap();

    assert_eq!(out.rows[0].cells[1], "+447700900123");
    assert_eq!(out.rows[1].cells[1], "+14155550199");
    assert_eq!(out.rows[2].cells[1], "+4930123456");
    assert_eq!(out.rows[3].cells[1], "call-desk");
    assert_eq!(out.rows[3].doubtful, vec![1]);
    assert!(out.warnings.iter().any(|w| w.code == "phone_normalize_invalid"));
}

#[test]
fn join_variants_and_append_align_columns_and_preserve_source_rows() {
    let left = make_table("left.csv", &["id", "val"], &[&["1", "L1"], &["2", "L2"]]);
    let right = make_table(
        "right.csv",
        &["id", "val", "extra"],
        &[&["2", "R2", "X"], &["3", "R3", "Y"]],
    );

    let inner = apply_transform(
        &left,
        &TransformStep::Join {
            left_key: "id".into(),
            right_key: "id".into(),
            kind: JoinKind::Inner,
            prefix: "r_".into(),
        },
        Some(&right),
    )
    .unwrap();
    assert_eq!(inner.headers, vec!["id", "val", "r_id", "r_val", "extra"]);
    assert_eq!(inner.rows.len(), 1);
    assert_eq!(inner.rows[0].cells, vec!["2", "L2", "2", "R2", "X"]);

    let left_join = apply_transform(
        &left,
        &TransformStep::Join {
            left_key: "id".into(),
            right_key: "id".into(),
            kind: JoinKind::Left,
            prefix: "r_".into(),
        },
        Some(&right),
    )
    .unwrap();
    assert_eq!(left_join.rows.len(), 2);
    assert_eq!(left_join.rows[0].cells, vec!["1", "L1", "", "", ""]);

    let appended = apply_transform(&left, &TransformStep::Append, Some(&right)).unwrap();
    assert_eq!(appended.headers, vec!["id", "val", "extra"]);
    assert_eq!(appended.rows.len(), 4);
    assert_eq!(appended.rows[0].cells, vec!["1", "L1", ""]);
    assert_eq!(appended.rows[0].source_row, 2);
    assert_eq!(appended.rows[2].cells, vec!["2", "R2", "X"]);
    assert_eq!(appended.rows[2].source_row, 2);
    assert_eq!(appended.rows[3].cells, vec!["3", "R3", "Y"]);
    assert_eq!(appended.rows[3].source_row, 3);
}

#[test]
fn preview_step_reports_affected_rows_and_samples() {
    let table = make_table("p.csv", &["k", "v"], &[&["a", "1"], &["b", "2"], &["a", "3"]]);
    let preview = preview_step(
        &table,
        &TransformStep::RemoveDuplicates {
            columns: vec!["k".into()],
            keep_last: false,
        },
        None,
    )
    .unwrap();
    assert_eq!(preview.step_name, "Remove duplicates");
    assert_eq!(preview.rows_before, 3);
    assert_eq!(preview.rows_after, 2);
    assert_eq!(preview.affected_rows, 1);
    assert_eq!(preview.sample_changes.len(), 1);
    assert_eq!(preview.sample_changes[0].0, 4);
}

#[test]
fn page_rows_slices_fifty_thousand_row_table_safely() {
    let headers = vec!["id".to_owned(), "value".to_owned()];
    let rows: Vec<DataRow> = (0..50_000)
        .map(|i| DataRow {
            source_row: i + 2,
            cells: vec![format!("{i:06}"), format!("{}", i * 3)],
            formulas: Vec::new(),
            doubtful: Vec::new(),
        })
        .collect();
    let table = DataTable {
        source_name: "big.csv".to_owned(),
        source_kind: DataSourceKind::Csv,
        sheet_name: None,
        available_sheets: Vec::new(),
        delimiter: Some(','),
        encoding: "utf-8".to_owned(),
        date_convention: "ymd".to_owned(),
        columns: Vec::new(),
        headers,
        rows,
        warnings: Vec::new(),
    };

    let (first_page, total) = page_rows(&table, 0, 100);
    assert_eq!(total, 50_000);
    assert_eq!(first_page.len(), 100);
    assert_eq!(first_page[0].cells[0], "000000");
    assert_eq!(first_page[99].cells[0], "000099");

    let (tail_page, total_tail) = page_rows(&table, 49_950, 100);
    assert_eq!(total_tail, 50_000);
    assert_eq!(tail_page.len(), 50);
    assert_eq!(tail_page[0].cells[0], "049950");
    assert_eq!(tail_page[49].cells[0], "049999");

    let (past_end, total_end) = page_rows(&table, 100_000, 100);
    assert_eq!(total_end, 50_000);
    assert!(past_end.is_empty());

    let (overflow, _) = page_rows(&table, 49_999, usize::MAX);
    assert_eq!(overflow.len(), 1);
    assert_eq!(overflow[0].source_row, 50_001);
}

#[test]
fn numeric_sort_and_filter_interpret_unambiguous_thousands_and_never_guess_ambiguous_commas() {
    let table = make_table(
        "amounts.csv",
        &["name", "amount"],
        &[
            &["thousands", "1,234.50"],
            &["hundreds", "999.99"],
            &["two_thousand", "2,000.00"],
            &["small", "13.734"],
            &["ambiguous", "13,734"],
        ],
    );
    let sorted = apply_transform(
        &table,
        &TransformStep::Sort {
            column: "amount".into(),
            descending: false,
            numeric: true,
        },
        None,
    )
    .unwrap();
    let names: Vec<&str> = sorted.rows.iter().map(|r| r.cells[0].as_str()).collect();
    // 13,734 could mean 13734 or 13.734, so it is not placed as a number.
    assert_eq!(
        names,
        vec!["small", "hundreds", "thousands", "two_thousand", "ambiguous"]
    );

    let filtered = apply_transform(
        &table,
        &TransformStep::Filter {
            conditions: vec![FilterCondition {
                column: "amount".into(),
                op: FilterOp::GreaterThan,
                value: "1,000.00".into(),
            }],
            match_all: true,
        },
        None,
    )
    .unwrap();
    let filtered_names: Vec<&str> = filtered.rows.iter().map(|r| r.cells[0].as_str()).collect();
    assert!(filtered_names.contains(&"thousands"));
    assert!(filtered_names.contains(&"two_thousand"));
    assert!(!filtered_names.contains(&"hundreds"));
    assert!(!filtered_names.contains(&"small"));

    let above = apply_transform(
        &table,
        &TransformStep::Filter {
            conditions: vec![FilterCondition {
                column: "amount".into(),
                op: FilterOp::GreaterThan,
                value: "13.5".into(),
            }],
            match_all: true,
        },
        None,
    )
    .unwrap();
    let above_names: Vec<&str> = above.rows.iter().map(|r| r.cells[0].as_str()).collect();
    assert!(above_names.contains(&"small"));
    assert!(!above_names.contains(&"ambiguous"));
}

#[test]
fn numeric_operations_preserve_large_precise_decimals() {
    let table = make_table(
        "large.csv",
        &["name", "amount"],
        &[
            &["large", "12345678901234567890.123456"],
            &["slightly_less", "12345678901234567890.123455"],
            &["identifier", "9007199254740993"],
        ],
    );
    let sorted = apply_transform(
        &table,
        &TransformStep::Sort {
            column: "amount".into(),
            descending: false,
            numeric: true,
        },
        None,
    )
    .unwrap();
    let names: Vec<&str> = sorted.rows.iter().map(|r| r.cells[0].as_str()).collect();
    assert_eq!(names, vec!["identifier", "slightly_less", "large"]);

    let filtered = apply_transform(
        &table,
        &TransformStep::Filter {
            conditions: vec![FilterCondition {
                column: "amount".into(),
                op: FilterOp::GreaterThan,
                value: "12345678901234567890.123455".into(),
            }],
            match_all: true,
        },
        None,
    )
    .unwrap();
    let names: Vec<&str> = filtered.rows.iter().map(|r| r.cells[0].as_str()).collect();
    assert_eq!(names, vec!["large"]);
}
