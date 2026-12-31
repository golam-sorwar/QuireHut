//! Spreadsheet readers and checked exports. Coordinates are one-based and empty rows and cells take no space.
use crate::{
    builtin::{
        ink::{Fill, Ink, Rgb, Rule},
        lines::{Align, Edge},
        pack::{on, tree, El, Pack, Rels, Step},
        sheet::{Cell, Side, Value},
        xlsx,
    },
    data::{import, transform},
    office,
};
use ff_core::{
    protocol::JSON_LIMIT, DataImportOptions, DataRow, DataSourceKind, DataTable, FfError, Result, SheetCell,
    SheetContent, SheetInfo, SheetKind, SheetLook, SheetRow, WorkbookSummary,
};
use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::rc::Rc;

pub(crate) mod aside;
pub use aside::Tone;
mod csv;
pub mod edit;
#[path = "workbook/xlsx.rs"]
mod excel;
pub mod formula;
pub mod give_back;
pub mod lines;
mod others;
mod outline;
pub mod photo;
pub mod save;
pub mod store;
pub mod stream_save;
pub mod summary;
mod tables;
pub mod views;

pub const MAX_BYTES: usize = 256 << 20;
const MAX_CELLS: usize = 5_000_000;
// Fixed JSON keys alone take at least this much space. Refuse impossible replies before
// expanding repeated strings. The worker checks exact encoded bytes before sending.
const CELL_OVERHEAD: usize = 70;

pub fn too_wide() -> FfError {
    FfError::invalid("This sheet is too large to show with its formatting. Open the plain table or split the sheet.")
}

fn kind(bytes: &[u8], name: &str) -> Result<String> {
    if bytes.len() > MAX_BYTES {
        return Err(FfError::invalid("This file is too large. Split it into smaller files."));
    }
    let kind = name
        .rsplit_once('.')
        .map(|(_, s)| s.to_ascii_lowercase())
        .unwrap_or_default();
    if kind == "xlsm" {
        return Ok("xlsx".into());
    }
    if !matches!(kind.as_str(), "xlsx" | "csv" | "tsv") {
        return Err(FfError::unsupported("Choose a CSV, TSV or XLSX file."));
    }
    Ok(kind)
}

pub fn summary(bytes: &[u8], name: &str, options: &DataImportOptions) -> Result<WorkbookSummary> {
    let kind = kind(bytes, name)?;
    let (sheets, notices) = if kind == "xlsx" {
        let mut book = Book::open(bytes)?;
        for (sheet, path) in &mut book.sheets {
            let text = book.pack.text(path).ok_or_else(missing)?;
            let doc = tree(&text)?;
            (sheet.rows, sheet.columns) = dimensions(doc.root_element(), false)?;
        }
        (book.sheets.into_iter().map(|(s, _)| s).collect(), book.notices)
    } else {
        let table = delimited(bytes, &kind, options)?;
        let rows = table.rows.last().map_or(0, |r| r.source_row);
        (
            vec![SheetInfo {
                name: name.to_owned(),
                hidden: false,
                rows,
                columns: table.columns,
            }],
            table.notices,
        )
    };
    Ok(WorkbookSummary {
        name: name.to_owned(),
        kind,
        sheets,
        notices,
    })
}

pub fn content(bytes: &[u8], name: &str, sheet: &str, options: &DataImportOptions) -> Result<SheetContent> {
    let kind = kind(bytes, name)?;
    let mut result = if kind == "xlsx" {
        let mut result = Book::open(bytes)?.sheet(sheet)?;
        calculated(&mut result, bytes, name);
        result
    } else {
        if sheet != name {
            return Err(missing());
        }
        delimited(bytes, &kind, options)?.sheet(name, options)?
    };
    if let Some(header) = options.header_row {
        result.heading = header
            .checked_add(1)
            .filter(|n| *n <= result.rows.last().map_or(0, |r| r.row))
            .ok_or_else(|| FfError::invalid("Choose a heading row in the sheet."))?;
    }
    Ok(result)
}

