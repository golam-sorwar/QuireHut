//! A plain-text merge, with values inserted literally and only once. The same
//! bounded plan drives the preview and final files, including their ZIP names.
use super::{blank, identify, package, run, set, tree, Review, HEAD, MAIN, W};
use crate::{data, office, templates};
use ff_core::{DataImportOptions, DataTable, FfError, Result, Warning};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    pub sheet: Option<String>,
    pub list_revision: String,
    pub layout: String,
    pub format: String,
    pub field: Option<String>,
    pub omit: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub source_row: usize,
    pub lines: Vec<String>,
    pub missing: Vec<String>,
    pub name: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct List {
    list_revision: String,
    headers: Vec<String>,
    sheets: Vec<String>,
    sheet: Option<String>,
    count: usize,
    warnings: Vec<Warning>,
}
fn large() -> FfError {
    FfError::invalid("This batch is too large. Split it into smaller lists with at most 1,000 recipients each.")
}
fn invalid() -> FfError {
    FfError::invalid("Use a field from the selected sheet, written with double braces.")
}
fn table(bytes: &[u8], name: &str, sheet: Option<String>) -> Result<DataTable> {
    if !matches!(
        name.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str(),
        "csv" | "tsv" | "xlsx"
    ) {
        return Err(FfError::invalid("Choose a CSV, TSV or XLSX list."));
    }
    if bytes.len() > 32 << 20 {
        return Err(large());
    }
    let table = data::import_bytes(
        bytes,
        name,
        &DataImportOptions {
            sheet: sheet.clone(),
            has_header: true,
            ..Default::default()
        },
    )?;
    if sheet.is_some() && table.sheet_name != sheet {
        return Err(FfError::invalid("Choose a sheet from this workbook."));
    }
    if table.rows.len() > 1000 || table.headers.len() > 512 {
        return Err(large());
    }
    if table.rows.is_empty() || table.headers.is_empty() {
        return Err(FfError::invalid("Use a list with headings and at least one recipient."));
    }
    if table.headers.iter().collect::<BTreeSet<_>>().len() != table.headers.len() {
        return Err(FfError::invalid("Use different names for each column."));
    }
    Ok(table)
}
pub fn list(bytes: &[u8], name: &str, sheet: Option<String>) -> Result<List> {
    let data = table(bytes, name, sheet)?;
    Ok(List {
        list_revision: identify(Some(bytes)),
        headers: data.headers,
        sheets: data.available_sheets,
        sheet: data.sheet_name,
        count: data.rows.len(),
        warnings: data.warnings,
    })
}

