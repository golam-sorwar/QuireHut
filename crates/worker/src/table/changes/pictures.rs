//! Pictures on the open sheet: where they are among the rows and columns that are shown, and the changes a person asks
//! for. The page only says what it wants. How that is written is worked out here from the heights and widths of the
//! file, which the grid on the screen does not know.
use super::*;
use ff_convert::workbook::{
    edit::{Frame, How, PICTURES},
    lines::{Area, Paper},
    photo,
};
use std::sync::Arc;

/// The bytes of new pictures that are kept in memory, also those that were undone.
const KEPT_BYTES: usize = 64 << 20;
/// A larger workbook could not be opened here again.
const WORKBOOK: u64 = 31 << 20;
/// How short and how long the longer side of a picture can be made, in pixels.
const SIDES: (f64, f64) = (8., 20_000.);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Spot {
    /// Counted from 1 among the lines that are shown, or past the last of them.
    row: usize,
    column: usize,
    top: f64,
    left: f64,
}
/// What the page asks for. A row and a column say where a new picture goes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wish {
    #[serde(rename = "op")]
    _op: String,
    row: Option<usize>,
    column: Option<usize>,
    id: Option<u64>,
    at: Option<Spot>,
    grow: Option<f64>,
    #[serde(default)]
    fit: bool,
    text: Option<String>,
    #[serde(default)]
    gone: bool,
}
fn unknown() -> FfError {
    FfError::invalid("This picture can't be changed here.")
}
fn lost() -> FfError {
    FfError::invalid("A picture of this workbook is no longer at hand. Insert it again.")
}
/// The names of the new pictures in some changes.
fn sources<'a>(v: &'a Value, out: &mut Vec<&'a str>) {
    match v {
        Value::Array(list) => list.iter().for_each(|v| sources(v, out)),
        Value::Object(map) if map.get("op").is_some_and(|op| op == "picture") => {
            out.extend(map.get("source").and_then(Value::as_str));
        }
        Value::Object(map) => map.values().for_each(|v| sources(v, out)),
        _ => {}
    }
}
/// Dragging a picture for a long time is one change. One that never was in the file leaves no trace.
pub(super) fn joined(steps: &mut Vec<Value>, step: &Value) -> Option<Value> {
    let old = steps.iter().position(|v| v["op"] == "picture" && v["id"] == step["id"]);
    let old = old.map(|i| steps.remove(i)).unwrap_or_default();
    let mut next = step.clone();
    if step["gone"] == true {
        return old["source"].is_null().then_some(next);
    }
    for key in ["place", "text", "source"] {
        if next[key].is_null() && !old[key].is_null() {
            next[key] = old[key].clone();
        }
    }
    Some(next)
}
/// The first and the last line that is shown of those from one to another, all counted from 0, and how many lie
/// between. Lines past the end of the sheet are shown too.
fn seen(shown: &[u32], sorted: bool, count: usize, from: usize, to: usize) -> Option<(usize, usize, [bool; 2])> {
    if !sorted {
        let at = |line: usize| match line.checked_sub(count) {
            Some(past) => (shown.len() + past, true),
            None => {
                let i = shown.partition_point(|l| (*l as usize) < line);
                (i, shown.get(i).is_some_and(|l| *l as usize == line))
            }
        };
        let ((first, own), (end, last)) = (at(from), at(to));
        let end = if last { end } else { end.checked_sub(1)? };
        return (first <= end).then_some((first, end, [own, last]));
    }
    // The rows of a picture are anywhere now. It stays with the first of them that is shown.
    let rows = from..=to.min(from.saturating_add(2000));
    let among = |l: &u32| rows.contains(&(*l as usize));
    let first = shown.iter().filter(|l| among(l)).min()?;
    let at = shown.iter().position(|l| l == first)?;
    let many = shown.iter().filter(|l| among(l)).count();
    Some((
        at,
        (at + many - 1).min(shown.len() - 1),
        [*first as usize == from, false],
    ))
}
fn sorted(a: &Active) -> bool {
    a.query.as_ref().is_some_and(|q| !q.sort.is_empty())
}
/// Writes where the grid shows a picture. Without a place it lies only on hidden rows or columns.
fn show(a: &Active, paper: &Paper, columns: &[u32], picture: &mut Value) -> Result<()> {
    let place: Frame = serde_json::from_value(picture["place"].clone()).map_err(|_| bad())?;
    let [_, _, width, height] = paper.area(&place);
    if width > 0. && height > 0. {
        picture["ratio"] = json!(width / height);
    }
    let (from, to) = paper.corners(&place);
    let mut spot = [0.; 8];
    for (i, shown, sorted, count) in [
        (0, a.order.as_slice(), sorted(a), a.store.rows()),
        (1, columns, false, a.store.columns()),
    ] {
        let (first, mut last, start, mut end) = (from.0[i] - 1, to.0[i] - 1, from.1[i], to.1[i]);
        if end <= 0. && last > first {
            // It ends exactly where the line before ends.
            (last, end) = (last - 1, 1.);
        }
        let Some((top, bottom, [own_first, own_last])) = seen(shown, sorted, count, first, last) else {
            return Ok(());
        };
        spot[i] = top as f64 + 1.;
        spot[2 + i] = if own_first { start } else { 0. };
        spot[4 + i] = bottom as f64 + 1.;
        spot[6 + i] = if own_last { end } else { 1. };
    }
    for (key, value) in [
        "row",
        "column",
        "top",
        "left",
        "lastRow",
        "lastColumn",
        "bottom",
        "right",
    ]
    .iter()
    .zip(spot)
    {
        picture[*key] = json!(value);
    }
    Ok(())
}

