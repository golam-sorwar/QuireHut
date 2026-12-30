//! Sandboxed tool dispatch inside the worker process for Data Studio, structured comparisons,
//! templates, visual assets and developer tools.
use crate::pipeline;
use ff_convert::{data, diff};
use ff_core::{protocol::Input, *};
use serde_json::{json, Value};
use std::path::Path;

fn parse_param<T: serde::de::DeserializeOwned>(v: &Value, key: &str) -> Result<T> {
    let raw = v.get(key).cloned().unwrap_or(Value::Null);
    serde_json::from_value(raw).map_err(|e| FfError::invalid(format!("invalid {key}: {e}")))
}

fn parse_opt<T: serde::de::DeserializeOwned + Default>(v: &Value, key: &str) -> Result<T> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(T::default()),
        Some(raw) => serde_json::from_value(raw.clone()).map_err(|e| FfError::invalid(format!("invalid {key}: {e}"))),
    }
}

fn transform_steps(params: &Value) -> Result<Vec<TransformStep>> {
    let steps: Vec<TransformStep> = parse_opt(params, "steps")?;
    if steps.len() > 64 {
        return Err(FfError::invalid("too many transform steps"));
    }
    Ok(steps)
}

// Only pass recognised steps to the preview. Mapping profiles from earlier versions
// have no steps and continue to load separately.
fn checked_profile(profile: Value) -> Result<Value> {
    if profile.get("steps").is_none() {
        return Ok(profile);
    }
    if profile["version"] != 1 || !profile["steps"].is_array() {
        return Err(FfError::invalid("choose a saved list of transform steps"));
    }
    Ok(json!({"version":1,"steps":transform_steps(&profile)?}))
}

const REPLY_LIMIT: usize = protocol::JSON_LIMIT as usize - br#"{"tool":}"#.len();
const REPORT_LIMIT: usize = 256 << 20;

/// One immutable comparison per dedicated worker. Only the small, editable form needs
/// pairing suggestions or a round trip through the page before export.
pub struct Comparison {
    report: ReconcileReport,
    starts: Vec<usize>,
}

impl Comparison {
    fn page(&self, index: usize) -> Result<Value> {
        let &start = self
            .starts
            .get(index)
            .ok_or_else(|| FfError::invalid("Choose a results page."))?;
        let total = self.report.entries.len();
        let end = self.starts.get(index + 1).copied().unwrap_or(total);
        Ok(json!({"entries": &self.report.entries[start..end],
            "page": {"index": index, "count": self.starts.len(), "start": start, "total": total}}))
    }

    fn open(mut report: ReconcileReport) -> Result<(Self, Value)> {
        let entries = std::mem::take(&mut report.entries);
        data::reconcile::check_message(&report, REPLY_LIMIT)?;
        let mut header = serde_json::to_value(&report).map_err(|_| FfError::invalid("reconcile report"))?;
        report.entries = entries;
        let mut starts = Vec::new();
        let mut wide = Vec::new();
        let mut start = 0;
        while start < report.entries.len() {
            let mut end = (start + 500).min(report.entries.len());
            // Keep groups intact. A single unusually wide group can occupy its own frame.
            while data::reconcile::check_message(&report.entries[start..end], 1 << 20).is_err() {
                if end == start + 1 {
                    data::reconcile::check_message(&report.entries[start], REPLY_LIMIT)?;
                    wide.push(starts.len());
                    break;
                }
                end = start + (end - start) / 2;
            }
            starts.push(start);
            start = end;
        }
        let session = Self { report, starts };
        // Include page metadata before offering the first page. Never promise an unreadable later page.
        for index in wide.into_iter().filter(|&i| i != 0) {
            data::reconcile::check_message(&session.page(index)?, REPLY_LIMIT)?;
        }
        let mut first = session.page(0)?;
        header["entries"] = first["entries"].take();
        header["page"] = first["page"].take();
        data::reconcile::check_message(&header, REPLY_LIMIT)?;
        Ok((session, header))
    }

    pub fn request(slot: &mut Option<Self>, kind: &str, mut params: Value, out: Option<&Path>) -> Result<Value> {
        if kind == "data.reconcile" && out.is_none() {
            let options: ReconcileOptions = parse_param(&params, "options")?;
            let mut table = |name: &str| -> Result<DataTable> {
                serde_json::from_value(params[name].take()).map_err(|_| FfError::invalid("Choose both tables."))
            };
            let left = table("leftTable")?;
            let right = table("rightTable")?;
            let report = data::reconcile::compare_for_worker(&left, &right, &options, REPORT_LIMIT)?;
            if report.entries.is_empty() || data::reconcile::check_message(&report, 8 << 20).is_ok() {
                return editable_report(left, right, report);
            }
            drop((left, right));
            let (session, first) = Self::open(report)?;
            *slot = Some(session);
            return Ok(first);
        }
        let session = slot
            .as_ref()
            .ok_or_else(|| FfError::invalid("Compare the tables again."))?;
        match kind {
            "data.page" if out.is_none() => session.page(parse_param(&params, "index")?),
            "data.export" if params.get("report").is_none() => export_report(&session.report, &params, out),
            _ => Err(FfError::PermissionDenied),
        }
    }
}

