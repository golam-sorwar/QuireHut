//! A letter merge, with values inserted literally and only once. The same
//! bounded plan drives the preview and final files, including their ZIP names.
use super::{blank, identify, package, run, set, tree, Block, Review, HEAD, MAIN, W};
use crate::{data, office, workbook::store::Store};
use ff_core::{DataImportOptions, DataTable, FfError, Result, Warning};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};
use std::ops::Range;

mod design;
mod same;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    pub sheet: Option<String>,
    /// An explicit, ordered list of physical row numbers. No fallback to all rows on save.
    pub source_rows: Vec<usize>,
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
    /// The replaced ranges and their new lengths, not a second copy of each styled paragraph.
    #[serde(skip)]
    changes: Vec<Vec<(Range<usize>, usize)>>,
    pub missing: Vec<String>,
    pub omitted: Vec<usize>,
    pub name: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Recipient {
    source_row: usize,
    hidden: bool,
    name: String,
    id: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct List {
    list_revision: String,
    headers: Vec<String>,
    sheets: Vec<String>,
    sheet: Option<String>,
    count: usize,
    recipients: Vec<Recipient>,
    hidden_columns: Vec<String>,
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
    if table
        .rows
        .windows(2)
        .any(|rows| rows[0].source_row >= rows[1].source_row)
    {
        return Err(FfError::invalid("Use a sheet with distinct row numbers in order."));
    }
    Ok(table)
}

fn revision(bytes: &[u8], sheet: Option<&str>) -> String {
    let mut token = identify(Some(bytes));
    if let Some(sheet) = sheet {
        token.push(':');
        token.push_str(sheet);
    }
    token
}

pub fn list(bytes: &[u8], name: &str, sheet: Option<String>) -> Result<List> {
    let data = table(bytes, name, sheet)?;
    // The list reader preserves the raw cells. Use the grid reader for visibility, including zero heights.
    let grid = data
        .sheet_name
        .as_deref()
        .map(|sheet| Store::open(Cursor::new(bytes), name, sheet, &Default::default()))
        .transpose()?;
    let hidden = |i: usize| grid.as_ref().is_some_and(|s| s.hidden_columns().contains(&(i + 1)));
    let hidden_columns = data
        .headers
        .iter()
        .enumerate()
        .filter(|(i, _)| hidden(*i))
        .map(|(_, h)| h.clone())
        .collect();
    let visible = |labels: &[&str]| {
        data.headers
            .iter()
            .enumerate()
            .find(|(i, h)| !hidden(*i) && labels.iter().any(|label| h.trim().eq_ignore_ascii_case(label)))
            .map(|(i, _)| i)
    };
    let id = visible(&["id", "student id", "code", "recipient id"]);
    let person = visible(&["name", "full name", "student name", "recipient"])
        .or_else(|| (0..data.headers.len()).find(|i| !hidden(*i) && Some(*i) != id));
    let mut remaining = 6usize << 20;
    let mut recipients = Vec::with_capacity(data.rows.len());
    for row in &data.rows {
        let value = |col: Option<usize>| col.and_then(|i| row.cells.get(i)).map(String::as_str).unwrap_or("");
        let (name, id) = (value(person), value(id));
        remaining = remaining.checked_sub(name.len() + id.len()).ok_or_else(large)?;
        recipients.push(Recipient {
            source_row: row.source_row,
            hidden: grid.as_ref().is_some_and(|s| s.hides_row(row.source_row)),
            name: name.to_owned(),
            id: id.to_owned(),
        });
    }
    Ok(List {
        list_revision: revision(bytes, data.sheet_name.as_deref()),
        headers: data.headers,
        sheets: data.available_sheets,
        sheet: data.sheet_name,
        count: data.rows.len(),
        recipients,
        hidden_columns,
        warnings: data.warnings,
    })
}

fn editable(b: &Block) -> bool {
    !b.locked && !b.hidden && b.picture.is_none() && b.table.is_none() && b.contents.is_none()
}

pub fn prepare(bytes: &[u8], name: &str, options: &Options, doc: &Review) -> Result<Vec<Draft>> {
    if options.list_revision != revision(bytes, options.sheet.as_deref()) {
        return Err(FfError::InputChanged);
    }
    if !matches!(options.format.as_str(), "docx" | "pdf")
        || !matches!(options.layout.as_str(), "combined" | "separate" | "single" | "labels")
    {
        return Err(invalid());
    }
    let input = table(bytes, name, options.sheet.clone())?;
    let mismatch = || FfError::invalid("Choose the rows again and preview the letters.");
    if options.sheet != input.sheet_name
        || options.source_rows.is_empty()
        || options.source_rows.len() > input.rows.len()
        || options.layout == "single" && options.source_rows.len() != 1
    {
        return Err(mismatch());
    }
    let column = |field: &str| input.headers.iter().position(|h| h == field).ok_or_else(invalid);
    let filename_column = options.field.as_deref().map(column).transpose()?;
    let mut plan = Vec::new();
    let mut fields = 0usize;
    let mut template = Vec::new();
    // Split once. Never interpret braces, tags, formulas or markup in the row values.
    for b in doc.blocks.iter().filter(|b| editable(b)) {
        if template.len() >= 256 || b.text.len() > 65536 {
            return Err(large());
        }
        let mut parts = vec![];
        let mut text = b.text.as_str();
        // Braces around the column keep a condition distinct from any valid field name.
        // Only a paragraph prefix can be a condition. Check its body even if no row matches.
        let condition = if let Some(rest) = text
            .strip_prefix("{{#if {")
            .or_else(|| text.strip_prefix("{{#unless {"))
        {
            let bad = || {
                FfError::invalid("Use one condition at the start of a paragraph with up to 128 characters and no braces in the value.")
            };
            let (key, rest) = rest.split_once("}=").ok_or_else(bad)?;
            let (value, body) = rest.split_once("}}").ok_or_else(bad)?;
            if key.is_empty()
                || key.contains(['{', '}', '\r', '\n'])
                || value.contains(['{', '}', '\r', '\n'])
                || value.chars().count() > 128
            {
                return Err(bad());
            }
            let invert = text.starts_with("{{#unless ");
            text = body;
            fields += 1;
            if fields > 128 {
                return Err(large());
            }
            Some((column(key)?, value, invert, b.text.len() - body.len()))
        } else {
            None
        };
        while let Some((prefix, rest)) = text.split_once("{{") {
            let (key, after) = rest.split_once("}}").ok_or_else(invalid)?;
            let key = key.trim();
            if key.is_empty() || key.contains(['{', '}']) || prefix.contains("}}") {
                return Err(invalid());
            }
            fields += 1;
            if fields > 128 {
                return Err(large());
            }
            let start = b.text.len() - text.len() + prefix.len();
            parts.push((prefix, column(key)?, start..b.text.len() - after.len()));
            text = after;
        }
        if text.contains("}}") {
            return Err(invalid());
        }
        template.push((condition, parts, text));
    }
    if fields == 0 {
        return Err(FfError::invalid("Insert a field before previewing the letters."));
    }
    let mut remaining = 6usize << 20;
    // Removing the row rejects a second request for it without deduplicating people who share a name.
    let mut rows: BTreeMap<_, _> = input
        .rows
        .iter()
        .enumerate()
        .map(|(i, r)| (r.source_row, (i, r)))
        .collect();
    for source in &options.source_rows {
        let (i, record) = rows.remove(source).ok_or_else(mismatch)?;
        let mut missing = BTreeSet::new();
        let mut lines = vec![];
        let mut changes = vec![];
        let mut omitted = vec![];
        let cell = |col: usize| record.cells.get(col).map(String::as_str).unwrap_or("");
        for (paragraph, (condition, parts, end)) in template.iter().enumerate() {
            let mut edits = vec![];
            if let Some((col, expected, invert, prefix)) = *condition {
                let value = cell(col);
                let matches = if expected.is_empty() {
                    value.trim().is_empty()
                } else {
                    value == expected
                };
                if matches == invert {
                    omitted.push(paragraph + 1);
                    continue;
                }
                edits.push((0..prefix, 0));
            }
            let mut line = String::new();
            let mut omit = false;
            for (literal, col, range) in parts {
                let value = cell(*col);
                if value.trim().is_empty() {
                    missing.insert(input.headers[*col].clone());
                    omit = options.omit
                }
                if literal.len() + value.len() + line.len() > 65536 {
                    return Err(large());
                }
                line.push_str(literal);
                let start = line.len();
                if value.contains('\r') {
                    line.push_str(&value.replace("\r\n", "\n").replace('\r', "\n"));
                } else {
                    line.push_str(value);
                }
                edits.push((range.clone(), line.len() - start));
            }
            if omit {
                omitted.push(paragraph + 1);
            } else {
                line.push_str(end);
                remaining = remaining.checked_sub(line.len() + 32).ok_or_else(large)?;
                lines.push(line);
                changes.push(edits);
            }
        }
        let raw = filename_column
            .and_then(|col| record.cells.get(col))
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
            changes,
            source_row: record.source_row,
            missing,
            omitted,
            name: filename,
        });
    }
    Ok(plan)
}