/// Fills in the results that the file has none for, and says which formulas stay empty.
fn calculated(sheet: &mut SheetContent, bytes: &[u8], name: &str) {
    let empty = |c: &&mut SheetCell| c.doubtful && c.formula.is_some();
    let mut cells = sheet
        .rows
        .iter_mut()
        .flat_map(|SheetRow { row, cells, .. }| cells.iter_mut().map(|c| (*row, c)))
        .filter(|(_, c)| empty(c))
        .peekable();
    if cells.peek().is_none() {
        return;
    }
    let store = store::Store::open(Cursor::new(bytes), name, &sheet.name, &Default::default()).ok();
    let Some((store, layout)) = store.as_ref().and_then(|s| Some((s, s.excel.as_ref()?))) else {
        sheet
            .notices
            .push("Some formulas have no saved result. They are shown empty.".into());
        return;
    };
    for (row, cell) in cells {
        let Some(row) = store.source_index(row) else { continue };
        let new = store.details(row, cell.column - 1);
        if !new.doubtful {
            (cell.kind, cell.raw, cell.text, cell.doubtful) = (new.kind, new.raw, new.text, false);
        }
    }
    sheet.notices.extend(layout.results());
}

/// Compact fallback. Exclude hidden values before generating headers, guesses or the reply.
pub fn plain(bytes: &[u8], name: &str, sheet: &str, options: &DataImportOptions) -> Result<serde_json::Value> {
    let kind = kind(bytes, name)?;
    let mut hidden_rows = vec![];
    let mut hidden_columns = vec![];
    let mut rows = vec![];
    let mut guessed = None;
    let (source_kind, delimiter, encoding, date_convention, width) = if kind == "xlsx" {
        let mut book = Book::open(bytes)?;
        let (_, part) = book.sheets.iter().find(|(s, _)| s.name == sheet).ok_or_else(missing)?;
        let xml = book.pack.text(part).ok_or_else(missing)?;
        let doc = tree(&xml)?;
        let root = doc.root_element();
        let (_, columns) = dimensions(root, true)?;
        let mut ink = Ink::new();
        let formats = xlsx::formats(&mut book.pack, &book.rels, &mut ink)?;
        let mut reader = formats.reader(book.late, &mut book.pack, &mut ink);
        let layout = reader.layout(root, sheet)?;
        let zeros = root
            .path("sheetViews/sheetView")
            .and_then(|v| v.at("showZeros"))
            .is_none_or(on);
        let mut positions = vec![None; columns + 1];
        let mut width = 0;
        for (i, pos) in positions.iter_mut().enumerate().skip(1) {
            if layout.col(i - 1) == 0. {
                hidden_columns.push(i);
            } else {
                *pos = Some(width);
                width += 1;
            }
        }
        let mut budget = JSON_LIMIT as usize;
        let mut row = 0;
        for r in root.kid("sheetData").into_iter().flat_map(|d| d.kids("row")) {
            row = row_number(r, row)?;
            if r.at("hidden").is_some_and(on) || r.number("ht") == Some(0.) {
                hidden_rows.push(row);
                continue;
            }
            if (rows.len() + 1).saturating_mul(width.max(1)) > MAX_CELLS {
                return Err(split());
            }
            let mut cells = vec![String::new(); width];
            let mut formulas = vec![];
            let mut doubtful = vec![];
            let mut col = 0;
            let mut labels = 0;
            let mut all_text = true;
            for c in r.kids("c") {
                col = column_number(c, row, col)?;
                let Some(i) = positions[col] else { continue };
                let (cell, raw) = reader.saved(c, zeros);
                cells[i] = shown(&cell, &raw);
                budget = budget.checked_sub(cells[i].len()).ok_or_else(split)?;
                if !cells[i].is_empty() {
                    labels += 1;
                    all_text &= matches!(cell.value, Value::Text);
                }
                if let Some(f) = c.kid("f") {
                    let formula = f.words();
                    budget = budget.checked_sub(formula.len()).ok_or_else(split)?;
                    formulas.resize(width, None);
                    formulas[i] = Some(formula);
                    if xlsx::unworked(c) {
                        doubtful.push(i);
                    }
                }
            }
            if rows.len() < 20 && labels > 1 && all_text {
                guessed.get_or_insert(row);
            }
            rows.push(DataRow {
                source_row: row,
                cells,
                formulas,
                doubtful,
            });
        }
        (
            DataSourceKind::Xlsx,
            None,
            "UTF-8".into(),
            if book.late { "1904" } else { "1900" }.into(),
            width,
        )
    } else {
        if sheet != name {
            return Err(missing());
        }
        let source = delimited(bytes, &kind, options)?;
        if source.rows.len().saturating_mul(source.columns) > MAX_CELLS {
            return Err(split());
        }
        for r in source.rows {
            if rows.len() < 20 && r.cells.len() > 1 {
                guessed.get_or_insert(r.source_row);
            }
            let mut cells = r.cells;
            cells.resize(source.columns, String::new());
            rows.push(DataRow {
                source_row: r.source_row,
                cells,
                formulas: vec![],
                doubtful: vec![],
            });
        }
        (
            if kind == "tsv" {
                DataSourceKind::Tsv
            } else {
                DataSourceKind::Csv
            },
            Some(source.delimiter),
            source.encoding,
            options.date_convention.clone().unwrap_or_else(|| "ymd".into()),
            source.columns,
        )
    };
    let heading = options
        .header_row
        .map(|h| h.saturating_add(1))
        .or(guessed)
        .or_else(|| rows.first().map(|r| r.source_row))
        .unwrap_or(1);
    let at = rows.partition_point(|r| r.source_row < heading);
    let headers = if rows.is_empty() && options.header_row.is_none() {
        vec![String::new(); width]
    } else {
        if rows.get(at).is_none_or(|r| r.source_row != heading) {
            return Err(FfError::invalid("Choose a visible heading row in the sheet."));
        }
        let headers = std::mem::take(&mut rows[at].cells);
        rows.drain(..=at);
        headers
    };
    let table = DataTable {
        source_name: name.into(),
        source_kind,
        sheet_name: Some(sheet.into()),
        available_sheets: vec![],
        delimiter,
        encoding,
        columns: transform::infer_columns(&headers, &rows, &date_convention),
        date_convention,
        headers,
        rows,
        warnings: vec![],
    };
    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Reply {
        #[serde(flatten)]
        table: DataTable,
        heading: usize,
        hidden_rows: Vec<usize>,
        hidden_columns: Vec<usize>,
    }
    let reply = Reply {
        table,
        heading,
        hidden_rows,
        hidden_columns,
    };
    crate::data::reconcile::check_message(&reply, JSON_LIMIT as usize - br#"{"tool":}"#.len()).map_err(|_| split())?;
    serde_json::to_value(reply).map_err(|_| split())
}

fn split() -> FfError {
    FfError::invalid("This file has more cells than QuireHut can show. Split it, or open one sheet.")
}

fn shown(cell: &Cell, raw: &str) -> String {
    // Paper layout shortens long general numbers. A grid can scroll to keep every digit.
    if matches!(cell.value, Value::Number(_, true)) && raw.len() > 15 && raw.bytes().all(|b| b.is_ascii_digit()) {
        raw.to_owned()
    } else {
        cell.text.iter().map(|(t, _)| t.as_str()).collect()
    }
}

fn heading(rows: &[SheetRow]) -> usize {
    // A single title above a row of names is common in both spreadsheets and CSV exports.
    rows.iter()
        .take(20)
        .find(|r| r.cells.len() > 1 && r.cells.iter().all(|c| c.kind == SheetKind::Text))
        .or_else(|| rows.first())
        .map_or(1, |r| r.row)
}

fn missing() -> FfError {
    FfError::damaged("A sheet is missing. Choose another workbook.")
}

const MACRO_NOTICE: &str = "Macros are not run. Check the saved values.";

/// The windowed reader keeps only the workbook index. Record package evidence before discarding the other parts.
#[derive(Default)]
struct WorkbookParts {
    macros: bool,
    links: bool,
    connections: bool,
}

impl WorkbookParts {
    fn inspect(&mut self, name: &str) {
        let path = name.to_ascii_lowercase();
        self.macros |= path.rsplit('/').next() == Some("vbaproject.bin")
            || path.starts_with("xl/macrosheets/") && path.ends_with(".xml");
        self.links |= path.starts_with("xl/externallinks/") && path.ends_with(".xml");
        self.connections |= path == "xl/connections.xml";
    }
}

struct Book<'a> {
    pack: Pack<'a>,
    rels: Rels,
    late: bool,
    sheets: Vec<(SheetInfo, String)>,
    notices: Vec<String>,
    /// The bytes that new pictures can use, by their name, and the parts that were made with them.
    media: edit::Media,
    made: std::collections::BTreeMap<String, String>,
    /// Nothing will be written.
    trial: bool,
}

