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
    let [input] = inputs else {
        return Err(FfError::invalid("Choose one spreadsheet."));
    };
    if out.is_some() || !matches!(kind, "sheet.summary" | "sheet.content") {
        return Err(FfError::invalid("This spreadsheet is read only."));
    }
    let options: DataImportOptions = match params.get("options") {
        None | Some(Value::Null) => Default::default(),
        Some(v) => serde_json::from_value(v.clone()).map_err(|_| FfError::invalid("Check the reading options."))?,
    };
    let limit = JSON_LIMIT as usize - br#"{"tool":}"#.len();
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
    reply(&workbook::content(&bytes, &input.name, sheet, &options)?, limit)
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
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
        assert!(run("sheet.content", &[], &p, None).is_err());
        assert!(run("sheet.write", &files, &p, None).is_err());
        assert!(run("sheet.content", &files, &p, Some(&path)).is_err());
        assert_eq!(std::fs::read(path).unwrap(), body);
    }
}