/// An address on a label has no room between its lines.
const TIGHT: &str = r#"<w:pPr><w:spacing w:before="0" w:after="0" w:line="240" w:lineRule="auto"/></w:pPr>"#;
fn labels(drafts: &[Draft]) -> Result<Vec<u8>> {
    let mut body = format!("{HEAD}<w:document xmlns:w=\"{W}\"><w:body>");
    body.push_str("<w:tbl><w:tblPr><w:tblW w:type=\"dxa\" w:w=\"9000\"/></w:tblPr><w:tblGrid><w:gridCol w:w=\"4500\"/><w:gridCol w:w=\"4500\"/></w:tblGrid>");
    for pair in drafts.chunks(2) {
        body.push_str("<w:tr><w:trPr><w:cantSplit/><w:trHeight w:val=\"1440\"/></w:trPr>");
        for i in 0..2 {
            body.push_str("<w:tc><w:tcPr><w:tcW w:w=\"4500\" w:type=\"dxa\"/></w:tcPr>");
            if let Some(person) = pair.get(i) {
                for line in &person.lines {
                    body.push_str(&format!("<w:p>{TIGHT}{}</w:p>", run(line, "", false)));
                }
            } else {
                body.push_str(&format!("<w:p>{TIGHT}</w:p>"))
            }
            body.push_str("</w:tc>");
        }
        body.push_str("</w:tr>");
    }
    body.push_str(&format!("</w:tbl><w:p>{TIGHT}</w:p></w:body></w:document>"));
    if body.len() > 24 << 20 {
        return Err(large());
    }
    tree(&body)?;
    let mut parts = blank();
    set(&mut parts, MAIN, body);
    package(&parts)
}
/// What became of one letter.
#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub source_row: usize,
    pub name: String,
    /// `saved` now, `kept` from the earlier ZIP, `failed`, or `conflict` when another file there has the name.
    pub state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}
