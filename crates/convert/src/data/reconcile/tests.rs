use super::*;
use crate::data::import::import_bytes;
use ff_core::DataImportOptions;

fn import_csv(csv: &str, name: &str) -> DataTable {
    import_bytes(
        csv.as_bytes(),
        name,
        &DataImportOptions {
            has_header: true,
            ..Default::default()
        },
    )
    .unwrap()
}

fn base_options() -> ReconcileOptions {
    ReconcileOptions {
        version: 1,
        mappings: vec![
            ColumnMapping {
                left: "id".into(),
                right: "id".into(),
                is_key: true,
                is_amount: false,
                is_date: false,
                is_currency: false,
                is_phone: false,
            },
            ColumnMapping {
                left: "amount".into(),
                right: "amount".into(),
                is_key: false,
                is_amount: true,
                is_date: false,
                is_currency: false,
                is_phone: false,
            },
        ],
        default_currency: Some("USD".into()),
        ..Default::default()
    }
}

#[test]
fn d02_mandatory_fixture_exact_tolerance_and_blank_keys() {
    let left_csv = "id,amount\n001,10.00\n002,20.00\n003,30.00\n004,40.00\n004,41.00\n";
    let right_csv = "id,amount\n001,10.00\n002,20.01\n005,50.00\n004,40.00\n";
    let left = import_csv(left_csv, "left.csv");
    let right = import_csv(right_csv, "right.csv");

    // Exact mode.
    let exact = reconcile(&left, &right, &base_options()).unwrap();
    assert_eq!(exact.summary.left_total_rows, 5);
    assert_eq!(exact.summary.right_total_rows, 4);
    assert_eq!(exact.summary.left_accounted_rows, 5);
    assert_eq!(exact.summary.right_accounted_rows, 4);
    assert_eq!(exact.summary.matched, 1);
    assert_eq!(exact.summary.changed, 1);
    assert_eq!(exact.summary.left_only, 1);
    assert_eq!(exact.summary.right_only, 1);
    assert_eq!(exact.summary.ambiguous_groups, 1);
    assert_eq!(exact.summary.ambiguous_left_rows, 2);
    assert_eq!(exact.summary.ambiguous_right_rows, 1);
    assert_eq!(exact.summary.invalid_left_rows, 0);
    assert_eq!(exact.summary.invalid_right_rows, 0);

    let changed = exact.entries.iter().find(|e| e.status == MatchStatus::Changed).unwrap();
    assert_eq!(changed.key_values, vec!["002"]);
    assert_eq!(changed.diffs[0].delta.as_deref(), Some("0.01"));

    let amb = exact
        .entries
        .iter()
        .find(|e| e.status == MatchStatus::Ambiguous)
        .unwrap();
    assert_eq!(amb.key_values, vec!["004"]);
    assert_eq!(amb.left_rows.len(), 2);
    assert_eq!(amb.right_rows.len(), 1);

    assert_eq!(exact.summary.currency_totals.len(), 1);
    let usd = &exact.summary.currency_totals[0];
    assert_eq!(usd.currency, "USD");
    assert_eq!(usd.left_total, "141.00");
    assert_eq!(usd.right_total, "120.01");
    assert_eq!(usd.difference, "-20.99");

    // With inclusive tolerance 0.01: ONLY 002 moves to matched; 004 stays ambiguous.
    let mut tol_opts = base_options();
    tol_opts.amount_tolerance = Some("0.01".into());
    let with_tol = reconcile(&left, &right, &tol_opts).unwrap();
    assert_eq!(with_tol.summary.matched, 2);
    assert_eq!(with_tol.summary.changed, 0);
    assert_eq!(with_tol.summary.left_only, 1);
    assert_eq!(with_tol.summary.right_only, 1);
    assert_eq!(with_tol.summary.ambiguous_groups, 1);
    assert_eq!(with_tol.summary.ambiguous_left_rows, 2);
    assert_eq!(with_tol.summary.ambiguous_right_rows, 1);

    // Blank keys are never paired and are classified as Invalid.
    let left_blank = import_csv("id,amount\n,5.00\n001,10.00\n", "left_blank.csv");
    let right_blank = import_csv("id,amount\n,5.00\n001,10.00\n", "right_blank.csv");
    let blank_report = reconcile(&left_blank, &right_blank, &base_options()).unwrap();
    assert_eq!(blank_report.summary.matched, 1);
    assert_eq!(blank_report.summary.invalid_left_rows, 1);
    assert_eq!(blank_report.summary.invalid_right_rows, 1);
    assert_eq!(blank_report.summary.left_accounted_rows, 2);
    assert_eq!(blank_report.summary.right_accounted_rows, 2);
    assert!(blank_report
        .entries
        .iter()
        .filter(|e| e.status == MatchStatus::Invalid)
        .all(|e| e.reason == "Missing key value"));
}

#[test]
fn repeat_on_reordered_columns_succeeds_and_missing_header_fails_clearly() {
    let left = import_csv("id,amount\n001,10.00\n002,20.00\n", "left.csv");
    let right_reordered = import_csv("amount,id\n10.00,001\n20.00,002\n", "right.csv");
    let report = reconcile(&left, &right_reordered, &base_options()).unwrap();
    assert_eq!(report.summary.matched, 2);
    assert_eq!(report.summary.changed, 0);

    let right_missing = import_csv("id,total\n001,10.00\n", "right_missing.csv");
    let err = reconcile(&left, &right_missing, &base_options()).unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("amount"), "expected missing column name in error: {msg}");
}

