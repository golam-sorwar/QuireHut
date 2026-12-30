use ff_convert::{data::reconcile, workbook};
use ff_core::{
    protocol::{Input, JSON_LIMIT},
    DataImportOptions, FfError, Result,
};
use serde::Serialize;
use serde_json::Value;
use std::path::Path;
use std::{fs::File, io::Read};

fn reply(answer: &impl Serialize, limit: usize) -> Result<Value> {
    // Count encoded bytes including escapes and the worker envelope before building the JSON tree.
    reconcile::check_message(answer, limit).map_err(|_| workbook::too_wide())?;
    serde_json::to_value(answer).map_err(|_| FfError::invalid("The sheet could not be shown. Choose another sheet."))
}

pub(crate) fn run(kind: &str, inputs: &[Input], params: &Value, out: Option<&Path>) -> Result<Value> {
    if kind == "sheet.new" && inputs.is_empty() {
        workbook::save::blank(File::create(out.ok_or(FfError::PermissionDenied)?)?)?;
        return Ok(Value::Bool(true));
    }
    if kind == "sheet.aggregate" && inputs.is_empty() && out.is_none() {
        use std::borrow::Cow;
        let config = &params["config"];
        let convention = params["convention"].as_str().unwrap_or("ymd");
        let records = params["data"]
            .as_array()
            .filter(|r| r.len() <= 100_000)
            .ok_or_else(workbook::too_wide)?;
        let rows = records
            .iter()
            .map(|r| {
                let field = |i: usize| r[i].as_str().ok_or_else(workbook::too_wide);
                let currency = if r.get(3).is_some() { field(3)? } else { "" };
                Ok((Cow::Borrowed(field(0)?), Cow::Borrowed(field(1)?), field(2)?, currency))
            })
            .collect::<Result<Vec<_>>>()?;
        let answer = if let Some(detail) = params["detail"].as_object() {
            let row = detail.get("row").and_then(Value::as_str);
            let col = detail.get("column").and_then(Value::as_str);
            let period = config["period"].as_str().unwrap_or("display");
            let matches = rows
                .into_iter()
                .enumerate()
                .filter_map(|(i, (key, c, _, _))| {
                    (row.is_none_or(|v| workbook::summary::group(key, period, convention) == v)
                        && col.is_none_or(|v| c == v))
                    .then_some(i)
                })
                .collect::<Vec<_>>();
            serde_json::json!({"matches":matches})
        } else {
            workbook::summary::aggregate(config, rows, convention)?
        };
        return reply(&answer, 999_000);
    }
    if kind == "sheet.export" {
        let path = out.ok_or_else(|| FfError::invalid("Choose a destination for the copy."))?;
        let table: ff_core::DataTable =
            serde_json::from_value(params["table"].clone()).map_err(|_| FfError::invalid("Select a table to save."))?;
        let width = table.headers.len();
        if inputs.len() > 1
            || width == 0
            || width > 16384
            || table.rows.len() > 1_048_575
            || table.rows.len().saturating_mul(width) > 5_000_000
            || table.rows.iter().any(|r| r.cells.len() != width)
        {
            return Err(FfError::invalid("Select a smaller, rectangular table to save."));
        }
        let bytes = match params["format"].as_str() {
            Some("csv") => ff_convert::data::export_table_csv(&table).into_bytes(),
            Some("xlsx") => ff_convert::data::export_table_xlsx(&table)?,
            _ => return Err(FfError::invalid("Choose Excel or CSV.")),
        };
        std::fs::write(path, &bytes)?;
        return Ok(serde_json::json!({"bytes":bytes.len(),"format":params["format"]}));
    }
    let [input] = inputs else {
        return Err(FfError::invalid("Choose one spreadsheet."));
    };
    if matches!(kind, "sheet.edit" | "sheet.check") {
        if (kind == "sheet.edit") != out.is_some() {
            return Err(FfError::PermissionDenied);
        }
        return workbook::edit::run(&input.path, &input.name, params, out);
    }
    if out.is_some() || !matches!(kind, "sheet.summary" | "sheet.content" | "sheet.plain") {
        return Err(FfError::invalid("This spreadsheet is read only."));
    }
    let options: DataImportOptions = match params.get("options") {
        None | Some(Value::Null) => Default::default(),
        Some(v) => serde_json::from_value(v.clone()).map_err(|_| FfError::invalid("Check the reading options."))?,
    };
    let limit = JSON_LIMIT as usize - br#"{"tool":}"#.len();
    if kind == "sheet.summary" && params["windowed"] == true {
        let store = workbook::store::Store::preview(File::open(&input.path)?, &input.name, "", &options)?;
        let mut book = reply(&store.summary(), limit)?;
        book["windowed"] = Value::Bool(true);
        return Ok(book);
    }
    let mut bytes = Vec::new();
    File::open(&input.path)?
        .take(workbook::MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if kind == "sheet.summary" {
        return reply(&workbook::summary(&bytes, &input.name, &options)?, limit);
    }
    let sheet = params
        .get("sheet")
        .and_then(Value::as_str)
        .ok_or_else(|| FfError::invalid("Choose a sheet."))?;
    if kind == "sheet.plain" {
        return workbook::plain(&bytes, &input.name, sheet, &options);
    }
    reply(&workbook::content(&bytes, &input.name, sheet, &options)?, limit)
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn new_spreadsheet_contains_a_blank_grid_and_requires_output() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("blank.xlsx");
        assert!(run("sheet.new", &[], &json!({}), None).is_err());
        assert_eq!(run("sheet.new", &[], &json!({}), Some(&path)).unwrap(), true);
        let sheet =
            workbook::store::Store::open(File::open(path).unwrap(), "blank.xlsx", "", &Default::default()).unwrap();
        assert!(sheet.rows() >= 100 && sheet.columns() >= 26);
        assert_eq!(sheet.raw(0, 0), "");
    }
    #[test]
    fn small_sheet_projection_matches_the_rows_behind_each_month() {
        let mut p = json!({"config":{"rows":1,"columns":2,"values":3,"calc":"sum","period":"month"},"convention":"dmy",
            "data":[["01/02/2025","Open","001"],["01/03/2025","Open","9"],["03/02/2025","Open","4"],["04/02/2025","Closed","8"]]});
        let answer = run("sheet.aggregate", &[], &p, None).unwrap();
        assert_eq!(answer["rows"][0]["label"], "2025-02");
        assert_eq!(answer["rows"][0]["values"], json!([5., 8.]));
        assert_eq!(answer["mixedCurrencies"], false);
        p["data"][0] = json!(["01/02/2025", "Open", "001", "USD"]);
        p["data"][2] = json!(["03/02/2025", "Open", "4", "EUR"]);
        assert_eq!(run("sheet.aggregate", &[], &p, None).unwrap()["mixedCurrencies"], true);
        p["detail"] = json!({"row":"2025-02","column":"Open"});
        assert_eq!(run("sheet.aggregate", &[], &p, None).unwrap()["matches"], json!([0, 2]));
        p["data"] = json!([["missing"]]);
        assert!(run("sheet.aggregate", &[], &p, None).is_err());
    }
    #[test]
    fn the_visible_table_saves_as_data_and_never_formula_code() {
        let tmp = tempfile::tempdir().unwrap();
        let table = ff_convert::data::import_clipboard_cells("Order\tCheck\n000127\t=1+1").unwrap();
        for format in ["csv", "xlsx"] {
            let file = tmp.path().join(format);
            let params = json!({"table":table,"format":format});
            let saved = run("sheet.export", &[], &params, Some(&file)).unwrap();
            let bytes = std::fs::read(&file).unwrap();
            assert_eq!(saved["bytes"], bytes.len());
            if format == "csv" {
                assert!(String::from_utf8(bytes).unwrap().contains("000127,'=1+1"))
            } else {
                assert!(bytes.starts_with(b"PK"))
            }
        }
    }
    #[test]
    fn escaped_text_must_fit_the_worker_reply_or_offer_the_plain_table() {
        let result = reply(
            &"
"
            .repeat(12),
            20,
        )
        .unwrap_err();
        assert!(result.to_string().contains("Open the plain table"));
    }
    #[test]
    fn only_a_single_open_input_supplies_sheet_data_and_the_source_stays_intact() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("orders.csv");
        let body = b"Order,City\n000127,Cork\n";
        std::fs::write(&path, body).unwrap();
        let files = [Input {
            path: path.clone(),
            name: "orders.csv".into(),
            ..Default::default()
        }];
        let book = run("sheet.summary", &files, &json!({}), None).unwrap();
        assert_eq!(book["sheets"][0]["columns"], 2);
        let p = json!({"sheet":"orders.csv","options":{}});
        let sheet = run("sheet.content", &files, &p, None).unwrap();
        assert_eq!(sheet["rows"][1]["cells"][0]["raw"], "000127");
        let plain = run("sheet.plain", &files, &p, None).unwrap();
        assert_eq!(plain["rows"][0]["cells"][0], "000127");
        assert_eq!(plain["heading"], 1);
        assert!(run("sheet.plain", &files, &p, Some(&path)).is_err());
        assert!(run("sheet.content", &[], &p, None).is_err());
        assert!(run("sheet.write", &files, &p, None).is_err());
        assert!(run("sheet.content", &files, &p, Some(&path)).is_err());
        assert_eq!(std::fs::read(path).unwrap(), body);
    }
}