impl<'a> Book<'a> {
    fn open(bytes: &'a [u8]) -> Result<Self> {
        let pack = Pack::open(bytes)?;
        let mut parts = WorkbookParts {
            macros: office::check_archive(bytes)?,
            ..Default::default()
        };
        for name in pack.names() {
            parts.inspect(&name);
        }
        Self::from_index(pack, parts)
    }

    fn from_index(mut pack: Pack<'a>, mut parts: WorkbookParts) -> Result<Self> {
        let (index, rels) = xlsx::index(&mut pack)?;
        let doc = tree(&index)?;
        let root = doc.root_element();
        // Relationships also cover custom part names. Never open the targets or expose their addresses.
        for rel in rels.values() {
            match rel.kind.as_str() {
                "vbaProject" | "xlMacrosheet" | "xlIntlMacrosheet" => parts.macros = true,
                "externalLink" => parts.links = true,
                "connections" => parts.connections = true,
                _ => {}
            }
        }
        let mut notices = Vec::new();
        if parts.macros {
            notices.push(MACRO_NOTICE.into());
        }
        if parts.links || root.path("externalReferences/externalReference").is_some() {
            notices.push("External links are not updated.".into());
        }
        if parts.connections {
            notices.push("Data connections are not refreshed.".into());
        }
        let late = root.kid("workbookPr").and_then(|p| p.at("date1904")).is_some_and(on);
        let mut sheets = vec![];
        let mut targets = HashSet::new();
        let mut names = HashSet::new();
        let mut unsupported = false;
        if !root.is("workbook") {
            return Err(missing());
        }
        for s in root.kid("sheets").ok_or_else(missing)?.kids("sheet") {
            let name = s.at("name").filter(|n| !n.is_empty()).ok_or_else(missing)?;
            if !names.insert(name) || names.len() > 50_000 || name.len() > 1024 {
                return Err(missing());
            }
            let rel = s.rel("id").and_then(|id| rels.get(id)).ok_or_else(missing)?;
            if rel.outside || rel.kind != "worksheet" {
                unsupported = true;
                continue;
            }
            if !targets.insert(&rel.target) || rel.target.len() > 4096 {
                return Err(missing());
            }
            let hidden = matches!(s.at("state"), Some("hidden" | "veryHidden"));
            sheets.push((
                SheetInfo {
                    name: name.to_owned(),
                    hidden,
                    rows: 0,
                    columns: 0,
                },
                rel.target.clone(),
            ));
        }
        if sheets.is_empty() {
            return Err(missing());
        }
        if unsupported {
            notices.push("Only worksheets are shown. Check other sheets in the original file.".into());
        }
        Ok(Self {
            pack,
            rels,
            late,
            sheets,
            notices,
            media: Default::default(),
            made: Default::default(),
            trial: false,
        })
    }