#[test]
fn explicit_normalization_options_for_dates_phones_case_and_currency() {
    let left = import_csv(
        "id,day,phone,currency,amount\n  abc ,2025-03-01,01711-000111,USD,100.00\n",
        "l.csv",
    );
    let right = import_csv(
        "id,day,phone,currency,amount\nABC,2025-03-03,+8801711000111,USD,100.01\n",
        "r.csv",
    );
    let mappings = vec![
        ColumnMapping {
            left: "id".into(),
            right: "id".into(),
            is_key: true,
            is_amount: false,
            is_date: false,
            is_currency: false,
            is_phone: false,
        },
        ColumnMapping {
            left: "day".into(),
            right: "day".into(),
            is_key: false,
            is_amount: false,
            is_date: true,
            is_currency: false,
            is_phone: false,
        },
        ColumnMapping {
            left: "phone".into(),
            right: "phone".into(),
            is_key: false,
            is_amount: false,
            is_date: false,
            is_currency: false,
            is_phone: true,
        },
        ColumnMapping {
            left: "currency".into(),
            right: "currency".into(),
            is_key: false,
            is_amount: false,
            is_date: false,
            is_currency: true,
            is_phone: false,
        },
        ColumnMapping {
            left: "amount".into(),
            right: "amount".into(),
            is_key: false,
            is_amount: true,
            is_date: false,
            is_currency: false,
            is_phone: false,
        },
    ];

    // Exact mode does not match padded/case-differing keys.
    let strict = reconcile(
        &left,
        &right,
        &ReconcileOptions {
            version: 1,
            mappings: mappings.clone(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(strict.summary.matched, 0);
    assert_eq!(strict.summary.left_only, 1);
    assert_eq!(strict.summary.right_only, 1);

    // Explicit flags allow trim, case-insensitive keys, 2-day window, phone normalization, and 0.01 tolerance.
    let relaxed = reconcile(
        &left,
        &right,
        &ReconcileOptions {
            version: 1,
            mappings,
            trim: true,
            ignore_case: true,
            normalize_phone: true,
            default_country_code: Some("+880".into()),
            date_window_days: Some(2),
            amount_tolerance: Some("0.01".into()),
            default_currency: None,
            require_matching_currency: true,
        },
    )
    .unwrap();
    assert_eq!(relaxed.summary.matched, 1);
    assert_eq!(relaxed.summary.changed, 0);
}

fn compare(left: &str, right: &str) -> ReconcileReport {
    reconcile(
        &import_csv(left, "left.csv"),
        &import_csv(right, "right.csv"),
        &ReconcileOptions {
            default_currency: None,
            ..base_options()
        },
    )
    .unwrap()
}

fn warned<'a>(report: &'a ReconcileReport, code: &str) -> Option<&'a str> {
    let found = report.warnings.iter().find(|w| w.code == code)?;
    Some(found.detail.as_str())
}

#[test]
fn columns_that_share_a_name_are_numbered_and_each_one_is_compared() {
    let left = import_csv("id,amount,amount\n001,10,99\n", "left.csv");
    assert_eq!(left.headers, ["id", "amount", "amount (2)"]);
    let right = import_csv("id,amount,amount\n001,10,10\n", "right.csv");
    let mut options = base_options();
    let third = ColumnMapping {
        left: "amount (2)".into(),
        right: "amount (2)".into(),
        ..options.mappings[1].clone()
    };
    options.mappings.push(third);
    let report = reconcile(&left, &right, &options).unwrap();
    assert_eq!(report.summary.changed, 1);
    assert_eq!(report.entries[0].left_values[0]["amount"], "10");
    assert_eq!(report.entries[0].left_values[0]["amount (2)"], "99");

    let pasted = crate::data::import_clipboard_cells("a\ta\ta (2)\n1\t2\t3\n").unwrap();
    assert_eq!(pasted.headers, ["a", "a (3)", "a (2)"]);
    assert!(pasted.warnings.iter().any(|w| w.code == "duplicate_headers"));
}

#[test]
fn amounts_with_separators_signs_and_brackets_are_read_and_the_reading_is_said() {
    let report = compare(
        "id,amount\na,\"2,300.00\"\nb,$250\nc,(40.00)\nd,\"1,234,567\"\n",
        "id,amount\na,2300\nb,250.00\nc,-40\nd,1234567\n",
    );
    assert_eq!(report.summary.matched, 4);
    let total = &report.summary.currency_totals[0];
    assert_eq!(total.left_total, "1237077.00");
    assert_eq!(total.right_total, "1237077.00");
    assert!(warned(&report, "assumed_number_format").unwrap().contains("2,300.00"));
    assert!(warned(&report, "unreadable_amounts").is_none());

    let plain = compare("id,amount\na,10.50\n", "id,amount\na,10.50\n");
    assert!(warned(&plain, "assumed_number_format").is_none());
}

#[test]
fn dotted_thousands_are_not_silently_reported_as_decimals() {
    let csv = "id,amount\na,1.234\nb,2.500\n";
    let report = compare(csv, csv);
    assert!(warned(&report, "possible_thousands_separator")
        .unwrap()
        .contains("left"));
    assert_eq!(report.summary.currency_totals[0].left_total, "3.734");
}

#[test]
fn an_amount_that_could_mean_two_numbers_is_left_out_and_named() {
    let report = compare(
        "id,amount\na,\"2,300\"\nb,\"12,50\"\nc,\"2.300,00\"\nd,5\n",
        "id,amount\na,2300\nb,12.50\nc,2300\nd,5\n",
    );
    assert_eq!(report.summary.matched, 1);
    assert_eq!(report.summary.changed, 3);
    assert_eq!(report.summary.currency_totals[0].left_total, "5.00");
    let said = warned(&report, "unreadable_amounts").unwrap();
    assert!(said.starts_with("3 amounts"), "{said}");
    assert!(said.contains("left row 2"), "{said}");
}

#[test]
fn amounts_in_different_currency_signs_are_not_equal_or_added_together() {
    let report = compare("id,amount\na,$250\n", "id,amount\na,€250\n");
    assert_eq!(report.summary.changed, 1);
    let by: Vec<&str> = report
        .summary
        .currency_totals
        .iter()
        .map(|t| t.currency.as_str())
        .collect();
    assert_eq!(by, ["$", "EUR"]);
}

fn buckets(report: &ReconcileReport) -> Vec<(&str, &str, &str)> {
    report
        .summary
        .currency_totals
        .iter()
        .map(|t| (t.currency.as_str(), t.left_total.as_str(), t.right_total.as_str()))
        .collect()
}

#[test]
fn amounts_written_with_a_currency_code_are_read() {
    let report = compare(
        "id,amount\na,USD 250\nb,250 USD\nc,-USD 40\nd,USD1500\ne,\"(USD 2,000.50)\"\nf,(40) USD\n",
        "id,amount\na,250\nb,USD 250\nc,-40\nd,1500 USD\ne,-2000.50\nf,USD -40\n",
    );
    assert_eq!(report.summary.matched, 6, "{:?}", report.entries);
    assert!(warned(&report, "unreadable_amounts").is_none());
    // One currency is written and some amounts have none, so the two sides stay in one total.
    assert_eq!(buckets(&report), [("UNSPECIFIED", "-80.50", "-80.50")]);

    let all = compare("id,amount\na,USD 1\nb,USD 2\n", "id,amount\na,1 USD\nb,USD 2\n");
    assert_eq!(buckets(&all), [("USD", "3.00", "3.00")]);

    // Small letters and words that are not currency codes are not read as money.
    let not = compare("id,amount\na,usd 5\nb,PCS 5\n", "id,amount\na,5\nb,5\n");
    assert_eq!(not.summary.changed, 2);
    assert!(warned(&not, "unreadable_amounts").unwrap().starts_with("2 amounts"));
}

#[test]
fn amounts_in_different_currency_codes_are_not_equal_or_added_together() {
    let report = compare(
        "id,amount\na,USD 250\nb,250 EUR\nc,$250\nd,GBP 7\n",
        "id,amount\na,EUR 250\nb,€250\nc,USD 250\nd,7\n",
    );
    let status = |key: &str| report.entries.iter().find(|e| e.key_values[0] == key).unwrap();
    assert_eq!(status("a").diffs[0].reason, "Currencies differ");
    assert_eq!(status("a").diffs[0].delta, None);
    assert_eq!(status("b").status, MatchStatus::Matched);
    assert_eq!(
        status("c").diffs[0].reason,
        "$ does not say which currency, so it is not taken as USD"
    );
    assert_eq!(status("d").status, MatchStatus::Matched);
    assert_eq!(
        buckets(&report),
        [
            ("$", "250.00", "0.00"),
            ("EUR", "250.00", "500.00"),
            ("GBP", "7.00", "0.00"),
            ("UNSPECIFIED", "0.00", "7.00"),
            ("USD", "250.00", "250.00"),
        ]
    );

    let mut tolerant = base_options();
    tolerant.default_currency = None;
    tolerant.amount_tolerance = Some("1".into());
    let close = reconcile(
        &import_csv("id,amount\na,USD 10\n", "left.csv"),
        &import_csv("id,amount\na,EUR 10.01\n", "right.csv"),
        &tolerant,
    )
    .unwrap();
    assert_eq!(close.summary.changed, 1);

    // A code beside the amount is held against the other side's currency column.
    let mut with_column = base_options();
    with_column.default_currency = None;
    with_column.mappings.push(ColumnMapping {
        left: "currency".into(),
        right: "currency".into(),
        is_amount: false,
        is_currency: true,
        ..with_column.mappings[1].clone()
    });
    let column = reconcile(
        &import_csv("id,amount,currency\na,USD 250,\n", "left.csv"),
        &import_csv("id,amount,currency\na,250,EUR\n", "right.csv"),
        &with_column,
    )
    .unwrap();
    assert!(column.entries[0].diffs.iter().any(|d| d.left_column == "amount"));
}

#[test]
fn explicit_currency_does_not_match_bare_amount_under_a_different_default_currency() {
    let mut options = base_options();
    options.default_currency = Some("EUR".into());
    let report = reconcile(
        &import_csv("id,amount\na,USD 250\nb,€250\nc,250\n", "left.csv"),
        &import_csv("id,amount\na,250\nb,250\nc,USD 250\n", "right.csv"),
        &options,
    )
    .unwrap();
    let entry = |key: &str| report.entries.iter().find(|e| e.key_values[0] == key).unwrap();

    assert_eq!(entry("a").status, MatchStatus::Changed);
    assert_eq!(entry("a").diffs.len(), 1);
    assert_eq!(entry("a").diffs[0].reason, "Currencies differ");
    assert_eq!(entry("a").diffs[0].delta, None);

    assert_eq!(entry("b").status, MatchStatus::Matched);
    assert!(entry("b").diffs.is_empty());

    assert_eq!(entry("c").status, MatchStatus::Changed);
    assert_eq!(entry("c").diffs.len(), 1);
    assert_eq!(entry("c").diffs[0].reason, "Currencies differ");
    assert_eq!(entry("c").diffs[0].delta, None);

    assert_eq!(
        buckets(&report),
        [("EUR", "500.00", "500.00"), ("USD", "250.00", "250.00")]
    );
}

#[test]
fn mixed_inline_currency_signs_codes_and_unlabeled_amounts_are_not_silently_folded() {
    let left = import_csv("id,amount\n1,$100.00\n2,€100.00\n3,100.00\n", "left.csv");
    let right = import_csv("id,amount\n1,€100.00\n2,100.00\n3,$100.00\n", "right.csv");

    // 1. Default options: $ vs EUR is Changed, totals stay in separate buckets, and warnings
    // explain mixed, ambiguous, and unlabeled currencies.
    let default_opts = ReconcileOptions {
        default_currency: None,
        ..base_options()
    };
    let default_report = reconcile(&left, &right, &default_opts).unwrap();
    fn entry<'a>(r: &'a ReconcileReport, key: &str) -> &'a ReconcileEntry {
        r.entries.iter().find(|e| e.key_values[0] == key).unwrap()
    }

    assert_eq!(entry(&default_report, "1").status, MatchStatus::Changed);
    assert_eq!(
        entry(&default_report, "1").diffs[0].reason,
        "$ does not say which currency, so it is not taken as EUR"
    );
    assert_eq!(entry(&default_report, "1").diffs[0].delta, None);
    assert_eq!(
        buckets(&default_report),
        [
            ("$", "100.00", "100.00"),
            ("EUR", "100.00", "100.00"),
            ("UNSPECIFIED", "100.00", "100.00"),
        ]
    );
    assert!(warned(&default_report, "mixed_currencies").is_some());
    assert!(warned(&default_report, "ambiguous_currency").is_some());
    assert!(warned(&default_report, "unlabeled_currencies").is_some());

    // 2. require_matching_currency: inline currency vs unlabeled amount must NOT match.
    let strict_opts = ReconcileOptions {
        default_currency: None,
        require_matching_currency: true,
        ..base_options()
    };
    let strict_report = reconcile(&left, &right, &strict_opts).unwrap();
    assert_eq!(strict_report.summary.matched, 0);
    assert_eq!(strict_report.summary.changed, 3);
    assert_eq!(
        entry(&strict_report, "1").diffs[0].reason,
        "$ does not say which currency, so it is not taken as EUR"
    );
    assert_eq!(
        entry(&strict_report, "2").diffs[0].reason,
        "Left says EUR, right does not say which currency"
    );
    assert_eq!(entry(&strict_report, "2").diffs[0].delta, None);
    assert_eq!(
        entry(&strict_report, "3").diffs[0].reason,
        "Right says $, left does not say which currency"
    );
    assert_eq!(entry(&strict_report, "3").diffs[0].delta, None);
    assert_eq!(
        buckets(&strict_report),
        [
            ("$", "100.00", "100.00"),
            ("EUR", "100.00", "100.00"),
            ("UNSPECIFIED", "100.00", "100.00"),
        ]
    );
    for tot in &strict_report.summary.currency_totals {
        assert_eq!(tot.difference, "0.00");
        assert_eq!(tot.matched_total, "0.00");
        assert_eq!(tot.changed_left_total, "100.00");
        assert_eq!(tot.changed_right_total, "100.00");
    }
    assert!(warned(&strict_report, "mixed_currencies").is_some());
    assert!(warned(&strict_report, "ambiguous_currency").is_some());
    assert!(warned(&strict_report, "unlabeled_currencies").is_some());

    // 3. Explicit default_currency: Some("EUR"): $ must stay in its own "$" bucket and must
    // NEVER be folded into EUR.
    let eur_opts = ReconcileOptions {
        default_currency: Some("EUR".into()),
        ..base_options()
    };
    let eur_report = reconcile(&left, &right, &eur_opts).unwrap();
    assert_eq!(eur_report.summary.matched, 1);
    assert_eq!(eur_report.summary.changed, 2);
    assert_eq!(entry(&eur_report, "1").status, MatchStatus::Changed);
    assert_eq!(entry(&eur_report, "2").status, MatchStatus::Matched);
    assert_eq!(entry(&eur_report, "3").status, MatchStatus::Changed);
    assert_eq!(
        entry(&eur_report, "1").diffs[0].reason,
        "$ does not say which currency, so it is not taken as EUR"
    );
    assert_eq!(
        entry(&eur_report, "3").diffs[0].reason,
        "$ does not say which currency, so it is not taken as EUR"
    );
    assert_eq!(eur_report.summary.currency_totals.len(), 2);
    let dollar = &eur_report.summary.currency_totals[0];
    assert_eq!(dollar.currency, "$");
    assert_eq!(dollar.left_total, "100.00");
    assert_eq!(dollar.right_total, "100.00");
    assert_eq!(dollar.difference, "0.00");
    assert_eq!(dollar.matched_total, "0.00");
    assert_eq!(dollar.changed_left_total, "100.00");
    assert_eq!(dollar.changed_right_total, "100.00");
    let eur = &eur_report.summary.currency_totals[1];
    assert_eq!(eur.currency, "EUR");
    assert_eq!(eur.left_total, "200.00");
    assert_eq!(eur.right_total, "200.00");
    assert_eq!(eur.difference, "0.00");
    assert_eq!(eur.matched_total, "100.00");
    assert_eq!(eur.changed_left_total, "100.00");
    assert_eq!(eur.changed_right_total, "100.00");
    assert!(warned(&eur_report, "mixed_currencies").is_some());
    assert!(warned(&eur_report, "ambiguous_currency").is_some());

    // Exports reflect the exact same buckets and warnings.
    let json = crate::data::export::export_json(&eur_report).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed["totals"].as_array().unwrap().len(), 2);
    assert_eq!(parsed["totals"][0]["currency"], "$");
    assert_eq!(parsed["totals"][0]["leftTotal"], "100.00");
    assert_eq!(parsed["totals"][1]["currency"], "EUR");
    assert_eq!(parsed["totals"][1]["leftTotal"], "200.00");
    let csv = crate::data::export::export_csv_exceptions(&strict_report);
    assert_eq!(csv.lines().count(), 4); // header + 3 changed rows
}

