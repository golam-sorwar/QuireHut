//! Change only the requested worksheet layout or sheet list. Relationships
//! attached to complex sheets are never detached or copied by approximation.
use super::*;
use crate::ooxml::REL;
use crate::workbook::aside::print_names;
use structure::Change;
const TYPES: &str = "[Content_Types].xml";
pub(super) const RELS: &str = "xl/_rels/workbook.xml.rels";
pub(super) const INDEX: &str = "xl/workbook.xml";

#[derive(Deserialize, Debug)]
#[serde(
    tag = "op",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Operation {
    ChoiceList {
        first_row: usize,
        last_row: usize,
        first_column: usize,
        last_column: usize,
        values: Vec<String>,
    },
    ColourRule {
        first_row: usize,
        last_row: usize,
        first_column: usize,
        last_column: usize,
        kind: String,
        #[serde(default)]
        value: String,
        /// The upper end, for values between two numbers.
        #[serde(default)]
        other: String,
        #[serde(default)]
        fill: String,
        /// From the smallest to the largest value.
        #[serde(default)]
        colours: Vec<String>,
    },
    DataCheck {
        first_row: usize,
        last_row: usize,
        first_column: usize,
        last_column: usize,
        kind: String,
        #[serde(default)]
        how: String,
        #[serde(default)]
        from: String,
        #[serde(default)]
        to: String,
        #[serde(default)]
        title: String,
        #[serde(default)]
        message: String,
        /// A colour for each word of a list, or nothing for a word without one.
        #[serde(default)]
        colours: Vec<String>,
    },
    /// Takes the colour rules and the checks of these cells away.
    ClearRules {
        first_row: usize,
        last_row: usize,
        first_column: usize,
        last_column: usize,
        /// "colours", "checks", or both when nothing is said.
        #[serde(default)]
        what: String,
    },
    /// Without cells the name goes.
    Name {
        name: String,
        #[serde(default)]
        area: Option<[usize; 4]>,
    },
    /// How wide columns are, in pixels, starting with this one.
    ColumnWidths {
        at: usize,
        widths: Vec<f64>,
    },
    PageSetup {
        page: Box<page::Page>,
    },
    Protect {
        on: bool,
    },
    /// Only the first cell is used. A block says where it goes when rows or columns move.
    Link {
        first_row: usize,
        last_row: usize,
        first_column: usize,
        last_column: usize,
        address: String,
    },
    Note {
        first_row: usize,
        last_row: usize,
        first_column: usize,
        last_column: usize,
        text: String,
    },
    /// Without a place and a look the chart goes.
    Chart {
        id: usize,
        #[serde(default)]
        place: Option<figure::Place>,
        #[serde(default)]
        look: Option<Box<figure::Figure>>,
    },
    /// Without a source it changes a picture of the file.
    Picture {
        id: usize,
        #[serde(default)]
        place: Option<picture::Frame>,
        #[serde(default)]
        text: Option<String>,
        #[serde(default)]
        gone: bool,
        #[serde(default)]
        source: Option<String>,
    },
    /// Makes a table of these cells. `shown` is what a person sees in its first row.
    Table {
        first_row: usize,
        last_row: usize,
        first_column: usize,
        last_column: usize,
        #[serde(default)]
        wish: tables::Wish,
        #[serde(default)]
        shown: Vec<String>,
    },
    /// Gives a table another name, look or place.
    ChangeTable {
        table: String,
        #[serde(default)]
        wish: tables::Wish,
        #[serde(default)]
        area: Option<[usize; 4]>,
        #[serde(default)]
        shown: Vec<String>,
    },
    /// Makes ordinary cells of a table.
    DropTable {
        table: String,
    },
    /// Without a view it only gets another name, and without a name as well the view goes.
    View {
        id: String,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        view: Option<Box<crate::workbook::views::View>>,
    },
    /// Whether formulas are calculated only when a person asks for it. It counts for the whole workbook.
    CalcMode {
        manual: bool,
    },
    /// Puts rows or columns into a group, or takes them out of one.
    Group {
        rows: bool,
        first: usize,
        last: usize,
        #[serde(default)]
        off: bool,
    },
    /// Folds a group away or shows it again.
    Fold {
        rows: bool,
        first: usize,
        last: usize,
        closed: bool,
    },
    Freeze {
        rows: usize,
        columns: usize,
    },
    HideRow {
        at: usize,
    },
    UnhideRow {
        #[serde(default)]
        at: Option<usize>,
    },
    HideColumn {
        at: usize,
    },
    UnhideColumn {
        #[serde(default)]
        at: Option<usize>,
    },
    Merge {
        first_row: usize,
        last_row: usize,
        first_column: usize,
        last_column: usize,
    },
    Unmerge {
        first_row: usize,
        last_row: usize,
        first_column: usize,
        last_column: usize,
    },
    Unfreeze,
    AddSheet {
        name: String,
    },
    RenameSheet {
        name: String,
    },
    CopySheet {
        name: String,
    },
    DeleteSheet,
    /// The sheet with this name. Without one it is the sheet that has the step.
    HideSheet {
        name: Option<String>,
    },
    ShowSheet {
        name: Option<String>,
    },
    MoveSheet {
        at: usize,
    },
    InsertRow {
        at: usize,
    },
    InsertColumn {
        at: usize,
    },
    DeleteRow {
        at: usize,
    },
    DeleteColumn {
        at: usize,
    },
    MoveRow {
        at: usize,
        to: usize,
    },
    MoveColumn {
        at: usize,
        to: usize,
    },
}
// Selections are made on the original grid. The writer patches a fresh
// revision after every step, so translate each selection through the exact
// same shifts as the worksheet. A move destination and freeze counts are
// absolute layout positions, not selections of source records.
fn rebase(actions: &mut [Operation]) -> Result<()> {
    use Operation::*;
    let mut shifts: Vec<Change> = Vec::new();
    let ambiguous = || {
        FfError::invalid(
        "An earlier change removed or split this selection. Undo that change or reopen the saved copy and select again."
    )
    };
    for action in actions {
        for &shift in &shifts {
            let follow = |n: &mut usize| -> Result<()> {
                *n = shift.remap(check(*n, shift.row)?)?.ok_or_else(ambiguous)?;
                Ok(())
            };
            match action {
                InsertRow { at } | DeleteRow { at } | MoveRow { at, .. } | HideRow { at } if shift.row => follow(at)?,
                UnhideRow { at: Some(at) } if shift.row => follow(at)?,
                InsertColumn { at } | DeleteColumn { at } | MoveColumn { at, .. } | HideColumn { at } if !shift.row => {
                    follow(at)?
                }
                UnhideColumn { at: Some(at) } if !shift.row => follow(at)?,
                Merge {
                    first_row,
                    last_row,
                    first_column,
                    last_column,
                }
                | Unmerge {
                    first_row,
                    last_row,
                    first_column,
                    last_column,
                }
                | ChoiceList {
                    first_row,
                    last_row,
                    first_column,
                    last_column,
                    ..
                }
                | Link {
                    first_row,
                    last_row,
                    first_column,
                    last_column,
                    ..
                }
                | Note {
                    first_row,
                    last_row,
                    first_column,
                    last_column,
                    ..
                }
                | ColourRule {
                    first_row,
                    last_row,
                    first_column,
                    last_column,
                    ..
                }
                | DataCheck {
                    first_row,
                    last_row,
                    first_column,
                    last_column,
                    ..
                }
                | ClearRules {
                    first_row,
                    last_row,
                    first_column,
                    last_column,
                    ..
                } => {
                    let (lo, hi) = if shift.row {
                        (first_row, last_row)
                    } else {
                        (first_column, last_column)
                    };
                    if *lo > *hi {
                        return Err(invalid());
                    }
                    let span = *hi - *lo;
                    // If one selected record moved, the resulting set may no
                    // longer be contiguous even when its endpoints did not move.
                    if span > 0 && shift.to.is_some() && (*lo..=*hi).contains(&shift.at) {
                        return Err(ambiguous());
                    }
                    follow(lo)?;
                    follow(hi)?;
                    if hi.checked_sub(*lo) != Some(span) {
                        return Err(ambiguous());
                    }
                }
                Group { rows, first, last, .. } | Fold { rows, first, last, .. } if *rows == shift.row => {
                    match shift.remap_range(*first, *last)? {
                        Some((a, b)) => (*first, *last) = (a, b),
                        None => return Err(ambiguous()),
                    }
                }
                Chart { .. }
                | Picture { .. }
                | Name { .. }
                | Table { .. }
                | ChangeTable { .. }
                | PageSetup { .. }
                | View { .. }
                | ColumnWidths { .. } => return Err(ambiguous()),
                _ => {}
            }
        }
        if let Some(shift) = movement(action)? {
            shifts.push(shift);
        }
    }
    Ok(())
}