const ROOM: usize = 128 << 20;

/// The letters of an earlier ZIP of the same list. It is only read.
fn earlier(bytes: &[u8], drafts: &[Draft]) -> Result<Vec<(String, Vec<u8>)>> {
    let other = || {
        FfError::invalid(
            "This ZIP does not hold letters of this list. Choose the ZIP that was saved from the same list.",
        )
    };
    if bytes.len() > ROOM {
        return Err(large());
    }
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| other())?;
    if archive.is_empty() || archive.len() > 1000 {
        return Err(other());
    }
    let mut files: Vec<(String, Vec<u8>)> = vec![];
    let mut names = BTreeSet::new();
    let mut remaining = ROOM;
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|_| other())?;
        let name = entry.name().map_err(|_| other())?.into_owned();
        let number = name.split_once('-').map(|(n, _)| n).filter(|n| n.len() >= 4);
        let known = number.is_some_and(|n| n.bytes().all(|c| c.is_ascii_digit()))
            && [".docx", ".pdf"].iter().any(|end| name.ends_with(end))
            && !name.contains(['/', '\\', ':']);
        if !known || !names.insert(name.to_lowercase()) {
            return Err(other());
        }
        let mut data = vec![];
        entry
            .take(remaining as u64 + 1)
            .read_to_end(&mut data)
            .map_err(|_| FfError::damaged("A letter in this ZIP is damaged. Create the letters again."))?;
        remaining = remaining.checked_sub(data.len()).ok_or_else(large)?;
        files.push((name, data));
    }
    // Each row keeps its number. The same number with another name would become a second letter for one person.
    for draft in drafts {
        let number = draft.name.split_once('-').map_or("", |(n, _)| n);
        if let Some((name, _)) = files
            .iter()
            .find(|(name, _)| name != &draft.name && name.split_once('-').is_some_and(|(n, _)| n == number))
        {
            return Err(FfError::invalid(format!(
                "Row {} is in this ZIP as “{name}”. Use the same list, order, format and file names, or create a new ZIP.",
                draft.source_row
            )));
        }
    }
    Ok(files)
}

/// Why a file that is there already does not count as the letter that was made for its row just now.
pub fn differs(opts: &Options, made: &[u8], there: &[u8]) -> Option<&'static str> {
    same::problem(&opts.format, made, there)
}