impl Book {
    /// The pictures of the sheet as they are now, written like the changes that make them.
    fn drawings(&self, a: &Active) -> Vec<Value> {
        let s = &a.store;
        let steps = self.sheets.get(s.source_name()).map_or(&[][..], |l| &l.steps);
        let mut list = Vec::new();
        for (i, picture) in s.pictures().0.iter().enumerate() {
            let mut picture = Some(picture.clone());
            for step in steps.iter().filter(|p| edit::is_movement_step(p)) {
                if let Some(old) = picture {
                    picture = edit::shift_overlay_step(&old, step, s.source_name()).ok().flatten();
                }
            }
            if let Some(mut picture) = picture {
                if picture["state"] == "shown" {
                    picture["key"] = json!(format!("{}-{i}", a.base));
                }
                list.push(picture);
            }
        }
        for step in steps.iter().filter(|p| p["op"] == "picture") {
            let own = |p: &Value| p["editable"] == true && p["id"] == step["id"];
            let at = list.iter().position(own);
            match at {
                Some(i) if step["gone"] == true => {
                    list.remove(i);
                }
                Some(i) => {
                    for key in ["place", "text"] {
                        if !step[key].is_null() {
                            list[i][key] = step[key].clone();
                        }
                    }
                }
                None if step["source"].is_string() => {
                    let mut new = step.clone();
                    new["key"] = step["source"].clone();
                    (new["editable"], new["state"]) = (json!(true), json!("shown"));
                    list.push(new);
                }
                None => {}
            }
        }
        list
    }
    /// The same for the page, which needs neither the units of the file nor the names of its parts.
    pub(in crate::table) fn pictures(&self, a: &Active) -> Result<Value> {
        let mut list = self.drawings(a);
        if list.is_empty() {
            return Ok(json!([]));
        }
        let paper = Paper::of(&a.store);
        let columns: Vec<u32> = a.cols.iter().map(|c| *c as u32).collect();
        for picture in &mut list {
            show(a, &paper, &columns, picture)?;
            let fields = picture.as_object_mut().ok_or_else(bad)?;
            for key in ["op", "part", "source", "place", "cut"] {
                fields.remove(key);
            }
        }
        Ok(json!(list))
    }
    /// A small copy of one picture, or nothing when it can't be shown.
    pub(in crate::table) fn thumb(&self, a: &Active, p: &Value) -> Result<Value> {
        let key = p["key"].as_str().ok_or_else(bad)?;
        let side = p["side"].as_u64().unwrap_or(800).min(1600) as u32;
        let list = self.drawings(a);
        let picture = list.iter().find(|v| v["key"] == key).ok_or_else(bad)?;
        let cut = serde_json::from_value(picture["cut"].clone()).ok();
        let read = || {
            if let Some(bytes) = self.media.get(key) {
                return Some(bytes.clone());
            }
            let part = picture["part"].as_str()?;
            photo::part(File::open(&a.source).ok()?, part).map(Arc::new)
        };
        let shown = read().and_then(|bytes| photo::shown(&bytes, cut, side));
        Ok(shown.unwrap_or_else(|| json!({ "data": null })))
    }
    /// Writes one new picture for the recovery copy.
    pub(in crate::table) fn keep(&self, id: &str, out: &Path) -> Result<Value> {
        let bytes = self.media.get(id).ok_or_else(lost)?;
        std::fs::write(out, bytes.as_slice())?;
        Ok(json!({"bytes":bytes.len()}))
    }
    /// Takes the pictures of a recovery copy. Their names are made from their bytes, so none can be another one.
    pub(in crate::table) fn take(&mut self, p: &Value, files: &[Input]) -> Result<()> {
        for file in files {
            let bytes = photo::again(&file.name, photo::read(&file.path)?)?;
            self.hold(&file.name, bytes)?;
        }
        let mut names = vec![];
        sources(&p["steps"], &mut names);
        if names.iter().any(|name| !self.media.contains_key(*name)) {
            return Err(lost());
        }
        Ok(())
    }
    fn hold(&mut self, id: &str, bytes: Vec<u8>) -> Result<()> {
        let held: usize = self.media.values().map(|b| b.len()).sum();
        if !self.media.contains_key(id) {
            if held + bytes.len() > KEPT_BYTES {
                return Err(FfError::invalid(
                    "This workbook holds as many new pictures as it can. Save a copy, open it and go on there.",
                ));
            }
            self.media.insert(id.to_owned(), Arc::new(bytes));
        }
        Ok(())
    }
    /// Whether the workbook stays small enough with another picture.
    fn fits(&self, a: &Active, more: u64) -> Result<()> {
        let changed = json!(self.changed());
        let mut names = vec![];
        sources(&changed, &mut names);
        names.sort_unstable();
        names.dedup();
        let held: usize = names.iter().filter_map(|n| self.media.get(*n)).map(|b| b.len()).sum();
        if a.source.metadata()?.len() + held as u64 + more > WORKBOOK {
            return Err(FfError::invalid(
                "The workbook would be too large to be opened here again. Choose a smaller picture.",
            ));
        }
        Ok(())
    }
    /// Turns a wish of the page into the change that is kept and saved, and says what was done to a new picture.
    pub(in crate::table) fn wished(&mut self, a: &Active, p: &Value, files: &[Input]) -> Result<(Value, Value)> {
        let wish: Wish = serde_json::from_value(p["step"].clone()).map_err(|_| bad())?;
        if a.store.protected() {
            return Err(edit::protected());
        }
        if !excel(a) || a.store.needs_stream_save() {
            return Err(FfError::invalid(
                "Use an Excel workbook of ordinary size for this. Save a smaller copy of this file first.",
            ));
        }
        let list = self.drawings(a);
        let mut done = Value::Null;
        let step = if let Some(id) = wish.id {
            if !files.is_empty() {
                return Err(bad());
            }
            let old = list.iter().find(|v| v["id"] == id && v["editable"] == true);
            let old = old.ok_or_else(unknown)?;
            let mut step = json!({"op":"picture","id":id});
            if wish.gone {
                step["gone"] = json!(true);
            } else {
                if let Some(text) = &wish.text {
                    step["text"] = json!(text.chars().take(edit::WORDS).collect::<String>());
                }
                let place: Frame = serde_json::from_value(old["place"].clone()).map_err(|_| bad())?;
                if wish.at.is_some() || wish.grow.is_some() || wish.fit {
                    step["place"] = json!(moved(a, &place, &wish)?);
                } else if wish.text.is_none() {
                    return Err(bad());
                }
            }
            step
        } else {
            let ([file], Some(row), Some(column)) = (files, wish.row, wish.column) else {
                return Err(bad());
            };
            if !(1..=1_048_576).contains(&row) || !(1..=16_384).contains(&column) {
                return Err(bad());
            }
            if list.len() + a.store.pictures().1 >= PICTURES {
                return Err(FfError::invalid(format!(
                    "This sheet has {PICTURES} pictures, which is as many as can be shown.",
                )));
            }
            let new = photo::clean(&photo::read(&file.path)?)?;
            let place = Paper::of(&a.store).fitted(cells(a, row, column), (new.width, new.height));
            let place = place.ok_or_else(|| FfError::invalid("Choose a cell that is not hidden."))?;
            self.fits(a, new.bytes.len() as u64)?;
            done = json!({"cleaned":new.cleaned,"reduced":new.reduced});
            self.hold(&new.id, new.bytes)?;
            let steps = self.sheets.get(a.store.source_name()).map_or(&[][..], |l| &l.steps);
            let used = steps.iter().chain(&list).filter_map(|c| c["id"].as_u64()).max();
            let id = used.unwrap_or(0).max(a.store.drawn()) + 1;
            let text = wish.text.unwrap_or_default();
            json!({"op":"picture","id":id,"place":place,"text":text,"source":new.id})
        };
        let mut next = p.clone();
        next["step"] = step;
        Ok((next, done))
    }
}
/// The cell, or all cells that it is merged with.
fn cells(a: &Active, row: usize, column: usize) -> [usize; 4] {
    let merged = a.store.merged().iter();
    let mut own = merged.filter(|[r1, c1, r2, c2]| (r1..=r2).contains(&&row) && (c1..=c2).contains(&&column));
    own.next().copied().unwrap_or([row, column, row, column])
}
fn moved(a: &Active, old: &Frame, wish: &Wish) -> Result<Frame> {
    if old.how == How::Sheet {
        return Err(unknown());
    }
    let paper = Paper::of(&a.store);
    let [mut x, mut y, mut width, mut height]: Area = paper.area(old);
    if wish.fit {
        let [row, column, ..] = old.from;
        let own = cells(a, row as usize, column as usize);
        // Only the form counts here, as it may become larger too.
        let sides = (width.max(1.) * 1000., height.max(1.) * 1000.);
        let new = paper.fitted(own, (sides.0.min(4e9) as u32, sides.1.min(4e9) as u32));
        let new = new.ok_or_else(|| FfError::invalid("Choose a cell that is not hidden."))?;
        return Ok(paper.place(paper.area(&new), old));
    }
    if let Some(at) = &wish.at {
        let far = |shown: Option<usize>, count: usize, len: usize, own: usize| {
            let own = own.checked_sub(1).filter(|n| *n < 1_048_576).ok_or_else(bad)?;
            Ok::<_, FfError>(shown.unwrap_or(count + own.saturating_sub(len)))
        };
        let shown = |i: usize| a.order.get(i.wrapping_sub(1)).map(|r| *r as usize);
        let row = far(shown(at.row), a.store.rows(), a.order.len(), at.row)?;
        let shown = a.cols.get(at.column.wrapping_sub(1)).copied();
        let column = far(shown, a.store.columns(), a.cols.len(), at.column)?;
        if row >= 1_048_576 || column >= 16_384 || !at.top.is_finite() || !at.left.is_finite() {
            return Err(bad());
        }
        y = paper.rows.start(row) + at.top.clamp(0., 1.) * paper.rows.size(row);
        x = paper.columns.start(column) + at.left.clamp(0., 1.) * paper.columns.size(column);
    }
    if let Some(grow) = wish.grow {
        let large = width.max(height);
        if !grow.is_finite() || grow <= 0. || large <= 0. {
            return Err(bad());
        }
        // Both sides stay within bounds, and the form stays the same.
        let least = (SIDES.0 / large).min(1.);
        let grow = grow.min((SIDES.1 / large).max(1.)).max(least);
        (width, height) = ((width * grow).max(1.), (height * grow).max(1.));
    }
    Ok(paper.place([x, y, width, height], old))
}

#[cfg(test)]
#[path = "picture_tests.rs"]
mod tests;
