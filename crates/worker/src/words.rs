//! Isolated DOCX copy editing. Paths come only from the broker's input and save grants.
use ff_convert::{office, words};
use ff_core::{protocol::Input, FfError, Result};
use serde_json::{json, Value};
use std::{io::Read, path::Path};

pub fn run(kind: &str, inputs: &[Input], params: &Value, out: Option<&Path>) -> Result<Value> {
    let invalid = || FfError::invalid("Choose a Word document and save to a different file.");
    if kind == "words.picture" && out.is_none() {
        let [file] = inputs else { return Err(invalid()) };
        let mut bytes = vec![];
        std::fs::File::open(&file.path)?
            .take((24 << 20) + 1)
            .read_to_end(&mut bytes)?;
        return serde_json::to_value(words::picture::prepare(&bytes)?).map_err(|_| invalid());
    }
    let (inputs, list) = if matches!(kind, "words.list" | "words.preview" | "words.letters") {
        let (sheet, docs) = inputs.split_last().ok_or_else(invalid)?;
        if out == Some(sheet.path.as_path()) || docs.len() > 1 {
            return Err(invalid());
        }
        let mut data = vec![];
        std::fs::File::open(&sheet.path)?
            .take((32 << 20) + 1)
            .read_to_end(&mut data)?;
        if kind == "words.list" && docs.is_empty() && out.is_none() {
            let name = params["sheet"].as_str().map(str::to_owned);
            return serde_json::to_value(words::letters::list(&data, &sheet.name, name)?).map_err(|_| invalid());
        }
        (docs, Some((data, sheet.name.as_str())))
    } else {
        (inputs, None)
    };
    let mut data = vec![];
    let source = match inputs {
        [i] if i.name.to_ascii_lowercase().ends_with(".docx") && out != Some(i.path.as_path()) => {
            std::fs::File::open(&i.path)?
                .take((32 << 20) + 1)
                .read_to_end(&mut data)?;
            Some(data.as_slice())
        }
        [] => None,
        _ => return Err(invalid()),
    };
    if kind == "words.read" && out.is_none() {
        return serde_json::to_value(words::read(source)?).map_err(|_| invalid());
    }
    if let Some((bytes, name)) = list {
        let review: words::Review = serde_json::from_value(params.clone()).map_err(|_| invalid())?;
        let options: words::letters::Options = serde_json::from_value(params.clone()).map_err(|_| invalid())?;
        if review.revision != words::read(source)?.revision {
            return Err(FfError::InputChanged);
        }
        let drafts = words::letters::prepare(&bytes, name, &options, &review)?;
        if kind == "words.preview" && out.is_none() {
            return serde_json::to_value(drafts).map_err(|_| invalid());
        }
        if kind != "words.letters" || drafts.iter().any(|d| !d.missing.is_empty()) && params["allowMissing"] != true {
            return Err(invalid());
        }
        let path = out.ok_or_else(invalid)?;
        let (result, warnings) = words::letters::produce(&options, &drafts)?;
        checked_write(path, &result)?;
        return Ok(json!({"count":drafts.len(),"warnings":warnings}));
    }
    if kind == "words.pages" && out.is_none() {
        let review: words::Review = serde_json::from_value(params.clone()).map_err(|_| invalid())?;
        let page = params["page"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n > 0)
            .ok_or_else(invalid)?;
        return words::preview(source, &review, page);
    }
    if kind != "words.save" {
        return Err(invalid());
    }
    let path = out.ok_or_else(invalid)?;
    let review: words::Review = serde_json::from_value(params.clone()).map_err(|_| invalid())?;
    let format = params["format"].as_str().ok_or_else(invalid)?;
    let mut warnings = vec![];
    let bytes = match format {
        "docx" => words::write(source, &review, true)?,
        "pdf" => {
            let docx = words::write(source, &review, false)?;
            let (pdf, issues) = office::built_in(&docx, "docx", &Default::default())?;
            warnings = issues;
            ff_pdf::Doc::open(&pdf, None)?;
            pdf
        }
        "txt" | "md" | "html" => {
            warnings = words::left_out(&review, format);
            words::text(&review, format)?.into_bytes()
        }
        _ => return Err(invalid()),
    };
    checked_write(path, &bytes)?;
    Ok(json!({"bytes":bytes.len(),"warnings":warnings}))
}

fn checked_write(path: &Path, bytes: &[u8]) -> Result<()> {
    std::fs::write(path, bytes)?;
    if std::fs::read(path)? != bytes {
        return Err(FfError::damaged("The saved copy could not be checked."));
    }
    Ok(())
}
