//! Patch only addressed rows of large Excel worksheets, leaving other rows
//! byte-identical. Bound every row before parsing it and fail closed on
//! protection, ambiguous XML or a non-standard worksheet namespace.
use super::{edit, outline::Levels, store::Store};
use crate::builtin::pack::{tree, El, Step};
use crate::ooxml::{column, x};
use ff_core::{FfError, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::Path;
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

fn unsupported() -> FfError {
    FfError::invalid(
        "This Excel file has parts that cannot be changed safely. Save the visible data as a new workbook.",
    )
}
fn small(zip: &mut ZipArchive<File>, name: &str) -> Result<String> {
    let part = zip.by_name(name).map_err(|_| unsupported())?;
    if part.size() > 16 << 20 {
        return Err(unsupported());
    }
    let mut xml = String::new();
    part.take((16 << 20) + 1).read_to_string(&mut xml)?;
    if xml.len() > 16 << 20 {
        return Err(unsupported());
    }
    Ok(xml)
}
struct Digest<W> {
    out: W,
    crc: crc32fast::Hasher,
    len: u64,
}
impl<W: Write> Write for Digest<W> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let n = self.out.write(bytes)?;
        self.crc.update(&bytes[..n]);
        self.len += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.out.flush()
    }
}
const MAX_ROW: usize = 16 << 20;

fn remap_row(orig: usize, shifts: &[edit::Change]) -> Result<Option<usize>> {
    let mut cur = orig;
    for &ch in shifts {
        match ch.remap(cur)? {
            Some(next) => cur = next,
            None => return Ok(None),
        }
    }
    Ok(Some(cur))
}

fn patch_str(src: &str, mut changes: Vec<(std::ops::Range<usize>, String)>) -> Result<String> {
    changes.sort_by_key(|(r, _)| (r.start, r.end));
    let (mut result, mut at) = (String::new(), 0);
    for (r, value) in changes {
        result.push_str(src.get(at..r.start).ok_or_else(unsupported)?);
        result.push_str(&value);
        at = r.end;
    }
    result.push_str(src.get(at..).ok_or_else(unsupported)?);
    Ok(result)
}

