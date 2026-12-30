//! Aggregate a projected view in one pass. Distinct axes and their cross product
//! stay bounded, regardless of the number of input rows.
use ff_core::{FfError, Result};
use serde_json::{json, Value};
use std::borrow::Cow;
use std::collections::HashMap;

fn invalid() -> FfError {
    FfError::invalid("Check the fields and calculation in Summary.")
}

pub fn group<'a>(text: Cow<'a, str>, period: &str, convention: &str) -> Cow<'a, str> {
    if period == "display" {
        return text;
    }
    let Some((year, month, _)) = crate::data::dates::parse_date(&text, convention) else {
        return text;
    };
    match period {
        "month" => format!("{year:04}-{month:02}").into(),
        "quarter" => format!("{year:04} Q{}", (month - 1) / 3 + 1).into(),
        "year" => format!("{year:04}").into(),
        _ => text,
    }
}

#[derive(Default, Clone, Copy)]
struct Stats {
    count: usize,
    sum: f64,
    compensation: f64,
    min: f64,
    max: f64,
}

impl Stats {
    fn add(&mut self, value: f64) {
        if self.count == 0 {
            self.min = value;
            self.max = value;
        }
        self.count += 1;
        self.min = self.min.min(value);
        self.max = self.max.max(value);
        // Compensate rounding when a long run of small amounts is added.
        let delta = value - self.compensation;
        let next = self.sum + delta;
        self.compensation = (next - self.sum) - delta;
        self.sum = next;
    }
    fn value(&self, calc: &str, total: f64) -> Result<Option<f64>> {
        if self.count == 0 {
            return Ok(None);
        }
        let n = match calc {
            "sum" => self.sum,
            "average" => self.sum / self.count as f64,
            "count" => self.count as f64,
            "smallest" => self.min,
            "largest" => self.max,
            "share" if total == 0. => {
                return Err(FfError::invalid("The total is zero. Choose a different calculation."))
            }
            "share" => 100. * self.sum / total,
            // One row or column without a total has no percentage, and the others still do.
            "shareRow" | "shareColumn" if total == 0. => return Ok(None),
            "shareRow" | "shareColumn" => 100. * self.sum / total,
            _ => return Err(invalid()),
        };
        if !n.is_finite() {
            return Err(FfError::invalid(
                "The summary would be too large. Filter the rows first.",
            ));
        }
        Ok(Some(n))
    }
}

const WIDTH: usize = 24;
fn index<'a>(map: &mut HashMap<Cow<'a, str>, usize>, key: Cow<'a, str>, limit: usize) -> Result<usize> {
    let next = map.len();
    if key.len() > 512 {
        return Err(FfError::invalid("Choose a shorter label for grouping."));
    }
    let pos = *map.entry(key).or_insert(next);
    if pos >= limit {
        return Err(FfError::invalid(
            "Too many groups. Filter the rows or choose a field with fewer values.",
        ));
    }
    Ok(pos)
}
fn labels(map: HashMap<Cow<'_, str>, usize>) -> Vec<String> {
    let mut names = vec![String::new(); map.len()];
    for (name, i) in map {
        names[i] = name.into_owned();
    }
    names
}

pub fn aggregate<'a>(
    config: &Value,
    records: impl IntoIterator<Item = (Cow<'a, str>, Cow<'a, str>, &'a str, &'a str)>,
    convention: &str,
) -> Result<Value> {
    let filtered = records
        .into_iter()
        .filter(|(name, col, text, _)| !name.trim().is_empty() || !col.trim().is_empty() || !text.trim().is_empty());
    aggregate_with(config, filtered, convention, |_, text| {
        Ok(text.trim().parse::<f64>().ok().filter(|n| n.is_finite()))
    })
}