fn with_date_convention(mut table: DataTable, convention: &str) -> DataTable {
    table.date_convention = convention.to_owned();
    table
}

fn date_options(key: bool) -> ReconcileOptions {
    let mut mappings = Vec::new();
    if !key {
        mappings.push(ColumnMapping {
            left: "id".into(),
            right: "id".into(),
            is_key: true,
            is_amount: false,
            is_date: false,
            is_currency: false,
            is_phone: false,
        });
    }
    mappings.push(ColumnMapping {
        left: "day".into(),
        right: "day".into(),
        is_key: key,
        is_amount: false,
        is_date: true,
        is_currency: false,
        is_phone: false,
    });
    ReconcileOptions {
        version: 1,
        mappings,
        ..Default::default()
    }
}

#[test]
fn dates_are_compared_as_calendar_days_using_each_sides_convention() {
    let left = with_date_convention(import_csv("id,day\n1,01/02/2025\n2,01/02/2025\n", "left.csv"), "dmy");
    let right = with_date_convention(import_csv("id,day\n1,01/02/2025\n2,2025-02-01\n", "right.csv"), "mdy");
    let mut options = date_options(false);
    // Row 1 is written the same way but is 1 February on the left and 2 January on the right.
    // Row 2 is written differently and is the same calendar day.
    let report = reconcile(&left, &right, &options).unwrap();
    assert_eq!(report.summary.matched, 1);
    assert_eq!(report.summary.changed, 1);
    assert_eq!(report.summary.left_only, 0);
    assert_eq!(report.summary.right_only, 0);
    let one = report.entries.iter().find(|e| e.key_values[0] == "1").unwrap();
    assert_eq!(one.status, MatchStatus::Changed);
    assert_eq!(one.diffs[0].delta.as_deref(), Some("-30d"));
    let two = report.entries.iter().find(|e| e.key_values[0] == "2").unwrap();
    assert_eq!(two.status, MatchStatus::Matched);

    // An ISO date has one meaning even when a side uses another day/month order.
    let right_dmy = with_date_convention(import_csv("id,day\n1,2025-02-01\n2,2025-02-01\n", "r.csv"), "dmy");
    options = date_options(false);
    let report = reconcile(&left, &right_dmy, &options).unwrap();
    assert_eq!(report.summary.matched, 2);
    assert_eq!(report.summary.changed, 0);
}

