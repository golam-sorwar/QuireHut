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
    let mut before = None;
    let mut there = None;
    let (inputs, list) = if matches!(kind, "words.list" | "words.preview" | "words.letters") {
        let (sheet, docs) = inputs.split_last().ok_or_else(invalid)?;
        // An earlier ZIP of these letters stands beside the list. It is read, and the result is a new file.
        let docs = match docs.split_last() {
            Some((zip, docs)) if kind == "words.letters" && params["resume"] == true => {
                if out == Some(zip.path.as_path()) || !zip.name.to_ascii_lowercase().ends_with(".zip") {
                    return Err(FfError::invalid("Choose the ZIP that was saved from the same list."));
                }
                let mut bytes = vec![];
                std::fs::File::open(&zip.path)?
                    .take((128 << 20) + 1)
                    .read_to_end(&mut bytes)?;
                before = Some(bytes);
                docs
            }
            // A letter with this name is in the folder already. It is only read, to see whose it is.
            Some((letter, docs)) if kind == "words.letters" && params["there"] == true => {
                let mut bytes = vec![];
                std::fs::File::open(&letter.path)?
                    .take((32 << 20) + 1)
                    .read_to_end(&mut bytes)?;
                there = Some(bytes);
                docs
            }
            _ => docs,
        };
        if params["there"] == true && (there.is_none() || params["layout"] != "single") {
            return Err(invalid());
        }
        if params["resume"] == true && before.is_none() {
            return Err(invalid());
        }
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
        if review.revision != words::revision(source)? {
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
        let (result, warnings, results) =
            words::letters::produce(&options, &drafts, &review, source, before.as_deref())?;
        if let Some(letter) = there {
            let problem = words::letters::differs(&options, &result, &letter);
            return Ok(
                json!({"count":0,"warnings":warnings,"results":[{"sourceRow":results[0].source_row,
                "name":results[0].name,"state":if problem.is_none() { "kept" } else { "conflict" },"problem":problem}]}),
            );
        }
        checked_write(path, &result)?;
        let count = results.iter().filter(|r| r.state == "saved").count();
        return Ok(json!({"count":count,"warnings":warnings,"results":results}));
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
    let chosen = params.get("pages").is_some() || params.get("pageCount").is_some();
    if chosen && format != "pdf" {
        return Err(FfError::invalid("Pages can only be chosen for a PDF copy."));
    }
    let mut warnings = vec![];
    let bytes = match format {
        "docx" => words::write(source, &review, true)?,
        "pdf" => {
            let docx = words::write(source, &review, false)?;
            let (pdf, issues) = office::built_in(&docx, "docx", &Default::default())?;
            warnings = issues;
            let mut doc = ff_pdf::Doc::open(&pdf, None)?;
            if chosen {
                // Choose from the finished layout so fields, numbering and wrapping match the preview.
                let pages = chosen_pages(params, doc.page_ids().len())?;
                ff_pdf::pages::arrange(&mut doc, &pages)?;
                let copy = doc.save()?;
                warnings.extend(doc.warnings);
                if ff_pdf::Doc::open(&copy, None)?.page_ids().len() != pages.len() {
                    return Err(FfError::damaged("The chosen PDF pages could not be checked."));
                }
                copy
            } else {
                pdf
            }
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

fn chosen_pages(params: &Value, count: usize) -> Result<Vec<usize>> {
    let invalid = || FfError::invalid("Update the PDF preview and choose pages in document order.");
    if params["pageCount"].as_u64() != Some(count as u64) {
        return Err(invalid());
    }
    let pages = params["pages"]
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= count)
        .ok_or_else(invalid)?;
    let mut order = Vec::with_capacity(pages.len());
    let mut previous = 0;
    for page in pages {
        let n = page
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|&n| n > previous && n <= count)
            .ok_or_else(invalid)?;
        order.push(n - 1);
        previous = n;
    }
    Ok(order)
}

fn checked_write(path: &Path, bytes: &[u8]) -> Result<()> {
    std::fs::write(path, bytes)?;
    if std::fs::read(path)? != bytes {
        return Err(FfError::damaged("The saved copy could not be checked."));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_invalid_or_stale_selection_never_means_all_pages() {
        for pages in [
            json!(null),
            json!([]),
            json!([0]),
            json!([3]),
            json!([2, 1]),
            json!([1, 1]),
        ] {
            assert!(chosen_pages(&json!({"pageCount":2, "pages":pages}), 2).is_err());
        }
        assert!(chosen_pages(&json!({"pageCount":3, "pages":[1]}), 2).is_err());
    }

    #[test]
    fn a_pdf_copy_keeps_only_the_chosen_pages_as_text() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("copy.pdf");
        let params = json!({
            "revision":"", "comments":true, "format":"pdf", "pages":[1, 3], "pageCount":3,
            "blocks":[
                {"text":"First"},
                {"text":"Private", "format":{"pageBreak":true}},
                {"text":"Third", "format":{"pageBreak":true}}
            ]
        });
        run("words.save", &[], &params, Some(&path)).unwrap();
        let pdf = ff_pdf::Pdfium::get()
            .unwrap()
            .open(std::fs::read(path).unwrap(), None)
            .unwrap();
        assert_eq!(pdf.pages, 2);
        for (page, expected) in ["First", "Third"].iter().enumerate() {
            let words = pdf.text(page).unwrap().words();
            assert_eq!(words.len(), 1);
            assert_eq!(words[0].text.trim(), *expected);
        }
    }
}