fn set_attrs(src: &str, node: El, attrs: &[(&str, Option<String>)]) -> Result<String> {
    let raw = &src[node.range()];
    let tag = raw.split_once('>').ok_or_else(unsupported)?.0;
    let mut changes = Vec::new();
    let mut insert = String::new();
    let at = node.range().start;
    for (name, value) in attrs {
        if let Some(a) = node.attribute_node(*name) {
            changes.push((a.range().start - at..a.range().end - at, String::new()));
        }
        if let Some(v) = value {
            insert.push_str(&format!(r#" {name}="{}""#, x(v)));
        }
    }
    let retained = patch_str(tag.trim_end_matches('/'), changes)?;
    Ok(format!("{}{}>", retained.trim_end(), insert))
}

struct RowShift<'a> {
    orig_r: usize,
    new_r: usize,
    shifts: &'a [edit::Change],
    sheet_name: &'a str,
    hidden_override: Option<bool>,
}
fn rewrite_row(header: &str, raw: &str, footer: &str, shift: RowShift<'_>) -> Result<String> {
    let RowShift {
        orig_r,
        new_r,
        shifts,
        sheet_name,
        hidden_override,
    } = shift;
    let full = format!("{header}{raw}{footer}");
    let doc = tree(&full)?;
    let row_el = doc
        .root_element()
        .kid("sheetData")
        .and_then(|d| d.kid("row"))
        .ok_or_else(unsupported)?;
    let mut changes = Vec::new();
    let shifted = new_r != orig_r;
    if shifted || hidden_override.is_some() {
        let mut attrs: Vec<(&str, Option<String>)> = vec![("r", Some(new_r.to_string()))];
        if shifted {
            attrs.push(("spans", None));
        }
        if let Some(h) = hidden_override {
            attrs.push(("hidden", h.then(|| "1".to_owned())));
        }
        let open = set_attrs(&full, row_el, &attrs)?;
        let node_raw = &full[row_el.range()];
        let open_end = row_el.range().start + node_raw.find('>').ok_or_else(unsupported)? + 1;
        if node_raw.ends_with("/>") {
            return Ok(format!("{}/>", open.trim_end_matches('>')));
        }
        changes.push((row_el.range().start..open_end, open));
    }
    if shifted || !shifts.is_empty() {
        let mut col = 0usize;
        for c in row_el.kids("c") {
            col = if let Some(r_attr) = c.at("r") {
                crate::builtin::xlsx::cell_at(r_attr)
                    .map(|(_, ci)| ci + 1)
                    .ok_or_else(unsupported)?
            } else {
                col + 1
            };
            if shifted {
                let new_ref = format!("{}{new_r}", column(col - 1));
                let open = set_attrs(&full, c, &[("r", Some(new_ref))])?;
                let c_raw = &full[c.range()];
                let open_end = c.range().start + c_raw.find('>').ok_or_else(unsupported)? + 1;
                if c_raw.ends_with("/>") {
                    changes.push((c.range(), format!("{}/>", open.trim_end_matches('>'))));
                } else {
                    changes.push((c.range().start..open_end, open));
                }
            }
            if !shifts.is_empty() {
                if let Some(f) = c.kid("f") {
                    if let Some(expr) = f.text() {
                        if !expr.is_empty() {
                            let updated = edit::shift_formula_changes(expr, shifts, sheet_name)?;
                            if updated != expr {
                                changes.push((f.range(), format!("<f>{}</f>", x(&updated))));
                            }
                        }
                    }
                }
            }
        }
    }
    let patched = patch_str(&full, changes)?;
    patched
        .strip_prefix(header)
        .and_then(|v| v.strip_suffix(footer))
        .map(str::to_owned)
        .ok_or_else(unsupported)
}

fn hidden_row(header: &str, raw: &str, footer: &str, row: usize) -> Result<String> {
    let hide = RowShift {
        orig_r: row,
        new_r: row,
        shifts: &[],
        sheet_name: "",
        hidden_override: Some(true),
    };
    rewrite_row(header, raw, footer, hide)
}

fn freeze_xml(rows: usize, cols: usize) -> String {
    if rows == 0 && cols == 0 {
        return String::new();
    }
    let first = format!("{}{}", column(cols), rows + 1);
    let active = if rows == 0 {
        "topRight"
    } else if cols == 0 {
        "bottomLeft"
    } else {
        "bottomRight"
    };
    format!(
        r#"<pane xSplit="{cols}" ySplit="{rows}" topLeftCell="{first}" activePane="{active}" state="frozen"/><selection pane="{active}" activeCell="{first}" sqref="{first}"/>"#
    )
}

fn rewrite_sheet_views(raw: &str, rows: usize, cols: usize) -> Result<String> {
    let doc = tree(raw)?;
    let root = doc.root_element();
    if root.kids("sheetView").count() != 1 {
        return Err(unsupported());
    }
    let view = root.kid("sheetView").ok_or_else(unsupported)?;
    let pane = freeze_xml(rows, cols);
    let mut inner = set_attrs(raw, view, &[("topLeftCell", None)])? + &pane;
    for child in view.children().filter(|n| !n.is("pane") && !n.is("selection")) {
        inner.push_str(&raw[child.range()]);
    }
    inner.push_str("</sheetView>");
    patch_str(raw, vec![(view.range(), inner)])
}

fn rewrite_merges(merges: &[[usize; 4]]) -> String {
    if merges.is_empty() {
        return String::new();
    }
    let items: String = merges
        .iter()
        .map(|&[a, b, c, d]| format!(r#"<mergeCell ref="{}{a}:{}{c}"/>"#, column(b - 1), column(d - 1)))
        .collect();
    format!(r#"<mergeCells count="{}">{items}</mergeCells>"#, merges.len())
}

/// Changes what comes after the cells of a sheet. `head` is everything from the start tag up to the first row.
fn rewrite_tail(head: &str, tail: &str, layout: &RowLayout, sheet_name: &str, fills: &mut Fills) -> Result<String> {
    let head = format!("{head}</sheetData>");
    let mut now = format!("{head}{tail}");
    for &change in &layout.row_shifts {
        let doc = tree(&now)?;
        let mut changes = Vec::new();
        for part in doc.root_element().children() {
            let next = if part.is("dataValidations") {
                edit::shift_validations(&now, part, change, sheet_name)?
            } else if part.is("conditionalFormatting") {
                edit::shift_cf(&now, part, change, sheet_name)?
            } else {
                continue;
            };
            changes.push((part.range(), next));
        }
        now = patch_str(&now, changes)?;
    }
    if let Some(merges) = &layout.merges {
        now = edit::put_merges(&now, &rewrite_merges(merges))?;
    }
    now = edit::put_rules(&now, &layout.rules, fills)?;
    now.strip_prefix(&head).map(str::to_owned).ok_or_else(unsupported)
}
/// The places in the style sheet of the colours that rules give, in the order of the rules.
type Fills = std::vec::IntoIter<usize>;

struct RowLayout {
    row_shifts: Vec<edit::Change>,
    hidden_changes: HashMap<usize, bool>,
    /// The rows that the file hides are shown, except for those above.
    all_shown: bool,
    freeze: Option<(usize, usize)>,
    merges: Option<Vec<[usize; 4]>>,
    /// Dropdown lists and colour rules.
    rules: Vec<Value>,
    levels: Levels,
}

impl RowLayout {
    fn from_steps(steps: &[Value], store: &Store) -> Result<Self> {
        let mut row_shifts = Vec::new();
        let mut hidden_changes = HashMap::new();
        let mut all_shown = false;
        let mut rules = Vec::new();
        let mut freeze = None;
        let mut merges_changed = false;
        let mut row_count = if store.layout_steps().is_empty() {
            store.rows()
        } else {
            1_048_575
        };
        for step in steps {
            let op = step["op"].as_str().ok_or_else(unsupported)?;
            match op {
                "insertRow" => {
                    let at = step["at"].as_u64().ok_or_else(unsupported)? as usize;
                    if at == 0 || at > row_count + 1 || row_count >= 1_048_576 {
                        return Err(unsupported());
                    }
                    row_shifts.push(edit::Change {
                        row: true,
                        at,
                        to: None,
                        delete: false,
                    });
                    row_count += 1;
                }
                "deleteRow" => {
                    let at = step["at"].as_u64().ok_or_else(unsupported)? as usize;
                    if at == 0 || at > row_count || row_count <= 1 {
                        return Err(unsupported());
                    }
                    row_shifts.push(edit::Change {
                        row: true,
                        at,
                        to: None,
                        delete: true,
                    });
                    row_count -= 1;
                }
                "hideRow" => {
                    let at = step["at"].as_u64().ok_or_else(unsupported)? as usize;
                    hidden_changes.insert(at, true);
                }
                "unhideRow" => {
                    if let Some(at) = step.get("at").and_then(Value::as_u64) {
                        hidden_changes.insert(at as usize, false);
                    } else {
                        hidden_changes.clear();
                        all_shown = true;
                    }
                }
                "freeze" => {
                    let r = step["rows"].as_u64().ok_or_else(unsupported)? as usize;
                    let c = step["columns"].as_u64().ok_or_else(unsupported)? as usize;
                    freeze = Some((r, c));
                }
                "unfreeze" => {
                    freeze = Some((0, 0));
                }
                "merge" | "unmerge" => {
                    merges_changed = true;
                }
                "choiceList" | "colourRule" => rules.push(step.clone()),
                "bulkPaste" | "bulkFill" | "bulkReplace" => {}
                _ => return Err(unsupported()),
            }
        }
        let merges = if merges_changed || !row_shifts.is_empty() {
            if !store.layout_steps().is_empty() {
                Some(store.merged().to_vec())
            } else {
                let mut list = store.merged().to_vec();
                for &ch in &row_shifts {
                    let mut next = Vec::new();
                    for rect in list {
                        if let Some(nr) = edit::shift_rect(rect, ch)? {
                            if nr[0] != nr[2] || nr[1] != nr[3] {
                                next.push(nr);
                            }
                        }
                    }
                    list = next;
                }
                Some(list)
            }
        } else {
            None
        };
        let mut levels = store.levels[0].clone();
        if store.layout_steps().is_empty() {
            for &change in &row_shifts {
                levels.follow(change);
            }
        }
        Ok(Self {
            levels,
            row_shifts,
            hidden_changes,
            all_shown,
            freeze,
            merges,
            rules,
        })
    }
    fn has_any(&self) -> bool {
        !self.hidden_changes.is_empty() || self.all_shown || self.freeze.is_some() || self.changes_tail()
    }
    /// Whether something after the cells changes.
    fn changes_tail(&self) -> bool {
        !self.row_shifts.is_empty() || self.merges.is_some() || !self.rules.is_empty()
    }
    fn hides(&self, row: usize) -> Option<bool> {
        let own = self.hidden_changes.get(&row).copied();
        own.or(self.all_shown.then_some(false))
    }
}

struct Rows<'a> {
    edits: BTreeMap<usize, Vec<Value>>,
    store: &'a Store,
    layout: RowLayout,
}
impl Rows<'_> {
    fn has_layout(&self) -> bool {
        self.layout.has_any()
    }
    fn emit_row_edits(
        &mut self,
        row_num: usize,
        header: &str,
        out: &mut impl Write,
        styles: &mut edit::styles::Styles,
    ) -> Result<()> {
        let footer = "</sheetData></worksheet>";
        // A new row between two of a group belongs to it.
        let grouped = match self.layout.levels.at(row_num) {
            0 => String::new(),
            level => format!(r#" outlineLevel="{level}""#),
        };
        let Some(items) = self.edits.remove(&row_num) else {
            let hidden = self.layout.hides(row_num);
            let hidden = if hidden == Some(true) { r#" hidden="1""# } else { "" };
            write!(out, r#"<row r="{row_num}"{grouped}{hidden}/>"#)?;
            return Ok(());
        };
        let hidden = self.layout.hides(row_num);
        let xml = format!(r#"{header}<row r="{row_num}"{grouped}></row>{footer}"#);
        let patched = edit::update_rows(&xml, &Value::Array(items), self.store, styles)?;
        let inner = patched
            .strip_prefix(header)
            .and_then(|v| v.strip_suffix(footer))
            .ok_or_else(unsupported)?;
        if hidden == Some(true) {
            out.write_all(hidden_row(header, inner, footer, row_num)?.as_bytes())?;
        } else {
            out.write_all(inner.as_bytes())?;
        }
        Ok(())
    }
    fn out(
        &mut self,
        source: impl Read,
        mut out: impl Write,
        styles: &mut edit::styles::Styles,
        fills: &mut Fills,
    ) -> Result<()> {
        let mut input = BufReader::with_capacity(128 << 10, source);
        let mut token = Vec::new();
        let mut header = String::new();
        let mut row_xml = Vec::new();
        let mut views_xml = Vec::new();
        let mut in_views = false;
        // What comes after the cells is small. It is changed as a whole, so that each part gets its place.
        let changes_tail = self.layout.changes_tail();
        let mut tail = Vec::new();
        let mut target_orig = 0usize;
        let mut target_new = 0usize;
        let mut skip_deleted = false;
        let mut inside = false;
        let mut closed = false;
        let mut previous = 0usize;
        let mut last_emitted = 0usize;
        let mut saw_sheet_views = false;
        let inserted_rows: Vec<usize> = self
            .layout
            .row_shifts
            .iter()
            .filter(|ch| !ch.delete && ch.to.is_none())
            .map(|ch| ch.at)
            .collect();
        let mut inserted_set = HashSet::new();
        if !inserted_rows.is_empty() {
            if !self.store.layout_steps().is_empty() {
                // Compute exact post-layout row numbers of blank inserted rows.
                for idx in 0..self.store.rows() {
                    if self.store.view_to_orig(idx + 1, 1).is_none() {
                        inserted_set.insert(idx + 1);
                    }
                }
            } else {
                // Track inserted positions directly by replaying row shifts forward.
                let mut tracked: Vec<usize> = Vec::new();
                for &ch in &self.layout.row_shifts {
                    let mut next = Vec::with_capacity(tracked.len() + 1);
                    for r in tracked {
                        if let Some(nr) = ch.remap(r)? {
                            next.push(nr);
                        }
                    }
                    if !ch.delete && ch.to.is_none() {
                        next.push(ch.at);
                    }
                    tracked = next;
                }
                inserted_set.extend(tracked);
            }
        }
        let has_row_shifts = !self.layout.row_shifts.is_empty();
        // Every row that has to be written although the file may not have it.
        let hidden = self.layout.hidden_changes.iter().filter(|(_, &on)| on).map(|(&r, _)| r);
        let mut due: BTreeSet<usize> = self.edits.keys().copied().chain(hidden).collect();
        due.extend(inserted_set);
        loop {
            token.clear();
            let size = (&mut input).take((MAX_ROW + 1) as u64).read_until(b'>', &mut token)?;
            if size == 0 {
                break;
            }
            if size > MAX_ROW {
                return Err(unsupported());
            }
            let Some(start) = token.iter().position(|&b| b == b'<') else {
                if !closed || !token.iter().all(u8::is_ascii_whitespace) {
                    return Err(unsupported());
                }
                if changes_tail {
                    tail.extend_from_slice(&token);
                } else {
                    out.write_all(&token)?;
                }
                continue;
            };
            let tag = &token[start + 1..];
            if tag.contains(&b'<') || tag.starts_with(b"!") || tag.last() != Some(&b'>') {
                return Err(unsupported());
            }
            let end = tag
                .iter()
                .position(|b| b.is_ascii_whitespace() || *b == b'>')
                .ok_or_else(unsupported)?;
            let name = &tag[..end];
            if name.ends_with(b":sheetProtection") || name.starts_with(b"sheetProtection") {
                return Err(unsupported());
            }
            if closed {
                if changes_tail {
                    tail.extend_from_slice(&token);
                    if tail.len() > MAX_ROW {
                        return Err(unsupported());
                    }
                } else {
                    out.write_all(&token)?;
                }
                continue;
            }
            if in_views {
                views_xml.extend_from_slice(&token);
                if views_xml.len() > MAX_ROW {
                    return Err(unsupported());
                }
                if name == b"/sheetViews" {
                    let raw = std::str::from_utf8(&views_xml).map_err(|_| unsupported())?;
                    let (r, c) = self.layout.freeze.ok_or_else(unsupported)?;
                    out.write_all(rewrite_sheet_views(raw, r, c)?.as_bytes())?;
                    in_views = false;
                }
                continue;
            }
            // The view stands before the sizes and columns.
            if !saw_sheet_views && matches!(name, b"sheetFormatPr" | b"cols" | b"sheetData") {
                saw_sheet_views = true;
                if let Some((r, c)) = self.layout.freeze.filter(|&at| at != (0, 0)) {
                    let pane = freeze_xml(r, c);
                    write!(
                        out,
                        r#"<sheetViews><sheetView workbookViewId="0">{pane}</sheetView></sheetViews>"#
                    )?;
                }
            }
            if name == b"worksheet" {
                if !header.is_empty() {
                    return Err(unsupported());
                }
                header = std::str::from_utf8(&token[start..])
                    .map_err(|_| unsupported())?
                    .to_owned();
                header.push_str("<sheetData>");
            } else if name == b"dimension" && (has_row_shifts || !self.edits.is_empty()) {
                let max_r = self
                    .store
                    .rows()
                    .max(self.edits.keys().next_back().copied().unwrap_or(1));
                let max_c = self.store.columns().max(1);
                out.write_all(&token[..start])?;
                write!(out, r#"<dimension ref="A1:{}{max_r}"/>"#, column(max_c - 1))?;
                continue;
            } else if name == b"sheetViews" && self.layout.freeze.is_some() && !inside {
                out.write_all(&token[..start])?;
                saw_sheet_views = true;
                if tag.ends_with(b"/>") {
                    let (r, c) = self.layout.freeze.ok_or_else(unsupported)?;
                    let pane = freeze_xml(r, c);
                    write!(
                        out,
                        r#"<sheetViews><sheetView workbookViewId="0">{pane}</sheetView></sheetViews>"#
                    )?;
                } else {
                    views_xml.extend_from_slice(&token[start..]);
                    in_views = true;
                }
                continue;
            } else if name == b"sheetData" {
                if header.is_empty() || inside || closed {
                    return Err(unsupported());
                }
                inside = true;
            } else if name == b"/sheetData" {
                if !inside || target_orig != 0 || skip_deleted {
                    return Err(unsupported());
                }
                // Flush any remaining edits or blank inserted rows past the last original row.
                let trailing: Vec<usize> = due.range(last_emitted + 1..).copied().collect();
                if !trailing.is_empty() {
                    out.write_all(&token[..start])?;
                    for r in trailing {
                        self.emit_row_edits(r, &header, &mut out, styles)?;
                    }
                    out.write_all(&token[start..])?;
                    inside = false;
                    closed = true;
                    continue;
                }
                inside = false;
                closed = true;
            } else if inside && name == b"row" {
                if target_orig != 0 || skip_deleted {
                    return Err(unsupported());
                }
                let raw = std::str::from_utf8(tag).map_err(|_| unsupported())?;
                let at = raw.find(" r=\"").ok_or_else(unsupported)? + 4;
                let number: usize = raw[at..]
                    .split_once('"')
                    .ok_or_else(unsupported)?
                    .0
                    .parse()
                    .map_err(|_| unsupported())?;
                if number <= previous {
                    return Err(unsupported());
                }
                previous = number;
                let mapped = if has_row_shifts {
                    remap_row(number, &self.layout.row_shifts)?
                } else {
                    Some(number)
                };
                let Some(new_r) = mapped else {
                    // Deleted row: skip its entire XML element.
                    if !tag.ends_with(b"/>") {
                        skip_deleted = true;
                    }
                    continue;
                };
                // Flush any inserted or newly edited rows strictly before new_r.
                if new_r <= last_emitted {
                    return Err(unsupported());
                }
                let pending_before: Vec<usize> = due.range(last_emitted + 1..new_r).copied().collect();
                if !pending_before.is_empty() {
                    out.write_all(&token[..start])?;
                    for &r in &pending_before {
                        self.emit_row_edits(r, &header, &mut out, styles)?;
                    }
                }
                let needs_patch = new_r != number
                    || self.edits.contains_key(&new_r)
                    || self.layout.hidden_changes.contains_key(&new_r)
                    || self.layout.all_shown && raw.contains(" hidden=")
                    || !self.store.solved_on(new_r).is_empty()
                    || has_row_shifts;
                if needs_patch {
                    target_orig = number;
                    target_new = new_r;
                    if pending_before.is_empty() {
                        out.write_all(&token[..start])?;
                    }
                    row_xml.extend_from_slice(&token[start..]);
                } else {
                    if !pending_before.is_empty() {
                        out.write_all(&token[start..])?;
                    } else {
                        out.write_all(&token)?;
                    }
                    last_emitted = new_r;
                    continue;
                }
            } else if skip_deleted {
                if name == b"/row" {
                    skip_deleted = false;
                }
                continue;
            } else if target_orig != 0 {
                row_xml.extend_from_slice(&token);
                if row_xml.len() > MAX_ROW {
                    return Err(unsupported());
                }
            }
            if target_orig == 0 {
                out.write_all(&token)?;
            } else if name == b"/row" || name == b"row" && tag.ends_with(b"/>") {
                let footer = "</sheetData></worksheet>";
                let raw = std::str::from_utf8(&row_xml).map_err(|_| unsupported())?;
                let hidden_override = self.layout.hides(target_new);
                let items = self.edits.remove(&target_new);
                // A row that is hidden after an edit is still shown while its cells are written.
                let hide = items.is_some() && hidden_override == Some(true);
                let shifted_inner = if target_new != target_orig || has_row_shifts || hidden_override.is_some() {
                    rewrite_row(
                        &header,
                        raw,
                        footer,
                        RowShift {
                            orig_r: target_orig,
                            new_r: target_new,
                            shifts: &self.layout.row_shifts,
                            sheet_name: self.store.name(),
                            hidden_override: hidden_override.map(|h| h && !hide),
                        },
                    )?
                } else {
                    raw.to_owned()
                };
                if let Some(items) = items {
                    let xml = format!("{header}{shifted_inner}{footer}");
                    let patched = edit::update_rows(&xml, &Value::Array(items), self.store, styles)?;
                    let inner = patched
                        .strip_prefix(&header)
                        .and_then(|v| v.strip_suffix(footer))
                        .ok_or_else(unsupported)?;
                    let hidden = if hide {
                        hidden_row(&header, inner, footer, target_new)?
                    } else {
                        inner.to_owned()
                    };
                    out.write_all(hidden.as_bytes())?;
                } else if self.store.solved_on(target_new).is_empty() {
                    out.write_all(shifted_inner.as_bytes())?;
                } else {
                    let xml = format!("{header}{shifted_inner}{footer}");
                    let filled = edit::solved_row(&xml, target_new, self.store, styles)?;
                    let inner = filled.strip_prefix(&header).and_then(|v| v.strip_suffix(footer));
                    out.write_all(inner.ok_or_else(unsupported)?.as_bytes())?;
                }
                last_emitted = target_new;
                row_xml.clear();
                target_orig = 0;
                target_new = 0;
            }
        }
        if !closed || !self.edits.is_empty() || skip_deleted {
            return Err(unsupported());
        }
        if changes_tail {
            let tail = std::str::from_utf8(&tail).map_err(|_| unsupported())?;
            let tail = rewrite_tail(&header, tail, &self.layout, self.store.name(), fills)?;
            out.write_all(tail.as_bytes())?;
        }
        Ok(())
    }
}
fn rows_for<'a>(store: &'a Store, changes: &Value, steps: &[Value]) -> Result<Rows<'a>> {
    let layout = store.excel.as_ref().ok_or_else(unsupported)?;
    let row_layout = RowLayout::from_steps(steps, store)?;
    let mut rows = Rows {
        store,
        edits: BTreeMap::new(),
        layout: row_layout,
    };
    if store
        .summary()
        .sheets
        .iter()
        .any(|s| s.name == store.name() && s.hidden)
    {
        return Err(unsupported());
    }
    let mut values = Vec::new();
    for e in changes.as_array().ok_or_else(unsupported)? {
        let r = e["row"].as_u64().ok_or_else(unsupported)? as usize;
        let c = e["column"].as_u64().ok_or_else(unsupported)? as usize;
        if r == 0 || r > store.rows() || c == 0 || c > store.columns() {
            return Err(unsupported());
        }
        if !e["kind"].is_null() {
            values.push((r, c));
        }
        rows.edits.entry(r).or_default().push(e.clone());
    }
    layout.check_writes(values)?;
    if rows.edits.is_empty() && !rows.has_layout() {
        return Err(unsupported());
    }
    Ok(rows)
}

#[cfg(test)]
pub(super) fn export(source: &Path, path: &Path, store: &Store, changes: &Value) -> Result<Value> {
    export_sheets(
        source,
        path,
        store,
        &[json!({"sheet":store.name(),"edits":changes,"steps":[]})],
        |_| Err(unsupported()),
    )
}

/// Whether rows of this sheet can move while the workbook is only read once. Other parts that name its cells would be
/// left behind, so a workbook that has any is not changed.
pub fn movable(source: &Path, store: &Store) -> Result<()> {
    let refused = || {
        FfError::invalid(
            "Rows can't be added or removed in this large workbook, because other parts of it use the cells of this sheet.",
        )
    };
    let sheet = store.excel.as_ref().ok_or_else(unsupported)?;
    if sheet.more || !sheet.formulas().all(edit::shifts) {
        return Err(refused());
    }
    // The name stands in front of its cells, perhaps in quotes. An apostrophe in it is written twice.
    let name = x(&store.source_name().replace('\'', "''"));
    let apostrophe = "(?:'|&apos;|&#39;)";
    let name = ["&apos;", "&#39;", "'"]
        .iter()
        .fold(name, |n, sign| n.replace(sign, "\u{1}"))
        .split('\u{1}')
        .map(regex::escape)
        .collect::<Vec<_>>()
        .join(apostrophe);
    // A reference over several sheets, such as Jan:Mar!A1, can go through this one without its name.
    // A cell comes after the sign, so a text such as "Ready!" and a reference that is already lost are none.
    let several = format!(
        r#"'[^'":<>&!]{{1,31}}:[^'":<>&!]{{1,31}}{apostrophe}!|(?:&apos;|&#39;)[^'":<>&!]{{1,31}}:[^'":<>&!]{{1,31}}{apostrophe}!|[\w.]:[\w.]+!"#
    );
    let named = regex::bytes::RegexBuilder::new(&format!(r"(?:(?:^|[^\w.]){name}{apostrophe}?!|{several})[\w$]"))
        .case_insensitive(true)
        .build()
        .map_err(|_| unsupported())?;
    let mut zip = ZipArchive::new(File::open(source)?).map_err(|_| unsupported())?;
    for i in 0..zip.len() {
        let part = zip.by_index(i).map_err(|_| unsupported())?;
        let name = part.name().map_err(|_| unsupported())?.to_lowercase();
        // The words of cells are kept apart, and what they say is no reference.
        if !name.starts_with("xl/")
            || !name.ends_with(".xml")
            || name == sheet.path.to_lowercase()
            || name.ends_with("sharedstrings.xml")
        {
            continue;
        }
        if says(part, &named)? {
            return Err(refused());
        }
    }
    Ok(())
}
/// Whether this is in a part, which is read in pieces that overlap. The name of a sheet has 31 letters at most.
fn says(mut part: impl Read, words: &regex::bytes::Regex) -> Result<bool> {
    const OVERLAP: usize = 1024;
    let mut buffer = vec![0; 256 << 10];
    let mut kept = 0;
    loop {
        let count = part.read(&mut buffer[kept..])?;
        if count == 0 {
            return Ok(false);
        }
        let end = kept + count;
        if words.is_match(&buffer[..end]) {
            return Ok(true);
        }
        let from = end.saturating_sub(OVERLAP);
        buffer.copy_within(from..end, 0);
        kept = end - from;
    }
}
/// Keep a single package writer and style table. Each additional sheet is
/// re-indexed only for its turn and released before loading the next one.
pub fn export_sheets(
    source: &Path,
    path: &Path,
    active: &Store,
    sheets: &[Value],
    mut load: impl FnMut(&str) -> Result<Store>,
) -> Result<Value> {
    if source == path || sheets.is_empty() || sheets.len() > 32 {
        return Err(unsupported());
    }
    let layout = active.excel.as_ref().ok_or_else(unsupported)?;
    let mut zip = ZipArchive::new(File::open(source)?).map_err(|_| unsupported())?;
    let mut names = HashSet::new();
    let mut expected = HashMap::new();
    for i in 0..zip.len() {
        let f = zip.by_index(i).map_err(|_| unsupported())?;
        let name = f.name().map_err(|_| unsupported())?.into_owned();
        if name.to_ascii_lowercase().contains("signature") {
            return Err(FfError::SignedDocument);
        }
        if !names.insert(name.to_lowercase()) {
            return Err(unsupported());
        }
        expected.insert(name, (f.size(), f.crc32()));
    }
    if small(&mut zip, "[Content_Types].xml")?
        .to_ascii_lowercase()
        .contains("digital-signature")
    {
        return Err(FfError::SignedDocument);
    }
    let main = edit::recalc(&small(&mut zip, &layout.workbook_path)?)?;
    let style_source = layout
        .style_path
        .as_deref()
        .map(|name| small(&mut zip, name))
        .transpose()?;
    let steps = sheets.iter().filter_map(|s| s["steps"].as_array()).flatten();
    let (style_source, mut fills) = match style_source {
        Some(src) => {
            let (src, fills) = edit::rule_fills(src, steps)?;
            (Some(src), fills.into_iter())
        }
        None => (None, vec![].into_iter()),
    };
    let mut bag = edit::styles::Bag::beside(&layout.workbook_path);
    if let Some(path) = &layout.bag_path {
        bag.path.clone_from(path);
        bag.old = Some(small(&mut zip, path)?);
    }
    let mut styles = edit::styles::Styles::new(style_source.as_deref())?.with(bag.old.as_deref());
    let file = BufWriter::new(File::create(path)?);
    let mut writer = ZipWriter::new(file);
    let options = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .compression_level(Some(1));
    let mut written = HashSet::new();
    let mut pending = 0usize;
    for patch in sheets {
        let name = patch["sheet"].as_str().ok_or_else(unsupported)?;
        let steps = patch["steps"].as_array().map(Vec::as_slice).unwrap_or(&[]);
        let loaded;
        let store = if name == active.name() {
            active
        } else {
            loaded = load(name)?;
            &loaded
        };
        let sheet = store.excel.as_ref().ok_or_else(unsupported)?;
        if store.name() != name
            || sheet.workbook_path != layout.workbook_path
            || sheet.style_path != layout.style_path
            || !written.insert(sheet.path.clone())
        {
            return Err(unsupported());
        }
        pending += usize::from(sheet.has_formulas());
        let mut rows = rows_for(store, &patch["edits"], steps)?;
        writer
            .start_file(sheet.path.as_str(), options)
            .map_err(|_| unsupported())?;
        {
            let mut sink = Digest {
                out: BufWriter::with_capacity(128 << 10, &mut writer),
                crc: crc32fast::Hasher::new(),
                len: 0,
            };
            rows.out(
                zip.by_name(&sheet.path).map_err(|_| unsupported())?,
                &mut sink,
                &mut styles,
                &mut fills,
            )?;
            sink.flush()?;
            expected.insert(sheet.path.clone(), (sink.len, sink.crc.finalize()));
        }
    }
    let mut extra = HashMap::from([(layout.workbook_path.clone(), main)]);
    let added = bag.old.is_none() && styles.additions().is_some();
    if let Some(text) = styles.additions() {
        let names = [
            bag.path.clone(),
            "[Content_Types].xml".into(),
            edit::attach::beside(&layout.workbook_path)?,
        ];
        let (kinds, rels) = (small(&mut zip, &names[1])?, small(&mut zip, &names[2])?);
        extra.extend(names.into_iter().zip(bag.parts(text, &kinds, &rels)?));
    }
    if let Some(xml) = styles.finish()? {
        extra.insert(layout.style_path.clone().ok_or_else(unsupported)?, xml);
    }
    for i in 0..zip.len() {
        let f = zip.by_index(i).map_err(|_| unsupported())?;
        let name = f.name().map_err(|_| unsupported())?.into_owned();
        if written.contains(&name) {
            continue;
        }
        if let Some(xml) = extra.remove(&name) {
            writer.start_file(&name, options).map_err(|_| unsupported())?;
            writer.write_all(xml.as_bytes())?;
            expected.insert(name, (xml.len() as u64, crc32fast::hash(xml.as_bytes())));
        } else {
            writer.raw_copy_file(f).map_err(|_| unsupported())?;
        }
    }
    if let Some(xml) = extra.remove(&bag.path).filter(|_| added) {
        writer.start_file(&bag.path, options).map_err(|_| unsupported())?;
        writer.write_all(xml.as_bytes())?;
        expected.insert(bag.path, (xml.len() as u64, crc32fast::hash(xml.as_bytes())));
    }
    if !extra.is_empty() {
        return Err(unsupported());
    }
    writer.finish().map_err(|_| unsupported())?.flush()?;
    let mut check = ZipArchive::new(File::open(path)?).map_err(|_| unsupported())?;
    for i in 0..check.len() {
        let mut f = check.by_index(i).map_err(|_| unsupported())?;
        let name = f.name().map_err(|_| unsupported())?;
        if expected.remove(name.as_ref()) != Some((f.size(), f.crc32())) {
            return Err(unsupported());
        }
        if std::io::copy(&mut f, &mut std::io::sink())? != f.size() {
            return Err(unsupported());
        }
    }
    if !expected.is_empty() {
        return Err(unsupported());
    }
    Ok(json!({"bytes":path.metadata()?.len(),"pending":pending}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    #[test]
    fn streamed_edits_respect_formula_ranges_anchored_on_other_rows() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("input.xlsx");
        let target = dir.path().join("copy.xlsx");
        for kind in ["array", "dataTable"] {
            let mut writer = ZipWriter::new(File::create(&source).unwrap());
            for (name, bytes) in super::super::save::parts() {
                writer.start_file(name, SimpleFileOptions::default()).unwrap();
                writer.write_all(bytes.as_bytes()).unwrap();
            }
            writer
                .start_file("xl/worksheets/sheet1.xml", SimpleFileOptions::default())
                .unwrap();
            write!(
                writer,
                r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>
                <row r="1"><c r="A1"><f t="{kind}" ref="A1:A2">123</f><v>123</v></c></row>
                <row r="2"><c r="A2"><v>123</v></c><c r="B2"><v>20</v></c></row>
                </sheetData></worksheet>"#
            )
            .unwrap();
            writer.finish().unwrap();
            let store = Store::open(File::open(&source).unwrap(), "input.xlsx", "", &Default::default()).unwrap();
            let child = json!([{"row":2,"column":1,"kind":"number","value":"7"}]);
            assert!(export(&source, &target, &store, &child).is_err(), "{kind}");
            assert!(edit::calculate_store(&store, &child).is_err(), "{kind}");
            let other = json!([{"row":2,"column":2,"kind":"number","value":"42"},
                {"row":2,"column":1,"style":{"bold":true}}]);
            export(&source, &target, &store, &other).unwrap();
            let copy = Store::open(File::open(&target).unwrap(), "copy.xlsx", "", &Default::default()).unwrap();
            assert_eq!(copy.raw(1, 0), "123");
            assert!(copy.looks()[copy.details(1, 0).look].bold);
            assert_eq!(copy.raw(1, 1), "42");
        }
    }
    #[test]
    fn streams_large_parts_and_preserves_every_other_row_and_opaque_part() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("input.xlsx");
        let target = dir.path().join("copy.xlsx");
        let mut writer = ZipWriter::new(File::create(&source).unwrap());
        for (name, bytes) in super::super::save::parts() {
            writer.start_file(name, SimpleFileOptions::default()).unwrap();
            writer.write_all(bytes.as_bytes()).unwrap();
        }
        writer
            .start_file("xl/drawings/opaque.bin", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"unchanged").unwrap();
        writer
            .start_file("xl/worksheets/sheet1.xml", SimpleFileOptions::default())
            .unwrap();
        let first = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Header</t></is></c></row>"#;
        let last = r#"<row r="3"><c r="A3"><v>5</v></c></row></sheetData></worksheet>"#;
        write!(writer, r#"{first}<row r="2"><c r="A2"><v>4</v></c></row>{last}"#).unwrap();
        writer.finish().unwrap();
        let store = Store::open(File::open(&source).unwrap(), "input.xlsx", "", &Default::default()).unwrap();
        let edits = json!([{"row":2,"column":1,"kind":"text","value":"00012","style":{"bold":true}}]);
        export(&source, &target, &store, &edits).unwrap();
        let mut result = ZipArchive::new(File::open(&target).unwrap()).unwrap();
        let xml = small(&mut result, "xl/worksheets/sheet1.xml").unwrap();
        assert!(xml.starts_with(first) && xml.ends_with(last));
        assert_eq!(small(&mut result, "xl/drawings/opaque.bin").unwrap(), "unchanged");
        let bytes = std::fs::read(&target).unwrap();
        let copy = Store::open(Cursor::new(bytes), "copy.xlsx", "", &Default::default()).unwrap();
        assert_eq!(copy.raw(1, 0), "00012");
        assert!(copy.looks()[copy.details(1, 0).look].bold);
    }
    #[test]
    fn streams_row_insert_and_delete_shifting_sum_formulas_and_reopens_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("input.xlsx");
        let inserted = dir.path().join("inserted.xlsx");
        let deleted = dir.path().join("deleted.xlsx");
        let mut writer = ZipWriter::new(File::create(&source).unwrap());
        for (name, bytes) in super::super::save::parts() {
            writer.start_file(name, SimpleFileOptions::default()).unwrap();
            writer.write_all(bytes.as_bytes()).unwrap();
        }
        writer
            .start_file("xl/worksheets/sheet1.xml", SimpleFileOptions::default())
            .unwrap();
        write!(
            writer,
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><dimension ref="A1:A4"/><sheetData><row r="1"><c r="A1"><v>10</v></c></row><row r="2"><c r="A2"><v>20</v></c></row><row r="3"><c r="A3"><v>30</v></c></row><row r="4"><c r="A4"><f>SUM(A1:A3)</f><v>60</v></c></row></sheetData><mergeCells count="1"><mergeCell ref="B2:C2"/></mergeCells></worksheet>"#
        )
        .unwrap();
        writer.finish().unwrap();

        let mut store = Store::open(File::open(&source).unwrap(), "input.xlsx", "", &Default::default()).unwrap();
        let insert_steps = vec![json!({"op":"insertRow","at":1})];
        store.apply_layout(&insert_steps).unwrap();
        assert_eq!(store.rows(), 5);
        assert_eq!(store.raw(0, 0), "");
        assert_eq!(store.raw(1, 0), "10");
        assert_eq!(store.details(4, 0).formula.as_deref(), Some("SUM(A2:A4)"));
        assert_eq!(store.merged(), &[[3, 2, 3, 3]]);

        export_sheets(
            &source,
            &inserted,
            &store,
            &[json!({"sheet":store.name(),"edits":[],"steps":insert_steps})],
            |_| Err(unsupported()),
        )
        .unwrap();
        let reopened = Store::open(File::open(&inserted).unwrap(), "inserted.xlsx", "", &Default::default()).unwrap();
        assert_eq!(reopened.raw(1, 0), "10");
        assert_eq!(reopened.raw(2, 0), "20");
        assert_eq!(reopened.raw(3, 0), "30");
        assert_eq!(reopened.details(4, 0).formula.as_deref(), Some("SUM(A2:A4)"));
        assert_eq!(reopened.merged(), &[[3, 2, 3, 3]]);

        // Now delete row 2 from the original file (inside SUM(A1:A3)).
        let mut store2 = Store::open(File::open(&source).unwrap(), "input.xlsx", "", &Default::default()).unwrap();
        let delete_steps = vec![json!({"op":"deleteRow","at":2})];
        store2.apply_layout(&delete_steps).unwrap();
        assert_eq!(store2.rows(), 3);
        assert_eq!(store2.raw(0, 0), "10");
        assert_eq!(store2.raw(1, 0), "30");
        assert_eq!(store2.details(2, 0).formula.as_deref(), Some("SUM(A1:A2)"));
        export_sheets(
            &source,
            &deleted,
            &store2,
            &[json!({"sheet":store2.name(),"edits":[],"steps":delete_steps})],
            |_| Err(unsupported()),
        )
        .unwrap();
        let reopened2 = Store::open(File::open(&deleted).unwrap(), "deleted.xlsx", "", &Default::default()).unwrap();
        assert_eq!(reopened2.raw(0, 0), "10");
        assert_eq!(reopened2.raw(1, 0), "30");
        assert_eq!(reopened2.details(2, 0).formula.as_deref(), Some("SUM(A1:A2)"));
    }
    #[test]
    fn new_parts_of_a_sheet_stand_in_the_order_that_excel_reads() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("input.xlsx");
        let target = dir.path().join("copy.xlsx");
        let mut writer = ZipWriter::new(File::create(&source).unwrap());
        for (name, bytes) in super::super::save::parts() {
            writer.start_file(name, SimpleFileOptions::default()).unwrap();
            writer.write_all(bytes.as_bytes()).unwrap();
        }
        let part = "xl/worksheets/sheet1.xml";
        writer.start_file(part, SimpleFileOptions::default()).unwrap();
        write!(
            writer,
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="1" width="12"/></cols><sheetData><row r="1"><c r="A1"><v>10</v></c><c r="C1"/></row><row r="3"><c r="A3"><v>11</v></c></row></sheetData><conditionalFormatting sqref="B1"><cfRule type="expression" priority="1"><formula>B1=9</formula></cfRule></conditionalFormatting><pageMargins left="1" right="1" top="1" bottom="1" header="0" footer="0"/></worksheet>"#
        )
        .unwrap();
        writer.finish().unwrap();
        let steps = vec![
            json!({"op":"freeze","rows":1,"columns":0}),
            json!({"op":"choiceList","firstRow":1,"lastRow":1,"firstColumn":3,"lastColumn":3,"values":["Yes"]}),
            json!({"op":"merge","firstRow":2,"lastRow":2,"firstColumn":1,"lastColumn":2}),
            json!({"op":"colourRule","firstRow":1,"lastRow":1,"firstColumn":1,"lastColumn":1,"kind":"less","value":"20","fill":"#ff0000"}),
        ];
        let mut store = Store::open(File::open(&source).unwrap(), "input.xlsx", "", &Default::default()).unwrap();
        store.apply_layout(&steps).unwrap();
        let sheets = [json!({"sheet":store.name(),"edits":[],"steps":steps})];
        export_sheets(&source, &target, &store, &sheets, |_| Err(unsupported())).unwrap();
        let xml = small(&mut ZipArchive::new(File::open(&target).unwrap()).unwrap(), part).unwrap();
        let doc = tree(&xml).unwrap();
        let names: Vec<_> = doc.root_element().children().map(|c| c.tag_name().name()).collect();
        assert_eq!(
            names,
            [
                "sheetViews",
                "sheetFormatPr",
                "cols",
                "sheetData",
                "mergeCells",
                "conditionalFormatting",
                "conditionalFormatting",
                "dataValidations",
                "pageMargins",
            ]
        );
    }
}
