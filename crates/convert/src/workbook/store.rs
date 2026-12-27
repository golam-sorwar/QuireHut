//! Positions in a sheet are zero-based. Only source_row and the wire metadata use file addresses.
use super::{csv, excel, missing, others};
use crate::{builtin::numbers, data::transform};
use ff_core::{
    DataCellType, DataImportOptions, DataRow, FfError, Result, SheetCell, SheetContent, SheetInfo, SheetKind,
    SheetLook, WorkbookSummary,
};
use std::{
    borrow::Cow,
    collections::HashMap,
    io::{Read, Seek},
};

pub(super) const PREVIEW: usize = 128;
pub(super) const MAX_BYTES: usize = 1 << 30;
pub(super) const MAX_CELL: usize = 10 << 20;
pub(super) const MAX_COLUMNS: usize = 16_384;
pub(super) const MAX_ROWS: usize = 5_000_000;
pub(super) const MAX_SPANS: usize = MAX_BYTES / 8;
pub(super) const TEXT: u8 = 0;
pub(super) const NUMBER: u8 = 1;
pub(super) const BOOLEAN: u8 = 2;
pub(super) const ERROR: u8 = 3;
pub(super) const DATE: u8 = 4;
pub(super) const MISSING: u8 = 5;
pub(super) const REVIEW: u8 = 128;

pub(super) fn limit() -> FfError {
    FfError::invalid("This table is too large. Open just the first rows, choose fewer columns or split the file.")
}

/// The 10 MiB limit on a single cell leaves the high byte for its type.
#[derive(Clone, Copy, Default)]
pub(super) struct Span {
    start: u32,
    size: u32,
}
impl Span {
    #[inline]
    pub(super) fn new(start: usize, size: usize, kind: u8) -> Result<Self> {
        if size > MAX_CELL || start > MAX_BYTES {
            return Err(limit());
        }
        Ok(Self {
            start: start as u32,
            size: size as u32 | ((kind as u32) << 24),
        })
    }
    #[inline]
    fn text(self, bytes: &str) -> &str {
        let start = self.start as usize;
        bytes
            .get(start..start + (self.size & 0x00ff_ffff) as usize)
            .unwrap_or_default()
    }
    fn kind(self) -> u8 {
        (self.size >> 24) as u8
    }
}

#[derive(Clone, Copy)]
pub(super) struct Row {
    pub start: u32,
    pub source: u32,
}

pub struct Store {
    pub(super) summary: WorkbookSummary,
    pub(super) sheet: SheetContent,
    pub(super) bytes: String,
    pub(super) rows: Vec<Row>,
    pub(super) spans: Vec<Span>,
    pub(super) columns: usize,
    pub(super) heading: usize,
    pub(super) inferred: Vec<SheetKind>,
    pub(super) excel: Option<excel::Layout>,
    pub(super) imported: others::Imported,
    // A far-right value on a mostly empty sheet must never allocate all cells to its left.
    pub(super) sparse: HashMap<(u32, u16), Span>,
}

impl Store {
    pub fn open(input: impl Read + Seek, name: &str, sheet: &str, options: &DataImportOptions) -> Result<Self> {
        Self::read(input, name, sheet, options, false)
    }
    pub fn preview(input: impl Read + Seek, name: &str, sheet: &str, options: &DataImportOptions) -> Result<Self> {
        Self::read(input, name, sheet, options, true)
    }
    fn read(
        input: impl Read + Seek,
        name: &str,
        sheet: &str,
        options: &DataImportOptions,
        preview: bool,
    ) -> Result<Self> {
        let kind = name.rsplit_once('.').map_or("", |(_, ext)| ext).to_ascii_lowercase();
        let mut store = match kind.as_str() {
            "csv" | "tsv" => {
                if !sheet.is_empty() && sheet != name {
                    return Err(missing());
                }
                csv::read(input, name, &kind, options, preview)?
            }
            "xlsx" | "xlsm" => excel::read(input, name, &kind, sheet, preview)?,
            "ods" => others::ods(input, name, sheet, preview)?,
            "json" | "html" | "htm" | "xml" => return others::structured(input, name, sheet, options, preview),
            _ => {
                return Err(FfError::unsupported(
                    "Choose a CSV, TSV, Excel or OpenDocument spreadsheet.",
                ))
            }
        };
        if let Some(requested) = options.header_row {
            let at = store.rows.partition_point(|r| r.source as usize <= requested);
            if store
                .rows
                .get(at)
                .is_some_and(|r| r.source as usize == requested.saturating_add(1))
            {
                store.heading = at;
            } else if !preview {
                return Err(FfError::invalid("Choose a heading row in the sheet."));
            }
        }
        store.sheet.heading = store.source_row(store.heading).max(1);
        if store.sheet.delimiter.is_some() {
            store.infer()
        }
        let count = store.rows();
        if let Some(info) = store
            .summary
            .sheets
            .iter_mut()
            .find(|info| info.name == store.sheet.name)
        {
            info.rows = count;
            info.columns = store.columns;
        }
        Ok(store)
    }