    fn sheet(mut self, name: &str) -> Result<SheetContent> {
        let (_, part) = self.sheets.iter().find(|(s, _)| s.name == name).ok_or_else(missing)?;
        let text = self.pack.text(part).ok_or_else(missing)?;
        let doc = tree(&text)?;
        let root = doc.root_element();
        let (_, columns) = dimensions(root, true)?;
        if root.kid("drawing").is_some() || root.kid("conditionalFormatting").is_some() {
            self.notices
                .push("Pictures and conditional formatting may be missing. Check the original file.".into());
        }
        let mut ink = Ink::new();
        let formats = xlsx::formats(&mut self.pack, &self.rels, &mut ink)?;
        let mut reader = formats.reader(self.late, &mut self.pack, &mut ink);
        let layout = reader.layout(root, name)?;
        let view = root.path("sheetViews/sheetView");
        let zeros = view.and_then(|v| v.at("showZeros")).is_none_or(on);
        let pane = view
            .and_then(|v| v.kid("pane"))
            .filter(|p| matches!(p.at("state"), Some("frozen" | "frozenSplit")));
        let split = |key| pane.and_then(|p| p.whole(key)).unwrap_or_default().max(0) as usize;
        let mut looks = Vec::new();
        let mut styles = HashMap::new();
        let mut rows = Vec::new();
        let mut hidden_rows = Vec::new();
        let mut budget = JSON_LIMIT as usize;
        let mut row = 0;
        for r in root.kid("sheetData").into_iter().flat_map(|d| d.kids("row")) {
            row = row_number(r, row)?;
            if r.at("hidden").is_some_and(on) || r.number("ht") == Some(0.) {
                hidden_rows.push(row);
            }
            let mut cells = vec![];
            let mut column = 0;
            for c in r.kids("c") {
                column = column_number(c, row, column)?;
                let formula = c.kid("f").map(|f| f.words());
                let (cell, raw) = reader.saved(c, zeros);
                if raw.is_empty() && formula.is_none() && cell.text.is_empty() && c.at("s").is_none() {
                    continue;
                }
                let doubtful = xlsx::unworked(c);
                let kind = match c.at("t").unwrap_or("n") {
                    "b" => SheetKind::Boolean,
                    "e" => SheetKind::Error,
                    "d" => SheetKind::Date,
                    "n" if cell.date => SheetKind::Date,
                    "n" => SheetKind::Number,
                    _ => SheetKind::Text,
                };
                let text = shown(&cell, &raw);
                budget = budget
                    .checked_sub(CELL_OVERHEAD + raw.len() + text.len() + formula.as_ref().map_or(0, String::len))
                    .ok_or_else(too_wide)?;
                let look = look(&cell, &mut styles, &mut looks)?;
                cells.push(SheetCell {
                    column,
                    text,
                    raw,
                    formula,
                    kind,
                    look,
                    doubtful,
                });
            }
            if !cells.is_empty() {
                rows.push(SheetRow { row, cells });
            }
        }
        let hidden_columns = layout
            .cols
            .iter()
            .filter_map(|(&i, &w)| (w == 0.).then_some(i + 1))
            .collect();
        let widths = (0..columns).map(|i| (layout.col(i) * 96. / 72.).round()).collect();
        Ok(SheetContent {
            name: name.to_owned(),
            heading: heading(&rows),
            rows,
            looks,
            hidden_rows,
            hidden_columns,
            widths,
            merged: layout.merged.into_iter().map(|a| a.map(|n| n + 1)).collect(),
            frozen_rows: split("ySplit").min(1_048_576),
            frozen_columns: split("xSplit").min(16_384),
            delimiter: None,
            encoding: "UTF-8".into(),
            date_convention: if self.late { "1904" } else { "1900" }.into(),
            notices: self.notices,
        })
    }
}