#[test]
fn date_keys_match_only_the_same_calendar_day() {
    let left = with_date_convention(import_csv("day\n01/02/2025\n", "left.csv"), "dmy");
    let right = with_date_convention(import_csv("day\n01/02/2025\n", "right.csv"), "mdy");
    let options = date_options(true);
    let report = reconcile(&left, &right, &options).unwrap();
    assert_eq!(report.summary.matched, 0);
    assert_eq!(report.summary.left_only, 1);
    assert_eq!(report.summary.right_only, 1);

    let same_day = with_date_convention(import_csv("day\n2025-02-01\n", "right.csv"), "ymd");
    let report = reconcile(&left, &same_day, &options).unwrap();
    assert_eq!(report.summary.matched, 1);
    assert_eq!(report.entries[0].key_values, vec!["01/02/2025"]);
}

#[test]
fn an_explicit_ymd_convention_does_not_silently_read_a_day_first_date() {
    let left = with_date_convention(import_csv("id,day\n1,14/03/2025\n", "left.csv"), "ymd");
    let right = with_date_convention(import_csv("id,day\n1,2025-03-14\n", "right.csv"), "ymd");
    let report = reconcile(&left, &right, &date_options(false)).unwrap();
    assert_eq!(report.summary.matched, 0);
    assert_eq!(report.summary.changed, 1);
    assert_eq!(report.entries[0].diffs[0].reason, "Date differs");
}

#[test]
fn opposite_date_conventions_make_the_same_slash_date_two_days_in_both_orders() {
    // 03/04/2026 is 3 April under day-first and 4 March under month-first.
    let left = with_date_convention(import_csv("id,day\n1,03/04/2026\n", "left.csv"), "dmy");
    let right = with_date_convention(import_csv("id,day\n1,03/04/2026\n", "right.csv"), "mdy");
    let options = date_options(false);
    let report = reconcile(&left, &right, &options).unwrap();
    assert_eq!(report.summary.matched, 0);
    assert_eq!(report.summary.changed, 1);
    assert_eq!(report.entries[0].status, MatchStatus::Changed);
    assert_eq!(report.entries[0].diffs[0].reason, "Date differs");
    assert_eq!(report.entries[0].diffs[0].delta.as_deref(), Some("-30d"));
    assert!(warned(&report, "unreadable_dates").is_none());

    let reversed = reconcile(&right, &left, &options).unwrap();
    assert_eq!(reversed.summary.matched, 0);
    assert_eq!(reversed.summary.changed, 1);
    assert_eq!(reversed.entries[0].diffs[0].delta.as_deref(), Some("30d"));
}

#[test]
fn iso_dates_equal_the_same_day_first_date_in_both_input_orders() {
    let day_first = with_date_convention(import_csv("id,day\n1,25/04/2026\n", "slash.csv"), "dmy");
    let iso = with_date_convention(import_csv("id,day\n1,2026-04-25\n", "iso.csv"), "dmy");
    let options = date_options(false);
    for (left, right) in [(&day_first, &iso), (&iso, &day_first)] {
        let report = reconcile(left, right, &options).unwrap();
        assert_eq!(report.summary.matched, 1);
        assert_eq!(report.summary.changed, 0);
        assert!(report.entries[0].diffs.is_empty());
        assert!(warned(&report, "unreadable_dates").is_none());
    }

    // The same equivalence holds when the date itself is the row key.
    let day_first_key = with_date_convention(import_csv("day\n25/04/2026\n", "slash.csv"), "dmy");
    let iso_key = with_date_convention(import_csv("day\n2026-04-25\n", "iso.csv"), "dmy");
    let key_options = date_options(true);
    for (left, right) in [(&day_first_key, &iso_key), (&iso_key, &day_first_key)] {
        let report = reconcile(left, right, &key_options).unwrap();
        assert_eq!(report.summary.matched, 1);
        assert_eq!(report.summary.left_only, 0);
        assert_eq!(report.summary.right_only, 0);
    }
}

