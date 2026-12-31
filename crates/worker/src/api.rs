//! API checks and sample data run in the disposable worker. Only the broker chooses the staging path.
use ff_convert::devtools::{api_checks, sample};
use ff_core::{
    protocol::{Input, JSON_LIMIT},
    FfError, Result, SampleDefinition,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{fs::File, io::Read, path::Path};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SampleRequest {
    definition: SampleDefinition,
    format: String,
    table: Option<String>,
}

fn preview(bytes: &[u8], limit: usize) -> Result<Value> {
    if bytes.len() > limit {
        return Err(FfError::invalid(
            "This preview is too large. Export the sample or choose fewer rows.",
        ));
    }
    serde_json::from_slice(bytes).map_err(|_| FfError::invalid("Could not read the generated rows."))
}

pub(crate) fn run(kind: &str, inputs: &[Input], params: &Value, out: Option<&Path>) -> Result<Value> {
    match (kind, inputs, out) {
        ("api.checks", [], None) => api_checks::Answer::deserialize(params)
            .map(|answer| answer.evaluate())
            .map_err(|_| FfError::invalid("Check the local request and its response checks.")),
        ("api.shape", [input], None) if params["description"] == true => crate::api_import::samples::describe(input),
        ("api.shape", [input], None) => {
            let extension = Path::new(&input.name)
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            let mut bytes = Vec::new();
            File::open(&input.path)?
                .take(sample::SHAPE_BYTES as u64 + 1)
                .read_to_end(&mut bytes)?;
            let text = std::str::from_utf8(&bytes).map_err(|_| FfError::invalid("Use a UTF-8 sample."))?;
            let definition = if extension == "csv" && params["csvHeadings"].as_bool() == Some(false) {
                sample::unheaded_csv_shape(text)?
            } else {
                sample::shape(text, &extension)?
            };
            serde_json::to_value(definition).map_err(|_| FfError::invalid("Could not read sample fields."))
        }
        ("api.sample", [], destination) => {
            let request: SampleRequest = serde_json::from_value(params.clone())
                .map_err(|_| FfError::invalid("Check the sample tables and field settings."))?;
            let format = if destination.is_some() {
                request.format.as_str()
            } else {
                "json"
            };
            // The broker cancels a running request by stopping this isolated worker.
            let bytes = sample::generate(&request.definition, format, request.table.as_deref(), || false)?;
            if let Some(path) = destination {
                std::fs::write(path, &bytes)?;
                Ok(json!({"bytes":bytes.len()}))
            } else {
                preview(&bytes, JSON_LIMIT as usize - br#"{"tool":}"#.len())
            }
        }
        _ => Err(FfError::invalid("Choose a supported action and the required files.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sample_shape_and_exports_leave_source_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("input.csv");
        let text = "city,total\nSECRET,82463\n";
        std::fs::write(&path, text).unwrap();
        let input = Input {
            path: path.clone(),
            name: "file.csv".into(),
            password: Default::default(),
        };
        let definition = run("api.shape", &[input], &json!({}), None).unwrap();
        let params = json!({"definition":definition,"format":"csv"});
        let preview = run("api.sample", &[], &params, None).unwrap();
        assert!(!preview.to_string().contains("SECRET"));
        assert!(preview["tables"][0]["rows"][0]["total"].is_number());
        let target = dir.path().join("output");
        let result = run("api.sample", &[], &params, Some(&target)).unwrap();
        let csv = std::fs::read_to_string(target).unwrap();
        assert!(csv.starts_with("city,total"));
        assert_eq!(result, json!({"bytes":csv.len()}));
        assert_eq!(std::fs::read_to_string(path).unwrap(), text);
    }

    #[test]
    fn a_csv_without_headings_never_exposes_even_a_text_only_first_row() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("input.csv");
        let text = "South,West\nNorth,East\n";
        std::fs::write(&path, text).unwrap();
        let input = Input {
            path: path.clone(),
            name: "file.csv".into(),
            password: Default::default(),
        };
        let def = run("api.shape", &[input], &json!({"csvHeadings":false}), None).unwrap();
        let fields = &def["tables"][0]["fields"];
        assert_eq!(fields[0]["name"], "Column 1");
        assert_eq!(fields[1]["name"], "Column 2");
        for value in ["South", "West", "North", "East"] {
            assert!(!def.to_string().contains(value));
        }
        assert_eq!(std::fs::read_to_string(path).unwrap(), text);
    }

    #[test]
    fn sample_preview_keeps_space_for_the_worker_message() {
        let bytes = br#"{"tables":[]}"#;
        assert!(preview(bytes, bytes.len()).is_ok());
        let error = preview(bytes, bytes.len() - 1).unwrap_err();
        assert!(error.to_string().contains("Export"));
    }
}