fn editable_report(left: DataTable, right: DataTable, report: ReconcileReport) -> Result<Value> {
    let groups = data::pair_repeated_keys(&left, &right, &report)?;
    drop((left, right));
    let mut value = serde_json::to_value(report).map_err(|_| FfError::invalid("reconcile report"))?;
    // The page splits a group by these when a person accepts it, so the rules stay here.
    for (entry, pairs) in groups {
        value["entries"][entry]["pairs"] = pairs
            .into_iter()
            .map(|p| json!({ "left": p.left, "right": p.right, "diffs": p.diffs }))
            .collect();
    }
    data::reconcile::check_message(&value, REPLY_LIMIT)?;
    Ok(value)
}

fn export_report(report: &ReconcileReport, params: &Value, out: Option<&Path>) -> Result<Value> {
    use std::io::{BufWriter, Write};
    let dest = out.ok_or_else(|| FfError::invalid("missing output staging path"))?;
    let format = params["format"].as_str().unwrap_or("xlsx").to_ascii_lowercase();
    match format.as_str() {
        "xlsx" => std::fs::write(dest, data::export_xlsx(report)?)?,
        "csv" => std::fs::write(dest, data::export_csv_exceptions(report))?,
        "json" => {
            let mut out = BufWriter::new(std::fs::File::create(dest)?);
            data::export::write_json(report, &mut out)?;
            out.flush()?;
        }
        other => return Err(FfError::unsupported(format!("export format {other}"))),
    }
    Ok(json!({ "bytes": std::fs::metadata(dest)?.len(), "format": format }))
}