#[test]
fn ambiguous_or_strict_invalid_dates_are_reported_and_not_guessed() {
    // Identical ambiguous text does not establish that the two calendar days agree.
    let auto_left = with_date_convention(import_csv("id,day\n1,03/04/2026\n", "left.csv"), "auto");
    let auto_right = with_date_convention(import_csv("id,day\n1,03/04/2026\n", "right.csv"), "auto");
    let auto_same = reconcile(&auto_left, &auto_right, &date_options(false)).unwrap();
    assert_eq!(auto_same.entries[0].status, MatchStatus::Changed);
    assert_eq!(auto_same.entries[0].diffs[0].reason, "Date order or value needs review");
    let labels = import_csv("id,day\n1,pending\n", "labels.csv");
    assert_eq!(
        reconcile(&labels, &labels, &date_options(false))
            .unwrap()
            .summary
            .matched,
        1
    );
    let auto_note = warned(&auto_same, "unreadable_dates").expect("ambiguous auto dates are reported");
    assert!(auto_note.contains("03/04/2026"), "{auto_note}");
    assert!(auto_note.contains("left row 2"), "{auto_note}");

    // An ambiguous auto date does not join an ISO date that could be one of its two days.
    let auto_iso = with_date_convention(import_csv("id,day\n1,2026-04-03\n", "right.csv"), "dmy");
    let auto_vs_iso = reconcile(&auto_left, &auto_iso, &date_options(false)).unwrap();
    assert_eq!(auto_vs_iso.summary.changed, 1);
    assert_eq!(auto_vs_iso.entries[0].diffs[0].reason, "Date differs");
    assert_eq!(auto_vs_iso.entries[0].diffs[0].delta, None);
    assert!(warned(&auto_vs_iso, "unreadable_dates").is_some());

    // A strict ymd convention refuses a day-first slash date and says so.
    let ymd_left = with_date_convention(import_csv("id,day\n1,25/04/2026\n", "left.csv"), "ymd");
    let ymd_right = with_date_convention(import_csv("id,day\n1,2026-04-25\n", "right.csv"), "ymd");
    let ymd = reconcile(&ymd_left, &ymd_right, &date_options(false)).unwrap();
    assert_eq!(ymd.summary.changed, 1);
    let ymd_note = warned(&ymd, "unreadable_dates").expect("wrong-order slash date is reported");
    assert!(ymd_note.contains("25/04/2026"), "{ymd_note}");

    // An impossible day-first calendar date is not read as a date.
    let invalid = with_date_convention(import_csv("id,day\n1,31/02/2026\n", "left.csv"), "dmy");
    let march = with_date_convention(import_csv("id,day\n1,2026-03-03\n", "right.csv"), "dmy");
    let invalid_report = reconcile(&invalid, &march, &date_options(false)).unwrap();
    assert_eq!(invalid_report.summary.changed, 1);
    let invalid_note = warned(&invalid_report, "unreadable_dates").expect("invalid date is reported");
    assert!(invalid_note.contains("31/02/2026"), "{invalid_note}");

    // Date keys that fail to parse are reported too, never silently assigned a day.
    let key_left = with_date_convention(import_csv("day\n03/04/2026\n", "left.csv"), "auto");
    let key_right = with_date_convention(import_csv("day\n03/04/2026\n", "right.csv"), "auto");
    let key_report = reconcile(&key_left, &key_right, &date_options(true)).unwrap();
    assert_eq!(key_report.summary.matched, 0);
    assert_eq!(
        (
            key_report.summary.invalid_left_rows,
            key_report.summary.invalid_right_rows
        ),
        (1, 1)
    );
    assert!(warned(&key_report, "unreadable_dates").is_some());
}

#[test]
fn date_conventions_flow_from_import_metadata_through_transform_and_reconcile() {
    let imported = |csv: &str, convention: &str| {
        import_bytes(
            csv.as_bytes(),
            "days.csv",
            &DataImportOptions {
                has_header: true,
                date_convention: Some(convention.into()),
                ..Default::default()
            },
        )
        .unwrap()
    };
    let left = imported("id,day\n1,25/04/2026\n2,03/04/2026\n", "dmy");
    assert_eq!(left.date_convention, "dmy");
    assert_eq!(left.columns[1].inferred, ff_core::DataCellType::Date);
    assert_eq!(left.rows[0].cells[1], "25/04/2026");
    assert_eq!(left.rows[1].cells[1], "03/04/2026");

    let right = imported("id,day\n1,2026-04-25\n2,2026-04-03\n", "ymd");
    assert_eq!(right.date_convention, "ymd");
    assert_eq!(right.columns[1].inferred, ff_core::DataCellType::Date);

    // Import metadata preserves each side's convention and both input orders reconcile.
    let direct = reconcile(&left, &right, &date_options(false)).unwrap();
    assert_eq!(direct.summary.matched, 2);
    assert_eq!(direct.summary.changed, 0);
    let swapped = reconcile(&right, &left, &date_options(false)).unwrap();
    assert_eq!(swapped.summary.matched, 2);
    assert_eq!(swapped.summary.changed, 0);

    // Normalizing the day-first table to ISO keeps its metadata and joins the ISO table.
    let normalized = crate::data::transform::apply_transform(
        &left,
        &ff_core::TransformStep::NormalizeDate {
            column: "day".into(),
            input_convention: "dmy".into(),
        },
        None,
    )
    .unwrap();
    assert_eq!(normalized.date_convention, "ymd");
    assert_eq!(normalized.rows[0].cells[1], "2026-04-25");
    assert_eq!(normalized.rows[1].cells[1], "2026-04-03");
    assert_eq!(normalized.columns[1].inferred, ff_core::DataCellType::Date);
    let after = reconcile(&normalized, &right, &date_options(false)).unwrap();
    assert_eq!(after.summary.matched, 2);
    assert_eq!(after.summary.changed, 0);
}

#[test]
fn ambiguous_comma_amounts_are_not_read_as_decimal_points() {
    let report = compare(
        "id,amount\na,\"13,734\"\nb,\"13,734.00\"\nc,\"1,234.00\"\nd,\"13,734,123.45\"\n",
        "id,amount\na,13.734\nb,13734\nc,1234\nd,13734123.45\n",
    );
    let entry = |key: &str| report.entries.iter().find(|e| e.key_values[0] == key).unwrap();
    assert_eq!(entry("a").status, MatchStatus::Changed);
    assert_eq!(entry("a").left_amount, None);
    assert_eq!(entry("a").right_amount.as_deref(), Some("13.734"));
    assert_eq!(entry("b").status, MatchStatus::Matched);
    assert_eq!(entry("c").status, MatchStatus::Matched);
    assert_eq!(entry("d").status, MatchStatus::Matched);
    let total = &report.summary.currency_totals[0];
    assert_eq!(total.left_total, "13749091.45");
    assert_eq!(total.right_total, "13749105.184");
    assert_eq!(total.difference, "13.734");
    let said = warned(&report, "unreadable_amounts").unwrap();
    assert!(said.contains("left row 2"), "{said}");
}

#[test]
fn large_identifiers_and_high_precision_amounts_stay_exact() {
    let report = compare(
        "id,amount\n12345678901234567890,12345678901234567890.123456\n12345678901234567891,0.000001\n",
        "id,amount\n12345678901234567890,12345678901234567890.123456\n12345678901234567891,0.000002\n",
    );
    let matched = report
        .entries
        .iter()
        .find(|e| e.key_values[0] == "12345678901234567890")
        .unwrap();
    assert_eq!(matched.status, MatchStatus::Matched);
    let changed = report
        .entries
        .iter()
        .find(|e| e.key_values[0] == "12345678901234567891")
        .unwrap();
    assert_eq!(changed.diffs[0].delta.as_deref(), Some("0.000001"));
    let total = &report.summary.currency_totals[0];
    assert_eq!(total.left_total, "12345678901234567890.123457");
    assert_eq!(total.right_total, "12345678901234567890.123458");
    assert_eq!(total.difference, "0.000001");
}

fn generated_comparison_table(rows: usize, right: bool) -> DataTable {
    let headers = vec!["id".to_owned(), "amount".to_owned()];
    let mut data = Vec::with_capacity(rows * 9 / 10);
    for i in 0..rows {
        let bucket = i % 100;
        let included = if right {
            !(10..20).contains(&bucket)
        } else {
            !(20..30).contains(&bucket)
        };
        if !included {
            continue;
        }
        let amount = if right && bucket < 10 { "1.01" } else { "1.00" };
        data.push(DataRow {
            source_row: i + 2,
            cells: vec![format!("{i:020}"), amount.to_owned()],
            formulas: Vec::new(),
            doubtful: Vec::new(),
        });
    }
    let columns = crate::data::transform::infer_columns(&headers, &data, "ymd");
    DataTable {
        source_name: if right { "right.csv" } else { "left.csv" }.into(),
        source_kind: ff_core::DataSourceKind::Csv,
        sheet_name: None,
        available_sheets: Vec::new(),
        delimiter: Some(','),
        encoding: "utf-8".into(),
        date_convention: "ymd".into(),
        headers,
        columns,
        rows: data,
        warnings: Vec::new(),
    }
}