pub fn aggregate_with<'a>(
    config: &Value,
    records: impl IntoIterator<Item = (Cow<'a, str>, Cow<'a, str>, &'a str, &'a str)>,
    convention: &str,
    mut number: impl FnMut(usize, &str) -> Result<Option<f64>>,
) -> Result<Value> {
    let calc = config["calc"]
        .as_str()
        .filter(|v| {
            matches!(
                *v,
                "sum" | "count" | "average" | "smallest" | "largest" | "share" | "shareRow" | "shareColumn"
            )
        })
        .ok_or_else(invalid)?;
    let period = config["period"]
        .as_str()
        .filter(|v| matches!(*v, "display" | "month" | "quarter" | "year"))
        .ok_or_else(invalid)?;
    let mut lines = Vec::<([Stats; WIDTH], Stats)>::new();
    let mut totals = [Stats::default(); WIDTH];
    let mut total = Stats::default();
    let (mut rows, mut cols) = (HashMap::new(), HashMap::new());
    let mut count = 0usize;
    let mut first_currency = None;
    let mut mixed_currencies = false;
    for (name, col, text, currency) in records {
        let i = index(&mut rows, group(name, period, convention), 400)?;
        let j = index(&mut cols, col, WIDTH)?;
        if i == lines.len() {
            lines.push(([Stats::default(); WIDTH], Stats::default()));
        }
        count += 1;
        let measured = number(count - 1, text)?;
        let n = if calc == "count" {
            1.
        } else {
            let Some(number) = measured else {
                continue;
            };
            // Only contributing values matter. Keep one borrowed label, never a list of codes.
            if !mixed_currencies {
                let code = currency.trim();
                if !code.is_empty() {
                    mixed_currencies = !first_currency.get_or_insert(code).eq_ignore_ascii_case(code);
                }
            }
            number
        };
        lines[i].0[j].add(n);
        lines[i].1.add(n);
        totals[j].add(n);
        total.add(n);
    }
    let columns = labels(cols);
    let values = |cells: &[Stats; WIDTH], group: &Stats| {
        cells[..columns.len()]
            .iter()
            .zip(&totals)
            .map(|(s, column)| {
                let whole = match calc {
                    "shareRow" => group,
                    "shareColumn" => column,
                    _ => &total,
                };
                s.value(calc, whole.sum)
            })
            .collect::<Result<Vec<_>>>()
    };
    let rows = labels(rows)
        .into_iter()
        .zip(lines)
        .map(|(label, (cells, group))| {
            let whole = if calc == "shareRow" { &group } else { &total };
            Ok(json!({"label":label,"values":values(&cells, &group)?,"total":group.value(calc, whole.sum)?}))
        })
        .collect::<Result<Vec<_>>>()?;
    let sums = values(&totals, &total)?;
    Ok(json!({
        "count":count,"skipped":count-total.count,"rows":rows,"columns":columns,"totals":sums,
        "total":total.value(calc,total.sum)?,"mixedCurrencies":mixed_currencies
    }))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totals_use_rows_instead_of_averaging_averages() {
        let rows = [
            ("Cork", "open", "1"),
            ("Cork", "open", "3"),
            ("Dublin", "paid", "8"),
            ("Galway", "open", "oops"),
        ];
        for (calc, expected) in [
            ("sum", 12.),
            ("average", 4.),
            ("smallest", 1.),
            ("largest", 8.),
            ("count", 4.),
            ("share", 100.),
        ] {
            let p = json!({"rows":1,"columns":2,"values":3,"calc":calc,"period":"display"});
            let answer = aggregate(
                &p,
                rows.iter()
                    .map(|&(a, b, c)| (Cow::Borrowed(a), Cow::Borrowed(b), c, "")),
                "ymd",
            )
            .unwrap();
            assert_eq!(answer["total"], expected);
            if calc == "share" {
                assert_eq!(answer["rows"][0]["total"], 100. * 4. / 12.);
                assert_eq!(answer["skipped"], 1);
            }
        }
    }
    #[test]
    fn percentages_compare_with_the_row_or_the_column() {
        let rows = [
            ("Cork", "open", "1"),
            ("Cork", "paid", "3"),
            ("Dublin", "paid", "9"),
            ("Kerry", "open", "0"),
        ];
        let ask = |calc: &str| {
            let p = json!({"rows":1,"columns":2,"values":3,"calc":calc,"period":"display"});
            let records = rows
                .iter()
                .map(|&(a, b, c)| (Cow::Borrowed(a), Cow::Borrowed(b), c, ""));
            aggregate(&p, records, "ymd").unwrap()
        };
        let row = ask("shareRow");
        assert_eq!(
            row["rows"][0],
            json!({"label":"Cork","values":[25.0,75.0],"total":100.0})
        );
        assert_eq!(
            row["rows"][2],
            json!({"label":"Kerry","values":[null,null],"total":null})
        );
        assert_eq!(row["totals"], json!([100. * 1. / 13., 100. * 12. / 13.]));
        let column = ask("shareColumn");
        assert_eq!(column["rows"][0]["values"], json!([100.0, 25.0]));
        assert_eq!(column["rows"][1]["total"], 100. * 9. / 13.);
        assert_eq!(
            (&column["totals"], &column["total"]),
            (&json!([100.0, 100.0]), &json!(100.0))
        );
    }
    #[test]
    fn a_million_rows_need_only_a_small_answer() {
        let p = json!({"rows":1,"columns":2,"values":3,"calc":"sum","period":"display"});
        let rows = (0..1_000_000).map(|i| {
            (
                Cow::Borrowed(if i % 2 == 0 { "Cork" } else { "Galway" }),
                Cow::Borrowed(if i % 3 == 0 { "paid" } else { "open" }),
                "0.10",
                if i == 999_999 { "EUR" } else { "USD" },
            )
        });
        let answer = aggregate(&p, rows, "ymd").unwrap();
        assert_eq!(answer["count"], 1_000_000);
        assert_eq!(answer["total"], 100000.);
        assert_eq!(answer["mixedCurrencies"], true);
        assert!(answer.to_string().len() < 1_000);
    }
    #[test]
    fn only_different_currencies_of_contributing_amounts_trigger_a_warning() {
        let rows = [("2", " usd "), ("5", "USD"), ("1", ""), ("oops", "EUR"), ("0", "EUR")];
        let check = |calc: &str, n| {
            let p = json!({"calc":calc,"period":"display"});
            let records = rows
                .iter()
                .take(n)
                .map(|&(amount, code)| (Cow::Borrowed("All rows"), Cow::Borrowed(""), amount, code));
            aggregate(&p, records, "ymd").unwrap()["mixedCurrencies"] == true
        };
        assert!(!check("sum", 4));
        assert!(check("sum", 5));
        assert!(!check("count", 5));
    }
    #[test]
    fn too_many_distinct_values_are_refused_instead_of_truncated() {
        let p = json!({"rows":1,"columns":0,"values":1,"calc":"count","period":"display"});
        assert!(aggregate(
            &p,
            (0..2000).map(|n| (Cow::Owned(n.to_string()), Cow::Borrowed(""), "", "")),
            "ymd"
        )
        .is_err());
    }
    #[test]
    fn empty_inserted_rows_are_not_counted_as_orders() {
        let rows = [
            ("Cork", "paid", "10"),
            ("", "", ""),
            ("Dublin", "open", "20"),
            ("  ", "", " "),
        ];
        for (calc, want) in [("count", 2.), ("sum", 30.), ("average", 15.)] {
            let p = json!({"rows":1,"columns":2,"values":3,"calc":calc,"period":"display"});
            let answer = aggregate(
                &p,
                rows.iter()
                    .map(|&(a, b, c)| (Cow::Borrowed(a), Cow::Borrowed(b), c, "")),
                "ymd",
            )
            .unwrap();
            assert_eq!(answer["count"], 2);
            assert_eq!(answer["total"], want);
        }
    }
    #[test]
    fn aggregate_with_keeps_empty_key_rows_in_sync_with_calculated_values() {
        let rows = [("Cork", "", ""), ("", "", ""), ("Dublin", "", "")];
        let vals = [10., 25., 5.];
        let p = json!({"rows":1,"columns":0,"values":1,"calc":"sum","period":"display"});
        let answer = aggregate_with(
            &p,
            rows.iter()
                .map(|&(a, b, c)| (Cow::Borrowed(a), Cow::Borrowed(b), c, "")),
            "ymd",
            |i, _| Ok(Some(vals[i])),
        )
        .unwrap();
        assert_eq!(answer["count"], 3);
        assert_eq!(answer["total"], 40.);
    }
}