pub fn run(kind: &str, inputs: &[Input], params: &Value, out: Option<&Path>) -> Result<Value> {
    if kind == "api.table" {
        let [input] = inputs else {
            return Err(FfError::PermissionDenied);
        };
        let secrets: Vec<String> =
            serde_json::from_value(params["secrets"].clone()).map_err(|_| FfError::PermissionDenied)?;
        crate::api_table::write(&input.path, out.ok_or(FfError::PermissionDenied)?, &secrets)?;
        return Ok(json!(true));
    }
    if kind == "notes.preview" && out.is_none() {
        let mut batch = ff_convert::notes_import::Batch::default();
        let mut left = 32 << 20;
        let mut files = vec![];
        for input in inputs {
            use std::io::Read;
            let file = std::fs::File::open(&input.path)?;
            let modified = file
                .metadata()?
                .modified()
                .ok()
                .and_then(|v| v.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |v| v.as_millis() as u64);
            let mut bytes = Vec::new();
            file.take(left + 1).read_to_end(&mut bytes)?;
            left = left
                .checked_sub(bytes.len() as u64)
                .ok_or_else(|| FfError::invalid("Choose up to 32 MiB of notes."))?;
            files.push((input.name.clone(), bytes, modified));
        }
        batch.add_all(&files)?;
        return batch.answer();
    }
    if kind.starts_with("words.") {
        return crate::words::run(kind, inputs, params, out);
    }
    if kind.starts_with("calendar.") {
        return crate::calendar::run(kind, inputs, params, out);
    }
    if kind.starts_with("sheet.") {
        return crate::sheet::run(kind, inputs, params, out);
    }
    if kind == "api.import" && out.is_none() {
        return crate::api_import::import(inputs, params);
    }
    if kind == "api.guide" && inputs.is_empty() {
        return crate::api_import::guide(
            params,
            out.ok_or_else(|| FfError::invalid("Choose a PDF destination."))?,
        );
    }
    if kind == "api.project.open" {
        return crate::api_project::open(inputs);
    }
    if kind.starts_with("api.") {
        return crate::api::run(kind, inputs, params, out);
    }
    match kind {
        "data.import" => {
            let input = inputs
                .first()
                .ok_or_else(|| FfError::invalid("choose a data file to open"))?;
            let bytes = pipeline::read(input)?;
            let opts: DataImportOptions = parse_opt(params, "options")?;
            let table = data::import_bytes(&bytes, &input.name, &opts)?;
            serde_json::to_value(table).map_err(|_| FfError::invalid("data table"))
        }
        "data.reconcile" => {
            let options: ReconcileOptions = parse_param(params, "options")?;
            // Only a side without a table of its own has a file, in left, right order.
            let mut files = inputs.iter();
            let left_table: DataTable = if let Some(v) = params.get("leftTable").filter(|v| !v.is_null()) {
                serde_json::from_value(v.clone()).map_err(|e| FfError::invalid(format!("left table: {e}")))?
            } else {
                let left_in = files.next().ok_or_else(|| FfError::invalid("choose a left dataset"))?;
                let left_opts: DataImportOptions = parse_opt(params, "leftOptions")?;
                data::import_bytes(&pipeline::read(left_in)?, &left_in.name, &left_opts)?
            };
            let right_table: DataTable = if let Some(v) = params.get("rightTable").filter(|v| !v.is_null()) {
                serde_json::from_value(v.clone()).map_err(|e| FfError::invalid(format!("right table: {e}")))?
            } else {
                let right_in = files.next().ok_or_else(|| FfError::invalid("choose a right dataset"))?;
                let right_opts: DataImportOptions = parse_opt(params, "rightOptions")?;
                data::import_bytes(&pipeline::read(right_in)?, &right_in.name, &right_opts)?
            };
            let report = data::reconcile::compare_for_worker(&left_table, &right_table, &options, REPLY_LIMIT)?;
            editable_report(left_table, right_table, report)
        }
        "data.loadProfile" => {
            let input = inputs
                .first()
                .ok_or_else(|| FfError::invalid("choose a profile JSON file"))?;
            let bytes = pipeline::read(input)?;
            if bytes.len() > 4 << 20 {
                return Err(FfError::invalid("the profile file is too large"));
            }
            let val: Value =
                serde_json::from_slice(&bytes).map_err(|e| FfError::invalid(format!("invalid profile JSON: {e}")))?;
            checked_profile(val)
        }
        "data.saveProfile" => {
            let dest = out.ok_or_else(|| FfError::invalid("missing output staging path"))?;
            let profile = params
                .get("profile")
                .ok_or_else(|| FfError::invalid("missing profile data"))?;
            let bytes = serde_json::to_vec_pretty(&checked_profile(profile.clone())?)
                .map_err(|_| FfError::invalid("profile"))?;
            if bytes.len() > 4 << 20 {
                return Err(FfError::invalid("the profile is too large to reopen"));
            }
            std::fs::write(dest, &bytes)?;
            Ok(json!({ "bytes": bytes.len() }))
        }
        "data.export" => {
            let mut report: ReconcileReport = parse_param(params, "report")?;
            data::settle(&mut report)?;
            export_report(&report, params, out)
        }
        "data.transform" => {
            let steps = transform_steps(params)?;
            let opts: DataImportOptions = parse_opt(params, "options")?;
            let mut files = inputs.iter();
            let mut table: DataTable = if let Some(v) = params.get("table").filter(|v| !v.is_null()) {
                serde_json::from_value(v.clone()).map_err(|e| FfError::invalid(format!("table: {e}")))?
            } else {
                let input = files
                    .next()
                    .ok_or_else(|| FfError::invalid("choose a table to change"))?;
                data::import_bytes(&pipeline::read(input)?, &input.name, &opts)?
            };
            let right = if let Some(v) = params.get("rightTable").filter(|v| !v.is_null()) {
                Some(serde_json::from_value(v.clone()).map_err(|e| FfError::invalid(format!("right table: {e}")))?)
            } else if let Some(input) = files.next() {
                Some(data::import_bytes(&pipeline::read(input)?, &input.name, &opts)?)
            } else {
                None
            };
            for step in &steps {
                table = data::apply_transform(&table, step, right.as_ref())?;
            }
            serde_json::to_value(table).map_err(|_| FfError::invalid("transformed table"))
        }
        "data.paste" => {
            let text = params.get("text").and_then(Value::as_str).unwrap_or("");
            if text.trim().is_empty() {
                return Err(FfError::invalid("paste a table first"));
            }
            let table = data::import_clipboard_cells(text)?;
            serde_json::to_value(table).map_err(|_| FfError::invalid("data table"))
        }
        "devtools.logPage" => {
            let input = inputs.first().ok_or_else(|| FfError::invalid("Choose a log file."))?;
            crate::text_files::page(&input.path, params)
        }
        "devtools.open" if params.get("encoding").is_some() => {
            let input = inputs.first().ok_or_else(|| FfError::invalid("Choose a text file."))?;
            crate::text_files::open(&input.path, params)
        }
        "devtools.open" => {
            use std::io::Read;
            let file = inputs.first().ok_or_else(|| FfError::invalid("Choose a text file."))?;
            let mut text = String::new();
            std::fs::File::open(&file.path)?
                .take((2 << 20) + 1)
                .read_to_string(&mut text)
                .map_err(|_| FfError::invalid("Choose a UTF-8 text file up to 2 MiB."))?;
            if text.len() > 2 << 20 || text.contains('\0') {
                return Err(FfError::invalid("Choose a UTF-8 text file up to 2 MiB."));
            }
            Ok(json!({"text": text.strip_prefix('\u{feff}').unwrap_or(&text)}))
        }
        "devtools.convert" => {
            use ff_convert::devtools::{
                structured::{convert_structured, StructuredFormat},
                studio,
            };
            let text = params["text"]
                .as_str()
                .filter(|s| s.len() <= 2 << 20)
                .ok_or_else(|| FfError::invalid("Choose up to 2 MiB of text."))?;
            let from = parse_param(params, "from")?;
            let to = parse_param(params, "to")?;
            let result = match (from, to) {
                (StructuredFormat::Xml, StructuredFormat::Json) => {
                    json!({"output":studio::xml_to_json(text)?,"warnings":[]})
                }
                (StructuredFormat::Json, StructuredFormat::Xml) => {
                    json!({"output":studio::json_to_xml(text,params["root"].as_str().unwrap_or("root"))?,"warnings":[]})
                }
                _ => {
                    let converted = convert_structured(text, from, to)?;
                    for warning in &converted.warnings {
                        match warning.code.as_str() {
                            "duplicate-key" => {
                                return Err(FfError::invalid("Resolve repeated keys before converting."))
                            }
                            "unsupported-toml-null" => {
                                return Err(FfError::invalid("TOML cannot keep null values. Use YAML instead."));
                            }
                            _ => {}
                        }
                    }
                    if converted.output.len() > 8 << 20 {
                        return Err(FfError::invalid("The output exceeds 8 MiB."));
                    }
                    serde_json::to_value(converted).map_err(|_| FfError::invalid("Conversion failed."))?
                }
            };
            Ok(result)
        }
        "devtools.har" => {
            let input = inputs.first().ok_or_else(|| FfError::invalid("choose a HAR file"))?;
            let report = ff_convert::devtools::http_jwt::inspect_har(&pipeline::read(input)?, &Default::default())?;
            serde_json::to_value(report).map_err(|_| FfError::invalid("could not prepare the HAR report"))
        }
        "devtools.decode" => {
            let input = inputs.first().ok_or_else(|| FfError::invalid("choose a code image"))?;
            crate::codes::inspect(&input.path)
        }
        "devtools.sheet" => {
            let dest = out.ok_or_else(|| FfError::invalid("Choose a PDF destination."))?;
            let sheet: ff_convert::devtools::labels::Sheet = serde_json::from_value(params.clone())
                .map_err(|_| FfError::invalid("Check the sheet options and rows."))?;
            let (pdf, pages, labels) = sheet.render()?;
            std::fs::write(dest, &pdf)?;
            let saved = std::fs::read(dest)?;
            if saved != pdf || ff_pdf::Doc::open(&saved, None)?.page_ids().len() != pages {
                return Err(FfError::damaged("The saved sheet could not be verified."));
            }
            Ok(json!({"pages":pages,"labels":labels}))
        }
        "devtools.code" => crate::codes::run(params, out),
        "devtools.save" => {
            let dest = out.ok_or_else(|| FfError::invalid("missing output staging path"))?;
            let content = params
                .get("content")
                .and_then(Value::as_str)
                .ok_or_else(|| FfError::invalid("nothing to save"))?;
            if content.len() > 8 << 20 {
                return Err(FfError::invalid("the text is too large to save"));
            }
            if params.get("encoding").is_some() {
                return crate::text_files::save(dest, content, params);
            }
            std::fs::write(dest, content.as_bytes())?;
            Ok(json!({ "bytes": content.len() }))
        }
        "compare.files" => {
            let left = inputs
                .first()
                .ok_or_else(|| FfError::invalid("choose a left file to compare"))?;
            let right = inputs
                .get(1)
                .ok_or_else(|| FfError::invalid("choose a right file to compare"))?;
            let lb = pipeline::read(left)?;
            let rb = pipeline::read(right)?;
            let mode = params
                .get("mode")
                .and_then(Value::as_str)
                .map(str::to_ascii_lowercase)
                .unwrap_or_else(|| detect_compare_mode(&left.name, &right.name));
            let mut report = match mode.as_str() {
                "json" => diff::diff_json(&lb, &rb, &left.name, &right.name)?,
                "xlsx" => diff::diff_xlsx(&lb, &rb, &left.name, &right.name)?,
                "docx" => diff::diff_docx(&lb, &rb, &left.name, &right.name)?,
                _ => {
                    let opts: TextDiffOptions = parse_opt(params, "options")?;
                    diff::diff_text(&lb, &rb, &left.name, &right.name, &opts)?
                }
            };
            if let Some(prof_val) = params.get("profile").filter(|v| !v.is_null()) {
                let profile: diff::CompareProfile = serde_json::from_value(prof_val.clone())
                    .map_err(|e| FfError::invalid(format!("compare profile: {e}")))?;
                diff::apply_profile(&mut report, &profile);
            }
            if let Some(dest) = out {
                let fmt = params
                    .get("reportFormat")
                    .and_then(Value::as_str)
                    .unwrap_or("json")
                    .to_ascii_lowercase();
                let bytes = match fmt.as_str() {
                    "md" | "markdown" => diff::render_markdown_report(&report).into_bytes(),
                    "html" => diff::render_html_report(&report).into_bytes(),
                    _ => serde_json::to_vec_pretty(&report).map_err(|_| FfError::invalid("report"))?,
                };
                std::fs::write(dest, bytes)?;
            }
            serde_json::to_value(report).map_err(|_| FfError::invalid("diff report"))
        }
        other => Err(FfError::unsupported(format!("tool {other}"))),
    }
}