fn check_generated_comparison(rows: usize) {
    let left = generated_comparison_table(rows, false);
    let right = generated_comparison_table(rows, true);
    let report = reconcile(&left, &right, &base_options()).unwrap();
    drop(left);
    drop(right);
    let matched = rows * 7 / 10;
    let changed = rows / 10;
    let each_only = rows / 10;
    assert_eq!(report.summary.left_total_rows, rows * 9 / 10);
    assert_eq!(report.summary.right_total_rows, rows * 9 / 10);
    assert_eq!(report.summary.left_accounted_rows, rows * 9 / 10);
    assert_eq!(report.summary.right_accounted_rows, rows * 9 / 10);
    assert_eq!(report.summary.matched, matched);
    assert_eq!(report.summary.changed, changed);
    assert_eq!(report.summary.left_only, each_only);
    assert_eq!(report.summary.right_only, each_only);
    assert_eq!(report.summary.ambiguous_groups, 0);
    assert_eq!(report.summary.invalid_left_rows, 0);
    assert_eq!(report.summary.invalid_right_rows, 0);
    assert_eq!(report.entries.len(), rows);
    assert_eq!(report.entries[0].key_values, vec![format!("{:020}", 0)]);
    // Every entry's status and amounts follow the known bucket pattern.
    assert_eq!(report.entries.first().unwrap().key_values[0], format!("{:020}", 0));
    assert_eq!(
        report.entries.last().unwrap().key_values[0],
        format!("{:020}", rows - 71)
    );
    assert_eq!(report.entries.last().unwrap().status, MatchStatus::RightOnly);
    for entry in &report.entries {
        let key: usize = entry.key_values[0].parse().unwrap();
        let bucket = key % 100;
        let expected = if bucket < 10 {
            MatchStatus::Changed
        } else if bucket < 20 {
            MatchStatus::LeftOnly
        } else if bucket < 30 {
            MatchStatus::RightOnly
        } else {
            MatchStatus::Matched
        };
        assert_eq!(entry.status, expected, "row {key}");
        assert_eq!(entry.currency.as_deref(), Some("USD"), "row {key}");
        match expected {
            MatchStatus::Changed => {
                assert_eq!(entry.left_amount.as_deref(), Some("1.00"), "row {key}");
                assert_eq!(entry.right_amount.as_deref(), Some("1.01"), "row {key}");
                assert_eq!(entry.diffs.len(), 1, "row {key}");
                assert_eq!(entry.diffs[0].delta.as_deref(), Some("0.01"), "row {key}");
            }
            MatchStatus::LeftOnly => {
                assert_eq!(entry.left_amount.as_deref(), Some("1.00"), "row {key}");
                assert_eq!(entry.right_amount, None, "row {key}");
            }
            MatchStatus::RightOnly => {
                assert_eq!(entry.left_amount, None, "row {key}");
                assert_eq!(entry.right_amount.as_deref(), Some("1.00"), "row {key}");
            }
            MatchStatus::Matched => {
                assert_eq!(entry.left_amount.as_deref(), Some("1.00"), "row {key}");
                assert_eq!(entry.right_amount.as_deref(), Some("1.00"), "row {key}");
                assert!(entry.diffs.is_empty(), "row {key}");
            }
            _ => unreachable!(),
        }
    }
    let total = &report.summary.currency_totals[0];
    let left_cents = (rows * 9 / 10) * 100;
    let right_cents = matched * 100 + changed * 101 + each_only * 100;
    let money = |cents: usize| format!("{}.{:02}", cents / 100, cents % 100);
    assert_eq!(total.currency, "USD");
    assert_eq!(total.left_total, money(left_cents));
    assert_eq!(total.right_total, money(right_cents));
    assert_eq!(total.difference, money(right_cents - left_cents));

    // The exported exceptions carry the same known statuses and amounts, one row per entry.
    let csv = crate::data::export::export_csv_exceptions(&report);
    let exported = import_bytes(
        csv.as_bytes(),
        "exceptions.csv",
        &DataImportOptions {
            has_header: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(exported.rows.len(), rows * 3 / 10);
    assert_eq!(exported.headers[1], "Status");
    for row in &exported.rows {
        let status = row.cells[1].as_str();
        let key: usize = row.cells[2].parse().unwrap();
        let bucket = key % 100;
        let (want, left_amount, right_amount) = if bucket < 10 {
            ("changed", "1.00", "1.01")
        } else if bucket < 20 {
            ("left-only", "1.00", "")
        } else {
            ("right-only", "", "1.00")
        };
        assert_eq!(status, want, "row {key}");
        assert_eq!(row.cells[6], left_amount, "row {key}");
        assert_eq!(row.cells[7], right_amount, "row {key}");
        if want == "changed" {
            assert!(row.cells[9].contains("delta 0.01"), "row {key}: {}", row.cells[9]);
        }
    }
    drop(exported);
    // The JSON export keeps every entry and the same totals without building another huge tree.
    let json = crate::data::export::export_json(&report).unwrap();
    if rows <= 1_000 {
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["summary"]["matched"].as_u64(), Some(matched as u64));
        assert_eq!(value["entries"].as_array().unwrap().len(), rows);
        assert_eq!(
            value["totals"][0]["leftTotal"].as_str(),
            Some(money(left_cents).as_str())
        );
        assert_eq!(
            value["totals"][0]["rightTotal"].as_str(),
            Some(money(right_cents).as_str())
        );
        assert_eq!(
            value["totals"][0]["difference"].as_str(),
            Some(money(right_cents - left_cents).as_str())
        );
        assert_eq!(value["warnings"].as_array().unwrap().len(), 0);
    } else {
        assert!(json.contains("\"leftSource\": \"left.csv\""));
        assert_eq!(json.matches("\"id\": \"entry-").count(), rows);
        assert_eq!(json.matches("\"status\": \"matched\"").count(), matched);
        assert_eq!(json.matches("\"status\": \"changed\"").count(), changed);
        assert_eq!(json.matches("\"status\": \"left-only\"").count(), each_only);
        assert_eq!(json.matches("\"status\": \"right-only\"").count(), each_only);
        assert!(json.contains(&format!("\"leftTotal\": \"{}\"", money(left_cents))));
        assert!(json.contains(&format!("\"rightTotal\": \"{}\"", money(right_cents))));
        assert!(json.contains(&format!("\"difference\": \"{}\"", money(right_cents - left_cents))));
        assert!(json.contains("\"warnings\": []"));
    }
}

#[test]
fn oversized_reports_fail_before_sending_and_small_reports_retain_all_values() {
    let l = generated_comparison_table(1000, false);
    let r = generated_comparison_table(1000, true);
    let opts = base_options();
    let report = reconcile(&l, &r, &opts).unwrap();
    let bytes = serde_json::to_vec(&report).unwrap().len();
    for limit in [100, bytes - 1] {
        let err = compare_for_worker(&l, &r, &opts, limit).unwrap_err();
        assert!(format!("{err:?}").contains("too large"));
    }
    assert_eq!(compare_for_worker(&l, &r, &opts, bytes).unwrap(), report);
}

#[test]
fn a_repeated_heading_costs_only_the_first_value_in_the_report() {
    let mut left = import_csv("id,amount\na,2\na,3\n,1\n", "left.csv");
    let right = import_csv("id,amount\na,5\n", "right.csv");
    left.headers.push("amount".into());
    for row in &mut left.rows {
        row.cells.push("x".repeat(10_000));
    }
    let options = base_options();
    let report = reconcile(&left, &right, &options).unwrap();
    assert_eq!(report.entries[0].status, MatchStatus::Ambiguous);
    assert_eq!(report.entries[1].status, MatchStatus::Invalid);
    let bytes = serde_json::to_vec(&report).unwrap().len();
    assert_eq!(compare_for_worker(&left, &right, &options, bytes).unwrap(), report);
    assert!(compare_for_worker(&left, &right, &options, bytes - 1).is_err());
}

#[test]
fn repeated_headings_on_blank_key_rows_are_checked_before_making_the_entries() {
    let mut table = import_csv("id,amount\n,2\n,3\n", "left.csv");
    table.headers.push("x".repeat(4096));
    assert!(entry_limit(&table, &table, 8192).is_err());
    let err = compare_for_worker(&table, &table, &base_options(), 8192).unwrap_err();
    assert!(format!("{err:?}").contains("Remove unneeded columns"));
    assert_eq!(reconcile(&table, &table, &base_options()).unwrap().entries.len(), 4);
}

#[test]
fn one_thousand_row_comparison_matches_known_answers() {
    check_generated_comparison(1_000);
}

#[test]
fn one_hundred_thousand_row_comparison_matches_known_answers() {
    check_generated_comparison(100_000);
}

fn generated_date_table(rows: usize, convention: &str, day_first: bool) -> DataTable {
    let headers = vec!["id".to_owned(), "day".to_owned()];
    let mut data = Vec::with_capacity(rows);
    for i in 0..rows {
        let day = match (day_first, i % 4) {
            (true, 0) => "25/04/2026",
            (false, 0) => "2026-04-25",
            (true, 1 | 2) => "03/04/2026",
            (false, 1) => "03/04/2026",
            (false, 2) => "2026-04-03",
            (true, _) => "31/02/2026",
            (false, _) => "2026-03-03",
        };
        data.push(DataRow {
            source_row: i + 2,
            cells: vec![format!("{i:06}"), day.to_owned()],
            formulas: Vec::new(),
            doubtful: Vec::new(),
        });
    }
    let columns = headers
        .iter()
        .enumerate()
        .map(|(index, name)| ff_core::DataColumnMeta {
            index,
            name: name.clone(),
            inferred: if index == 1 {
                ff_core::DataCellType::Date
            } else {
                ff_core::DataCellType::Text
            },
            empty_count: 0,
            has_leading_zeros: index == 0,
            has_long_digits: false,
        })
        .collect();
    DataTable {
        source_name: if day_first { "dmy.csv" } else { "mdy.csv" }.into(),
        source_kind: ff_core::DataSourceKind::Csv,
        sheet_name: None,
        available_sheets: Vec::new(),
        delimiter: Some(','),
        encoding: "utf-8".into(),
        date_convention: convention.into(),
        headers,
        columns,
        rows: data,
        warnings: Vec::new(),
    }
}

fn check_generated_date_comparison(rows: usize) {
    let dmy = generated_date_table(rows, "dmy", true);
    let mdy = generated_date_table(rows, "mdy", false);
    // Both input orders: day-first left / month-first right, then the reverse.
    for (left, right, reverse) in [(&dmy, &mdy, false), (&mdy, &dmy, true)] {
        let report = reconcile(left, right, &date_options(false)).unwrap();
        assert_eq!(report.summary.left_total_rows, rows);
        assert_eq!(report.summary.right_total_rows, rows);
        assert_eq!(report.summary.matched, rows / 2);
        assert_eq!(report.summary.changed, rows / 2);
        assert_eq!(report.summary.left_only, 0);
        assert_eq!(report.summary.right_only, 0);
        assert_eq!(report.entries.len(), rows);
        let note = warned(&report, "unreadable_dates").expect("invalid dates are reported");
        assert!(note.starts_with(&format!("{} ", rows / 4)), "{note}");
        assert!(note.contains("31/02/2026"), "{note}");

        for (i, entry) in report.entries.iter().enumerate() {
            assert_eq!(entry.key_values, vec![format!("{i:06}")], "row {i}");
            match i % 4 {
                0 | 2 => {
                    assert_eq!(entry.status, MatchStatus::Matched, "row {i}");
                    assert!(entry.diffs.is_empty(), "row {i}");
                }
                1 => {
                    assert_eq!(entry.status, MatchStatus::Changed, "row {i}");
                    assert_eq!(entry.diffs[0].reason, "Date differs", "row {i}");
                    let delta = if reverse { "30d" } else { "-30d" };
                    assert_eq!(entry.diffs[0].delta.as_deref(), Some(delta), "row {i}");
                }
                _ => {
                    assert_eq!(entry.status, MatchStatus::Changed, "row {i}");
                    assert_eq!(entry.diffs[0].reason, "Date differs", "row {i}");
                    assert_eq!(entry.diffs[0].delta, None, "row {i}");
                }
            }
        }
        drop(report);
    }
}

#[test]
fn one_thousand_row_date_comparison_matches_calendar_semantics_in_both_orders() {
    check_generated_date_comparison(1_000);
}

#[test]
fn one_hundred_thousand_row_date_comparison_matches_calendar_semantics_in_both_orders() {
    check_generated_date_comparison(100_000);
}

#[test]
fn single_tagged_currency_vs_unlabeled_stays_separate_when_matching_is_required() {
    let strict = ReconcileOptions {
        default_currency: None,
        require_matching_currency: true,
        ..base_options()
    };
    for (left, right, label, reason) in [
        (
            "id,amount\na,USD 250\n",
            "id,amount\na,250\n",
            "USD",
            "Left says USD, right does not say which currency",
        ),
        (
            "id,amount\na,250\n",
            "id,amount\na,USD 250\n",
            "USD",
            "Right says USD, left does not say which currency",
        ),
        (
            "id,amount\na,$100\n",
            "id,amount\na,100\n",
            "$",
            "Left says $, right does not say which currency",
        ),
        (
            "id,amount\na,100\n",
            "id,amount\na,$100\n",
            "$",
            "Right says $, left does not say which currency",
        ),
    ] {
        let report = reconcile(&import_csv(left, "l.csv"), &import_csv(right, "r.csv"), &strict).unwrap();
        assert_eq!(report.summary.matched, 0, "{left} vs {right}");
        assert_eq!(report.summary.changed, 1, "{left} vs {right}");
        assert_eq!(report.entries[0].diffs[0].reason, reason);
        assert_eq!(report.entries[0].diffs[0].delta, None);
        assert_eq!(
            report.summary.currency_totals.len(),
            2,
            "{:?}",
            report.summary.currency_totals
        );
        let tagged = report
            .summary
            .currency_totals
            .iter()
            .find(|t| t.currency == label)
            .unwrap();
        let unspec = report
            .summary
            .currency_totals
            .iter()
            .find(|t| t.currency == "UNSPECIFIED")
            .unwrap();
        assert_ne!(tagged.difference, "0.00");
        assert_ne!(unspec.difference, "0.00");
    }
}

#[test]
fn duplicate_key_groups_never_sum_across_conflicting_currencies() {
    let base_no_default = ReconcileOptions {
        default_currency: None,
        ..base_options()
    };

    // 1. Conflicting ISO currencies inside one duplicate-key group (USD + EUR on left, USD on right).
    let mut mixed_iso = reconcile(
        &import_csv("id,amount\nK1,USD 100.00\nK1,EUR 50.00\n", "l.csv"),
        &import_csv("id,amount\nK1,USD 100.00\n", "r.csv"),
        &base_no_default,
    )
    .unwrap();
    let k1 = &mixed_iso.entries[0];
    assert_eq!(k1.status, MatchStatus::Ambiguous);
    assert_eq!(k1.left_amount, None);
    assert_eq!(k1.right_amount.as_deref(), Some("100.00"));
    assert_eq!(k1.currency, None);
    assert!(k1.reason.contains("Duplicate key (2 left, 1 right)"), "{}", k1.reason);
    assert!(k1.reason.contains("mixed currencies"), "{}", k1.reason);
    assert_eq!(
        buckets(&mixed_iso),
        [("EUR", "50.00", "0.00"), ("USD", "100.00", "100.00")]
    );
    // Settling an unresolved mixed group preserves None instead of summing across currencies.
    settle(&mut mixed_iso).unwrap();
    assert_eq!(mixed_iso.entries[0].left_amount, None);
    assert_eq!(mixed_iso.entries[0].right_amount.as_deref(), Some("100.00"));
    assert_eq!(mixed_iso.entries[0].currency, None);
    assert_eq!(
        buckets(&mixed_iso),
        [("EUR", "50.00", "0.00"), ("USD", "100.00", "100.00")]
    );

    // A pair that a review takes out of the group says its own currency again.
    let entry = &mut mixed_iso.entries[0];
    entry.status = MatchStatus::Matched;
    entry.left_values.truncate(1);
    entry.left_rows.truncate(1);
    settle(&mut mixed_iso).unwrap();
    assert_eq!(mixed_iso.entries[0].currency.as_deref(), Some("USD"));

    // 2. Ambiguous sign "$" mixed with ISO code "USD" inside one duplicate-key group.
    let sign_mix = reconcile(
        &import_csv("id,amount\nK2,USD 100.00\nK2,$50.00\n", "l.csv"),
        &import_csv("id,amount\nK2,USD 150.00\n", "r.csv"),
        &base_no_default,
    )
    .unwrap();
    assert_eq!(sign_mix.entries[0].status, MatchStatus::Ambiguous);
    assert_eq!(sign_mix.entries[0].left_amount, None);
    assert_eq!(sign_mix.entries[0].right_amount.as_deref(), Some("150.00"));
    assert_eq!(sign_mix.entries[0].currency, None);
    assert!(sign_mix.entries[0].reason.contains("mixed currencies"));
    assert_eq!(
        buckets(&sign_mix),
        [("$", "50.00", "0.00"), ("USD", "100.00", "150.00")]
    );

    // 3. Tagged currency + unlabeled amount when matching currency is required.
    let strict = ReconcileOptions {
        default_currency: None,
        require_matching_currency: true,
        ..base_options()
    };
    let strict_mix = reconcile(
        &import_csv("id,amount\nK3,USD 100.00\nK3,50.00\n", "l.csv"),
        &import_csv("id,amount\nK3,USD 150.00\n", "r.csv"),
        &strict,
    )
    .unwrap();
    assert_eq!(strict_mix.entries[0].status, MatchStatus::Ambiguous);
    assert_eq!(strict_mix.entries[0].left_amount, None);
    assert_eq!(strict_mix.entries[0].right_amount.as_deref(), Some("150.00"));
    assert_eq!(strict_mix.entries[0].currency, None);
    assert_eq!(
        buckets(&strict_mix),
        [("UNSPECIFIED", "50.00", "0.00"), ("USD", "100.00", "150.00")]
    );

    // 4. Consistent single-currency duplicate-key group still reports the group sum and currency.
    let same_cur = reconcile(
        &import_csv("id,amount\nK4,USD 100.00\nK4,USD 50.00\n", "l.csv"),
        &import_csv("id,amount\nK4,USD 150.00\n", "r.csv"),
        &base_no_default,
    )
    .unwrap();
    assert_eq!(same_cur.entries[0].status, MatchStatus::Ambiguous);
    assert_eq!(same_cur.entries[0].left_amount.as_deref(), Some("150.00"));
    assert_eq!(same_cur.entries[0].right_amount.as_deref(), Some("150.00"));
    assert_eq!(same_cur.entries[0].currency.as_deref(), Some("USD"));
    assert_eq!(same_cur.entries[0].reason, "Duplicate key (2 left, 1 right)");
    assert_eq!(buckets(&same_cur), [("USD", "150.00", "150.00")]);
}

#[test]
fn lowercase_default_and_column_currencies_share_normalized_iso_buckets() {
    // 1. Lowercase default_currency ("usd") merges with inline "USD" in one "USD" bucket.
    let default_usd = ReconcileOptions {
        default_currency: Some("usd".into()),
        ..base_options()
    };
    let report = reconcile(
        &import_csv("id,amount\na,USD 100.00\n", "l.csv"),
        &import_csv("id,amount\na,100.00\n", "r.csv"),
        &default_usd,
    )
    .unwrap();
    assert_eq!(report.summary.matched, 1);
    assert_eq!(report.summary.changed, 0);
    assert_eq!(report.entries[0].currency.as_deref(), Some("USD"));
    assert_eq!(report.summary.currency_totals.len(), 1);
    let usd = &report.summary.currency_totals[0];
    assert_eq!(usd.currency, "USD");
    assert_eq!(usd.left_total, "100.00");
    assert_eq!(usd.right_total, "100.00");
    assert_eq!(usd.difference, "0.00");
    assert_eq!(usd.matched_total, "100.00");

    // 2. Lowercase currency column ("eur") merges with inline "EUR"/"€" and uppercase "EUR".
    let mut with_col = ReconcileOptions {
        default_currency: None,
        ignore_case: true,
        ..base_options()
    };
    with_col.mappings.push(ColumnMapping {
        left: "currency".into(),
        right: "currency".into(),
        is_key: false,
        is_amount: false,
        is_date: false,
        is_currency: true,
        is_phone: false,
    });
    let col_report = reconcile(
        &import_csv("id,amount,currency\na,EUR 75.50,eur\nb,€24.50,eur\n", "l.csv"),
        &import_csv("id,amount,currency\na,75.50,eur\nb,24.50,EUR\n", "r.csv"),
        &with_col,
    )
    .unwrap();
    assert_eq!(col_report.summary.matched, 2);
    assert_eq!(col_report.summary.changed, 0);
    assert_eq!(col_report.summary.currency_totals.len(), 1);
    let eur = &col_report.summary.currency_totals[0];
    assert_eq!(eur.currency, "EUR");
    assert_eq!(eur.left_total, "100.00");
    assert_eq!(eur.right_total, "100.00");
    assert_eq!(eur.difference, "0.00");
    assert_eq!(eur.matched_total, "100.00");
}

#[test]
fn amounts_and_currency_codes_are_read_as_the_review_screen_reads_them() {
    // The page works totals out again during a review and is tested against the same file.
    let shared: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../apps/desktop/tests/fixtures/data-amounts.json"
    ))
    .unwrap();
    let codes: Vec<&str> = shared["codes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c.as_str())
        .collect();
    assert_eq!(codes, ISO_CODES.split_whitespace().collect::<Vec<_>>());
    for case in shared["amounts"].as_array().unwrap() {
        let read = read_amount(case["text"].as_str().unwrap());
        assert_eq!(
            read.as_ref().map(|a| a.value.format_fixed(2)).as_deref(),
            case["value"].as_str(),
            "{case}"
        );
        assert_eq!(read.and_then(|a| a.currency), case["currency"].as_str(), "{case}");
    }
}
