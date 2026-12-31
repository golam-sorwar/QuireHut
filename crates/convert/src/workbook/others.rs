//! Reuse the bounded readers for structured data, extracted PDF tables and OpenDocument.
use super::{
    look, missing,
    store::{
        limit, Row, Span, Store, BOOLEAN, DATE, ERROR, MAX_COLUMNS, MAX_ROWS, MAX_SPANS, NUMBER, PREVIEW, REVIEW, TEXT,
    },
    MAX_BYTES,
};
use crate::{
    builtin::{
        ink::Ink,
        ods,
        pack::{tree, Pack, Step},
        sheet::{Sheet, Stored, Value},
    },
    data, office,
};
use ff_core::{DataCellType, DataImportOptions, DataSourceKind, DataTable, FfError, Result, SheetInfo, SheetLook};
use std::{collections::HashMap, io::Read};

#[derive(Default)]
pub(super) struct Imported {
    styles: HashMap<(usize, usize), usize>,
    expressions: HashMap<(usize, usize), String>,
    /// Stored values that differ from the words of their cells, and the number of their format.
    values: HashMap<(u32, u16), (Span, u16)>,
    /// Excel formats of the values. The first one is for cells without a format.
    pub codes: Vec<String>,
}
impl Imported {
    #[inline]
    pub fn stored<'a>(&self, row: usize, col: usize, bytes: &'a str) -> Option<&'a str> {
        if self.values.is_empty() {
            return None;
        }
        let (span, _) = self.values.get(&(row as u32, col as u16))?;
        Some(span.text(bytes))
    }
    pub fn code(&self, row: usize, col: usize) -> usize {
        self.values
            .get(&(row as u32, col as u16))
            .map_or(0, |(_, code)| usize::from(*code))
    }
    pub fn look(&self, row: usize, col: usize) -> usize {
        *self.styles.get(&(row, col)).unwrap_or(&0)
    }
    pub fn formula(&self, row: usize, col: usize) -> Option<String> {
        self.expressions.get(&(row, col)).cloned()
    }
    pub fn formula_positions(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.expressions.keys().copied()
    }
}

fn bytes(input: impl Read) -> Result<Vec<u8>> {
    let mut buffer = Vec::new();
    input.take(MAX_BYTES as u64 + 1).read_to_end(&mut buffer)?;
    if buffer.len() > MAX_BYTES {
        return Err(limit());
    }
    Ok(buffer)
}

pub(super) fn structured(
    input: impl Read,
    name: &str,
    sheet: &str,
    options: &DataImportOptions,
    preview: bool,
) -> Result<Store> {
    let mut table = data::import_bytes(&bytes(input)?, name, options)?;
    if preview {
        table.rows.truncate(PREVIEW - 1)
    }
    let store = Store::from_table(table)?;
    if !sheet.is_empty() && sheet != store.name() {
        return Err(missing());
    }
    Ok(store)
}