/// One file for all letters, or one for each in a ZIP. A letter that fails does not take the others with it.
/// `before` is an earlier ZIP. All of its files stay as they are. One counts as the letter of a row only when it says
/// what the row gives now, because another list can give the same name to somebody else.
pub fn produce(
    opts: &Options,
    drafts: &[Draft],
    doc: &Review,
    source: Option<&[u8]>,
    before: Option<&[u8]>,
) -> Result<(Vec<u8>, Vec<Warning>, Vec<Outcome>)> {
    if drafts.iter().map(|d| d.source_row).ne(opts.source_rows.iter().copied()) {
        return Err(FfError::invalid("Preview the chosen recipients again."));
    }
    let empty = |d: &Draft| d.lines.iter().all(|l| l.trim().is_empty());
    let separate = opts.layout == "separate";
    if before.is_some() && !separate {
        return Err(invalid());
    }
    let nothing = || FfError::invalid("A letter is empty. Add text or fill the missing fields.");
    if drafts.is_empty() || !separate && drafts.iter().any(empty) {
        return Err(nothing());
    }
    let mut warnings = vec![];
    let mut design = (opts.layout != "labels")
        .then(|| design::Design::new(doc, source, &mut warnings))
        .transpose()?;
    let mut render = |rows: &[Draft]| -> Result<Vec<u8>> {
        let docx = match &mut design {
            Some(design) => design.document(rows)?,
            None => labels(rows)?,
        };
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
    let mut outcomes = vec![];
    let mut note = |draft: &Draft, state, problem| {
        outcomes.push(Outcome {
            source_row: draft.source_row,
            name: draft.name.clone(),
            state,
            problem,
        });
    };
    let output = if separate {
        let mut files = before.map(|b| earlier(b, drafts)).transpose()?.unwrap_or_default();
        let mut remaining = files
            .iter()
            .try_fold(ROOM, |n, f| n.checked_sub(f.1.len()))
            .ok_or_else(large)?;
        let (mut first, mut other) = (None, None);
        let mut added = 0;
        for draft in drafts {
            let there = files.iter().find(|(name, _)| *name == draft.name);
            let made = if empty(draft) {
                Err(nothing())
            } else {
                render(std::slice::from_ref(draft)).and_then(|data| {
                    if there.is_some() {
                        return Ok(data);
                    }
                    remaining = remaining.checked_sub(data.len()).ok_or_else(large)?;
                    Ok(data)
                })
            };
            match made {
                Ok(data) => {
                    if let Some((name, old)) = there {
                        match same::problem(&opts.format, &data, old) {
                            None => note(draft, "kept", None),
                            Some(problem) => {
                                other.get_or_insert_with(|| (draft.source_row, name.clone(), problem));
                                note(draft, "conflict", Some(problem.to_owned()));
                            }
                        }
                        continue;
                    }
                    files.push((draft.name.clone(), data));
                    added += 1;
                    note(draft, "saved", None);
                }
                Err(e) => {
                    let problem = match &e {
                        FfError::InvalidRequest { detail } => detail.clone(),
                        _ => "This letter could not be created.".to_owned(),
                    };
                    note(draft, "failed", Some(problem));
                    first.get_or_insert(e);
                }
            }
        }
        if let Some((row, name, problem)) = other.filter(|_| added == 0) {
            let what = if problem == same::UNSURE {
                "could not be checked as"
            } else {
                "is not"
            };
            return Err(FfError::invalid(format!(
                "Nothing was saved. The file “{name}” in this ZIP {what} the letter of row {row}. Use the ZIP that was saved from the same list and text, or create a new one."
            )));
        }
        if added == 0 {
            return Err(first.unwrap_or_else(|| {
                FfError::invalid("Every chosen letter is already in this ZIP. Nothing was saved again.")
            }));
        }
        if before.is_some() {
            files.sort_by(|a, b| a.0.cmp(&b.0));
        }
        let bytes = package(&files)?;
        // The worker checks the staged bytes. First check the named letters inside those bytes.
        let bad = || FfError::damaged("The letters in the ZIP could not be checked.");
        let mut archive = zip::ZipArchive::new(Cursor::new(&bytes)).map_err(|_| bad())?;
        if archive.len() != files.len() {
            return Err(bad());
        }
        let mut buffer = [0; 16 * 1024];
        for (i, (name, data)) in files.iter().enumerate() {
            let mut entry = archive.by_index(i).map_err(|_| bad())?;
            if entry.name().map_err(|_| bad())? != name.as_str() {
                return Err(bad());
            }
            for chunk in data.chunks(buffer.len()) {
                entry.read_exact(&mut buffer[..chunk.len()]).map_err(|_| bad())?;
                if &buffer[..chunk.len()] != chunk {
                    return Err(bad());
                }
            }
            if entry.read(&mut buffer).map_err(|_| bad())? != 0 {
                return Err(bad());
            }
        }
        drop(archive);
        bytes
    } else {
        let bytes = render(drafts)?;
        for draft in drafts {
            note(draft, "saved", None);
        }
        bytes
    };
    Ok((output, warnings, outcomes))
}
