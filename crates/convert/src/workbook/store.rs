//! Positions in a sheet are zero-based. Only source_row and the wire metadata use file addresses.
mod dependents;
mod fill;
use super::{
    csv,
    edit::{shift_formula_changes, shift_rect, Change},
    excel, missing, others,
    outline::{Group, Levels},
};
use crate::builtin::numbers;
pub(crate) use dependents::areas;
pub use dependents::one_cell;
use ff_core::{
    DataImportOptions, DataRow, FfError, Result, SheetCell, SheetContent, SheetInfo, SheetKind, SheetLook,
    WorkbookSummary,
};
pub use fill::{block, BulkStep, Fill};
use serde_json::Value;
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    io::{Read, Seek},
};

pub(super) const PREVIEW: usize = 128;
pub(super) const MAX_BYTES: usize = 1 << 30;
pub(super) const MAX_CELL: usize = 10 << 20;
pub(super) const MAX_COLUMNS: usize = 16_384;
pub(super) const MAX_ROWS: usize = 5_000_000;
const EXCEL_ROWS: usize = 1_048_576;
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
    pub(super) fn text(self, bytes: &str) -> &str {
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

struct LayoutSnapshot {
    hidden_rows: Vec<usize>,
    hidden_columns: Vec<usize>,
    merged: Vec<[usize; 4]>,
    widths: Vec<f64>,
    levels: [Levels; 2],
    frozen_rows: usize,
    frozen_columns: usize,
    heading: usize,
    sheet_heading: usize,
    name: String,
    sheets: Vec<SheetInfo>,
    rows: usize,
    columns: usize,
}

struct LayoutView {
    snapshot: LayoutSnapshot,
    row_shifts: Vec<Change>,
    col_shifts: Vec<Change>,
    all_shifts: Vec<Change>,
    row_count: usize,
    col_count: usize,
    contiguous_rows: bool,
    steps: Vec<Value>,
}

impl LayoutView {
    fn orig_row_index(&self, view_row: usize) -> Option<usize> {
        let mut r = view_row + 1;
        for shift in self.row_shifts.iter().rev() {
            r = shift.reverse_remap(r)?;
        }
        r.checked_sub(1).filter(|&i| i < self.snapshot.rows)
    }
    fn orig_col_index(&self, view_col: usize) -> Option<usize> {
        let mut c = view_col + 1;
        for shift in self.col_shifts.iter().rev() {
            c = shift.reverse_remap(c)?;
        }
        c.checked_sub(1).filter(|&i| i < self.snapshot.columns)
    }
    fn orig_cell(&self, view_row: usize, view_col: usize) -> Option<(usize, usize)> {
        Some((self.orig_row_index(view_row)?, self.orig_col_index(view_col)?))
    }
    fn orig_to_view(&self, orig_row_1: usize, orig_col_1: usize) -> Option<(usize, usize)> {
        let mut r = orig_row_1;
        let mut c = orig_col_1;
        for shift in &self.all_shifts {
            if shift.row {
                r = shift.remap(r).ok()??;
            } else {
                c = shift.remap(c).ok()??;
            }
        }
        Some((r, c))
    }
}

fn valid_sheet_name(name: &str, sheets: &[SheetInfo]) -> Result<()> {
    if name.trim().is_empty()
        || name.trim() != name
        || name.encode_utf16().count() > 31
        || name.contains(['*', '?', ':', '/', '\\', '[', ']'])
        || name.chars().any(char::is_control)
        || name.starts_with('\'')
        || name.ends_with('\'')
        || name.eq_ignore_ascii_case("history")
        || sheets.iter().any(|s| s.name.eq_ignore_ascii_case(name))
    {
        return Err(FfError::invalid(
            "Choose a different sheet name of up to 31 characters.",
        ));
    }
    Ok(())
}

fn step_usize(step: &Value, key: &str) -> Result<usize> {
    step[key]
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .ok_or_else(|| FfError::invalid("Check the selected layout position."))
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
    pub fill: Option<Fill>,
    pub bulk: Vec<BulkStep>,
    layout: Option<Box<LayoutView>>,
    /// The groups of the rows and of the columns, where they are now.
    pub(super) levels: [Levels; 2],
    /// Array anchors and their last cells, both in one-based file coordinates.
    pub spill_ends: HashMap<(usize, usize), (usize, usize)>,
    changes: HashMap<(usize, usize), SheetCell>,
    /// How far the sheet goes with the cells that were typed after its last row or column.
    grown: (usize, usize),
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
            fill: None,
            bulk: Vec::new(),
            layout: None,
            levels: Default::default(),
            spill_ends: HashMap::new(),
            changes: HashMap::new(),
            grown: (0, 0),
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
        self.inferred = csv::kinds(self.columns, &sample, &self.sheet.date_convention, |c| {
            self.raw(self.heading, c)
        });
    }
    pub fn rows(&self) -> usize {
        self.own().0.max(self.grown.0)
    }
    pub fn columns(&self) -> usize {
        self.own().1.max(self.grown.1)
    }
    /// The rows and columns of the file, without those that only have cells typed since.
    pub fn own(&self) -> (usize, usize) {
        self.layout
            .as_ref()
            .map_or((self.rows.len(), self.columns), |lv| (lv.row_count, lv.col_count))
    }
    /// Lets the sheet go on until this row and column. Nothing is stored for the empty cells in between.
    pub fn grow(&mut self, rows: usize, columns: usize) {
        self.grown = (rows, columns);
    }
    /// Refuses a new step on cells that are not in the sheet.
    pub fn check_step(&self, step: &Value) -> Result<()> {
        let (rows, columns) = (self.rows(), self.columns());
        let past = |name: &str, end: usize| step[name].as_u64().is_some_and(|at| at > end as u64);
        let refused = match step["op"].as_str() {
            Some("hideRow") if past("at", rows) => "Choose a valid row to hide.",
            Some("hideColumn") if past("at", columns) => "Choose a valid column to hide.",
            Some("merge") if past("lastRow", rows) || past("lastColumn", columns) => {
                "Merge cells inside the used part of the sheet, or type something further out first."
            }
            Some("freeze") if past("rows", rows.max(1) - 1) || past("columns", columns.max(1) - 1) => {
                "Choose fewer frozen rows or columns than the sheet size."
            }
            _ => return Ok(()),
        };
        Err(FfError::invalid(refused))
    }
    /// The rows after those of the file that have a typed cell.
    pub fn typed_rows(&self) -> HashSet<usize> {
        let end = self.own().0;
        self.changes.keys().map(|at| at.0).filter(|r| *r >= end).collect()
    }
    /// Whether a copy could hold a sheet that goes on until this row and column.
    pub fn holds(&self, rows: usize, columns: usize) -> bool {
        let own = self.own();
        let (rows, columns) = (rows.max(own.0), columns.max(own.1));
        let last = rows.checked_sub(1).map_or(0, |last| self.source_row(last));
        last <= EXCEL_ROWS && columns <= MAX_COLUMNS && (self.excel.is_some() || rows * columns <= MAX_SPANS)
    }
    /// The place of a row of the file, which can also be one after the last.
    pub fn reach(&self, source_row: usize) -> Option<usize> {
        if let Some(at) = self.source_index(source_row) {
            return Some(at);
        }
        let end = self.own().0;
        let past = match end.checked_sub(1) {
            Some(last) => source_row.checked_sub(self.source_row(last))?,
            None => source_row,
        };
        let at = end + past.checked_sub(1)?;
        (source_row <= EXCEL_ROWS).then_some(at)
    }
    pub fn layout_steps(&self) -> &[Value] {
        self.layout.as_deref().map_or(&[], |lv| &lv.steps)
    }
    pub fn all_shifts_count(&self) -> usize {
        self.layout.as_deref().map_or(0, |lv| lv.all_shifts.len())
    }
    pub fn set_bulk(&mut self, next: Vec<BulkStep>) -> Vec<BulkStep> {
        std::mem::replace(&mut self.bulk, next)
    }
    pub fn bulk(&self) -> &[BulkStep] {
        &self.bulk
    }
    pub fn map_orig_to_view(&self, orig_row_1: usize, orig_col_1: usize) -> Option<(usize, usize)> {
        match &self.layout {
            Some(lv) => lv.orig_to_view(orig_row_1, orig_col_1),
            None => Some((orig_row_1, orig_col_1)),
        }
    }
    pub fn view_to_orig(&self, view_row_1: usize, view_col_1: usize) -> Option<(usize, usize)> {
        match &self.layout {
            Some(lv) => lv
                .orig_cell(view_row_1.checked_sub(1)?, view_col_1.checked_sub(1)?)
                .map(|(r, c)| (r + 1, c + 1)),
            None => Some((view_row_1, view_col_1)),
        }
    }
    fn snapshot(&self) -> LayoutSnapshot {
        LayoutSnapshot {
            hidden_rows: self.sheet.hidden_rows.clone(),
            hidden_columns: self.sheet.hidden_columns.clone(),
            merged: self.sheet.merged.clone(),
            widths: self.sheet.widths.clone(),
            levels: self.levels.clone(),
            frozen_rows: self.sheet.frozen_rows,
            frozen_columns: self.sheet.frozen_columns,
            heading: self.heading,
            sheet_heading: self.sheet.heading,
            name: self.sheet.name.clone(),
            sheets: self.summary.sheets.clone(),
            rows: self.rows.len(),
            columns: self.columns,
        }
    }
    fn restore_snapshot(&mut self, snap: &LayoutSnapshot) {
        self.sheet.hidden_rows = snap.hidden_rows.clone();
        self.sheet.hidden_columns = snap.hidden_columns.clone();
        self.sheet.merged = snap.merged.clone();
        self.sheet.widths = snap.widths.clone();
        self.levels = snap.levels.clone();
        self.sheet.frozen_rows = snap.frozen_rows;
        self.sheet.frozen_columns = snap.frozen_columns;
        self.heading = snap.heading;
        self.sheet.heading = snap.sheet_heading;
        self.sheet.name = snap.name.clone();
        self.summary.sheets = snap.sheets.clone();
    }
    /// Restore the sheet to its original layout metadata (before any layout steps).
    pub fn clear_layout(&mut self) {
        if let Some(lv) = self.layout.take() {
            self.restore_snapshot(&lv.snapshot);
        }
    }
    /// Apply a sequence of layout steps directly in memory so the live grid,
    /// row labels, formulas, merges, hidden flags, freeze panes, and sheet list
    /// update immediately without saving a copy first. On error, rolls back.
    pub fn apply_layout(&mut self, steps: &[Value]) -> Result<()> {
        self.apply_layout_inner(steps, false)
    }
    /// Apply layout steps where overlay ops (hide, merge, freeze, rules) are
    /// already stored at current post-movement coordinates (matches saving).
    pub fn apply_live_layout(&mut self, steps: &[Value]) -> Result<()> {
        self.apply_layout_inner(steps, true)
    }
    fn apply_layout_inner(&mut self, steps: &[Value], live: bool) -> Result<()> {
        let snap = if let Some(existing) = self.layout.take() {
            self.restore_snapshot(&existing.snapshot);
            existing.snapshot
        } else {
            self.snapshot()
        };
        if steps.is_empty() {
            return Ok(());
        }
        let ordered: Vec<Value> = if live {
            let (mv, ov): (Vec<_>, Vec<_>) = steps.iter().cloned().partition(|s| {
                matches!(
                    s["op"].as_str(),
                    Some(
                        "insertRow"
                            | "deleteRow"
                            | "moveRow"
                            | "insertColumn"
                            | "deleteColumn"
                            | "moveColumn"
                            | "addSheet"
                            | "copySheet"
                            | "renameSheet"
                            | "deleteSheet"
                            | "hideSheet"
                            | "showSheet"
                            | "moveSheet"
                    )
                )
            });
            mv.into_iter().chain(ov).collect()
        } else {
            steps.to_vec()
        };
        let steps = ordered.as_slice();
        // Moves are about the rows and columns of the file. What lies on the cells can also be after them, on typed ones
        // or where typed ones were.
        let far = (EXCEL_ROWS, MAX_COLUMNS);
        let contiguous = self.rows.iter().enumerate().all(|(i, r)| r.source as usize == i + 1);
        let mut lv = Box::new(LayoutView {
            row_count: snap.rows,
            col_count: snap.columns,
            contiguous_rows: contiguous,
            snapshot: snap,
            row_shifts: Vec::new(),
            col_shifts: Vec::new(),
            all_shifts: Vec::new(),
            steps: steps.to_vec(),
        });
        let result = (|| -> Result<()> {
            for step in steps {
                let op = step["op"]
                    .as_str()
                    .ok_or_else(|| FfError::invalid("Missing layout operation."))?;
                match op {
                    "insertRow" | "deleteRow" | "moveRow" => {
                        let at = step_usize(step, "at")?;
                        let (to, delete) = match op {
                            "insertRow" => {
                                if at == 0 || at > lv.row_count + 1 || lv.row_count >= 1_048_576 {
                                    return Err(FfError::invalid("Choose a valid row position."));
                                }
                                (None, false)
                            }
                            "deleteRow" => {
                                if at == 0 || at > lv.row_count || lv.row_count <= 1 {
                                    return Err(FfError::invalid("Choose a valid row to delete."));
                                }
                                (None, true)
                            }
                            _ => {
                                let dest = step_usize(step, "to")?;
                                if at == 0 || at > lv.row_count || dest == 0 || dest > lv.row_count {
                                    return Err(FfError::invalid("Choose valid source and destination rows."));
                                }
                                (Some(dest), false)
                            }
                        };
                        let ch = Change {
                            row: true,
                            at,
                            to,
                            delete,
                        };
                        let mut next_hidden = Vec::new();
                        for &hr in &self.sheet.hidden_rows {
                            if let Some(nr) = ch.remap(hr)? {
                                next_hidden.push(nr);
                            }
                        }
                        next_hidden.sort_unstable();
                        next_hidden.dedup();
                        self.sheet.hidden_rows = next_hidden;
                        let mut next_merged = Vec::new();
                        for &rect in &self.sheet.merged {
                            if let Some(nr) = shift_rect(rect, ch)? {
                                if nr[0] != nr[2] || nr[1] != nr[3] {
                                    next_merged.push(nr);
                                }
                            }
                        }
                        self.sheet.merged = next_merged;
                        if ch.to.is_none() {
                            if delete {
                                lv.row_count -= 1;
                                if at <= self.sheet.frozen_rows {
                                    self.sheet.frozen_rows -= 1;
                                }
                                if at < self.sheet.heading {
                                    self.sheet.heading = self.sheet.heading.saturating_sub(1).max(1);
                                    self.heading = self.sheet.heading.saturating_sub(1);
                                }
                            } else {
                                lv.row_count += 1;
                                if at <= self.sheet.frozen_rows {
                                    self.sheet.frozen_rows += 1;
                                }
                                if at <= self.sheet.heading {
                                    self.sheet.heading += 1;
                                    self.heading += 1;
                                }
                            }
                        }
                        self.levels[0].follow(ch);
                        lv.row_shifts.push(ch);
                        lv.all_shifts.push(ch);
                    }
                    "insertColumn" | "deleteColumn" | "moveColumn" => {
                        let at = step_usize(step, "at")?;
                        let (to, delete) = match op {
                            "insertColumn" => {
                                if at == 0 || at > lv.col_count + 1 || lv.col_count >= MAX_COLUMNS {
                                    return Err(FfError::invalid("Choose a valid column position."));
                                }
                                (None, false)
                            }
                            "deleteColumn" => {
                                if at == 0 || at > lv.col_count || lv.col_count <= 1 {
                                    return Err(FfError::invalid("Choose a valid column to delete."));
                                }
                                (None, true)
                            }
                            _ => {
                                let dest = step_usize(step, "to")?;
                                if at == 0 || at > lv.col_count || dest == 0 || dest > lv.col_count {
                                    return Err(FfError::invalid("Choose valid source and destination columns."));
                                }
                                (Some(dest), false)
                            }
                        };
                        let ch = Change {
                            row: false,
                            at,
                            to,
                            delete,
                        };
                        let mut next_hidden = Vec::new();
                        for &hc in &self.sheet.hidden_columns {
                            if let Some(nc) = ch.remap(hc)? {
                                next_hidden.push(nc);
                            }
                        }
                        next_hidden.sort_unstable();
                        next_hidden.dedup();
                        self.sheet.hidden_columns = next_hidden;
                        let mut next_merged = Vec::new();
                        for &rect in &self.sheet.merged {
                            if let Some(nr) = shift_rect(rect, ch)? {
                                if nr[0] != nr[2] || nr[1] != nr[3] {
                                    next_merged.push(nr);
                                }
                            }
                        }
                        self.sheet.merged = next_merged;
                        if let Some(dest) = to {
                            if at <= self.sheet.widths.len() && dest <= self.sheet.widths.len() {
                                let w = self.sheet.widths.remove(at - 1);
                                self.sheet.widths.insert(dest - 1, w);
                            }
                        } else if delete {
                            lv.col_count -= 1;
                            if at <= self.sheet.widths.len() {
                                self.sheet.widths.remove(at - 1);
                            }
                            if at <= self.sheet.frozen_columns {
                                self.sheet.frozen_columns -= 1;
                            }
                        } else {
                            lv.col_count += 1;
                            if at - 1 <= self.sheet.widths.len() {
                                self.sheet.widths.insert(at - 1, -1.0);
                            }
                            if at <= self.sheet.frozen_columns {
                                self.sheet.frozen_columns += 1;
                            }
                        }
                        self.levels[1].follow(ch);
                        lv.col_shifts.push(ch);
                        lv.all_shifts.push(ch);
                    }
                    "hideRow" => {
                        let at = step_usize(step, "at")?;
                        if at == 0 || at > far.0 {
                            return Err(FfError::invalid("Choose a valid row to hide."));
                        }
                        if !self.sheet.hidden_rows.contains(&at) {
                            self.sheet.hidden_rows.push(at);
                            self.sheet.hidden_rows.sort_unstable();
                        }
                    }
                    "unhideRow" => {
                        if step.get("at").is_some_and(|v| !v.is_null()) {
                            let at = step_usize(step, "at")?;
                            self.sheet.hidden_rows.retain(|&r| r != at);
                        } else {
                            self.sheet.hidden_rows.clear();
                        }
                    }
                    "hideColumn" => {
                        let at = step_usize(step, "at")?;
                        if at == 0 || at > far.1 {
                            return Err(FfError::invalid("Choose a valid column to hide."));
                        }
                        if !self.sheet.hidden_columns.contains(&at) {
                            self.sheet.hidden_columns.push(at);
                            self.sheet.hidden_columns.sort_unstable();
                        }
                    }
                    "unhideColumn" => {
                        if step.get("at").is_some_and(|v| !v.is_null()) {
                            let at = step_usize(step, "at")?;
                            self.sheet.hidden_columns.retain(|&c| c != at);
                        } else {
                            self.sheet.hidden_columns.clear();
                        }
                    }
                    "fold" => {
                        let (first, last) = (step_usize(step, "first")?, step_usize(step, "last")?);
                        let rows = step["rows"] == true;
                        let most = if rows { lv.row_count } else { lv.col_count };
                        if first == 0 || last < first || last > most {
                            return Err(FfError::invalid("Choose a group of this sheet."));
                        }
                        let (levels, hidden) = if rows {
                            (&mut self.levels[0], &mut self.sheet.hidden_rows)
                        } else {
                            (&mut self.levels[1], &mut self.sheet.hidden_columns)
                        };
                        levels.fold(first, last, step["closed"] == true, hidden);
                        if step["closed"] == true && hidden.len() >= most {
                            return Err(FfError::invalid(
                                "Keep one row or column outside of the group, so that the sheet still shows something.",
                            ));
                        }
                    }
                    "merge" => {
                        let a = step_usize(step, "firstRow")?;
                        let b = step_usize(step, "firstColumn")?;
                        let c = step_usize(step, "lastRow")?;
                        let d = step_usize(step, "lastColumn")?;
                        if a == 0 || b == 0 || c < a || d < b || c > far.0 || d > far.1 || (a == c && b == d) {
                            return Err(FfError::invalid("Select at least two cells to merge."));
                        }
                        if self
                            .sheet
                            .merged
                            .iter()
                            .any(|&[r0, c0, r1, c1]| r0 <= c && r1 >= a && c0 <= d && c1 >= b)
                        {
                            return Err(FfError::invalid("That selection overlaps an existing merged range."));
                        }
                        self.sheet.merged.push([a, b, c, d]);
                    }
                    "unmerge" => {
                        let a = step_usize(step, "firstRow")?;
                        let b = step_usize(step, "firstColumn")?;
                        let c = step_usize(step, "lastRow")?;
                        let d = step_usize(step, "lastColumn")?;
                        self.sheet
                            .merged
                            .retain(|&[r0, c0, r1, c1]| !(r0 <= c && r1 >= a && c0 <= d && c1 >= b));
                    }
                    "freeze" => {
                        let rows = step_usize(step, "rows")?;
                        let cols = step_usize(step, "columns")?;
                        if rows >= far.0 || cols >= far.1 {
                            return Err(FfError::invalid(
                                "Choose fewer frozen rows or columns than the sheet size.",
                            ));
                        }
                        self.sheet.frozen_rows = rows;
                        self.sheet.frozen_columns = cols;
                    }
                    "unfreeze" => {
                        self.sheet.frozen_rows = 0;
                        self.sheet.frozen_columns = 0;
                    }
                    "addSheet" => {
                        let name = step["name"]
                            .as_str()
                            .ok_or_else(|| FfError::invalid("Enter a sheet name."))?;
                        valid_sheet_name(name, &self.summary.sheets)?;
                        self.summary.sheets.push(SheetInfo {
                            name: name.to_owned(),
                            hidden: false,
                            rows: 0,
                            columns: 0,
                        });
                    }
                    "copySheet" => {
                        let name = step["name"]
                            .as_str()
                            .ok_or_else(|| FfError::invalid("Enter a sheet name."))?;
                        valid_sheet_name(name, &self.summary.sheets)?;
                        self.summary.sheets.push(SheetInfo {
                            name: name.to_owned(),
                            hidden: false,
                            rows: lv.row_count,
                            columns: lv.col_count,
                        });
                    }
                    "renameSheet" => {
                        let name = step["name"]
                            .as_str()
                            .ok_or_else(|| FfError::invalid("Enter a sheet name."))?;
                        let current = self.sheet.name.clone();
                        let others: Vec<_> = self
                            .summary
                            .sheets
                            .iter()
                            .filter(|s| s.name != current)
                            .cloned()
                            .collect();
                        valid_sheet_name(name, &others)?;
                        if let Some(info) = self.summary.sheets.iter_mut().find(|s| s.name == current) {
                            info.name = name.to_owned();
                        }
                        self.sheet.name = name.to_owned();
                    }
                    "deleteSheet" => {
                        if self.summary.sheets.iter().filter(|s| !s.hidden).count() < 2 {
                            return Err(FfError::invalid("A workbook needs at least one visible sheet."));
                        }
                        let current = self.sheet.name.clone();
                        self.summary.sheets.retain(|s| s.name != current);
                    }
                    "moveSheet" => {
                        let at = step_usize(step, "at")?;
                        if at == 0 || at > self.summary.sheets.len() {
                            return Err(FfError::invalid("Choose a valid sheet position."));
                        }
                        let current = self.sheet.name.clone();
                        if let Some(pos) = self.summary.sheets.iter().position(|s| s.name == current) {
                            let item = self.summary.sheets.remove(pos);
                            self.summary.sheets.insert(at - 1, item);
                        }
                    }
                    "hideSheet" => {
                        if self.summary.sheets.iter().filter(|s| !s.hidden).count() < 2 {
                            return Err(FfError::invalid("Keep at least one visible sheet."));
                        }
                        let target = step["name"].as_str().unwrap_or(&self.sheet.name).to_owned();
                        if let Some(info) = self.summary.sheets.iter_mut().find(|s| s.name == target) {
                            info.hidden = true;
                        }
                    }
                    "showSheet" => {
                        let target = step["name"].as_str().unwrap_or(&self.sheet.name).to_owned();
                        if let Some(info) = self.summary.sheets.iter_mut().find(|s| s.name == target) {
                            info.hidden = false;
                        }
                    }
                    "group" | "dataCheck" | "clearRules" | "name" | "columnWidths" | "pageSetup" | "protect"
                    | "view" => {}
                    "choiceList" | "colourRule" | "link" | "note" | "chart" | "picture" | "fill" | "bulkPaste"
                    | "bulkFill" | "bulkReplace" => {}
                    _ => return Err(FfError::invalid("Unsupported layout action.")),
                }
            }
            if let Some(info) = self.summary.sheets.iter_mut().find(|s| s.name == self.sheet.name) {
                info.rows = lv.row_count;
                info.columns = lv.col_count;
            }
            Ok(())
        })();
        if let Err(err) = result {
            self.restore_snapshot(&lv.snapshot);
            return Err(err);
        }
        self.layout = Some(lv);
        Ok(())
    }
    /// The groups that the rows, or the columns, fold away with.
    pub fn groups(&self, rows: bool) -> Vec<Group> {
        if rows {
            self.levels[0].groups(&self.sheet.hidden_rows)
        } else {
            self.levels[1].groups(&self.sheet.hidden_columns)
        }
    }
    pub fn heading(&self) -> usize {
        self.heading
    }
    pub fn name(&self) -> &str {
        &self.sheet.name
    }
    /// The name this sheet has in the file, which stays the same while a new name is not saved yet.
    pub fn source_name(&self) -> &str {
        self.layout.as_ref().map_or(&self.sheet.name, |l| &l.snapshot.name)
    }
    /// Whether the workbook asks to be calculated only by hand.
    pub fn manual(&self) -> bool {
        self.excel.as_ref().is_some_and(|l| l.aside.manual)
    }
    /// Whether some formula counts on the rows that are hidden.
    pub fn counts_hidden_rows(&self) -> bool {
        let formulas = self.excel.iter().flat_map(|l| l.formulas());
        formulas.into_iter().any(super::edit::has_parts)
    }
    pub fn has_formulas(&self) -> bool {
        self.excel.as_ref().is_some_and(excel::Layout::has_formulas)
    }
    /// Puts a calculated result where the file has none.
    pub(super) fn put(&mut self, row: usize, col: usize, text: &str, kind: u8) -> Result<()> {
        let span = Span::new(self.bytes.len(), text.len(), kind)?;
        self.bytes.push_str(text);
        let at = self.rows.get(row).ok_or_else(missing)?.start as usize + col;
        let end = self.rows.get(row + 1).map_or(self.spans.len(), |r| r.start as usize);
        if at < end {
            self.spans[at] = span;
        } else {
            self.sparse.insert((row as u32, col as u16), span);
        }
        Ok(())
    }
    /// The columns of a row, both counted from one, with results that were calculated because the file has none.
    pub(super) fn solved_on(&self, row: usize) -> Vec<usize> {
        let Some(excel) = self.excel.as_ref().filter(|e| !e.solved.is_empty()) else {
            return vec![];
        };
        let Some((from, _)) = self.view_to_orig(row, 1) else {
            return vec![];
        };
        let on_row = excel.solved.range((from - 1, 0)..(from, 0));
        on_row
            .filter_map(|&(r, c)| self.map_orig_to_view(r + 1, c + 1).map(|at| at.1))
            .collect()
    }
    /// Whether the result of a cell was calculated when the file was opened, because the file has none.
    pub fn solved_here(&self, row: usize, col: usize) -> bool {
        let solved = self.excel.as_ref().map(|e| &e.solved).filter(|s| !s.is_empty());
        solved.is_some_and(|solved| self.in_file(row, col).is_some_and(|at| solved.contains(&at)))
    }
    /// All these cells that are still in the sheet.
    pub fn solved_cells(&self) -> Vec<(usize, usize)> {
        let solved = self.excel.iter().flat_map(|e| &e.solved);
        let place = |&(r, c): &(usize, usize)| self.map_orig_to_view(r + 1, c + 1).map(|(r, c)| (r - 1, c - 1));
        solved.filter_map(place).collect()
    }
    /// Why a formula stays empty.
    pub fn empty_reason(&self, row: usize, col: usize) -> Option<&str> {
        let at = self.in_file(row, col)?;
        self.excel.as_ref()?.left.get(&at).map(String::as_str)
    }
    /// Whether no formula of the sheet has a result. Some programs write workbooks without calculating them.
    pub fn unsolved(&self) -> bool {
        let all = self
            .excel
            .as_ref()
            .map(|x| x.formula_positions(10_000))
            .unwrap_or_default();
        !all.is_empty() && all.iter().all(|(r, c)| self.value(*r, *c).is_empty())
    }
    pub fn sheet(&self) -> &SheetContent {
        &self.sheet
    }
    pub fn summary(&self) -> WorkbookSummary {
        self.summary.clone()
    }
    /// The same without the steps that were made since.
    pub(super) fn hidden_in_file(&self) -> &[usize] {
        let file = self.layout.as_deref().map(|lv| &lv.snapshot.hidden_rows);
        file.unwrap_or(&self.sheet.hidden_rows)
    }
    pub fn hidden_rows(&self) -> &[usize] {
        &self.sheet.hidden_rows
    }
    /// A filtered sheet can hide very many rows, and they are kept in order.
    pub fn hides_row(&self, source: usize) -> bool {
        self.sheet.hidden_rows.binary_search(&source).is_ok()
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
        let end = self.own().0;
        if row >= end {
            let last = end.checked_sub(1).map_or(0, |last| self.source_row(last));
            return last + (row - end) + 1;
        }
        if let Some(lv) = &self.layout {
            if lv.contiguous_rows {
                return row + 1;
            }
            return lv
                .orig_row_index(row)
                .and_then(|i| self.rows.get(i))
                .map_or(row + 1, |r| r.source as usize);
        }
        self.rows.get(row).map_or(0, |r| r.source as usize)
    }
    /// Store positions are zero-based. CSV source rows may skip a physical line after quoted text.
    pub fn source_index(&self, source_row: usize) -> Option<usize> {
        if self.grown.0 > self.own().0 {
            let end = self.own().0;
            let last = end.checked_sub(1).map_or(0, |last| self.source_row(last));
            if source_row > last {
                return Some(end + source_row - last - 1).filter(|at| *at < self.grown.0);
            }
        }
        if let Some(lv) = &self.layout {
            if lv.contiguous_rows {
                return (1..=lv.row_count).contains(&source_row).then_some(source_row - 1);
            }
            return (0..lv.row_count).find(|&r| self.source_row(r) == source_row);
        }
        self.rows.binary_search_by_key(&source_row, |r| r.source as usize).ok()
    }
    pub fn needs_stream_save(&self) -> bool {
        self.excel.as_ref().is_some_and(|x| x.stream_save)
    }
    /// Refuses the first change of a workbook that could not be saved afterwards.
    pub fn changeable(&self) -> Result<()> {
        let closed = self.excel.as_ref().and_then(|excel| excel.closed);
        closed.map_or(Ok(()), |why| Err(FfError::invalid(why)))
    }
    pub fn late(&self) -> bool {
        self.excel.as_ref().is_some_and(|excel| excel.late)
    }
    /// Swap a complete sparse revision, returning the previous layer for transactional rollback.
    /// No source bytes or offsets are modified, even during undo.
    pub fn changes(&mut self, next: HashMap<(usize, usize), SheetCell>) -> HashMap<(usize, usize), SheetCell> {
        std::mem::replace(&mut self.changes, next)
    }
    #[inline]
    pub fn changed(&self, row: usize, col: usize) -> Option<&SheetCell> {
        if self.changes.is_empty() {
            return None;
        }
        self.changes.get(&(row, col))
    }
    /// Recalculated formulas on a single stored row. Column labels are one based
    /// so the writer can match them against the addresses in the worksheet.
    pub(crate) fn changed_formulas(&self, row: usize) -> impl Iterator<Item = (usize, &SheetCell)> {
        self.changes.iter().filter_map(move |(&(r, c), cell)| {
            (r == row && cell.formula.is_some() && !cell.doubtful).then_some((c + 1, cell))
        })
    }
    pub fn format_value(
        &self,
        cell: &SheetCell,
        code: &str,
        decimals: Option<u8>,
        symbol: Option<&str>,
    ) -> Result<String> {
        if code == "general" {
            return Ok(cell.raw.clone());
        }
        let format = super::edit::styles::number_code(code, decimals, symbol)?;
        let number = cell.raw.parse::<f64>().ok().filter(|v| v.is_finite());
        Ok(if matches!(cell.kind, SheetKind::Number | SheetKind::Date) {
            number
                .map(|n| numbers::show(n, &format, self.late()).text)
                .unwrap_or_else(|| cell.text.clone())
        } else {
            cell.text.clone()
        })
    }
    /// The web address or the place, after `#`, that a cell leads to.
    pub fn link(&self, row: usize, col: usize) -> Option<&str> {
        let (r, c) = match &self.layout {
            Some(lv) => lv.orig_cell(row, col)?,
            None => (row, col),
        };
        let links = &self.excel.as_ref()?.links;
        links
            .iter()
            .find(|([a, b, d, e], _)| (*a..=*d).contains(&r) && (*b..=*e).contains(&c))
            .map(|(_, to)| to.as_str())
    }
    /// Whether a new value for a cell can take the place of its formula.
    pub fn stands_alone(&self, row: usize, col: usize) -> bool {
        let file = |excel: &excel::Layout| self.in_file(row, col).is_none_or(|(r, c)| excel.stands_alone(r, c));
        !self.spilled(row, col) && self.excel.as_ref().is_some_and(file)
    }
    /// Whether the result of a formula in another cell reaches over this one.
    fn spilled(&self, row: usize, col: usize) -> bool {
        let at = (self.source_row(row), col + 1);
        let inside = |(from, to): (&(usize, usize), &(usize, usize))| {
            from != to && (from.0..=to.0).contains(&at.0) && (from.1..=to.1).contains(&at.1)
        };
        self.spill_ends.iter().any(inside)
    }
    /// Whether the file shows the numbers of a cell as dates.
    pub fn shows_dates(&self, row: usize, col: usize) -> bool {
        let style = |(r, c)| self.excel.as_ref().is_some_and(|e| e.style(r, c).date);
        self.in_file(row, col).is_some_and(style)
    }
    /// Where a cell on the screen is in the file, or nothing for one that was added since.
    pub(super) fn in_file(&self, row: usize, col: usize) -> Option<(usize, usize)> {
        Some((self.was(row, true)?, self.was(col, false)?))
    }
    /// The rows and columns that moved since the file was read.
    pub(super) fn shifts(&self) -> &[Change] {
        self.layout.as_ref().map_or(&[], |lv| &lv.all_shifts)
    }
    /// Each row that is in the file with its place on the screen.
    pub(super) fn view_rows(&self) -> Vec<(usize, usize)> {
        let at = |r: usize| Some((self.layout.as_ref().map_or(Some(r), |lv| lv.orig_row_index(r))?, r));
        (0..self.own().0).filter_map(at).collect()
    }
    pub(super) fn view_columns(&self) -> Vec<(usize, usize)> {
        let at = |c: usize| Some((self.layout.as_ref().map_or(Some(c), |lv| lv.orig_col_index(c))?, c));
        (0..self.own().1).filter_map(at).collect()
    }
    /// The charts of the sheet in the file, written as the steps that would make them.
    pub fn charts(&self) -> &[Value] {
        self.excel.as_ref().map_or(&[], |e| &e.charts)
    }
    /// The highest number that something on the drawing of the sheet has, also what is not listed.
    pub fn drawn(&self) -> u64 {
        self.excel.as_ref().map_or(0, |e| e.drawn)
    }
    /// The pictures of the sheet in the file, and how many more it has than are listed.
    pub fn pictures(&self) -> (&[Value], usize) {
        self.excel.as_ref().map_or((&[], 0), |e| (&e.pictures, e.unlisted))
    }
    /// The height of a row and the width of a column that say nothing about it, in pixels.
    pub(super) fn usual(&self) -> (f64, f64) {
        self.excel
            .as_ref()
            .map_or((20., 64.), |e| (e.heights.usual(), e.usual_width))
    }
    /// Where a row or column was in the file, also past the last one that is used.
    fn was(&self, line: usize, rows: bool) -> Option<usize> {
        let Some(lv) = &self.layout else { return Some(line) };
        let shifts = if rows { &lv.row_shifts } else { &lv.col_shifts };
        let back = shifts.iter().rev().try_fold(line + 1, |n, s| s.reverse_remap(n));
        back?.checked_sub(1)
    }
    /// How many rows and columns there are until the last one with a size of its own.
    pub(super) fn extent(&self) -> (usize, usize) {
        let own = self
            .excel
            .as_ref()
            .map_or((0, 0), |e| (e.heights.end(), e.widths.len()));
        let more = self
            .layout
            .as_ref()
            .map_or((0, 0), |lv| (lv.row_shifts.len(), lv.col_shifts.len()));
        (self.rows().max(own.0 + more.0), self.columns().max(own.1 + more.1))
    }
    /// How high the file says that a row is, also when it moved since.
    pub(super) fn height(&self, row: usize) -> f64 {
        let at = self.was(row, true);
        let known = self.excel.as_ref().and_then(|e| Some(e.heights.of(at?)));
        known.unwrap_or_else(|| self.usual().0)
    }
    /// How wide a column is, also one that was hidden in the file.
    pub(super) fn width(&self, col: usize) -> f64 {
        let own = self.sheet.widths.get(col).copied().filter(|w| *w > 0.);
        let kept = || {
            let (e, at) = (self.excel.as_ref()?, self.was(col, false)?);
            let far = e.widths.get(at).copied().filter(|w| *w > 0.);
            far.or_else(|| e.folded.get(&at).copied())
        };
        own.or_else(kept).unwrap_or_else(|| self.usual().1)
    }
    pub fn comment(&self, row: usize, col: usize) -> Option<&str> {
        let (r, c) = match &self.layout {
            Some(lv) => lv.orig_cell(row, col)?,
            None => (row, col),
        };
        self.excel.as_ref()?.comments.get(&(r, c)).map(String::as_str)
    }
    #[inline]
    fn bulk_raw(&self, row: usize, col: usize) -> Option<&str> {
        for step in self.bulk.iter().rev() {
            if let Some(val) = step.raw(row, col) {
                return Some(val);
            }
        }
        None
    }
    fn bulk_cell(&self, row: usize, col: usize) -> Option<SheetCell> {
        for step in self.bulk.iter().rev() {
            if let Some(cell) = step.cell(row, col) {
                return Some(cell);
            }
        }
        None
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
        if let Some(cell) = self.changed(row, col) {
            return &cell.raw;
        }
        if let Some(raw) = self.bulk_raw(row, col) {
            return raw;
        }
        if let Some(raw) = self.fill.as_ref().and_then(|f| f.raw(row, col)) {
            return raw;
        }
        let (r, c) = match &self.layout {
            Some(lv) => match lv.orig_cell(row, col) {
                Some(pair) => pair,
                None => return "",
            },
            None => (row, col),
        };
        let stored = self.imported.stored(r, c, &self.bytes);
        stored.unwrap_or_else(|| self.span(r, c).text(&self.bytes))
    }
    pub fn value(&self, row: usize, col: usize) -> Cow<'_, str> {
        if let Some(cell) = self.changed(row, col) {
            return Cow::Borrowed(&cell.text);
        }
        if let Some(raw) = self.bulk_raw(row, col) {
            return Cow::Borrowed(raw);
        }
        if let Some(raw) = self.fill.as_ref().and_then(|f| f.raw(row, col)) {
            return Cow::Borrowed(raw);
        }
        let (r, c) = match &self.layout {
            Some(lv) => match lv.orig_cell(row, col) {
                Some(pair) => pair,
                None => return Cow::Borrowed(""),
            },
            None => (row, col),
        };
        let span = self.span(r, c);
        let raw = span.text(&self.bytes);
        let Some(excel) = &self.excel else {
            return Cow::Borrowed(raw);
        };
        let style = excel.style(r, c);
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
    pub fn filled(&self, row: usize, col: usize) -> Option<SheetCell> {
        self.fill.as_ref()?.cell(row, col)
    }
    /// Use the grid's type for sums and values-only exports. Avoid building two
    /// owned strings per cell when scanning a large unedited delimited file.
    pub fn cell_kind(&self, row: usize, col: usize) -> SheetKind {
        if self.sheet.delimiter.is_some()
            && self.layout.is_none()
            && self.changes.is_empty()
            && self.bulk.is_empty()
            && self.fill.is_none()
        {
            return self.delimited_kind(row, col, self.raw(row, col));
        }
        self.details(row, col).kind
    }
    /// The number in a cell when the file says that it is one. Other files have only words, which can be codes.
    pub fn exact(&self, row: usize, col: usize) -> Option<f64> {
        let known = matches!(self.summary.kind.as_str(), "xlsx" | "xlsm" | "ods");
        if !known || self.cell_kind(row, col) != SheetKind::Number {
            return None;
        }
        let n = self.raw(row, col).trim().parse::<f64>().ok()?;
        super::formula::fits_excel(n).then_some(n)
    }
    fn delimited_kind(&self, row: usize, col: usize, raw: &str) -> SheetKind {
        if row <= self.heading {
            return SheetKind::Text;
        }
        self.inferred
            .get(col)
            .map_or(SheetKind::Text, |kind| csv::cell_kind(kind, raw))
    }
    pub fn details(&self, row: usize, col: usize) -> SheetCell {
        if let Some(cell) = self.changed(row, col) {
            return cell.clone();
        }
        if let Some(cell) = self.bulk_cell(row, col) {
            return cell;
        }
        if let Some(cell) = self.fill.as_ref().and_then(|f| f.cell(row, col)) {
            return cell;
        }
        let (r, c) = match &self.layout {
            Some(lv) => match lv.orig_cell(row, col) {
                Some(pair) => pair,
                None => {
                    return SheetCell {
                        column: col.saturating_add(1),
                        kind: SheetKind::Text,
                        raw: String::new(),
                        text: String::new(),
                        look: 0,
                        formula: None,
                        doubtful: false,
                    };
                }
            },
            None => (row, col),
        };
        let span = self.span(r, c);
        let raw = self.imported.stored(r, c, &self.bytes);
        let raw = raw.unwrap_or_else(|| span.text(&self.bytes));
        let mut doubtful = span.kind() == MISSING || span.kind() & REVIEW != 0;
        let (kind, look, formula) = if let Some(excel) = &self.excel {
            let style = excel.style(r, c);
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
            let formula = excel.formula(r, c).map(|expr| {
                if let Some(lv) = &self.layout {
                    if !lv.all_shifts.is_empty() {
                        match shift_formula_changes(&expr, &lv.all_shifts, &lv.snapshot.name) {
                            Ok(shifted) => shifted,
                            Err(_) => {
                                doubtful = true;
                                expr
                            }
                        }
                    } else {
                        expr
                    }
                } else {
                    expr
                }
            });
            (kind, look, formula)
        } else {
            let kind = match span.kind() & !REVIEW {
                NUMBER => SheetKind::Number,
                BOOLEAN => SheetKind::Boolean,
                DATE => SheetKind::Date,
                ERROR => SheetKind::Error,
                _ => self.delimited_kind(r, c, raw),
            };
            let formula = self.imported.formula(r, c).map(|expr| {
                if let Some(lv) = &self.layout {
                    if !lv.all_shifts.is_empty() {
                        match shift_formula_changes(&expr, &lv.all_shifts, &lv.snapshot.name) {
                            Ok(shifted) => shifted,
                            Err(_) => {
                                doubtful = true;
                                expr
                            }
                        }
                    } else {
                        expr
                    }
                } else {
                    expr
                }
            });
            (kind, self.imported.look(r, c), formula)
        };
        SheetCell {
            column: col.saturating_add(1),
            kind,
            raw: raw.to_owned(),
            text: self.value(row, col).into_owned(),
            look,
            formula,
            doubtful,
        }
    }
}