fn row_number(r: El, previous: usize) -> Result<usize> {
    let row = match r.at("r") {
        Some(n) => n.parse().map_err(|_| missing())?,
        None => r
            .kid("c")
            .and_then(|c| c.at("r"))
            .and_then(xlsx::cell_at)
            .map_or(previous + 1, |(i, _)| i + 1),
    };
    if row <= previous || row > 1_048_576 {
        return Err(missing());
    }
    Ok(row)
}

fn column_number(c: El, row: usize, previous: usize) -> Result<usize> {
    let col = match c.at("r") {
        Some(address) => xlsx::cell_at(address)
            .filter(|&(i, _)| i + 1 == row)
            .map(|(_, j)| j + 1)
            .ok_or_else(missing)?,
        None => previous + 1,
    };
    if col <= previous || col > 16_384 {
        return Err(missing());
    }
    Ok(col)
}

fn dimensions(root: El, enforce_limit: bool) -> Result<(usize, usize)> {
    if !root.is("worksheet") {
        return Err(missing());
    }
    // Each column range is expanded by the layout reader. Bound even overlapping ranges.
    let mut spans = 0usize;
    for col in root.kid("cols").into_iter().flat_map(|d| d.kids("col")) {
        if let (Some(a), Some(b)) = (col.whole("min"), col.whole("max")) {
            if a < 1 || b < a || b > 16384 {
                return Err(missing());
            }
            spans += (b - a + 1) as usize;
            if enforce_limit && spans > MAX_CELLS {
                return Err(split());
            }
        }
    }
    let (mut row, mut width, mut count) = (0, 0, 0);
    for r in root.kid("sheetData").into_iter().flat_map(|d| d.kids("row")) {
        row = row_number(r, row)?;
        let mut col = 0;
        for c in r.kids("c") {
            col = column_number(c, row, col)?;
            count += 1;
            if enforce_limit && count > MAX_CELLS {
                return Err(split());
            }
        }
        width = width.max(col);
    }
    for m in root.kid("mergeCells").into_iter().flat_map(|d| d.kids("mergeCell")) {
        if let Some([_, _, r, c]) = m.at("ref").and_then(xlsx::area) {
            row = row.max(r + 1);
            width = width.max(c + 1);
        }
    }
    Ok((row, width))
}