fn detect_compare_mode(left_name: &str, right_name: &str) -> String {
    let ext = |n: &str| {
        n.rsplit_once('.')
            .map(|(_, e)| e.to_ascii_lowercase())
            .unwrap_or_default()
    };
    match (ext(left_name).as_str(), ext(right_name).as_str()) {
        ("json", "json") => "json".into(),
        ("xlsx", "xlsx") => "xlsx".into(),
        ("docx", "docx") => "docx".into(),
        _ => "text".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const LEFT: &str = "id,amount,date,ref\n\
        000123,10.00,2025-01-31,0042\n\
        000124,\"2,300.00\",2025-02-01,B\n\
        12345678901234567890,0.000001,2025-03-01,C\n\
        DUP,5.00,2025-04-01,D\n\
        DUP,5.00,2025-04-01,D\n\
        TWO,1.00,2025-04-02,E\n\
        TWO,2.00,2025-04-02,E\n\
        IGN,7.00,2025-04-03,F\n\
        IGN,8.00,2025-04-03,F\n\
        ONLY,(40.00),2025-04-04,G\n";
    const RIGHT: &str = "id,amount,date,ref\n\
        000123,10.00,2025-01-31,0042\n\
        000124,$2300,2025-02-01,B\n\
        12345678901234567890,0.000002,2025-03-01,C\n\
        DUP,5.00,2025-04-01,D\n\
        TWO,3.00,2025-04-02,E\n\
        TWO,1.00,2025-04-02,E\n\
        IGN,7.00,2025-04-03,F\n\
        IGN,9.00,2025-04-03,F\n\
        NEW,$250,2025-04-05,H\n";

    /// The page's tests read the same two files, so both halves are held to one set of rows.
    fn shared(name: &str) -> Value {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../apps/desktop/tests/fixtures")
            .join(name);
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    }

    fn file(dir: &Path, name: &str, text: &str) -> Input {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        Input {
            path,
            name: name.into(),
            ..Default::default()
        }
    }

    #[test]
    fn studio_reads_bounded_utf8_and_never_changes_the_input() {
        let dir = tempfile::tempdir().unwrap();
        let original = "\u{feff}{\"id\":9007199254740993}";
        let source = file(dir.path(), "sample.json", original);
        let opened = run("devtools.open", std::slice::from_ref(&source), &Value::Null, None).unwrap();
        assert_eq!(opened["text"], &original[3..]);
        let result = run(
            "devtools.convert",
            &[],
            &json!({"from":"json","to":"xml","root":"invoice","text":opened["text"]}),
            None,
        )
        .unwrap();
        assert!(result["output"].as_str().unwrap().contains("9007199254740993"));
        assert_eq!(std::fs::read_to_string(&source.path).unwrap(), original);
        for bad in ["a\0b".into(), "x".repeat((2 << 20) + 1)] {
            let input = file(dir.path(), "bad.json", &bad);
            assert!(run("devtools.open", &[input], &Value::Null, None).is_err());
        }
        let invalid = file(dir.path(), "broken.txt", "x");
        std::fs::write(&invalid.path, [0xff, 0xff]).unwrap();
        assert!(run("devtools.open", &[invalid], &Value::Null, None).is_err());
    }

    #[test]
    fn studio_refuses_repeated_keys_and_lossy_numbers() {
        for (from, to, text) in [
            ("yaml", "json", "a: 1\na: 2"),
            ("yaml", "json", "- {id: 1, 'id': 2}"),
            ("yaml", "json", "outer:\n  - id: 1\n    \"\\u0069d\": 2"),
            ("json", "yaml", r#"{"a":1,"\u0061":2}"#),
            ("yaml", "json", "n: .inf"),
            ("toml", "json", "n = [1, nan]"),
            ("toml", "json", "n = -inf"),
            ("json", "toml", r#"{"n":[1,null,2]}"#),
            ("json", "toml", r#"{"n":9223372036854775808}"#),
            ("json", "toml", r#"{"n":1e400}"#),
            ("json", "toml", r#"{"n":1e-400}"#),
            ("json", "toml", r#"{"n":0.1234567890123456789012345}"#),
        ] {
            let params = json!({"from":from,"to":to,"text":text});
            assert!(run("devtools.convert", &[], &params, None).is_err(), "{params}");
        }
    }

    #[test]
    fn studio_keeps_number_spelling_in_both_directions() {
        for (kind, text) in [
            (
                "yaml",
                r#"{"ids":[1e400,-0,1.200E+03,123456789012345678901234567890,0.1234567890123456789012345,"00123"]}"#,
            ),
            (
                "toml",
                r#"{"ids":[9007199254740993,-0,1.200E+03,-9223372036854775808,9223372036854775807,"00123"]}"#,
            ),
        ] {
            let params = json!({"from":"json","to":kind,"text":text});
            let out = run("devtools.convert", &[], &params, None).unwrap();
            let back = json!({"from":kind,"to":"json","text":out["output"]});
            let returned = run("devtools.convert", &[], &back, None).unwrap();
            let json = returned["output"].as_str().unwrap();
            assert_eq!(
                ff_convert::devtools::structured::minify_json(json).unwrap().output,
                text
            );
        }
    }

    #[test]
    fn studio_converts_simple_records_in_both_directions() {
        for kind in ["yaml", "toml", "xml"] {
            let output = run(
                "devtools.convert",
                &[],
                &json!({"from":"json","to":kind,"text":r#"{"id":42}"#}),
                None,
            )
            .unwrap();
            let back = run(
                "devtools.convert",
                &[],
                &json!({"from":kind,"to":"json","text":output["output"]}),
                None,
            )
            .unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(back["output"].as_str().unwrap()).unwrap(),
                json!({"id":42})
            );
        }
    }

    fn options() -> Value {
        let map = |column: &str, key: bool, amount: bool, date: bool| {
            json!({ "left": column, "right": column, "isKey": key, "isAmount": amount, "isDate": date,
                "isCurrency": false, "isPhone": false })
        };
        json!({ "version": 1, "trim": false, "ignoreCase": false, "normalizePhone": false,
            "requireMatchingCurrency": false, "mappings": [
                map("id", true, false, false), map("amount", false, true, false),
                map("date", false, false, true), map("ref", false, false, false)] })
    }

    fn compared(dir: &Path) -> Value {
        let inputs = [file(dir, "left.csv", LEFT), file(dir, "right.csv", RIGHT)];
        run("data.reconcile", &inputs, &json!({ "options": options() }), None).unwrap()
    }

    #[test]
    fn a_repeated_key_comes_with_the_rows_that_belong_together() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(compared(dir.path()), shared("data-review-compared.json"));
    }

    #[test]
    fn a_small_comparison_keeps_its_editable_pairs_and_needs_no_worker_session() {
        let table = |name: &str, text: &str| data::import_bytes(text.as_bytes(), name, &Default::default()).unwrap();
        let params = json!({"options":options(), "leftTable":table("left.csv", LEFT),
            "rightTable":table("right.csv", RIGHT)});
        let mut slot = None;
        let result = Comparison::request(&mut slot, "data.reconcile", params, None).unwrap();
        assert_eq!(result, shared("data-review-compared.json"));
        assert!(slot.is_none());
        assert!(Comparison::request(&mut slot, "data.page", json!({"index":0}), None).is_err());
    }

    #[test]
    fn a_wide_comparison_pages_by_bytes_and_stays_in_its_own_viewer() {
        use ff_core::protocol::{Answer, Ask};
        let mut table = data::import_bytes(b"id,note\nA,x\n", "table.csv", &Default::default()).unwrap();
        table.headers[1] = "x".repeat(32_768);
        table.rows = (0..150)
            .map(|i| DataRow {
                source_row: i + 2,
                cells: vec![i.to_string(), "x".into()],
                formulas: vec![],
                doubtful: vec![],
            })
            .collect();
        let ask = |kind: &str, params| Ask::RunTool {
            kind: kind.into(),
            inputs: vec![],
            params,
            out: None,
        };
        let params = json!({"comparison":"one", "leftTable":table, "rightTable":table,
            "options":{"mappings":[{"left":"id","right":"id","isKey":true}]}});
        let mut viewer = crate::view::Viewer::default();
        let Answer::Tool(first) = viewer.answer(ask("data.reconcile", params), &[]).0 else {
            panic!("expected a comparison");
        };
        let n = first["entries"].as_array().unwrap().len();
        assert!((1..150).contains(&n));
        assert_eq!(first["summary"]["matched"], 150);
        let next = ask("data.page", json!({"comparison":"one", "index":1}));
        assert!(matches!(
            crate::view::Viewer::default().answer(next.clone(), &[]).0,
            Answer::Failed(_)
        ));
        let Answer::Tool(second) = viewer.answer(next, &[]).0 else {
            panic!("expected another page");
        };
        assert_eq!(second["page"]["start"], n);
        assert_eq!(second["entries"][0]["keyValues"][0], n.to_string());
    }

    #[test]
    fn paged_comparison_exports_all_entries_even_when_the_last_page_is_short() {
        let table = |amount: u32| {
            let mut text = String::from("id,amount,date,ref\n");
            for i in 0..1001 {
                text.push_str(&format!("{i},{amount},2025-01-01,A\n"));
            }
            data::import_bytes(text.as_bytes(), "table.csv", &Default::default()).unwrap()
        };
        let options = serde_json::from_value(options()).unwrap();
        let report = data::reconcile(&table(1), &table(2), &options).unwrap();
        let (session, first) = Comparison::open(report).unwrap();
        assert_eq!(first["summary"]["changed"], 1001);
        assert_eq!(first["entries"].as_array().unwrap().len(), 500);
        assert_eq!(first["page"], json!({"index":0,"count":3,"total":1001,"start":0}));
        let mut slot = Some(session);
        let last = Comparison::request(&mut slot, "data.page", json!({"index":2}), None).unwrap();
        assert_eq!(last["entries"].as_array().unwrap().len(), 1);
        assert_eq!(last["entries"][0]["keyValues"][0], "1000");
        assert!(Comparison::request(&mut slot, "data.page", json!({"index":3}), None).is_err());
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("staged");
        assert!(Comparison::request(&mut slot, "data.export", json!({"report":last}), Some(&out)).is_err());
        assert!(!out.exists());
        for format in ["json", "csv", "xlsx"] {
            Comparison::request(&mut slot, "data.export", json!({"format":format}), Some(&out)).unwrap();
            let bytes = std::fs::read(&out).unwrap();
            if format == "json" {
                let saved: ReconcileReport = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(saved, slot.as_ref().unwrap().report);
            } else {
                let rows = if format == "csv" {
                    data::import_bytes(
                        &bytes,
                        "report.csv",
                        &DataImportOptions {
                            has_header: false,
                            ..Default::default()
                        },
                    )
                    .unwrap()
                    .rows
                    .into_iter()
                    .map(|r| r.cells)
                    .collect()
                } else {
                    sheet(&bytes, "Changed")
                };
                assert_eq!(rows.len(), 1002);
                for (i, row) in rows.iter().skip(1).enumerate() {
                    assert_eq!(row[2], i.to_string());
                }
            }
        }
    }

    #[test]
    fn three_hundred_thousand_comparison_entries_are_available_in_order_in_bounded_pages() {
        let mut table = data::import_bytes(b"id,amount\n0,1.00\n", "table.csv", &Default::default()).unwrap();
        table.rows = (0..300_000)
            .map(|i| DataRow {
                source_row: i + 2,
                cells: vec![format!("{i:020}"), "1.00".into()],
                formulas: vec![],
                doubtful: vec![],
            })
            .collect();
        let options = serde_json::from_value(json!({"mappings":[{"left":"id","right":"id","isKey":true},
            {"left":"amount","right":"amount","isAmount":true}]}))
        .unwrap();
        let report = data::reconcile::compare_for_worker(&table, &table, &options, REPORT_LIMIT).unwrap();
        drop(table);
        assert!(data::reconcile::check_message(&report, REPLY_LIMIT).is_err());
        let (session, first) = Comparison::open(report).unwrap();
        assert_eq!(first["summary"]["matched"], 300_000);
        assert_eq!(first["page"]["total"], 300_000);
        let mut seen = 0;
        for index in 0..session.starts.len() {
            let page = session.page(index).unwrap();
            assert_eq!(page["page"]["start"], seen);
            assert!(serde_json::to_vec(&page).unwrap().len() < 1 << 20);
            for entry in page["entries"].as_array().unwrap() {
                assert_eq!(entry["keyValues"][0], format!("{seen:020}"));
                seen += 1;
            }
        }
        assert_eq!(seen, 300_000);
    }

    fn sheet(bytes: &[u8], name: &str) -> Vec<Vec<String>> {
        let options = DataImportOptions {
            sheet: Some(name.into()),
            has_header: false,
            ..Default::default()
        };
        let table = data::import_bytes(bytes, "report.xlsx", &options).unwrap();
        table.rows.into_iter().map(|r| r.cells).collect()
    }

    /// Source row numbers named in one column of some report rows, in order.
    fn source_rows(rows: &[&Vec<String>], column: usize) -> Vec<usize> {
        let mut all: Vec<usize> = rows
            .iter()
            .flat_map(|r| r.get(column).map(String::as_str).unwrap_or("").split(", "))
            .filter_map(|n| n.parse().ok())
            .collect();
        all.sort_unstable();
        all
    }

    #[test]
    fn every_saved_format_agrees_with_what_was_reviewed() {
        let dir = tempfile::tempdir().unwrap();
        let reviewed = shared("data-review-decided.json");
        let saved = |format: &str| {
            let out = dir.path().join(format!("report.{format}"));
            run(
                "data.export",
                &[],
                &json!({ "format": format, "report": reviewed }),
                Some(&out),
            )
            .unwrap();
            std::fs::read(out).unwrap()
        };
        let (csv, xlsx, json_bytes) = (saved("csv"), saved("xlsx"), saved("json"));

        let report: Value = serde_json::from_slice(&json_bytes).unwrap();
        for count in [
            "matched",
            "changed",
            "leftOnly",
            "rightOnly",
            "ambiguousGroups",
            "ambiguousLeftRows",
            "ambiguousRightRows",
            "leftAccountedRows",
            "rightAccountedRows",
        ] {
            assert_eq!(report["summary"][count], reviewed["summary"][count], "{count}");
        }
        let total = &report["summary"]["currencyTotals"][0];
        let shown = &reviewed["summary"]["currencyTotals"][0];
        for sum in [
            "currency",
            "leftTotal",
            "rightTotal",
            "difference",
            "matchedTotal",
            "changedLeftTotal",
            "changedRightTotal",
        ] {
            assert_eq!(total[sum], shown[sum], "{sum}");
        }
        assert_eq!(total["leftTotal"], "2298.000001");
        assert_eq!(total["rightTotal"], "2585.000002");
        // 10.00, 2300.00, one 5.00 pair and one 1.00 pair.
        assert_eq!(total["matchedTotal"], "2316.00");
        assert_eq!(total["changedLeftTotal"], "2.000001");

        let summary = sheet(&xlsx, "Summary");
        let value = |name: &str| {
            let row = summary.iter().find(|r| r[0] == name).unwrap();
            row[1].clone()
        };
        for (label, count) in [
            ("Matched", "matched"),
            ("Changed", "changed"),
            ("Left only", "leftOnly"),
            ("Right only", "rightOnly"),
            ("Ambiguous groups", "ambiguousGroups"),
            ("Left accounted rows", "leftAccountedRows"),
            ("Right accounted rows", "rightAccountedRows"),
        ] {
            assert_eq!(value(label), report["summary"][count].to_string(), "{label}");
        }
        let money = summary.iter().find(|r| r[0] == "UNSPECIFIED").unwrap();
        assert_eq!(money[1..4], ["2298.000001", "2585.000002", "287.000001"]);
        assert_eq!(money[4], "2316.00");
        assert!(summary.iter().any(|r| r[0] == "Note" && r[1].contains("2,300.00")));

        let as_written = DataImportOptions {
            has_header: false,
            ..Default::default()
        };
        let csv_rows = data::import_bytes(&csv, "exceptions.csv", &as_written).unwrap();
        let exceptions = sheet(&xlsx, "Exceptions");
        assert_eq!(csv_rows.rows.len(), exceptions.len());
        for (a, b) in csv_rows.rows.iter().zip(&exceptions) {
            assert_eq!(&a.cells, b);
        }
        let matched = sheet(&xlsx, "Matched");
        let every: Vec<&Vec<String>> = matched.iter().skip(1).chain(exceptions.iter().skip(1)).collect();
        assert_eq!(source_rows(&every, 3), (2..=11).collect::<Vec<_>>());
        assert_eq!(source_rows(&every, 4), (2..=10).collect::<Vec<_>>());
        let listed = report["entries"].as_array().unwrap();
        assert_eq!(listed.len(), every.len());
        for (status, count) in [("left-only", 2), ("right-only", 1), ("changed", 2), ("ambiguous", 1)] {
            assert_eq!(exceptions.iter().filter(|r| r[1] == status).count(), count, "{status}");
        }
        let ignored: Vec<_> = exceptions.iter().filter(|r| r[10] == "ignore").collect();
        assert_eq!(ignored.len(), 2, "ignored rows stay in the exceptions");

        let text = [
            String::from_utf8(csv).unwrap(),
            format!("{matched:?}{exceptions:?}"),
            String::from_utf8(json_bytes).unwrap(),
        ];
        for kept in ["12345678901234567890", "0.000001", "2025-03-01", "(40.00)"] {
            assert!(text.iter().all(|t| t.contains(kept)), "{kept}");
        }
        for kept in ["000123", "0042", "2,300.00"] {
            assert!(
                format!("{matched:?}").contains(kept) && text[2].contains(kept),
                "{kept}"
            );
        }
    }

    #[test]
    fn a_table_for_one_side_leaves_the_file_for_the_other() {
        let dir = tempfile::tempdir().unwrap();
        let table = run("data.paste", &[], &json!({ "text": "id\tamount\nA1\t10\n" }), None).unwrap();
        let right = [file(dir.path(), "right.csv", "id,amount\nA1,10\n")];
        let map = json!({ "version": 1, "trim": false, "ignoreCase": false, "normalizePhone": false,
            "requireMatchingCurrency": false, "mappings": [{ "left": "id", "right": "id", "isKey": true,
            "isAmount": false, "isDate": false, "isCurrency": false, "isPhone": false }] });
        let report = run(
            "data.reconcile",
            &right,
            &json!({ "options": map, "leftTable": table }),
            None,
        )
        .unwrap();
        assert_eq!(report["summary"]["matched"], 1);

        let joined = run(
            "data.transform",
            &right,
            &json!({ "table": table, "steps": [{ "op": "append" }] }),
            None,
        )
        .unwrap();
        assert_eq!(joined["rows"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn a_saved_transform_recipe_reopens_without_table_rows() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("steps.json");
        let recipe = json!({"version":1,"steps":[{"op":"sort","column":"id","numeric":false,"descending":true}]});
        run("data.saveProfile", &[], &json!({"profile":recipe}), Some(&path)).unwrap();
        let on_disk: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(on_disk, recipe);
        let reopened = run(
            "data.loadProfile",
            &[Input {
                path,
                name: "steps.json".into(),
                ..Default::default()
            }],
            &json!({}),
            None,
        )
        .unwrap();
        assert_eq!(reopened, recipe);
        let damaged = file(dir.path(), "bad.json", r#"{"version":1,"steps":[{"op":"filter"}]}"#);
        assert!(run("data.loadProfile", &[damaged], &json!({}), None).is_err());
    }
}