#[cfg(test)]
mod overlay_tests {
    use super::*;
    use std::io::Cursor;
    #[test]
    fn changes_override_all_accessors_without_touching_the_source() {
        let bytes = b"a,b\n1,\"a\nb\"\n2,0003\n";
        let mut s = Store::open(Cursor::new(bytes), "a.csv", "", &Default::default()).unwrap();
        assert_eq!(s.source_index(4), Some(2));
        assert_eq!(s.source_index(3), None);
        assert!(!s.late());
        let original = s.details(2, 1);
        let mut changed = original.clone();
        changed.raw = "100".into();
        changed.text = "$100".into();
        changed.kind = SheetKind::Number;
        changed.formula = Some("A4*50".into());
        let clean = s.changes(HashMap::from([((2, 1), changed.clone())]));
        assert_eq!(s.raw(2, 1), "100");
        assert_eq!(s.value(2, 1), "$100");
        assert_eq!(s.details(2, 1), changed);
        assert_eq!(s.changed_formulas(2).collect::<Vec<_>>(), vec![(2, &changed)]);
        assert_eq!(s.changed_formulas(1).count(), 0);
        s.changes(clean);
        assert_eq!(s.changed_formulas(2).count(), 0);
        assert_eq!(s.details(2, 1), original);
    }
}
