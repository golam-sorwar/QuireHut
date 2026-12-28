//! Tables of a workbook for a note, with the values as the workbook shows them.
use crate::{
    builtin::{ink::Ink, ods},
    office,
    text::quiet,
    words::{
        flow::{clean, Flow},
        rich::Piece,
    },
    workbook::store::Store,
};
use ff_core::Result;
use std::{borrow::Cow, collections::HashSet, io::Cursor};

/// One more than a note gets, so that the table knows that something is missing.
const ROWS: usize = 1_001;
const COLUMNS: usize = 51;
/// Cells further down are only looked at to tell whether there are any.
const LOOK: usize = 200_000;

/// What a table needs to know about a sheet, whichever program made it. Places are counted from 0.
struct Source<'a> {
    rows: usize,
    columns: usize,
    hidden_row: &'a dyn Fn(usize) -> bool,
    hidden_column: &'a dyn Fn(usize) -> bool,
    value: &'a dyn Fn(usize, usize) -> Cow<'a, str>,
}

fn table(flow: &mut Flow, name: Option<&str>, s: &Source) -> Result<()> {
    let columns: Vec<usize> = (0..s.columns).filter(|c| !(s.hidden_column)(*c)).collect();
    if columns.len() < s.columns {
        flow.left.add("hidden columns");
    }
    let filled = |r: usize, c: usize| !(s.value)(r, c).trim().is_empty();
    let mut rows = vec![];
    let mut ends: Option<(usize, usize)> = None;
    for r in 0..s.rows {
        if (s.hidden_row)(r) {
            flow.left.add("hidden rows");
            continue;
        }
        if rows.len() == ROWS {
            break;
        }
        let first = columns.iter().position(|c| filled(r, *c));
        let last = columns.iter().rposition(|c| filled(r, *c));
        // Empty rows above the table say nothing.
        if let Some((a, b)) = first.zip(last) {
            ends = Some(ends.map_or((a, b), |e| (e.0.min(a), e.1.max(b))));
        } else if rows.is_empty() {
            continue;
        }
        rows.push((r, last.is_some()));
    }
    // Empty rows below it don't either, unless there is more far below.
    if rows.len() < ROWS {
        let used = rows.iter().rposition(|r| r.1).map_or(0, |i| i + 1);
        rows.truncate(used);
    }
    let Some((first, last)) = ends else { return Ok(()) };
    let columns = &columns[first..=last.min(first + COLUMNS - 1)];
    let mut grid = vec![];
    for (r, _) in rows {
        let mut row = vec![];
        for c in columns {
            let value = clean(&(s.value)(r, *c));
            flow.count(value.len())?;
            row.push(quiet(value.trim()));
        }
        grid.push(row);
    }
    if let Some(name) = name {
        let text = name.to_owned();
        let mut title = vec![];
        flow.say(
            &mut title,
            Piece {
                text,
                ..Default::default()
            },
        )?;
        flow.push(title, Some(2), None);
    }
    flow.table(grid)
}

/// Reads every sheet that is shown. `room` is how much may still be unpacked for one import.
pub(super) fn sheets(bytes: &[u8], kind: &str, size: u64, room: &mut u64) -> Result<Flow> {
    let mut flow = Flow::default();
    if kind == "ods" {
        open_document(bytes, &mut flow)?;
        return Ok(flow);
    }
    let name = format!("table.{kind}");
    let first = Store::open(Cursor::new(bytes), &name, "", &Default::default())?;
    if matches!(kind, "csv" | "tsv") {
        store(&mut flow, None, &first)?;
        return Ok(flow);
    }
    let all = first.summary().sheets;
    let mut first = Some(first);
    for sheet in all {
        if sheet.hidden {
            flow.left.add(format!("the hidden sheet “{}”", short(&sheet.name)));
            continue;
        }
        let opened = match first.take_if(|f| f.name() == sheet.name) {
            Some(s) => s,
            // The whole file is read again for each sheet, so a small file with many of them has an end too.
            None if *room < size => {
                flow.left.add(format!("the sheet “{}”", short(&sheet.name)));
                continue;
            }
            None => {
                *room -= size;
                Store::open(Cursor::new(bytes), &name, &sheet.name, &Default::default())?
            }
        };
        store(&mut flow, Some(&sheet.name), &opened)?;
    }
    Ok(flow)
}
fn short(name: &str) -> String {
    clean(name).chars().take(60).collect()
}
fn store(flow: &mut Flow, name: Option<&str>, s: &Store) -> Result<()> {
    let rows: HashSet<usize> = s.hidden_rows().iter().copied().collect();
    let columns: HashSet<usize> = s.hidden_columns().iter().copied().collect();
    if !s.charts().is_empty() {
        flow.left.add("charts");
    } else if s.drawn() > 0 {
        flow.left.add("pictures and drawings");
    }
    if s.unsolved() {
        flow.left.add("results of formulas, which the file does not hold");
    }
    let source = Source {
        rows: s.rows().min(LOOK),
        columns: s.columns(),
        hidden_row: &|r| rows.contains(&s.source_row(r)),
        hidden_column: &|c| columns.contains(&(c + 1)),
        value: &|r, c| s.value(r, c),
    };
    table(flow, name, &source)
}
fn open_document(bytes: &[u8], flow: &mut Flow) -> Result<()> {
    let sheets = ods::read(bytes, &mut Ink::new())?;
    for (name, _) in office::parts(bytes, "ods").sheets {
        if !sheets.iter().any(|s| s.name == name) {
            flow.left
                .add(format!("the sheet “{}”, which is hidden or not printed", short(&name)));
        }
    }
    for s in &sheets {
        let rows = s.cells.keys().map(|k| k.0 + 1).max().unwrap_or(0);
        let columns = s.cells.keys().map(|k| k.1 + 1).max().unwrap_or(0);
        if !s.drawings.is_empty() {
            flow.left.add("pictures and drawings");
        }
        let source = Source {
            rows: rows.min(LOOK),
            columns,
            hidden_row: &|r| s.rows.get(&r) == Some(&0.0),
            hidden_column: &|c| s.cols.get(&c) == Some(&0.0),
            value: &|r, c| {
                let cell = s.cells.get(&(r, c));
                Cow::Owned(
                    cell.map(|c| c.text.iter().map(|t| t.0.as_str()).collect())
                        .unwrap_or_default(),
                )
            },
        };
        table(flow, Some(&s.name), &source)?;
    }
    Ok(())
}