    pub(super) fn empty(name: &str, kind: &str) -> Self {
        Self {
            summary: WorkbookSummary {
                name: name.into(),
                kind: kind.into(),
                notices: vec![],
                sheets: vec![SheetInfo {
                    name: name.into(),
                    hidden: false,
                    rows: 0,
                    columns: 0,
                }],
            },
            sheet: SheetContent {
                name: name.into(),
                rows: vec![],
                merged: vec![],
                widths: vec![],
                hidden_rows: vec![],
                hidden_columns: vec![],
                frozen_rows: 0,
                frozen_columns: 0,
                heading: 1,
                looks: vec![],
                delimiter: None,
                encoding: "utf-8".into(),
                date_convention: "ymd".into(),
                notices: vec![],
            },
            rows: vec![],
            spans: vec![],
            bytes: String::new(),
            columns: 0,
            heading: 0,
            excel: None,
            imported: Default::default(),
            inferred: vec![],
            sparse: HashMap::new(),
        }
    }

    // Sample a bounded prefix. Do not construct a second table to guess column types.
    fn infer(&mut self) {
        let start = (self.heading + 1).min(self.rows());
        let end = (start + (65_536 / self.columns.max(1)).min(256)).min(self.rows());
        let mut sample = Vec::new();
        let mut left = 1 << 20;
        for row in start..end {
            let mut cells = Vec::new();
            for col in 0..self.columns {
                let text = self.raw(row, col);
                if text.len() > left {
                    left = 0;
                    break;
                }
                left -= text.len();
                cells.push(text.to_owned());
            }
            if left == 0 {
                break;
            }
            sample.push(DataRow {
                source_row: self.source_row(row),
                cells,
                formulas: vec![],
                doubtful: vec![],
            });
        }
        self.inferred =
            transform::infer_columns(&vec![String::new(); self.columns], &sample, &self.sheet.date_convention)
                .into_iter()
                .map(|meta| match meta.inferred {
                    DataCellType::Number | DataCellType::Decimal => SheetKind::Number,
                    DataCellType::Date => SheetKind::Date,
                    DataCellType::Boolean => SheetKind::Boolean,
                    _ => SheetKind::Text,
                })
                .collect();
    }
    pub fn rows(&self) -> usize {
        self.rows.len()
    }
    pub fn columns(&self) -> usize {
        self.columns
    }
    pub fn heading(&self) -> usize {
        self.heading
    }
    pub fn name(&self) -> &str {
        &self.sheet.name
    }
    pub fn sheet(&self) -> &SheetContent {
        &self.sheet
    }
    pub fn summary(&self) -> WorkbookSummary {
        self.summary.clone()
    }
    pub fn hidden_rows(&self) -> &[usize] {
        &self.sheet.hidden_rows
    }
    pub fn hidden_columns(&self) -> &[usize] {
        &self.sheet.hidden_columns
    }
    pub fn frozen_rows(&self) -> usize {
        self.sheet.frozen_rows
    }
    pub fn frozen_columns(&self) -> usize {
        self.sheet.frozen_columns
    }
    pub fn looks(&self) -> &[SheetLook] {
        &self.sheet.looks
    }
    pub fn widths(&self) -> &[f64] {
        &self.sheet.widths
    }
    pub fn merged(&self) -> &[[usize; 4]] {
        &self.sheet.merged
    }
    pub fn source_row(&self, row: usize) -> usize {
        self.rows.get(row).map_or(0, |r| r.source as usize)
    }
    pub fn comment(&self, row: usize, col: usize) -> Option<&str> {
        self.excel.as_ref()?.comments.get(&(row, col)).map(String::as_str)
    }
    #[inline]
    fn span(&self, row: usize, col: usize) -> Span {
        let Some(record) = self.rows.get(row) else {
            return Span::default();
        };
        if col >= self.columns {
            return Span::default();
        }
        let at = record.start as usize + col;
        let end = self.rows.get(row + 1).map_or(self.spans.len(), |r| r.start as usize);
        if at < end {
            self.spans[at]
        } else {
            self.sparse.get(&(row as u32, col as u16)).copied().unwrap_or_default()
        }
    }
    #[inline]
    pub fn raw(&self, row: usize, col: usize) -> &str {
        self.span(row, col).text(&self.bytes)
    }
    pub fn value(&self, row: usize, col: usize) -> Cow<'_, str> {
        let span = self.span(row, col);
        let raw = span.text(&self.bytes);
        let Some(excel) = &self.excel else {
            return Cow::Borrowed(raw);
        };
        let style = excel.style(row, col);
        match span.kind() {
            BOOLEAN => Cow::Borrowed(if raw == "1" || raw == "true" { "TRUE" } else { "FALSE" }),
            NUMBER | DATE => {
                if raw.is_empty() {
                    return Cow::Borrowed(raw);
                }
                if style.code == "General" && raw.len() > 15 && raw.bytes().all(|b| b.is_ascii_digit()) {
                    return Cow::Borrowed(raw);
                }
                if style.code == "General"
                    && excel.zeros
                    && raw.len() <= 10
                    && raw.bytes().all(|b| b.is_ascii_digit())
                    && !raw.starts_with('0')
                {
                    return Cow::Borrowed(raw);
                }
                let number = if span.kind() == DATE {
                    crate::builtin::xlsx::iso(raw, excel.late)
                } else {
                    raw.trim().parse::<f64>().ok()
                };
                match number.filter(|n| n.is_finite()) {
                    Some(0.) if !excel.zeros => Cow::Borrowed(""),
                    Some(n) => Cow::Owned(numbers::show(n, &style.code, excel.late).text),
                    None => Cow::Borrowed(raw),
                }
            }
            TEXT if style.code != "General" && !raw.is_empty() => Cow::Owned(numbers::text(raw, &style.code)),
            _ => Cow::Borrowed(raw),
        }
    }
    pub fn details(&self, row: usize, col: usize) -> SheetCell {
        let span = self.span(row, col);
        let raw = span.text(&self.bytes);
        let (kind, look, formula) = if let Some(excel) = &self.excel {
            let style = excel.style(row, col);
            let kind = match span.kind() {
                DATE => SheetKind::Date,
                NUMBER if style.date => SheetKind::Date,
                NUMBER | MISSING => SheetKind::Number,
                ERROR => SheetKind::Error,
                BOOLEAN => SheetKind::Boolean,
                _ => SheetKind::Text,
            };
            let look = if matches!(kind, SheetKind::Number | SheetKind::Date) {
                style.numeric
            } else {
                style.text
            };
            (kind, look, excel.formula(row, col))
        } else {
            let kind = if row <= self.heading {
                SheetKind::Text
            } else {
                self.inferred.get(col).cloned().unwrap_or(SheetKind::Text)
            };
            let kind = match span.kind() & !REVIEW {
                NUMBER => SheetKind::Number,
                BOOLEAN => SheetKind::Boolean,
                DATE => SheetKind::Date,
                _ => kind,
            };
            (kind, self.imported.look(row, col), self.imported.formula(row, col))
        };
        SheetCell {
            column: col.saturating_add(1),
            kind,
            raw: raw.to_owned(),
            text: self.value(row, col).into_owned(),
            look,
            formula,
            doubtful: span.kind() == MISSING || span.kind() & REVIEW != 0,
        }
    }
}