pub fn prepare(bytes: &[u8], name: &str, options: &Options, doc: &Review) -> Result<Vec<Draft>> {
    if options.list_revision != identify(Some(bytes)) {
        return Err(FfError::invalid(
            "The spreadsheet changed. Choose it again and preview the letters.",
        ));
    }
    if !matches!(options.format.as_str(), "docx" | "pdf")
        || !matches!(options.layout.as_str(), "combined" | "separate" | "labels")
    {
        return Err(invalid());
    }
    let input = table(bytes, name, options.sheet.clone())?;
    if options
        .field
        .as_ref()
        .is_some_and(|field| !input.headers.contains(field))
    {
        return Err(invalid());
    }
    let mut plan = Vec::new();
    let mut fields = 0usize;
    let mut template = Vec::new();
    // Split once. Never interpret braces, tags, formulas or markup in the row values.
    for b in doc
        .blocks
        .iter()
        .filter(|b| !b.locked && b.picture.is_none() && b.table.is_none())
    {
        if template.len() >= 256 || b.text.len() > 65536 {
            return Err(large());
        }
        let mut parts = vec![];
        let mut text = b.text.as_str();
        while let Some((prefix, rest)) = text.split_once("{{") {
            let (key, after) = rest.split_once("}}").ok_or_else(invalid)?;
            let key = key.trim();
            if key.is_empty()
                || key.contains(['{', '}'])
                || prefix.contains("}}")
                || !input.headers.iter().any(|h| h == key)
            {
                return Err(invalid());
            }
            fields += 1;
            if fields > 128 {
                return Err(large());
            }
            parts.push((prefix, key));
            text = after;
        }
        if text.contains("}}") {
            return Err(invalid());
        }
        template.push((parts, text));
    }
    if fields == 0 {
        return Err(FfError::invalid("Insert a field before previewing the letters."));
    }
    let mut remaining = 6usize << 20;
    for (i, record) in templates::map_table_to_records(&input, &BTreeMap::new())
        .into_iter()
        .enumerate()
    {
        let mut missing = BTreeSet::new();
        let mut lines = vec![];
        for (parts, end) in &template {
            let mut line = String::new();
            let mut omit = false;
            for (literal, key) in parts {
                let value = record.values.get(*key).map(String::as_str).unwrap_or("");
                if value.trim().is_empty() {
                    missing.insert(key.to_string());
                    omit = options.omit
                }
                if literal.len() + value.len() + line.len() > 65536 {
                    return Err(large());
                }
                line.push_str(literal);
                line.push_str(value);
            }
            if !omit {
                line.push_str(end);
                remaining = remaining.checked_sub(line.len() + 32).ok_or_else(large)?;
                lines.push(line.replace("\r\n", "\n").replace('\r', "\n"));
            }
        }
        let raw = options
            .field
            .as_ref()
            .and_then(|f| record.values.get(f))
            .map(String::as_str)
            .unwrap_or("Letter");
        let stem: String = raw
            .chars()
            .take(45)
            .map(|c| {
                if c.is_alphanumeric() || matches!(c, '-' | '_' | ' ') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let filename = format!("{:04}-{}.{}", i + 1, stem.trim(), options.format);
        let missing: Vec<_> = missing.into_iter().collect();
        remaining = remaining
            .checked_sub(filename.len() + missing.iter().map(|k| k.len() + 4).sum::<usize>())
            .ok_or_else(large)?;
        plan.push(Draft {
            lines,
            source_row: record.source_row,
            missing,
            name: filename,
        });
    }
    Ok(plan)
}

/// An address on a label has no room between its lines.
const TIGHT: &str = r#"<w:pPr><w:spacing w:before="0" w:after="0" w:line="240" w:lineRule="auto"/></w:pPr>"#;
fn paragraphs(out: &mut String, draft: &Draft, new_page: bool, tight: bool) {
    for (i, line) in draft.lines.iter().enumerate() {
        out.push_str("<w:p>");
        if new_page && i == 0 {
            out.push_str("<w:pPr><w:pageBreakBefore/></w:pPr>")
        }
        if tight {
            out.push_str(TIGHT)
        }
        out.push_str(&run(line, "", false));
        out.push_str("</w:p>");
    }
}

fn document(drafts: &[Draft], layout: &str) -> Result<Vec<u8>> {
    let mut body = format!("{HEAD}<w:document xmlns:w=\"{W}\"><w:body>");
    if layout == "labels" {
        body.push_str("<w:tbl><w:tblPr><w:tblW w:type=\"dxa\" w:w=\"9000\"/></w:tblPr><w:tblGrid><w:gridCol w:w=\"4500\"/><w:gridCol w:w=\"4500\"/></w:tblGrid>");
        for pair in drafts.chunks(2) {
            body.push_str("<w:tr><w:trPr><w:cantSplit/><w:trHeight w:val=\"1440\"/></w:trPr>");
            for i in 0..2 {
                body.push_str("<w:tc><w:tcPr><w:tcW w:w=\"4500\" w:type=\"dxa\"/></w:tcPr>");
                if let Some(person) = pair.get(i) {
                    paragraphs(&mut body, person, false, true)
                } else {
                    body.push_str(&format!("<w:p>{TIGHT}</w:p>"))
                }
                body.push_str("</w:tc>");
            }
            body.push_str("</w:tr>");
        }
        body.push_str(&format!("</w:tbl><w:p>{TIGHT}</w:p>"));
    } else {
        for (i, d) in drafts.iter().enumerate() {
            paragraphs(&mut body, d, i > 0, false)
        }
    }
    body.push_str("</w:body></w:document>");
    if body.len() > 24 << 20 {
        return Err(large());
    }
    tree(&body)?;
    let mut parts = blank();
    set(&mut parts, MAIN, body);
    package(&parts)
}
pub fn produce(opts: &Options, drafts: &[Draft]) -> Result<(Vec<u8>, Vec<Warning>)> {
    if drafts.is_empty() || drafts.iter().any(|d| d.lines.iter().all(|l| l.trim().is_empty())) {
        return Err(FfError::invalid(
            "A letter is empty. Add text or fill the missing fields.",
        ));
    }
    let mut warnings = vec![];
    let mut render = |rows: &[Draft]| -> Result<Vec<u8>> {
        let docx = document(rows, &opts.layout)?;
        if opts.format == "docx" {
            return Ok(docx);
        }
        let (pdf, issues) = office::built_in(&docx, "docx", &Default::default())?;
        ff_pdf::Doc::open(&pdf, None)?;
        for issue in issues {
            if warnings.len() < 32 && !warnings.contains(&issue) {
                warnings.push(issue)
            }
        }
        Ok(pdf)
    };
    let output = if opts.layout == "separate" {
        let mut files = vec![];
        let mut remaining = 128usize << 20;
        for draft in drafts {
            let data = render(std::slice::from_ref(draft))?;
            remaining = remaining.checked_sub(data.len()).ok_or_else(large)?;
            files.push((draft.name.clone(), data));
        }
        package(&files)?
    } else {
        render(drafts)?
    };
    Ok((output, warnings))
}