pub(super) fn movement(op: &Operation) -> Result<Option<Change>> {
    use Operation::*;
    let (row, at, to, delete) = match *op {
        InsertRow { at } => (true, at, None, false),
        InsertColumn { at } => (false, at, None, false),
        DeleteRow { at } => (true, at, None, true),
        DeleteColumn { at } => (false, at, None, true),
        MoveRow { at, to } => (true, at, Some(to), false),
        MoveColumn { at, to } => (false, at, Some(to), false),
        _ => return Ok(None),
    };
    Ok(Some(Change {
        row,
        at: check(at, row)?,
        to: to.map(|n| check(n, row)).transpose()?,
        delete,
    }))
}

fn is_movement(op: &Operation) -> bool {
    use Operation::*;
    matches!(
        op,
        InsertRow { .. }
            | InsertColumn { .. }
            | DeleteRow { .. }
            | DeleteColumn { .. }
            | MoveRow { .. }
            | MoveColumn { .. }
    )
}
fn is_sheet(op: &Operation) -> bool {
    use Operation::*;
    matches!(
        op,
        AddSheet { .. }
            | CopySheet { .. }
            | RenameSheet { .. }
            | DeleteSheet
            | HideSheet { .. }
            | ShowSheet { .. }
            | MoveSheet { .. }
    )
}
/// Steps before the edits, which move cells, and steps after them. Changes to whole sheets come last, because edits
/// are listed under the name a sheet has in the file, and a copy of a sheet includes its edits.
pub(super) fn split_plan(plan: Plan) -> (Plan, Plan) {
    let mut first = Vec::new();
    let mut second = Vec::new();
    for (sheet, ops) in plan {
        let mut mv = Vec::new();
        let mut ov = Vec::new();
        for op in ops {
            // A sheet has to be open before its cells can change, and is closed after that.
            if matches!(op, Operation::Protect { on: false }) {
                mv.insert(0, op);
            } else if is_movement(&op) {
                mv.push(op);
            } else {
                ov.push(op);
            }
        }
        if !mv.is_empty() {
            first.push((sheet.clone(), mv));
        }
        ov.sort_by_key(is_sheet);
        if !ov.is_empty() {
            second.push((sheet, ov));
        }
    }
    (first, second)
}
type Plan = Vec<(String, Vec<Operation>)>;
/// The rows of a sheet that are hidden after these steps, or nothing when they hide and show none. The steps run on a
/// sheet with the same rows and no cells.
pub(super) fn hidden_rows(src: &str, steps: &[Operation]) -> Result<Option<HashSet<usize>>> {
    use Operation::*;
    let of_rows = |op: &&Operation| {
        matches!(
            op,
            HideRow { .. } | UnhideRow { .. } | Fold { rows: true, .. } | Group { rows: true, .. }
        )
    };
    if !steps.iter().any(|op| of_rows(&op)) || steps.iter().any(is_movement) {
        return Ok(None);
    }
    let doc = tree(src)?;
    let root = doc.root_element();
    let mut now = opening(src, root, &[])?;
    for part in root.children().filter(|c| c.is("sheetPr") || c.is("sheetFormatPr")) {
        now.push_str(&src[part.range()]);
    }
    now.push_str("<sheetData>");
    for row in root.kids("sheetData").flat_map(|d| d.kids("row")) {
        now.push_str(&opening(src, row, &[])?);
        now.push_str("</row>");
    }
    now.push_str("</sheetData></worksheet>");
    for step in steps.iter().filter(of_rows) {
        now = layout(&now, step, "")?.ok_or_else(unsupported)?.0;
    }
    let doc = tree(&now)?;
    let mut rows = HashSet::new();
    let mut at = 0;
    for row in doc.root_element().kids("sheetData").flat_map(|d| d.kids("row")) {
        at = row_number(row, at)?;
        if row.at("hidden").is_some_and(crate::builtin::pack::on) {
            rows.insert(at);
        }
    }
    Ok(Some(rows))
}
/// The cells of each sheet whose formulas changed with the layout.
type Rewritten = HashMap<String, HashSet<Coord>>;
/// The name a sheet ends up with, when these steps give it another one.
pub(super) fn new_name(steps: &[Operation]) -> Option<&str> {
    steps.iter().rev().find_map(|op| match op {
        Operation::RenameSheet { name } => Some(name.as_str()),
        _ => None,
    })
}
/// How many changes of the layout one copy can take. They are asked for while a person works, so nobody finds out
/// only when saving.
#[derive(Default)]
pub struct Count {
    small: usize,
    other: usize,
}
impl Count {
    pub fn add(&mut self, step: &Value) -> Result<()> {
        let (seen, most) = if matches!(step["op"].as_str(), Some("link" | "note" | "picture")) {
            (&mut self.small, 512)
        } else {
            (&mut self.other, 128)
        };
        *seen += 1;
        if *seen > most {
            return Err(FfError::invalid(
                "This copy has as many changes as it can take. Save it and open the saved copy to go on.",
            ));
        }
        Ok(())
    }
}
pub(super) fn plan(params: &Value, default: &str, live: bool) -> Result<Plan> {
    let mut list = Vec::new();
    let mut count = Count::default();
    for item in params["sheets"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_else(|| std::slice::from_ref(params))
    {
        if item["steps"].is_null() {
            continue;
        }
        let mut actions: Vec<Operation> = serde_json::from_value(item["steps"].clone()).map_err(|_| invalid())?;
        if actions.is_empty() {
            continue;
        }
        for step in item["steps"].as_array().into_iter().flatten() {
            count.add(step)?;
        }
        if actions.iter().any(|op| matches!(op, Operation::DeleteSheet))
            && (actions.len() > 1 || item["edits"].as_array().is_some_and(|a| !a.is_empty()))
        {
            return Err(invalid());
        }
        let name = if params["sheets"].is_array() {
            item["sheet"].as_str().ok_or_else(invalid)?
        } else {
            default
        };
        if !live {
            rebase(&mut actions)?;
        }
        list.push((name.to_owned(), actions));
    }
    Ok(list)
}

fn check(at: usize, row: bool) -> Result<usize> {
    if at == 0 || at > if row { 1048576 } else { 16384 } {
        return Err(invalid());
    }
    Ok(at)
}
fn freeze(src: &str, root: El, rows: usize, columns: usize) -> Result<String> {
    if rows >= 1048576 || columns >= 16384 {
        return Err(invalid());
    }
    let mut pane = String::new();
    if rows > 0 || columns > 0 {
        let first = address((rows + 1, columns + 1));
        let active = if rows == 0 {
            "topRight"
        } else if columns == 0 {
            "bottomLeft"
        } else {
            "bottomRight"
        };
        pane = format!(
            r#"<pane xSplit="{columns}" ySplit="{rows}" topLeftCell="{first}" activePane="{active}" state="frozen"/><selection pane="{active}" activeCell="{first}" sqref="{first}"/>"#
        );
    }
    let fresh = format!(r#"<sheetView workbookViewId="0">{pane}</sheetView>"#);
    if let Some(views) = root.kid("sheetViews") {
        if views.kids("sheetView").count() != 1 {
            return Err(unsupported());
        }
        let view = views.kid("sheetView").ok_or_else(unsupported)?;
        let mut content = opening(src, view, &[("topLeftCell", None)])? + &pane;
        for child in view.children().filter(|n| !n.is("pane") && !n.is("selection")) {
            content.push_str(&src[child.range()]);
        }
        content.push_str("</sheetView>");
        return patch(src, vec![(view.range(), content)]);
    }
    let at = root
        .children()
        .find(|c| c.is_element() && !c.is("sheetPr") && !c.is("dimension"))
        .ok_or_else(unsupported)?
        .range()
        .start;
    patch(src, vec![(at..at, format!("<sheetViews>{fresh}</sheetViews>"))])
}
fn hide_row(src: &str, root: El, at: usize) -> Result<String> {
    check(at, true)?;
    let data = root.kid("sheetData").ok_or_else(unsupported)?;
    let mut n = 0;
    let new = format!(r#"<row r="{at}" hidden="1"/>"#);
    for row in data.kids("row") {
        n = row_number(row, n)?;
        if n == at {
            let value = append_to(src, row, "", &[("hidden", Some("1".into()))])?;
            return patch(src, vec![(row.range(), value)]);
        }
        if n > at {
            let pos = row.range().start;
            return patch(src, vec![(pos..pos, new)]);
        }
    }
    patch(src, vec![(data.range(), append_to(src, data, &new, &[])?)])
}
fn set_col(src: &str, root: El, at: usize, set: &[(&str, &str)]) -> Result<String> {
    check(at, false)?;
    let said: String = set.iter().map(|(k, v)| format!(r#" {k}="{v}""#)).collect();
    let new = format!(r#"<col min="{at}" max="{at}"{said}/>"#);
    let Some(cols) = root.kid("cols") else {
        let pos = root.kid("sheetData").ok_or_else(unsupported)?.range().start;
        return patch(src, vec![(pos..pos, format!("<cols>{new}</cols>"))]);
    };
    if root.kids("cols").count() != 1 {
        return Err(unsupported());
    }
    let mut previous = 0;
    let mut updated = opening(src, cols, &[])?;
    let mut found = false;
    for col in cols.children().filter(|c| c.is_element()) {
        if !col.is("col") {
            return Err(unsupported());
        }
        let get = |key: &str| {
            col.at(key)
                .and_then(|s| s.parse::<usize>().ok())
                .ok_or_else(unsupported)
        };
        let (min, max) = (get("min")?, get("max")?);
        if min <= previous || max < min || max > 16384 {
            return Err(unsupported());
        }
        previous = max;
        if !found && at < min {
            updated.push_str(&new);
            found = true;
        }
        if (min..=max).contains(&at) {
            let span = |a: usize, b: usize, here: bool| {
                let mut attrs = vec![("min", Some(a.to_string())), ("max", Some(b.to_string()))];
                if here {
                    attrs.extend(set.iter().map(|&(k, v)| (k, Some(v.to_owned()))));
                }
                append_to(src, col, "", &attrs)
            };
            if min < at {
                updated.push_str(&span(min, at - 1, false)?)
            }
            updated.push_str(&span(at, at, true)?);
            if max > at {
                updated.push_str(&span(at + 1, max, false)?)
            }
            found = true;
        } else {
            updated.push_str(&src[col.range()])
        }
    }
    if !found {
        updated.push_str(&new)
    }
    updated.push_str("</cols>");
    patch(src, vec![(cols.range(), updated)])
}
fn merge(src: &str, root: El, start: Coord, end: Coord) -> Result<String> {
    let (a, b) = (check(start.0, true)?, check(start.1, false)?);
    let (c, d) = (check(end.0, true)?, check(end.1, false)?);
    if c < a || d < b || start == end || (c - a + 1).saturating_mul(d - b + 1) > 100000 {
        return Err(invalid());
    }
    let mut r = 0;
    for row in root.kid("sheetData").ok_or_else(unsupported)?.kids("row") {
        r = row_number(row, r)?;
        if r < a || r > c {
            continue;
        }
        let mut n = 0;
        for cell in row.kids("c") {
            n = column_number(cell, r, n)?;
            if (b..=d).contains(&n)
                && (r, n) != start
                && (cell.children().any(|ch| ch.is_element()) || cell.at("cm").is_some() || cell.at("vm").is_some())
            {
                return Err(FfError::invalid(
                    "Only the first cell of a merged range can contain a value. Move the other values first.",
                ));
            }
        }
    }
    let new = format!(r#"<mergeCell ref="{}:{}"/>"#, address(start), address(end));
    if let Some(merges) = root.kid("mergeCells") {
        let mut count = 1;
        for existing in merges.kids("mergeCell") {
            let [r, k, s, l] = existing
                .at("ref")
                .and_then(crate::builtin::xlsx::area)
                .ok_or_else(unsupported)?;
            if r < c && k < d && s + 1 >= a && l + 1 >= b {
                return Err(unsupported());
            }
            count += 1;
        }
        return patch(
            src,
            vec![(
                merges.range(),
                append_to(src, merges, &new, &[("count", Some(count.to_string()))])?,
            )],
        );
    }
    let at = merges_at(root)?;
    patch(
        src,
        vec![(at..at, format!(r#"<mergeCells count="1">{new}</mergeCells>"#))],
    )
}
/// Where the list of merged cells belongs in a sheet that has none.
fn merges_at(root: El) -> Result<usize> {
    let before = |c: &El| {
        matches!(
            c.tag_name().name(),
            "sheetData"
                | "sheetCalcPr"
                | "sheetProtection"
                | "protectedRanges"
                | "scenarios"
                | "autoFilter"
                | "sortState"
                | "dataConsolidate"
                | "customSheetViews"
        )
    };
    let parts = root.children().filter(|c| c.is_element()).filter(before);
    parts.map(|c| c.range().end).next_back().ok_or_else(unsupported)
}
/// Replaces the list of merged cells of a sheet, whose cells need not be there.
pub(crate) fn put_merges(src: &str, list: &str) -> Result<String> {
    let doc = tree(src)?;
    let root = doc.root_element();
    let at = match root.kid("mergeCells") {
        Some(old) => old.range(),
        None => merges_at(root).map(|at| at..at)?,
    };
    patch(src, vec![(at, list.to_owned())])
}
/// Adds the colours of these steps to the style sheet and says where each one is.
pub(crate) fn rule_fills<'a>(
    mut styles: String,
    steps: impl Iterator<Item = &'a Value>,
) -> Result<(String, Vec<usize>)> {
    let mut places = Vec::new();
    for step in steps.filter(|s| s["op"] == "colourRule") {
        let (next, at) = rules::differential(&styles, step["fill"].as_str().ok_or_else(invalid)?)?;
        styles = next;
        places.push(at);
    }
    Ok((styles, places))
}
/// Writes the dropdown lists and simple colour rules of a sheet, whose cells need not be there.
pub(crate) fn put_rules(src: &str, steps: &[Value], fills: &mut impl Iterator<Item = usize>) -> Result<String> {
    use Operation::*;
    let mut now = src.to_owned();
    for step in steps {
        now = match serde_json::from_value(step.clone()).map_err(|_| invalid())? {
            ChoiceList {
                first_row,
                last_row,
                first_column,
                last_column,
                values,
            } => {
                let range = rules::range((first_row, first_column), (last_row, last_column))?;
                rules::dropdown(&now, &range, &values)?
            }
            ColourRule {
                first_row,
                last_row,
                first_column,
                last_column,
                kind,
                value,
                other,
                ..
            } => {
                let range = rules::range((first_row, first_column), (last_row, last_column))?;
                let fill = fills.next().ok_or_else(unsupported)?;
                rules::colour(&now, &range, &kind, [&value, &other], fill)?
            }
            _ => return Err(unsupported()),
        };
    }
    Ok(now)
}
fn unhide_row(src: &str, root: El, at: Option<usize>) -> Result<String> {
    if let Some(n) = at {
        check(n, true)?;
    }
    let data = root.kid("sheetData").ok_or_else(unsupported)?;
    let mut changes = Vec::new();
    let mut n = 0;
    for row in data.kids("row") {
        n = row_number(row, n)?;
        if at.is_some_and(|target| target != n) {
            continue;
        }
        if row.at("hidden").is_some() {
            changes.push((row.range(), append_to(src, row, "", &[("hidden", None)])?));
        }
    }
    if changes.is_empty() {
        Ok(src.to_owned())
    } else {
        patch(src, changes)
    }
}
fn unhide_col(src: &str, root: El, at: Option<usize>) -> Result<String> {
    if let Some(n) = at {
        check(n, false)?;
    }
    let Some(cols) = root.kid("cols") else {
        return Ok(src.to_owned());
    };
    if root.kids("cols").count() != 1 {
        return Err(unsupported());
    }
    let mut previous = 0;
    let mut updated = opening(src, cols, &[])?;
    for col in cols.children().filter(|c| c.is_element()) {
        if !col.is("col") {
            return Err(unsupported());
        }
        let get = |key: &str| {
            col.at(key)
                .and_then(|s| s.parse::<usize>().ok())
                .ok_or_else(unsupported)
        };
        let (min, max) = (get("min")?, get("max")?);
        if min <= previous || max < min || max > 16384 {
            return Err(unsupported());
        }
        previous = max;
        if col.at("hidden").is_some() {
            if let Some(target) = at {
                if (min..=max).contains(&target) {
                    if min < target {
                        updated.push_str(&append_to(
                            src,
                            col,
                            "",
                            &[("min", Some(min.to_string())), ("max", Some((target - 1).to_string()))],
                        )?);
                    }
                    updated.push_str(&append_to(
                        src,
                        col,
                        "",
                        &[
                            ("min", Some(target.to_string())),
                            ("max", Some(target.to_string())),
                            ("hidden", None),
                        ],
                    )?);
                    if max > target {
                        updated.push_str(&append_to(
                            src,
                            col,
                            "",
                            &[("min", Some((target + 1).to_string())), ("max", Some(max.to_string()))],
                        )?);
                    }
                } else {
                    updated.push_str(&src[col.range()]);
                }
            } else {
                updated.push_str(&append_to(src, col, "", &[("hidden", None)])?);
            }
        } else {
            updated.push_str(&src[col.range()]);
        }
    }
    updated.push_str("</cols>");
    patch(src, vec![(cols.range(), updated)])
}
fn unmerge(src: &str, root: El, start: Coord, end: Coord) -> Result<String> {
    let (a, b) = (check(start.0, true)?, check(start.1, false)?);
    let (c, d) = (check(end.0, true)?, check(end.1, false)?);
    if c < a || d < b {
        return Err(invalid());
    }
    let Some(merges) = root.kid("mergeCells") else {
        return Ok(src.to_owned());
    };
    let mut kept = Vec::new();
    for existing in merges.kids("mergeCell") {
        let [r, k, s, l] = existing
            .at("ref")
            .and_then(crate::builtin::xlsx::area)
            .ok_or_else(unsupported)?;
        if !(r < c && s + 1 >= a && k < d && l + 1 >= b) {
            kept.push(&src[existing.range()]);
        }
    }
    if kept.is_empty() {
        patch(src, vec![(merges.range(), String::new())])
    } else {
        let count = kept.len();
        let body = kept.concat();
        let out = format!(
            r#"{}{body}</mergeCells>"#,
            opening(src, merges, &[("count", Some(count.to_string()))])?
        );
        patch(src, vec![(merges.range(), out)])
    }
}
fn layout(src: &str, op: &Operation, sheet: &str) -> Result<Option<(String, HashSet<Coord>)>> {
    use Operation::*;
    let d = tree(src)?;
    let root = d.root_element();
    if root.lookup_namespace_uri(None) != Some(NS) {
        return Err(unsupported());
    }
    // Names and the printed page can change on a protected sheet, as in Excel.
    if closed(root) && !matches!(op, Protect { .. } | PageSetup { .. } | Name { .. }) {
        return Err(protected());
    }
    let result = match *op {
        Freeze { rows, columns } => (freeze(src, root, rows, columns)?, HashSet::new()),
        Group { rows, first, last, off } => {
            let what = if off { levels::Do::Ungroup } else { levels::Do::Group };
            (levels::change(src, root, rows, first, last, &what)?, HashSet::new())
        }
        Fold {
            rows,
            first,
            last,
            closed,
        } => (
            levels::change(src, root, rows, first, last, &levels::Do::Fold(closed))?,
            HashSet::new(),
        ),
        Unfreeze => (freeze(src, root, 0, 0)?, HashSet::new()),
        HideRow { at } => (hide_row(src, root, at)?, HashSet::new()),
        UnhideRow { at } => (unhide_row(src, root, at)?, HashSet::new()),
        HideColumn { at } => (set_col(src, root, at, &[("hidden", "1")])?, HashSet::new()),
        UnhideColumn { at } => (unhide_col(src, root, at)?, HashSet::new()),
        Merge {
            first_row,
            last_row,
            first_column,
            last_column,
        } => (
            merge(src, root, (first_row, first_column), (last_row, last_column))?,
            HashSet::new(),
        ),
        Unmerge {
            first_row,
            last_row,
            first_column,
            last_column,
        } => (
            unmerge(src, root, (first_row, first_column), (last_row, last_column))?,
            HashSet::new(),
        ),
        _ => match movement(op)? {
            Some(change) => structure::shift(src, change, sheet)?,
            None => return Ok(None),
        },
    };
    Ok(Some(result))
}

struct Tab {
    source: String,
    name: String,
    xml: String,
    id: u32,
    rid: String,
    hidden: bool,
    index: usize,
}
fn available(name: &str, tabs: &[Tab]) -> Result<()> {
    if name.trim().is_empty()
        || name.trim() != name
        || name.encode_utf16().count() > 31
        || name.contains(['*', '?', ':', '/', '\\', '[', ']'])
        || name.chars().any(char::is_control)
        || name.starts_with('\'')
        || name.ends_with('\'')
        || name.eq_ignore_ascii_case("history")
        || tabs.iter().any(|t| t.name.to_lowercase() == name.to_lowercase())
    {
        return Err(FfError::invalid(
            "Choose a different sheet name of up to 31 characters.",
        ));
    }
    Ok(())
}
pub(super) fn part(book: &mut Book, changed: &HashMap<String, String>, path: &str) -> Result<String> {
    changed.get(path).cloned().map_or_else(|| read_text(book, path), Ok)
}
/// The part that holds the looks of this workbook.
fn styles_of(book: &Book) -> Result<String> {
    let mut parts = book.rels.values().filter(|r| !r.outside && r.kind == "styles");
    Ok(parts.next().ok_or_else(unsupported)?.target.clone())
}
pub(super) fn add_item(src: &str, element: &str) -> Result<String> {
    let d = tree(src)?;
    let root = d.root_element();
    patch(src, vec![(root.range(), append_to(src, root, element, &[])?)])
}
pub(super) fn remove_item(src: &str, key: &str, value: &str) -> Result<String> {
    let d = tree(src)?;
    let root = d.root_element();
    let mut found = root.children().filter(|n| n.is_element() && n.at(key) == Some(value));
    let item = found.next().ok_or_else(unsupported)?;
    if found.next().is_some() {
        return Err(unsupported());
    }
    patch(src, vec![(item.range(), String::new())])
}
/// Takes away the relations with these names, each of which is there once.
pub(super) fn unrelated(src: &str, ids: &[&str]) -> Result<String> {
    let doc = tree(src)?;
    let own = doc.root_element().children();
    let gone = own.filter(|n| n.at("Id").is_some_and(|id| ids.contains(&id)));
    let gone: Vec<_> = gone.map(|n| (n.range(), String::new())).collect();
    if gone.len() != ids.len() {
        return Err(unsupported());
    }
    patch(src, gone)
}
pub(super) fn refused(change: &str, has: &str) -> FfError {
    FfError::invalid(format!(
        "This sheet can't be {change} here, because the workbook has {has}. Nothing was changed. Use the program that made the workbook."
    ))
}
/// Refuses a change to the list of sheets when something else in the workbook may depend on it, and says what.
fn guard(
    book: &mut Book,
    changed: &HashMap<String, String>,
    files: &HashSet<String>,
    index: El,
    action: &Operation,
) -> Result<()> {
    let refuse = |has: &str| {
        let change = match action {
            Operation::MoveSheet { .. } => "moved",
            Operation::DeleteSheet => "deleted",
            _ => "changed this way",
        };
        refused(change, has)
    };
    if index
        .kid("definedNames")
        .is_some_and(|node| node.kid("definedName").is_some())
    {
        return Err(refuse("a named range or a print area"));
    }
    for (start, has) in [
        ("xl/charts/", "a chart"),
        ("xl/pivot", "a pivot table"),
        ("xl/tables/", "a table"),
        ("xl/calcchain.xml", "a saved order for its calculations"),
    ] {
        if files.iter().any(|s| s.starts_with(start)) {
            return Err(refuse(has));
        }
    }
    if files.iter().any(|s| s.ends_with(".bin")) {
        return Err(refuse("macros, printer settings or another part that can't be checked"));
    }
    let mut bytes = SIZE;
    for (_, path) in book.sheets.clone() {
        let text = part(book, changed, &path)?;
        bytes = bytes.checked_sub(text.len()).ok_or_else(large)?;
        if text.to_ascii_uppercase().contains("INDIRECT(") {
            return Err(refuse("a formula with INDIRECT"));
        }
        if text.contains('!') {
            let linked = tree(&text)?
                .descendants()
                .any(|n| n.is("f") && n.words().contains('!') || n.at("location").is_some_and(|s| s.contains('!')));
            return Err(refuse(if linked {
                "a formula or a link that may point to another sheet"
            } else {
                "an exclamation mark in a sheet, which may be a link to another sheet"
            }));
        }
    }
    Ok(())
}

pub(super) fn apply(
    book: &mut Book,
    changed: &mut HashMap<String, String>,
    plan: Plan,
) -> Result<(HashSet<String>, Rewritten)> {
    use Operation::*;
    let mut removed = HashSet::new();
    let mut rewritten = Rewritten::new();
    if plan.is_empty() {
        return Ok((removed, rewritten));
    }
    let mut files: HashSet<_> = book.pack.names().into_iter().map(|s| s.to_lowercase()).collect();
    let index = changed.get(INDEX).cloned().ok_or_else(unsupported)?;
    let doc = tree(&index)?;
    let root = doc.root_element();
    if root.lookup_namespace_uri(None) != Some(NS) {
        return Err(unsupported());
    }
    let group = root.kid("sheets").ok_or_else(unsupported)?;
    let mut tabs = Vec::new();
    for (i, node) in group.kids("sheet").enumerate() {
        let name = node.at("name").ok_or_else(unsupported)?.to_owned();
        let hidden = node.at("state").is_some_and(|v| v != "visible");
        tabs.push(Tab {
            source: name.clone(),
            name,
            xml: index[node.range()].to_owned(),
            id: node
                .at("sheetId")
                .and_then(|s| s.parse().ok())
                .ok_or_else(unsupported)?,
            rid: node.rel("id").ok_or_else(unsupported)?.to_owned(),
            hidden,
            index: i,
        });
    }
    if tabs.len() != book.sheets.len() {
        return Err(unsupported());
    }
    let mut next = tabs.iter().map(|t| t.id).max().ok_or_else(unsupported)?;
    let expand_links = plan.iter().flat_map(|(_, ops)| ops).all(|op| {
        !matches!(
            op,
            DeleteSheet | RenameSheet { .. } | MoveSheet { .. } | AddSheet { .. } | CopySheet { .. }
        )
    });
    let mut checked = false;
    let mut reorder = false;
    let mut defined: Vec<(String, String, bool, Option<String>)> = Vec::new();
    let mut calculated: Option<bool> = None;
    // Each sheet that was copied, its copy, and how many of the names above were there by then.
    let mut copied: Vec<(String, String, usize)> = Vec::new();
    let mut names = Vec::new();
    for node in root.kid("definedNames").into_iter().flat_map(|n| n.kids("definedName")) {
        names.push((node, node.words()));
    }
    let mut budget = 256usize << 20;
    for (sheet, actions) in plan {
        let path = book
            .sheets
            .iter()
            .find(|(s, _)| !s.hidden && s.name == sheet)
            .ok_or_else(missing)?
            .1
            .clone();
        let base = path.strip_prefix("xl/worksheets/").ok_or_else(unsupported)?;
        let related = files.contains(&format!("xl/worksheets/_rels/{}.rels", base.to_lowercase()));
        for action in actions {
            let src = part(book, changed, &path)?;
            budget = budget.checked_sub(src.len()).ok_or_else(large)?;
            let structure = matches!(
                action,
                InsertRow { .. }
                    | InsertColumn { .. }
                    | DeleteRow { .. }
                    | DeleteColumn { .. }
                    | MoveRow { .. }
                    | MoveColumn { .. }
            );
            if structure && expand_links {
                if files.iter().any(|s| {
                    // Only the usual kind of chart says where its cells are in a way that is known here.
                    s.contains("chartex") || s.starts_with("xl/pivot") || s.ends_with(".bin") || s == "xl/calcchain.xml"
                }) {
                    return Err(unsupported());
                }
                let change = movement(&action)?.ok_or_else(unsupported)?;
                figure::retarget(book, changed, &sheet, change)?;
                let index = changed.get(INDEX).ok_or_else(unsupported)?;
                if let Some((new, _)) = structure::linked(index, change, &sheet, false)? {
                    changed.insert(INDEX.into(), new);
                }
                for (other, target) in book.sheets.clone() {
                    if target == path {
                        continue;
                    }
                    let xml = part(book, changed, &target)?;
                    budget = budget.checked_sub(xml.len()).ok_or_else(large)?;
                    if let Some((new, coords)) = structure::linked(&xml, change, &sheet, other.hidden)? {
                        changed.insert(target, new);
                        if !coords.is_empty() {
                            rewritten.entry(other.name).or_default().extend(coords);
                        }
                    }
                }
            } else if !checked && (structure || matches!(action, DeleteSheet | MoveSheet { .. })) {
                guard(book, changed, &files, root, &action)?;
                checked = true;
            }
            if related && matches!(action, DeleteSheet | CopySheet { .. })
                || (related && (structure || matches!(action, Merge { .. })) && !attach::movable(book, changed, &path)?)
            {
                return Err(unsupported());
            }
            if let Merge {
                first_row,
                last_row,
                first_column,
                last_column,
            } = action
            {
                if tables::meets(book, changed, &path, [first_row, first_column, last_row, last_column])? {
                    return Err(FfError::invalid("The cells of a table can't be merged."));
                }
            }
            if let Some((result, coords)) = layout(&src, &action, &sheet)? {
                changed.insert(path.clone(), result);
                if let Some(ch) = movement(&action)? {
                    attach::shift(book, changed, &path, ch)?;
                    tables::shift(book, changed, (&sheet, &path), ch)?;
                    if let Some(existing) = rewritten.remove(&sheet) {
                        let mut remapped = HashSet::new();
                        for (r, c) in existing {
                            if ch.row {
                                if let Some(nr) = ch.remap(r)? {
                                    remapped.insert((nr, c));
                                }
                            } else if let Some(nc) = ch.remap(c)? {
                                remapped.insert((r, nc));
                            }
                        }
                        if !remapped.is_empty() {
                            rewritten.insert(sheet.clone(), remapped);
                        }
                    }
                }
                if !coords.is_empty() {
                    rewritten.entry(sheet.clone()).or_default().extend(coords);
                }
                continue;
            }
            match &action {
                Link {
                    first_row,
                    first_column,
                    address,
                    ..
                } => {
                    check(*first_row, true)?;
                    check(*first_column, false)?;
                    attach::link(book, changed, &path, (*first_row, *first_column), address)?;
                    continue;
                }
                Note {
                    first_row,
                    first_column,
                    text,
                    ..
                } => {
                    check(*first_row, true)?;
                    check(*first_column, false)?;
                    attach::note(book, changed, &path, (*first_row, *first_column), text)?;
                    continue;
                }
                Table {
                    first_row,
                    last_row,
                    first_column,
                    last_column,
                    wish,
                    shown,
                } => {
                    let area = [*first_row, *first_column, *last_row, *last_column];
                    tables::create(book, changed, &path, area, wish, shown)?;
                    files.insert("xl/tables/".into());
                    continue;
                }
                ChangeTable {
                    table,
                    wish,
                    area,
                    shown,
                } => {
                    tables::change(book, changed, &path, table, wish, *area, shown)?;
                    continue;
                }
                DropTable { table } => {
                    removed.extend(tables::remove(book, changed, &path, table)?);
                    continue;
                }
                Chart { id, place, look } => {
                    let gone = figure::put(book, changed, (&sheet, &path), *id, place.as_ref(), look.as_deref())?;
                    removed.extend(gone);
                    if look.is_some() {
                        files.insert("xl/charts/".into());
                    }
                    continue;
                }
                Picture {
                    id,
                    place,
                    text,
                    gone,
                    source,
                } => {
                    let wanted = picture::Wanted {
                        place: place.as_ref(),
                        text: text.as_deref(),
                        gone: *gone,
                        source: source.as_deref(),
                    };
                    removed.extend(picture::put(book, changed, &path, *id, &wanted)?);
                    continue;
                }
                View { id, name, view } => {
                    removed.extend(views::put(book, changed, &path, id, name.as_deref(), view.as_deref())?);
                    continue;
                }
                ChoiceList {
                    first_row,
                    last_row,
                    first_column,
                    last_column,
                    values,
                } => {
                    let range = rules::range((*first_row, *first_column), (*last_row, *last_column))?;
                    changed.insert(path.clone(), rules::dropdown(&src, &range, values)?);
                    continue;
                }
                ColourRule {
                    first_row,
                    last_row,
                    first_column,
                    last_column,
                    kind,
                    value,
                    other,
                    fill,
                    colours,
                } => {
                    let range = rules::range((*first_row, *first_column), (*last_row, *last_column))?;
                    if let Some(scale) = rules::scale(kind, fill, colours)? {
                        changed.insert(path.clone(), rules::graded(&src, &range, &scale)?);
                        continue;
                    }
                    let key = styles_of(book)?;
                    let (styles, id) = rules::differential(&part(book, changed, &key)?, fill)?;
                    changed.insert(key, styles);
                    changed.insert(path.clone(), rules::colour(&src, &range, kind, [value, other], id)?);
                    continue;
                }
                DataCheck {
                    first_row,
                    last_row,
                    first_column,
                    last_column,
                    kind,
                    how,
                    from,
                    to,
                    title,
                    message,
                    colours,
                } => {
                    let check = rules::Check {
                        kind,
                        how,
                        from,
                        to,
                        title,
                        message,
                    };
                    let range = rules::range((*first_row, *first_column), (*last_row, *last_column))?;
                    let (clean, before) = rules::plain_words(&src, &range)?;
                    let clean = rules::without(&clean, &range, false, true)?;
                    let mut looks: HashMap<(Option<usize>, &str), usize> = HashMap::new();
                    let mut words = vec![];
                    let listed = from.lines().map(str::trim).filter(|w| kind == "words" && !w.is_empty());
                    let colours = colours.iter().map(String::as_str).chain(std::iter::repeat(""));
                    for (word, colour) in listed.zip(colours) {
                        let old = before.get(&crate::workbook::aside::plain(word)).copied();
                        if let Some(look) = looks.get(&(old, colour)) {
                            words.push((word, *look));
                            continue;
                        }
                        let key = styles_of(book)?;
                        let styles = part(book, changed, &key)?;
                        // Bold letters and the like, which another program gave to the word, stay.
                        let kept = old.map(|old| rules::recoloured(&styles, old, colour)).transpose()?;
                        let (styles, id) = match kept.flatten() {
                            Some(made) => made,
                            None if colour.is_empty() => continue,
                            None => match looks.get(&(None, colour)) {
                                Some(look) => {
                                    words.push((word, *look));
                                    continue;
                                }
                                None => rules::differential(&styles, colour)?,
                            },
                        };
                        changed.insert(key, styles);
                        looks.insert((old, colour), id);
                        words.push((word, id));
                    }
                    let made = rules::checked(&clean, &range, &check, book.late)?;
                    changed.insert(path.clone(), rules::coloured(&made, &range, &words)?);
                    continue;
                }
                ClearRules {
                    first_row,
                    last_row,
                    first_column,
                    last_column,
                    what,
                } => {
                    let range = rules::range((*first_row, *first_column), (*last_row, *last_column))?;
                    let plain = match what.as_str() {
                        "checks" => rules::plain_words(&src, &range)?.0,
                        _ => src,
                    };
                    changed.insert(
                        path.clone(),
                        rules::without(&plain, &range, what != "checks", what != "colours")?,
                    );
                    continue;
                }
                Name { name, area } => {
                    page::name_checked(name)?;
                    if area.is_none() {
                        page::unused(book, changed, name)?;
                    }
                    let target = area
                        .map(|[a, b, c, d]| {
                            rules::range((a, b), (c, d))?;
                            Ok::<_, FfError>((page::fixed((a, b)), page::fixed((c, d))))
                        })
                        .transpose()?;
                    defined.push((
                        sheet.clone(),
                        name.clone(),
                        false,
                        target.map(|(a, b)| format!("{a}:{b}")),
                    ));
                    continue;
                }
                ColumnWidths { at, widths } => {
                    let mut next = src.to_string();
                    for (i, pixels) in widths.iter().enumerate() {
                        if !(8. ..=1800.).contains(pixels) {
                            return Err(invalid());
                        }
                        // Excel counts in digits of 7 points with 5 points beside them.
                        let digits = (((pixels - 5.) / 7.) * 256.).round() / 256.;
                        let doc = tree(&next)?;
                        let set = [("width", &*digits.to_string()), ("customWidth", "1")];
                        let done = set_col(&next, doc.root_element(), at + i, &set)?;
                        next = done;
                    }
                    changed.insert(path.clone(), next);
                    continue;
                }
                PageSetup { page } => {
                    let at = tabs.iter().find(|t| t.source == sheet).ok_or_else(unsupported)?.index;
                    let mut said = {
                        let doc = tree(changed.get(INDEX).ok_or_else(unsupported)?)?;
                        print_names(doc.root_element(), at)
                    };
                    // An earlier change of the page in the same plan counts as well.
                    for (_, name, _, target) in defined.iter().filter(|d| d.0 == sheet && d.2) {
                        said.retain(|s| s.0 != *name);
                        said.extend(target.clone().map(|t| (name.clone(), t)));
                    }
                    let (next, names) = page.put(&src, &said)?;
                    changed.insert(path.clone(), next);
                    for (name, target) in names {
                        defined.push((sheet.clone(), name.to_owned(), true, target));
                    }
                    continue;
                }
                CalcMode { manual } => {
                    calculated = Some(*manual);
                    continue;
                }
                Protect { on } => {
                    changed.insert(path.clone(), page::protect(&src, *on)?);
                    continue;
                }
                _ => {}
            }
            let pos = tabs.iter().position(|t| t.source == sheet).ok_or_else(unsupported)?;
            // Only a sheet that is shown can have steps, so a hidden one is shown by its name.
            let named = |tabs: &[Tab], name: Option<String>| match name {
                Some(name) => tabs.iter().position(|t| t.name == name).ok_or_else(missing),
                None => Ok(pos),
            };
            let copying = matches!(action, CopySheet { .. });
            match action {
                MoveSheet { at } => {
                    if at == 0 || at > tabs.len() {
                        return Err(invalid());
                    }
                    let tab = tabs.remove(pos);
                    tabs.insert(at - 1, tab);
                }
                RenameSheet { name } => {
                    available(&name, &tabs)?;
                    rename::carry(book, changed, &tabs[pos].name, &name)?;
                    for (_, value) in &mut names {
                        if let Some(next) = rename::formula(value, &tabs[pos].name, &name)? {
                            *value = next;
                        }
                    }
                    let original = group.kids("sheet").nth(tabs[pos].index).ok_or_else(unsupported)?;
                    tabs[pos].xml = append_to(&index, original, "", &[("name", Some(name.clone()))])?;
                    if let Some((info, _)) = book.sheets.iter_mut().find(|(s, _)| s.name == tabs[pos].name) {
                        info.name = name.clone();
                    }
                    tabs[pos].name = name;
                }
                HideSheet { name } => {
                    let pos = named(&tabs, name)?;
                    if tabs.iter().filter(|t| !t.hidden).count() < 2 {
                        return Err(FfError::invalid("Keep at least one visible sheet."));
                    }
                    let original = group.kids("sheet").nth(tabs[pos].index).ok_or_else(unsupported)?;
                    tabs[pos].xml = append_to(&index, original, "", &[("state", Some("hidden".into()))])?;
                    if let Some((info, _)) = book.sheets.iter_mut().find(|(s, _)| s.name == tabs[pos].name) {
                        info.hidden = true;
                    }
                    tabs[pos].hidden = true;
                }
                ShowSheet { name } => {
                    let pos = named(&tabs, name)?;
                    let original = group.kids("sheet").nth(tabs[pos].index).ok_or_else(unsupported)?;
                    tabs[pos].xml = append_to(&index, original, "", &[("state", None)])?;
                    if let Some((info, _)) = book.sheets.iter_mut().find(|(s, _)| s.name == tabs[pos].name) {
                        info.hidden = false;
                    }
                    tabs[pos].hidden = false;
                }
                DeleteSheet => {
                    if tabs.iter().filter(|t| !t.hidden).count() < 2 || src.contains("t=\"s\"") || src.contains("t='s'")
                    {
                        return Err(unsupported());
                    }
                    let tab = tabs.remove(pos);
                    book.sheets.retain(|(_, p)| p != &path);
                    changed.insert(RELS.into(), remove_item(&part(book, changed, RELS)?, "Id", &tab.rid)?);
                    changed.insert(
                        TYPES.into(),
                        remove_item(&part(book, changed, TYPES)?, "PartName", &format!("/{path}"))?,
                    );
                    changed.remove(&path);
                    removed.insert(path.clone());
                }
                AddSheet { name } | CopySheet { name } => {
                    available(&name, &tabs)?;

                    let xml = if copying {
                        let d = tree(&src)?;
                        if d.descendants().any(|n| {
                            n.is_element()
                                && (n.at("codeName").is_some()
                                    || n.rel("id").is_some()
                                    || n.at("tabSelected").is_some_and(crate::builtin::pack::on))
                        }) {
                            return Err(unsupported());
                        }
                        copied.push((sheet.clone(), name.clone(), defined.len()));
                        src
                    } else {
                        // The same empty grid as in a new workbook, so there are cells to write in.
                        save::blank_sheet()
                    };
                    let mut rels = part(book, changed, RELS)?;
                    let (part_name, rid) = loop {
                        next = next.checked_add(1).filter(|v| *v <= 65534).ok_or_else(large)?;
                        let p = format!("xl/worksheets/sheet{next}.xml");
                        let rid = format!("rSheet{next}");
                        if !files.contains(&p) && !rels.contains(&rid) {
                            break (p, rid);
                        }
                    };
                    let rel = format!(
                        r#"<Relationship Id="{rid}" Type="{REL}/worksheet" Target="worksheets/sheet{next}.xml"/>"#
                    );
                    rels = add_item(&rels, &rel)?;
                    changed.insert(RELS.into(), rels);
                    let over = format!(
                        r#"<Override PartName="/{part_name}" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#
                    );
                    changed.insert(TYPES.into(), add_item(&part(book, changed, TYPES)?, &over)?);
                    files.insert(part_name.clone());
                    changed.insert(part_name.clone(), xml);
                    let xml = format!(
                        r#"<sheet xmlns:r="{REL}" name="{}" sheetId="{next}" r:id="{rid}"/>"#,
                        x(&name)
                    );
                    book.sheets.push((
                        ff_core::SheetInfo {
                            name: name.clone(),
                            rows: 0,
                            columns: 0,
                            hidden: false,
                        },
                        part_name,
                    ));
                    tabs.push(Tab {
                        source: String::new(),
                        name,
                        xml,
                        id: next,
                        rid,
                        hidden: false,
                        index: usize::MAX,
                    });
                }
                _ => return Err(invalid()),
            }
            reorder = true;
        }
    }
    let titles: HashMap<String, String> = tabs.iter().map(|t| (t.source.clone(), t.name.clone())).collect();
    if reorder {
        // Other steps may have changed the index since it was read, so only what these steps did is written into it.
        let index = changed.get(INDEX).cloned().ok_or_else(unsupported)?;
        let doc = tree(&index)?;
        let root = doc.root_element();
        let group = root.kid("sheets").ok_or_else(unsupported)?;
        let mut changes = Vec::new();
        if let Some(views) = root.kid("bookViews") {
            for view in views.kids("workbookView") {
                let mut attrs = Vec::new();
                for key in ["activeTab", "firstSheet"] {
                    let old = view
                        .at(key)
                        .unwrap_or("0")
                        .parse::<usize>()
                        .map_err(|_| unsupported())?;
                    let new = tabs
                        .iter()
                        .position(|t| t.index == old)
                        .or_else(|| tabs.iter().position(|t| !t.hidden))
                        .ok_or_else(unsupported)?;
                    if old != new {
                        attrs.push((key, Some(new.to_string())))
                    }
                }
                if !attrs.is_empty() {
                    changes.push((view.range(), append_to(&index, view, "", &attrs)?))
                }
            }
        }
        let mut renamed: HashMap<_, Vec<_>> = HashMap::new();
        for (node, value) in names {
            if value != node.words() {
                let key = (node.at("name"), node.at("localSheetId"));
                renamed.entry(key).or_default().push((node.words(), value));
            }
        }
        for node in root.kid("definedNames").into_iter().flat_map(|n| n.kids("definedName")) {
            // One that is no longer there went with what it belonged to.
            let key = (node.at("name"), node.at("localSheetId"));
            if let Some(own) = renamed.get(&key) {
                let words = node.words();
                let (_, value) = own
                    .iter()
                    .find(|(before, _)| *before == words)
                    .ok_or_else(unsupported)?;
                changes.push((rename::text_range(&index, node)?, rename::text(value)));
            }
        }
        let mut listed = opening(&index, group, &[])?;
        for tab in tabs {
            listed.push_str(&tab.xml)
        }
        listed.push_str("</sheets>");
        changes.push((group.range(), listed));
        changed.insert(INDEX.into(), patch(&index, changes)?);
    }
    let mut ready = 0;
    let ends = copied.iter().map(|(from, to, at)| (*at, Some((from, to))));
    for (end, copy) in ends.chain([(defined.len(), None)]) {
        let list: Vec<_> = defined[std::mem::replace(&mut ready, end)..end]
            .iter()
            .cloned()
            .filter_map(|(sheet, name, local, target)| {
                let title = titles.get(&sheet)?;
                let quoted = page::quoted(title);
                let target = target.map(|t| match local {
                    true => t.replace("''!", &format!("{quoted}!")),
                    false => format!("{quoted}!{t}"),
                });
                let sheet = local.then(|| title.clone());
                Some(page::Name { name, sheet, target })
            })
            .collect();
        if !list.is_empty() {
            let index = changed.get(INDEX).ok_or_else(unsupported)?;
            changed.insert(INDEX.into(), page::define(index, &list)?);
        }
        if let Some((from, to)) = copy {
            let from = titles.get(from).ok_or_else(unsupported)?;
            let index = changed.get(INDEX).ok_or_else(unsupported)?;
            if let Some(next) = page::copy_names(index, from, to)? {
                changed.insert(INDEX.into(), next);
            }
        }
    }
    if let Some(manual) = calculated {
        let index = changed.get(INDEX).ok_or_else(unsupported)?;
        let doc = tree(index)?;
        let calc = doc.root_element().kid("calcPr").ok_or_else(unsupported)?;
        let mode = if manual { "manual" } else { "auto" };
        let next = append_to(index, calc, "", &[("calcMode", Some(mode.into()))])?;
        let next = patch(index, vec![(calc.range(), next)])?;
        changed.insert(INDEX.into(), next);
    }
    Ok((removed, rewritten))
}