type LookKey = (
    Rc<str>,
    u64,
    [bool; 6],
    Rgb,
    Option<Rgb>,
    [&'static str; 2],
    i32,
    [Option<String>; 4],
);
/// The name Excel has for the line of a cell, and its colour.
fn edge_name(edge: &Edge) -> String {
    let [r, g, b] = edge.colour;
    let line = match (edge.rule, edge.width) {
        (Rule::Double, _) => "double",
        (Rule::Dotted, _) => "dotted",
        (Rule::Dashed, w) if w > 1. => "mediumDashed",
        (Rule::Dashed, _) => "dashed",
        (_, w) if w > 2. => "thick",
        (_, w) if w > 1. => "medium",
        _ => "thin",
    };
    format!("{line} #{r:02x}{g:02x}{b:02x}")
}

fn look(cell: &Cell, styles: &mut HashMap<LookKey, usize>, looks: &mut Vec<SheetLook>) -> Result<usize> {
    let f = &cell.format;
    let font = cell.text.first().map_or(&f.look, |(_, l)| l);
    let fill = match &f.fill {
        Some(Fill::Flat(c, _)) => Some(*c),
        Some(Fill::Shade { stops, .. }) => stops.first().map(|(_, c)| *c),
        None => None,
    };
    let align = match f.side {
        Side::Is(Align::Centre) | Side::Across => "center",
        Side::Is(Align::End) => "right",
        Side::Kind if matches!(cell.value, Value::Number(..)) => "right",
        _ => "left",
    };
    let valign = match f.valign {
        v if v < 0.25 => "top",
        v if v < 0.75 => "center",
        _ => "bottom",
    };
    let (underline, strike) = (font.under != Rule::None, font.strike != Rule::None);
    let edges = f.edges.map(|e| e.as_ref().map(edge_name));
    let key = (
        font.family.clone(),
        font.size.to_bits(),
        [font.bold, font.italic, underline, strike, f.wrap, f.tick],
        font.colour,
        fill,
        [align, valign],
        f.turn,
        edges.clone(),
    );
    if let Some(i) = styles.get(&key) {
        return Ok(*i);
    }
    if looks.len() >= 70_000 || font.family.len() > 256 {
        return Err(too_wide());
    }
    let hex = |[r, g, b]: Rgb| format!("#{r:02x}{g:02x}{b:02x}");
    let index = looks.len();
    looks.push(SheetLook {
        font: font.family.to_string(),
        size: font.size * 96. / 72.,
        bold: font.bold,
        italic: font.italic,
        colour: (font.colour != [0; 3] || fill.is_some()).then(|| hex(font.colour)),
        fill: fill.map(hex),
        align: align.into(),
        underline,
        strike,
        valign: valign.into(),
        wrap: f.wrap,
        turn: f.turn,
        tick: f.tick,
        edges,
    });
    styles.insert(key, index);
    Ok(index)
}

struct Delimited {
    rows: Vec<import::ParsedRow>,
    encoding: String,
    delimiter: char,
    columns: usize,
    notices: Vec<String>,
}

fn delimited(bytes: &[u8], kind: &str, options: &DataImportOptions) -> Result<Delimited> {
    // Use the table parser before it pads ragged input or treats a title as a heading.
    let mut warnings = Vec::new();
    let (text, encoding) = import::decode_text(bytes, options.encoding.as_deref(), &mut warnings)?;
    let delimiter = options
        .delimiter
        .unwrap_or_else(|| import::detect_delimiter(&text, Some(kind)));
    let (rows, unclosed) = import::parse_csv_records(&text, delimiter, None)?;
    let columns = rows.iter().map(|r| r.cells.len()).max().unwrap_or(0);
    let mut notices = Vec::new();
    if !warnings.is_empty() {
        notices.push("Some characters may look different. Check the encoding.".into());
    }
    if unclosed {
        notices.push("A quoted field has no closing quote. Check the final row.".into());
    }
    if rows.iter().any(|r| r.cells.len() != columns) {
        notices.push("Some rows have fewer cells. Check the separator.".into());
    }
    Ok(Delimited {
        rows,
        encoding,
        delimiter,
        columns,
        notices,
    })
}

impl Delimited {
    fn sheet(self, name: &str, options: &DataImportOptions) -> Result<SheetContent> {
        let date_convention = options.date_convention.clone().unwrap_or_else(|| "ymd".into());
        let header = options
            .header_row
            .map(|n| n.saturating_add(1))
            .or_else(|| {
                self.rows
                    .iter()
                    .take(20)
                    .find(|r| r.cells.len() > 1)
                    .map(|r| r.source_row)
            })
            .or_else(|| self.rows.first().map(|r| r.source_row))
            .unwrap_or(1);
        let mut budget = JSON_LIMIT as usize;
        let mut records = Vec::with_capacity(self.rows.len());
        for r in self.rows {
            for s in r.cells.iter().filter(|s| !s.is_empty()) {
                budget = budget.checked_sub(CELL_OVERHEAD + s.len() * 2).ok_or_else(too_wide)?;
            }
            records.push(DataRow {
                source_row: r.source_row,
                cells: r.cells,
                formulas: vec![],
                doubtful: vec![],
            });
        }
        let start = records.partition_point(|r| r.source_row <= header);
        // Keep inference bounded even for a sparse input with one unusually wide record.
        let end = records.len().min(start + MAX_CELLS / self.columns.max(1));
        let headings = records[..start].last().filter(|r| r.source_row == header);
        let kinds = csv::kinds(self.columns, &records[start..end], &date_convention, |i| {
            headings.and_then(|r| r.cells.get(i)).map_or("", String::as_str)
        });
        let mut rows = Vec::with_capacity(records.len());
        for r in records {
            let mut cells = Vec::new();
            for (i, text) in r.cells.into_iter().enumerate() {
                if text.is_empty() {
                    continue;
                }
                let kind = if r.source_row <= header {
                    SheetKind::Text
                } else {
                    csv::cell_kind(&kinds[i], &text)
                };
                cells.push(SheetCell {
                    column: i + 1,
                    raw: text.clone(),
                    text,
                    formula: None,
                    kind,
                    look: 0,
                    doubtful: false,
                });
            }
            rows.push(SheetRow {
                row: r.source_row,
                cells,
            });
        }
        let style = SheetLook {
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
        };
        Ok(SheetContent {
            name: name.to_owned(),
            rows,
            heading: header,
            looks: vec![style],
            merged: vec![],
            widths: vec![],
            hidden_rows: vec![],
            hidden_columns: vec![],
            frozen_rows: 0,
            frozen_columns: 0,
            delimiter: Some(self.delimiter.to_string()),
            encoding: self.encoding,
            date_convention,
            notices: self.notices,
        })
    }
}