impl Store {
    /// Includes tables already extracted by the PDF or OCR reader.
    pub fn from_table(table: DataTable) -> Result<Self> {
        let kind = match table.source_kind {
            DataSourceKind::Json => "json",
            DataSourceKind::Xml => "xml",
            DataSourceKind::Html => "html",
            DataSourceKind::PdfTable => "pdf",
            DataSourceKind::OcrTable => "ocr",
            DataSourceKind::Clipboard => "clipboard",
            DataSourceKind::Csv => "csv",
            DataSourceKind::Tsv => "tsv",
            DataSourceKind::Xlsx => "xlsx",
            DataSourceKind::Markdown => "markdown",
        };
        let mut s = Store::empty(&table.source_name, kind);
        if let Some(name) = table.sheet_name {
            s.sheet.name = name
        }
        s.sheet.encoding = table.encoding;
        s.sheet.delimiter = table.delimiter.map(|v| v.to_string());
        s.sheet.date_convention = table.date_convention;
        s.columns = table.headers.len();
        if s.columns > MAX_COLUMNS
            || table.rows.len() > MAX_ROWS
            || table.rows.len().saturating_mul(s.columns) > MAX_SPANS
        {
            return Err(limit());
        }
        s.summary.notices = table.warnings.into_iter().map(|w| w.detail).collect();
        s.sheet.looks.push(SheetLook {
            font: String::new(),
            size: 13.,
            bold: false,
            italic: false,
            colour: None,
            fill: None,
            align: "left".into(),
            underline: false,
            strike: false,
            valign: "bottom".into(),
            wrap: false,
            turn: 0,
            tick: false,
            edges: Default::default(),
        });
        // Existing structured readers sometimes synthesize headings for records numbered from
        // one. Reserve a display row for those headings, preserving gaps between source rows.
        let first = table.rows.first().map_or(2, |r| r.source_row);
        let shift = 2_usize.saturating_sub(first);
        let heading = first.saturating_sub(1).max(1);
        s.sheet.heading = heading;
        if s.columns != 0 {
            s.rows.push(Row {
                source: u32::try_from(heading).map_err(|_| limit())?,
                start: 0,
            });
            for label in table.headers {
                push(&mut s, &label, TEXT)?
            }
        }
        for r in table.rows {
            if r.cells.len() != s.columns {
                return Err(FfError::invalid("Choose a rectangular table."));
            }
            let source = u32::try_from(r.source_row.saturating_add(shift)).map_err(|_| limit())?;
            let row = s.rows.len();
            s.rows.push(Row {
                source,
                start: s.spans.len() as u32,
            });
            let mut doubt = r.doubtful;
            doubt.sort_unstable();
            for (col, text) in r.cells.into_iter().enumerate() {
                let mut kind = match table.columns.get(col).map(|c| c.inferred) {
                    Some(DataCellType::Number | DataCellType::Decimal) => NUMBER,
                    Some(DataCellType::Date) => DATE,
                    Some(DataCellType::Boolean) => BOOLEAN,
                    _ => TEXT,
                };
                if doubt.binary_search(&col).is_ok() {
                    kind |= REVIEW
                }
                push(&mut s, &text, kind)?;
            }
            for (col, formula) in r.formulas.into_iter().enumerate() {
                if let Some(text) = formula {
                    s.imported.expressions.insert((row, col), text);
                }
            }
        }
        s.summary.sheets = vec![SheetInfo {
            name: s.sheet.name.clone(),
            rows: s.rows.len(),
            columns: s.columns,
            hidden: false,
        }];
        Ok(s)
    }
}

fn push(store: &mut Store, text: &str, kind: u8) -> Result<()> {
    store.spans.push(Span::new(store.bytes.len(), text.len(), kind)?);
    store.bytes.push_str(text);
    Ok(())
}

fn dimensions(sheet: &Sheet) -> SheetInfo {
    let mut rows = 0;
    let mut columns = 0;
    for &(r, c) in sheet.cells.keys() {
        rows = rows.max(r + 1);
        columns = columns.max(c + 1)
    }
    for area in &sheet.merged {
        rows = rows.max(area[2] + 1);
        columns = columns.max(area[3] + 1)
    }
    SheetInfo {
        name: sheet.name.clone(),
        rows,
        columns,
        hidden: false,
    }
}

/// A linked sheet in an OpenDocument file points at another file. Its cells are not
/// stored here, so they cannot be read, and a saved copy would leave the link out.
/// Cell hyperlinks keep working and say nothing about a data link, so only a table
/// that carries an outside address counts.
fn linked_tables(bytes: &[u8]) -> bool {
    let Ok(mut pack) = Pack::open(bytes) else { return false };
    let Some(content) = pack.text("content.xml") else {
        return false;
    };
    let Ok(doc) = tree(&content) else { return false };
    let Some(body) = doc.root_element().path("body/spreadsheet") else {
        return false;
    };
    let linked = body
        .kids("table")
        .any(|t| t.at("href").is_some_and(|h| !h.starts_with('#')));
    linked
}

/// A number with all of its digits, which can be read again without a change.
fn digits(n: f64) -> String {
    let text = n.to_string();
    if text.len() > 24 {
        format!("{n:e}")
    } else {
        text
    }
}

pub(super) fn ods(input: impl Read, name: &str, sheet: &str, preview: bool) -> Result<Store> {
    let bytes = bytes(input)?;
    let macros = office::check_archive(&bytes)?;
    let sheets = ods::read(&bytes, &mut Ink::new())?;
    let mut s = Store::empty(name, "ods");
    s.summary.sheets = sheets.iter().map(dimensions).collect();
    let at = s
        .summary
        .sheets
        .iter()
        .position(|info| sheet.is_empty() || info.name == sheet)
        .ok_or_else(missing)?;
    let info = &s.summary.sheets[at];
    s.columns = info.columns;
    let count = if preview { info.rows.min(PREVIEW) } else { info.rows };
    if count > 1_048_576 || s.columns > MAX_COLUMNS {
        return Err(limit());
    }
    let source = sheets.into_iter().nth(at).ok_or_else(missing)?;
    s.summary
        .notices
        .push("Only printable sheets and their saved values are shown. Check formulas in the original file.".into());
    if macros {
        s.summary.notices.push(super::MACRO_NOTICE.into());
    }
    if linked_tables(&bytes) {
        s.summary.notices.push("External links are not updated.".into());
    }
    s.sheet.name = source.name.clone();
    s.sheet.hidden_rows = source
        .rows
        .iter()
        .filter_map(|(r, h)| (*h == 0.).then_some(r + 1))
        .collect();
    s.sheet.hidden_columns = source
        .cols
        .iter()
        .filter_map(|(c, w)| (*w == 0.).then_some(c + 1))
        .collect();
    s.sheet.widths = (0..s.columns).map(|c| (source.col(c) * 96. / 72.).round()).collect();
    s.sheet.merged = source.merged.into_iter().map(|area| area.map(|i| i + 1)).collect();
    s.heading = source
        .title_rows
        .map(|(r, _)| r)
        .or_else(|| source.cells.keys().next().map(|(r, _)| *r))
        .unwrap_or(0);
    let mut styles = HashMap::new();
    let mut usual = false;
    let mut codes = HashMap::from([(String::new(), 0)]);
    s.imported.codes.push(String::new());
    let mut cells = source.cells.into_iter().peekable();
    for row in 0..count {
        let start = s.spans.len();
        s.rows.push(Row {
            source: row as u32 + 1,
            start: start as u32,
        });
        while let Some(((_, col), cell)) = cells.next_if(|((r, _), _)| *r == row) {
            let text = cell.text.iter().map(|(t, _)| t.as_str()).collect::<String>();
            let kind = match cell.kept.as_deref().map(|k| &k.value) {
                Some(Stored::Number(_)) => NUMBER,
                Some(Stored::Date(_)) => DATE,
                Some(Stored::Boolean(_)) => BOOLEAN,
                Some(Stored::Error(_)) => ERROR,
                // An error that Excel has no name for is still none that a formula may use as text.
                None => match cell.value {
                    Value::Number(..) => NUMBER,
                    Value::Other => BOOLEAN,
                    _ => TEXT,
                },
            };
            let id = look(&cell, &mut styles, &mut s.sheet.looks)?;
            if id != 0 {
                s.imported.styles.insert((row, col), id);
            }
            if start + col > s.spans.len() + 32 {
                s.sparse
                    .insert((row as u32, col as u16), Span::new(s.bytes.len(), text.len(), kind)?);
                s.bytes.push_str(&text)
            } else {
                s.spans.resize(start + col, Span::default());
                push(&mut s, &text, kind)?
            }
            if let Some(kept) = cell.kept.as_deref() {
                usual |= kept.usual;
                let raw = match &kept.value {
                    Stored::Number(n) | Stored::Date(n) => digits(*n),
                    Stored::Boolean(on) => u8::from(*on).to_string(),
                    Stored::Error(name) => name.clone(),
                };
                let next = codes.len();
                let code = *codes.entry(kept.code.clone()).or_insert(next);
                if code == s.imported.codes.len() {
                    // More formats than Excel keeps would be a damaged file.
                    if code > 4_000 {
                        return Err(limit());
                    }
                    s.imported.codes.push(kept.code.clone());
                }
                if raw != text || code != 0 {
                    let span = Span::new(s.bytes.len(), raw.len(), kind)?;
                    s.bytes.push_str(&raw);
                    s.imported.values.insert((row as u32, col as u16), (span, code as u16));
                }
            }
        }
    }
    if usual {
        s.summary.notices.push(
            "Some number formats have no equal in Excel. A saved copy shows those values in the usual format.".into(),
        );
    }
    Ok(s)
}
