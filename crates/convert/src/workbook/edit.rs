//! Small, sparse edits. Only the addressed worksheet, calculation settings and
//! explicitly requested styles may change. The broker owns any publication.
use super::{column_number, delimited, formula, missing, row_number, save, Book};
use crate::{
    builtin::pack::{tree, El, Step},
    ooxml::{column, package, x},
};
use ff_core::{DataImportOptions, FfError, Result, SheetKind};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::File,
    io::{Cursor, Read, Write},
    path::Path,
};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};
pub(crate) mod attach;
pub use attach::checked as link_checked;
pub use metadata::Count as StepCount;
pub(crate) use metadata::{put_merges, put_rules, rule_fills};
mod calculate;
mod chart;
mod figure;
mod levels;
pub use chart::chart;
pub(crate) use figure::listed as charts_of;
pub use figure::{chart_checked, Figure, POINTS, SERIES};
mod metadata;
mod page;
pub use page::name_checked;
mod picture;
pub(crate) use picture::pictures_of;
pub use picture::{units, Frame, How, Media, MOST as PICTURES, WORDS};
mod rename;
pub use rename::rename_sheets;
mod rules;
pub(crate) mod shared;
mod slicers;
mod structure;
pub(super) use calculate::missing_results;
use calculate::Data;
pub(crate) use structure::{
    references, shift_break, shift_cf, shift_condition, shift_formula_changes, shift_rect, shift_validations, shifts,
    Change,
};
#[cfg(test)]
mod advanced_tests;
#[cfg(test)]
mod excel_tests;
#[cfg(test)]
mod foreign_tests;
#[cfg(test)]
mod picture_tests;
#[cfg(test)]
mod results_tests;
#[cfg(test)]
mod rules_tests;
mod statistics;
pub(crate) mod styles;
mod tables;
#[cfg(test)]
mod tables_tests;
#[cfg(test)]
mod tests;
mod views;
#[cfg(test)]
mod views_tests;
pub(super) use calculate::has_parts;
type Coord = (usize, usize);
type Entries = BTreeMap<Coord, Value>;
/// How often formulas that fill cells on several sheets are calculated for each other.
const FILLS: usize = 4;
/// A sheet with its edits and the results expected in the saved copy.
type SavedSheet = (String, BTreeMap<Coord, Edit>, HashMap<Coord, Data>);
const NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const SIZE: usize = 32 << 20;
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
struct Edit {
    row: usize,
    column: usize,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    value: String,
    #[serde(default)]
    style: Option<styles::Style>,
    /// The kind and the value that a cell had in an earlier workbook. Only a cell that is put back may take the place
    /// of a formula, and a formula that can't be calculated here keeps this result until Excel does it.
    #[serde(default)]
    earlier: Option<(String, String)>,
    #[serde(skip)]
    spill: Option<Coord>,
}
fn invalid() -> FfError {
    FfError::invalid("Check the selected cells, numbers and formatting.")
}
fn unsupported() -> FfError {
    FfError::invalid("This workbook has protected or unsupported parts. Keep the original and export a table instead.")
}
/// Whether the sheet is protected now. What it allows can stay in the file while the protection is off.
fn closed(root: El) -> bool {
    let sheet = root.kid("sheetProtection").and_then(|p| p.at("sheet"));
    sheet.is_some_and(crate::builtin::pack::on)
}
pub fn protected() -> FfError {
    FfError::invalid("This sheet is protected. Turn off its protection in the Data menu to change it.")
}
fn large() -> FfError {
    FfError::invalid("Choose a smaller workbook or change fewer cells at once.")
}
fn address((r, c): Coord) -> String {
    format!("{}{r}", column(c - 1))
}
fn escaped(s: &str) -> Result<String> {
    let mut buf = vec![];
    save::escape(&mut buf, s)?;
    String::from_utf8(buf).map_err(|_| invalid())
}
fn inline(s: &str) -> Result<String> {
    Ok(format!(r#"<is><t xml:space="preserve">{}</t></is>"#, escaped(s)?))
}
fn from_text(bytes: &[u8], kind: &str, opt: &DataImportOptions) -> Result<Vec<u8>> {
    let data = delimited(bytes, kind, opt)?.sheet("Data", opt)?;
    let mut xml = format!(r#"<worksheet xmlns="{NS}"><sheetData>"#);
    for row in data.rows {
        if row.row > 1_048_576 {
            return Err(large());
        }
        xml.push_str(&format!(r#"<row r="{}">"#, row.row));
        for cell in row.cells {
            if cell.column > 16384 {
                return Err(large());
            }
            let at = address((row.row, cell.column));
            if let (SheetKind::Number, Ok(n)) = (cell.kind, formula::number(&cell.raw)) {
                xml.push_str(&format!(r#"<c r="{at}"><v>{n}</v></c>"#));
            } else {
                xml.push_str(&format!(r#"<c r="{at}" t="inlineStr">{}</c>"#, inline(&cell.raw)?));
            }
        }
        xml.push_str("</row>");
        if xml.len() > SIZE {
            return Err(large());
        }
    }
    xml.push_str("</sheetData></worksheet>");
    let mut parts: Vec<_> = save::parts()
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.into_bytes()))
        .collect();
    parts.push(("xl/worksheets/sheet1.xml".into(), xml.into_bytes()));
    package(&parts)
}
/// Apply ordered, non-overlapping replacements against the original offsets.
fn patch(src: &str, mut changes: Vec<(std::ops::Range<usize>, String)>) -> Result<String> {
    changes.sort_by_key(|(r, _)| (r.start, r.end));
    let (mut result, mut at) = (String::new(), 0);
    for (r, value) in changes {
        result.push_str(src.get(at..r.start).ok_or_else(unsupported)?);
        result.push_str(&value);
        at = r.end;
        if result.len() > SIZE {
            return Err(large());
        }
    }
    result.push_str(src.get(at..).ok_or_else(unsupported)?);
    if result.len() > SIZE {
        return Err(large());
    }
    Ok(result)
}
fn opening(src: &str, node: El, attrs: &[(&str, Option<String>)]) -> Result<String> {
    let raw = &src[node.range()];
    let tag = raw.split_once('>').ok_or_else(unsupported)?.0;
    if tag.split_ascii_whitespace().next().is_some_and(|s| s.contains(':')) {
        return Err(unsupported());
    }
    let mut changes = vec![];
    let mut insert = String::new();
    for (name, value) in attrs {
        if let Some(a) = node.attribute_node(*name) {
            let at = node.range().start;
            changes.push((a.range().start - at..a.range().end - at, String::new()));
        }
        if let Some(v) = value {
            insert.push_str(&format!(r#" {name}="{}""#, x(v)))
        }
    }
    let retained = patch(tag.trim_end_matches('/'), changes)?;
    Ok(format!("{}{}>", retained.trim_end(), insert))
}
fn inside<'a>(src: &'a str, node: El) -> Result<&'a str> {
    let raw = &src[node.range()];
    if raw.ends_with("/>") {
        return Ok("");
    }
    raw.split_once('>')
        .and_then(|(_, s)| s.rsplit_once("</"))
        .map(|(s, _)| s)
        .ok_or_else(unsupported)
}
fn append_to(src: &str, node: El, extra: &str, attrs: &[(&str, Option<String>)]) -> Result<String> {
    Ok(format!(
        "{}{}{extra}</{}>",
        opening(src, node, attrs)?,
        inside(src, node)?,
        node.tag_name().name()
    ))
}
fn cell_xml(src: &str, old: Option<El>, e: &Edit, value: Option<&Data>, looks: &mut styles::Styles) -> Result<String> {
    let mut attrs = vec![("r", Some(address((e.row, e.column))))];
    if let Some(style) = &e.style {
        let base = old
            .and_then(|c| c.at("s"))
            .unwrap_or("0")
            .parse()
            .map_err(|_| invalid())?;
        attrs.push(("s", Some(looks.add(base, style)?.to_string())));
    }
    let body = if let Some(kind) = e.kind.as_deref() {
        // The formula of an array or of a shared group belongs to other cells too.
        let alone = |f: El| f.at("ref").is_none() && matches!(f.at("t"), None | Some("normal" | "shared"));
        if old.is_some_and(|c| {
            c.kid("f").is_some_and(|f| e.earlier.is_none() || !alone(f))
                || c.kid("extLst").is_some()
                || c.at("cm").is_some()
                || c.at("vm").is_some()
        }) {
            return Err(FfError::invalid(
                "An existing formula or linked cell is protected. Choose another cell.",
            ));
        }
        attrs.push((
            "t",
            match kind {
                "text" => Some("inlineStr".to_owned()),
                "boolean" => Some("b".into()),
                "date" => Some("d".into()),
                "error" => Some("e".into()),
                "formula" => value.and_then(Data::xlsx_type),
                _ => None,
            },
        ));
        match kind {
            "text" => inline(&e.value)?,
            "clear" => String::new(),
            "number" => format!("<v>{}</v>", formula::number(&e.value)?),
            "boolean" => format!("<v>{}</v>", Data::raw("boolean", &e.value, false)?.cache()?),
            "date" => format!("<v>{}</v>", x(&e.value)),
            "error" => format!("<v>{}</v>", Data::raw("error", &e.value, false)?.cache()?),
            "formula" => {
                let attrs = e
                    .spill
                    .map(|end| format!(r#" t="array" ref="{}:{}""#, address((e.row, e.column)), address(end)))
                    .unwrap_or_default();
                format!(
                    "<f{attrs}>{}</f><v>{}</v>",
                    x(&excel_formula(e.value.trim().strip_prefix('=').ok_or_else(invalid)?)),
                    value.ok_or_else(invalid)?.cache()?
                )
            }
            _ => return Err(invalid()),
        }
    } else if let Some(c) = old {
        let inner = inside(src, c)?;
        let place = c.kid("v").map(|v| v.range());
        // A formula without a result gets one right behind it.
        let place = place.or_else(|| c.kid("f").map(|f| f.range().end..f.range().end));
        if let (Some(span), Some(n)) = (place, value) {
            let at = c.range().start + src[c.range()].find('>').ok_or_else(unsupported)? + 1;
            attrs.push(("t", n.xlsx_type()));
            patch(
                inner,
                vec![(span.start - at..span.end - at, format!("<v>{}</v>", n.cache()?))],
            )?
        } else {
            inner.to_owned()
        }
    } else {
        String::new()
    };
    let start = if let Some(c) = old {
        opening(src, c, &attrs)?
    } else {
        let mut start = String::from("<c");
        for (k, v) in attrs {
            if let Some(s) = v {
                start.push_str(&format!(r#" {k}="{s}""#));
            }
        }
        start.push('>');
        start
    };
    Ok(format!("{start}{body}</c>"))
}
fn update_sheet(
    src: &str,
    edits: &BTreeMap<Coord, Edit>,
    results: &HashMap<Coord, Data>,
    styles: &mut styles::Styles,
) -> Result<String> {
    let doc = tree(src)?;
    let root = doc.root_element();
    let data = root.kid("sheetData").ok_or_else(unsupported)?;
    if root.tag_name().namespace() != Some(NS) || data.lookup_namespace_uri(None) != Some(NS) {
        return Err(unsupported());
    }
    let locked = closed(root);
    // A caller can supply physical coordinates even when the grid omits
    // hidden or merged cells. Check every target against the original XML.
    let mut checks = 2_000_000usize;
    for cell in root.kids("mergeCells").flat_map(|group| group.kids("mergeCell")) {
        let [r, c, b, d] = cell
            .at("ref")
            .and_then(crate::builtin::xlsx::area)
            .ok_or_else(unsupported)?;
        for (&(_, column), _) in edits.range((r + 1, c + 1)..=(b + 1, d + 1)) {
            checks = checks.checked_sub(1).ok_or_else(large)?;
            if column > c && column <= d + 1 {
                return Err(unsupported());
            }
        }
    }
    for f in data
        .descendants()
        .filter(|n| n.is("f") && matches!(n.at("t"), Some("array" | "dataTable")))
    {
        let [r, c, b, d] = f
            .at("ref")
            .and_then(crate::builtin::xlsx::area)
            .ok_or_else(unsupported)?;
        for (&(_, column), e) in edits.range((r + 1, c + 1)..=(b + 1, d + 1)) {
            checks = checks.checked_sub(1).ok_or_else(large)?;
            if column > c && column <= d + 1 && e.kind.is_some() {
                return Err(unsupported());
            }
        }
    }
    let columns: std::collections::BTreeSet<_> = edits.keys().map(|&(_, c)| c).collect();
    for col in root.kids("cols").flat_map(|group| group.kids("col")) {
        if col.at("hidden").is_some_and(crate::builtin::pack::on) || col.number("width") == Some(0.) {
            let from = col
                .at("min")
                .and_then(|s| s.parse::<usize>().ok())
                .ok_or_else(unsupported)?;
            let to = col
                .at("max")
                .and_then(|s| s.parse::<usize>().ok())
                .ok_or_else(unsupported)?;
            if from > to || columns.range(from..=to).next().is_some() {
                return Err(unsupported());
            }
        }
    }
    let mut rows = BTreeMap::new();
    let mut row = 0;
    for r in data.kids("row") {
        row = row_number(r, row)?;
        rows.insert(row, r);
    }
    let mut groups = BTreeMap::<usize, Vec<&Edit>>::new();
    for e in edits.values() {
        groups.entry(e.row).or_default().push(e);
    }
    let mut changes = Vec::new();
    let mut added = String::new();
    for (n, items) in groups {
        if let Some(r) = rows.get(&n).copied() {
            if r.at("hidden").is_some_and(crate::builtin::pack::on) || r.number("ht") == Some(0.) {
                return Err(unsupported());
            }
            let mut cells = BTreeMap::new();
            let mut col = 0;
            for c in r.kids("c") {
                col = column_number(c, n, col)?;
                cells.insert(col, c);
            }
            let mut fill = String::new();
            for e in items {
                let c = cells.get(&e.column).copied();
                if locked {
                    let style = c
                        .and_then(|c| c.at("s"))
                        .unwrap_or("0")
                        .parse()
                        .map_err(|_| invalid())?;
                    if e.style.is_some() || !styles.unlocked(style) {
                        return Err(protected());
                    }
                }
                let text = cell_xml(src, c, e, results.get(&(n, e.column)), styles)?;
                if let Some(node) = c {
                    changes.push((node.range(), text));
                } else if let Some((_, next)) = cells.range(e.column..).next() {
                    let at = next.range().start;
                    changes.push((at..at, text));
                } else {
                    fill.push_str(&text)
                }
            }
            if !fill.is_empty() {
                let raw = &src[r.range()];
                if raw.ends_with("/>") {
                    changes.push((r.range(), append_to(src, r, &fill, &[])?));
                } else {
                    let at = r
                        .kid("extLst")
                        .map(|v| v.range().start)
                        .unwrap_or(r.range().start + raw.rfind("</").ok_or_else(unsupported)?);
                    changes.push((at..at, fill));
                }
            }
        } else {
            if locked {
                return Err(protected());
            }
            let mut line = format!(r#"<row r="{n}">"#);
            for e in items {
                line.push_str(&cell_xml(src, None, e, results.get(&(n, e.column)), styles)?);
            }
            line.push_str("</row>");
            if let Some((_, next)) = rows.range(n..).next() {
                let at = next.range().start;
                changes.push((at..at, line));
            } else {
                added.push_str(&line)
            }
        }
    }
    if !added.is_empty() {
        let raw = &src[data.range()];
        if raw.ends_with("/>") {
            changes.push((data.range(), append_to(src, data, &added, &[])?));
        } else {
            let at = data.range().start + raw.rfind("</").ok_or_else(unsupported)?;
            changes.push((at..at, added));
        }
    }
    // A stale used range can hide an appended column in streaming readers.
    if let Some(dim) = root.kid("dimension") {
        let (_, _, last_row, last_col) = dim
            .at("ref")
            .and_then(crate::builtin::xlsx::area)
            .map(|[a, b, c, d]| (a, b, c + 1, d + 1))
            .unwrap_or((0, 0, 1, 1));
        let end = address((
            last_row.max(edits.keys().map(|k| k.0).max().unwrap_or(1)),
            last_col.max(edits.keys().map(|k| k.1).max().unwrap_or(1)),
        ));
        changes.push((dim.range(), format!(r#"<dimension ref="A1:{end}"/>"#)));
    }
    changes.extend(results_of(src, root, edits, results, styles)?);
    patch(src, changes)
}
/// The formulas of a sheet with another result than the file has, as they are written.
fn results_of(
    src: &str,
    root: El,
    edits: &BTreeMap<Coord, Edit>,
    results: &HashMap<Coord, Data>,
    styles: &mut styles::Styles,
) -> Result<Vec<(std::ops::Range<usize>, String)>> {
    let mut changes = Vec::new();
    let mut row = 0;
    for r in root.kid("sheetData").ok_or_else(unsupported)?.kids("row") {
        row = row_number(r, row)?;
        let mut col = 0;
        for c in r.kids("c") {
            col = column_number(c, row, col)?;
            if edits.contains_key(&(row, col)) {
                continue;
            }
            if let Some(value) = results.get(&(row, col)) {
                let stale = match c.kid("v") {
                    Some(old) => {
                        old.text().unwrap_or("") != value.cache()?
                            || c.at("t").unwrap_or("n") != value.xlsx_type().as_deref().unwrap_or("n")
                    }
                    None => true,
                };
                if stale {
                    let edit = Edit {
                        row,
                        column: col,
                        ..Default::default()
                    };
                    changes.push((c.range(), cell_xml(src, Some(c), &edit, Some(value), styles)?));
                }
            }
        }
    }
    Ok(changes)
}

// Reopen the private file and compare every unmodified part, including parts
// whose formats this program does not interpret.
fn write_checked(
    bytes: &[u8],
    path: &Path,
    changed: &HashMap<String, String>,
    removed: &HashSet<String>,
    made: &[(String, std::sync::Arc<Vec<u8>>)],
) -> Result<()> {
    let mut orig = ZipArchive::new(Cursor::new(bytes)).map_err(|_| missing())?;
    let mut writer = ZipWriter::new(File::create(path)?);
    let mut names = HashSet::new();
    for i in 0..orig.len() {
        let f = orig.by_index(i).map_err(|_| missing())?;
        let name = f.name().map_err(|_| missing())?.into_owned();
        if !names.insert(name.to_lowercase()) {
            return Err(unsupported());
        }
        if removed.contains(&name) {
            continue;
        }
        if let Some(new) = changed.get(&name) {
            tree(new)?;
            writer
                .start_file(&name, SimpleFileOptions::default())
                .map_err(|_| missing())?;
            writer.write_all(new.as_bytes())?;
        } else {
            writer.raw_copy_file(f).map_err(|_| missing())?;
        }
    }
    let mut extra = Vec::new();
    for (name, text) in changed {
        if !names.contains(&name.to_lowercase()) {
            tree(text)?;
            writer
                .start_file(name, SimpleFileOptions::default())
                .map_err(|_| missing())?;
            writer.write_all(text.as_bytes())?;
            extra.push(name);
        }
    }
    for (name, data) in made {
        if names.contains(&name.to_lowercase()) {
            return Err(unsupported());
        }
        // Pictures are packed already.
        let plain = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        writer.start_file(name, plain).map_err(|_| missing())?;
        writer.write_all(data)?;
    }
    writer.finish().map_err(|_| missing())?.sync_all()?;
    let mut check = ZipArchive::new(File::open(path)?).map_err(|_| missing())?;
    if orig.len() + extra.len() + made.len() != check.len() + removed.len()
        || removed.iter().any(|n| check.by_name(n).is_ok())
        || !changed.keys().all(|n| check.by_name(n).is_ok())
    {
        return Err(unsupported());
    }
    let extra = extra.into_iter().map(|name| (name, changed[name].as_bytes()));
    for (name, wanted) in extra.chain(made.iter().map(|(name, data)| (name, data.as_slice()))) {
        let mut bytes = Vec::new();
        check
            .by_name(name)
            .map_err(|_| unsupported())?
            .take((SIZE + 1) as u64)
            .read_to_end(&mut bytes)?;
        if bytes != wanted {
            return Err(FfError::verify("A new part of the workbook did not match."));
        }
    }
    let mut a = [0u8; 16384];
    let mut b = [0u8; 16384];
    let mut budget = 256usize << 20;
    for i in 0..orig.len() {
        let old = orig.by_index(i).map_err(|_| missing())?;
        let name = old.name().map_err(|_| missing())?;
        if removed.contains(name.as_ref() as &str) {
            continue;
        }
        let mut saved = check.by_name(&name).map_err(|_| missing())?;
        let mut expected: Box<dyn Read + '_> = if let Some(new) = changed.get(name.as_ref()) {
            Box::new(new.as_bytes())
        } else {
            Box::new(old)
        };
        loop {
            let n = saved.read(&mut a)?;
            budget = budget.checked_sub(n).ok_or_else(large)?;
            if n == 0 {
                if expected.read(&mut b[..1])? != 0 {
                    return Err(unsupported());
                }
                break;
            }
            expected.read_exact(&mut b[..n])?;
            if a[..n] != b[..n] {
                return Err(FfError::verify("The workbook copy did not match."));
            }
        }
    }
    Ok(())
}
/// Whether the workbook keeps its sheets or windows as they are.
pub(crate) fn structure_closed(root: El) -> bool {
    root.kid("workbookProtection")
        .is_some_and(|p| p.attributes().len() != 0 || p.has_children())
}
pub(crate) fn recalc(xml: &str) -> Result<String> {
    let doc = tree(xml)?;
    let root = doc.root_element();
    if structure_closed(root) {
        return Err(unsupported());
    }
    if let Some(c) = root.kid("calcPr") {
        let new = append_to(
            xml,
            c,
            "",
            &[
                ("fullCalcOnLoad", Some("1".into())),
                ("forceFullCalc", Some("1".into())),
            ],
        )?;
        patch(xml, vec![(c.range(), new)])
    } else {
        let at = root
            .children()
            .filter(|c| {
                c.is_element()
                    && matches!(
                        c.tag_name().name(),
                        "oleSize"
                            | "customWorkbookViews"
                            | "pivotCaches"
                            | "smartTagPr"
                            | "smartTagTypes"
                            | "webPublishing"
                            | "fileRecoveryPr"
                            | "webPublishObjects"
                            | "extLst"
                    )
            })
            .map(|c| c.range().start)
            .next()
            .or_else(|| xml.rfind("</"))
            .ok_or_else(unsupported)?;
        patch(xml, vec![(at..at, r#"<calcPr calcId="0" fullCalcOnLoad="1"/>"#.into())])
    }
}
fn read_text(book: &mut Book, name: &str) -> Result<String> {
    let data = book.pack.bytes(name).ok_or_else(unsupported)?;
    if data.len() > SIZE {
        return Err(large());
    }
    String::from_utf8(data).map_err(|_| unsupported())
}
fn collect_edits(raw: &Value) -> Result<BTreeMap<Coord, Edit>> {
    let edits: Vec<Edit> = serde_json::from_value(raw.clone()).map_err(|_| invalid())?;
    if edits.is_empty() || edits.len() > 10_000 {
        return Err(large());
    }
    let mut by_cell = BTreeMap::new();
    for e in edits {
        if !(1..=1_048_576).contains(&e.row)
            || !(1..=16_384).contains(&e.column)
            || (e.kind.is_none() && e.style.is_none())
            || by_cell.insert((e.row, e.column), e).is_some()
        {
            return Err(invalid());
        }
    }
    Ok(by_cell)
}
/// `block` has the cells of a large paste, which are more than a list of edits may have.
fn prepare(
    bytes: &[u8],
    name: &str,
    params: &Value,
    block: Option<BTreeMap<Coord, Edit>>,
    out: Option<&Path>,
) -> Result<Value> {
    prepare_with(bytes, name, params, block, Media::default(), out)
}
/// The cells that typed formulas fill besides their own, when formulas on several sheets can read them.
fn filled_elsewhere(
    book: &mut Book,
    index: &str,
    sheets: &BTreeMap<String, BTreeMap<Coord, Edit>>,
    changed: &HashMap<String, String>,
    known: calculate::Outside,
) -> Result<HashMap<String, HashMap<Coord, Data>>> {
    let formula = |e: &&Edit| e.kind.as_deref() == Some("formula");
    let typed: Vec<_> = sheets.iter().filter(|(_, e)| e.values().any(|e| formula(&e))).collect();
    let mut filled = HashMap::new();
    let mut all = typed.iter().flat_map(|(_, edits)| edits.values()).filter(formula);
    if typed.len() < 2 || !all.any(|e| e.value.contains('!')) {
        return Ok(filled);
    }
    for _ in 0..FILLS {
        let mut now = HashMap::new();
        for (sheet, _) in &typed {
            let Some((_, path)) = book.sheets.iter().find(|(s, _)| s.name == **sheet).cloned() else {
                continue;
            };
            let xml = metadata::part(book, changed, &path)?;
            let known = calculate::Outside {
                filled: &filled,
                ..known
            };
            let report = calculate::evaluate(book, sheet, &xml, index, sheets, changed, known);
            // What can't be calculated is said when the sheet is written.
            if let Some(report) = report.ok().filter(|r| !r.children.is_empty()) {
                now.insert((*sheet).clone(), report.children);
            }
        }
        if now == filled {
            break;
        }
        filled = now;
    }
    Ok(filled)
}
fn lacks_results(book: &mut Book, changed: &HashMap<String, String>) -> bool {
    book.sheets.clone().iter().any(|(_, path)| match changed.get(path) {
        Some(text) => calculate::lacks(text),
        None => read_text(book, path).is_ok_and(|text| calculate::lacks(&text)),
    })
}
fn prepare_with(
    bytes: &[u8],
    name: &str,
    params: &Value,
    block: Option<BTreeMap<Coord, Edit>>,
    media: Media,
    out: Option<&Path>,
) -> Result<Value> {
    let kind = super::kind(bytes, name)?;
    let parse_edits = |item: &Value| {
        if (out.is_none() || params["sheets"].is_array() || item["steps"].as_array().is_some_and(|s| !s.is_empty()))
            && item["edits"].as_array().is_some_and(Vec::is_empty)
        {
            Ok(BTreeMap::new())
        } else {
            collect_edits(&item["edits"])
        }
    };
    let mut sheets = BTreeMap::new();
    let mut by_cell = if let Some(batch) = params["sheets"].as_array() {
        if kind != "xlsx" || batch.is_empty() || batch.len() > 32 {
            return Err(invalid());
        }
        for item in batch {
            let name = item["sheet"].as_str().ok_or_else(invalid)?;
            if sheets.insert(name.to_string(), parse_edits(item)?).is_some() {
                return Err(invalid());
            }
        }
        BTreeMap::new()
    } else if let Some(block) = block {
        block
    } else {
        parse_edits(params)?
    };
    let generated;
    let (bytes, sheet) = if kind == "xlsx" {
        (
            bytes,
            params["sheet"]
                .as_str()
                .or_else(|| sheets.keys().next().map(String::as_str))
                .ok_or_else(invalid)?,
        )
    } else {
        let options = if params["options"].is_null() {
            Default::default()
        } else {
            serde_json::from_value(params["options"].clone()).map_err(|_| invalid())?
        };
        generated = from_text(bytes, &kind, &options)?;
        (generated.as_slice(), "Data")
    };
    let mut book = Book::open(bytes)?;
    (book.media, book.trial) = (media, out.is_none());
    if book
        .pack
        .names()
        .iter()
        .any(|n| n.to_ascii_lowercase().contains("signature"))
        || read_text(&mut book, "[Content_Types].xml")?
            .to_ascii_lowercase()
            .contains("digital-signature")
    {
        return Err(FfError::SignedDocument);
    }
    let main = book
        .pack
        .rels("")
        .into_values()
        .find(|r| r.kind == "officeDocument" && !r.outside)
        .map_or("xl/workbook.xml".to_owned(), |r| r.target);
    let index = read_text(&mut book, &main)?;
    let live = params["editsAfterLayout"] == true;
    let plan = metadata::plan(params, sheet, live)?;
    if sheets.is_empty() {
        sheets.insert(sheet.to_owned(), std::mem::take(&mut by_cell));
    }
    let any_edits = sheets.values().any(|e| !e.is_empty());
    if !any_edits && plan.is_empty() && out.is_some() {
        return Err(invalid());
    }
    let mut changed = HashMap::from([(main.clone(), recalc(&index)?)]);
    let (movements, overlays) = if live {
        metadata::split_plan(plan)
    } else {
        (Vec::new(), plan)
    };
    // Changes are listed under the names in the file. A copy is checked under the names it was saved with.
    let renamed: HashMap<String, String> = overlays
        .iter()
        .filter_map(|(sheet, ops)| Some((sheet.clone(), metadata::new_name(ops)?.to_owned())))
        .collect();
    let moved = !movements.is_empty();
    let mut origin = None;
    if moved {
        let changes = |ops: &Vec<_>| {
            let changes = ops.iter().filter_map(|op| metadata::movement(op).transpose());
            changes.collect::<Result<Vec<_>>>()
        };
        let moves = movements.iter().map(|(sheet, ops)| Ok((sheet.clone(), changes(ops)?)));
        origin = calculate::origin(&mut book, &index, &moves.collect::<Result<Vec<_>>>()?)?;
        for (_, path) in book.sheets.clone() {
            if let Some(text) = shared::apart(&read_text(&mut book, &path)?)? {
                changed.insert(path, text);
            }
        }
    }
    let (mut removed, shifted) = metadata::apply(&mut book, &mut changed, movements)?;
    let index = changed.get(&main).cloned().unwrap_or(index);
    // Only a saved copy needs the results of the other sheets. While somebody works they are read when they are opened.
    let mut counts = moved || sheets.values().flat_map(|e| e.values()).any(|e| e.kind.is_some());
    // Some formulas leave out the rows that nobody sees.
    let mut hidden = calculate::Hidden::new();
    for (sheet, steps) in &overlays {
        let Some((_, path)) = book.sheets.iter().find(|(s, _)| s.name == *sheet).cloned() else {
            continue;
        };
        if let Some(rows) = metadata::hidden_rows(&metadata::part(&mut book, &changed, &path)?, steps)? {
            hidden.insert(sheet.clone(), rows);
        }
    }
    if !hidden.is_empty() && !counts {
        for (_, path) in book.sheets.clone() {
            counts |= has_parts(&metadata::part(&mut book, &changed, &path)?);
        }
    }
    // Formulas that the file has no result for get one in every copy.
    let lacking = out.is_some() && !counts && lacks_results(&mut book, &changed);
    let mut before = out.filter(|_| counts || lacking).map(|_| changed.clone());
    let mut typed_results = HashMap::<String, HashMap<Coord, Data>>::new();
    let mut written = HashMap::<String, HashMap<Coord, Data>>::new();
    let style_path = book
        .rels
        .values()
        .find(|r| !r.outside && r.kind == "styles")
        .map(|r| r.target.clone());
    let restyled = sheets
        .values()
        .flat_map(|m| m.values())
        .any(|e| e.style.is_some() || e.kind.as_deref() == Some("formula"));
    let style_src = style_path
        .as_deref()
        .map(|p| changed.get(p).cloned().map_or_else(|| read_text(&mut book, p), Ok))
        .transpose();
    // Values alone never change the formats. These only tell then which cells of a protected sheet are open.
    let style_src = if restyled {
        style_src?
    } else {
        style_src.unwrap_or_default()
    };
    let mut bag = styles::Bag::beside(&main);
    if let Some(r) = book
        .rels
        .values()
        .find(|r| !r.outside && r.kind == "FeaturePropertyBag")
    {
        bag.path.clone_from(&r.target);
        bag.old = Some(match changed.get(&bag.path) {
            Some(text) => text.clone(),
            None => read_text(&mut book, &bag.path)?,
        });
    }
    let mut styles = if restyled {
        styles::Styles::new(style_src.as_deref())?.with(bag.old.as_deref())
    } else {
        styles::Styles::known(style_src.as_deref())
    };
    for (sheet, edits) in &mut sheets {
        if let Some((_, path)) = book.sheets.iter().find(|(s, _)| !s.hidden && s.name == *sheet).cloned() {
            tables::typed(&mut book, &mut changed, &path, edits)?;
        }
    }
    let mut reply = Value::Null;
    let mut replies = Vec::new();
    let mut expected_saved: Vec<SavedSheet> = Vec::new();
    let empty_rewritten = HashSet::new();
    for extra in shifted.keys() {
        if !sheets.contains_key(extra) {
            sheets.entry(extra.clone()).or_default();
        }
    }
    let outside = calculate::Outside {
        origin: origin.as_ref(),
        filled: &HashMap::new(),
        rewritten: &empty_rewritten,
        hidden: &hidden,
    };
    let filled = filled_elsewhere(&mut book, &index, &sheets, &changed, outside)?;
    for (sheet, edits) in &sheets {
        let target = book
            .sheets
            .iter()
            .find(|(s, _)| !s.hidden && s.name == *sheet)
            .ok_or_else(missing)?
            .1
            .clone();
        let sheet_rewritten = shifted.get(sheet).unwrap_or(&empty_rewritten);
        if edits.is_empty() && !any_edits && sheet_rewritten.is_empty() && out.is_some() {
            reply = json!({"results":[],"pending":0,"updated":[],"marked":[],"recalculated":0});
            if sheets.len() > 1 {
                replies.push(json!({"sheet":sheet,"result":reply}));
            }
            continue;
        }
        let xml = match changed.get(&target) {
            Some(text) => text.clone(),
            None => read_text(&mut book, &target)?,
        };
        let known = calculate::Outside {
            filled: &filled,
            rewritten: sheet_rewritten,
            ..outside
        };
        let report = calculate::evaluate(&mut book, sheet, &xml, &index, &sheets, &changed, known)?;
        let mut all = edits.clone();
        for (at, end) in report.spills {
            all.get_mut(&at).ok_or_else(invalid)?.spill = Some(end);
        }
        if style_src.is_some() {
            for (at, cell) in &report.results {
                if matches!(cell, Data::Date(_)) {
                    if let Some(e) = all.get_mut(at) {
                        if e.style.is_none() {
                            e.style = Some(styles::Style::date());
                        }
                    }
                }
            }
        }
        let mut given = report.children.clone();
        for (at, e) in edits {
            // A formula with an earlier result may have only that one.
            if e.kind.as_deref() == Some("formula") && e.earlier.is_none() {
                given.extend(report.results.get(at).map(|v| (*at, v.clone())));
            }
        }
        typed_results.insert(sheet.clone(), given);
        for ((row, column), data) in report.children {
            all.insert(
                (row, column),
                Edit {
                    row,
                    column,
                    kind: Some(data.kind().to_owned()),
                    value: data.canonical(book.late)?,
                    ..Default::default()
                },
            );
        }
        let updated = update_sheet(&xml, &all, &report.results, &mut styles)?;
        if live && out.is_some() {
            let saved = renamed.get(sheet).unwrap_or(sheet).clone();
            expected_saved.push((saved, all.clone(), report.results.clone()));
        }
        changed.insert(target, updated);
        written.insert(sheet.clone(), report.results);
        reply = report.reply;
        if sheets.len() > 1 {
            replies.push(json!({"sheet":sheet,"result":reply}));
        }
    }
    if let Some(before) = before.take() {
        let known = calculate::Known {
            edits: &sheets,
            before: &before,
            origin: origin.as_ref(),
            typed: &typed_results,
            written: &written,
            hidden: &hidden,
        };
        let mut pending = reply["pending"].as_u64().unwrap_or(0) as usize;
        match calculate::settle(&mut book, &index, &known)? {
            Some(settled) => {
                pending = if counts { settled.pending } else { 0 };
                for (name, results) in settled.results {
                    let Some((_, path)) = book.sheets.iter().find(|(s, _)| s.name == name).cloned() else {
                        continue;
                    };
                    let xml = match changed.get(&path) {
                        Some(text) => text.clone(),
                        None => read_text(&mut book, &path)?,
                    };
                    match update_sheet(&xml, &BTreeMap::new(), &results, &mut styles) {
                        Ok(new) if new != xml => {
                            changed.insert(path, new);
                        }
                        Ok(_) => {}
                        // The sheet stays as it was, and so do its results.
                        Err(_) => pending += results.len(),
                    }
                }
            }
            // Too large to look at every sheet, so some results may wait for Excel.
            None if counts => pending = pending.max(1),
            None => pending = 0,
        }
        reply["pending"] = json!(pending);
    } else if out.is_some() && !reply.is_null() {
        // A look alone changes no result.
        reply["pending"] = json!(0);
    }
    if let Some(text) = styles.additions() {
        let names = [bag.path.clone(), "[Content_Types].xml".into(), attach::beside(&main)?];
        let mut now = |name: &String| match changed.get(name) {
            Some(text) => Ok(text.clone()),
            None => read_text(&mut book, name),
        };
        let (kinds, rels) = (now(&names[1])?, now(&names[2])?);
        changed.extend(names.into_iter().zip(bag.parts(text, &kinds, &rels)?));
    }
    if let (Some(path), Some(text)) = (style_path, styles.finish()?) {
        changed.insert(path, text);
    }
    if !replies.is_empty() {
        reply["sheets"] = json!(replies);
    }
    removed.extend(metadata::apply(&mut book, &mut changed, overlays)?.0);
    if let Some(path) = out {
        let made = book
            .made
            .iter()
            .map(|(name, source)| (name.clone(), book.media[source].clone()));
        write_checked(bytes, path, &changed, &removed, &made.collect::<Vec<_>>())?;
        if live {
            verify_saved_cells(path, name, &expected_saved)?;
        }
        reply["bytes"] = json!(path.metadata()?.len());
    }
    Ok(reply)
}
pub fn run(source: &Path, name: &str, params: &Value, out: Option<&Path>) -> Result<Value> {
    run_with(source, name, params, Media::default(), out)
}
/// The same for changes with new pictures, whose bytes are in `media`.
pub fn run_with(source: &Path, name: &str, params: &Value, media: Media, out: Option<&Path>) -> Result<Value> {
    let mut data = vec![];
    File::open(source)?.take((SIZE + 1) as u64).read_to_end(&mut data)?;
    if data.len() > SIZE || serde_json::to_vec(params).map_err(|_| invalid())?.len() > 900_000 {
        return Err(large());
    }
    prepare_with(&data, name, params, None, media, out)
}
/// Writes the cells of a large pasted block into a copy of an Excel file. They were read by `store::block`.
pub fn paste(
    source: &Path,
    name: &str,
    sheet: &str,
    cells: Vec<(usize, usize, &'static str, String)>,
    out: &Path,
) -> Result<Value> {
    let mut data = vec![];
    File::open(source)?.take((SIZE + 1) as u64).read_to_end(&mut data)?;
    if data.len() > SIZE {
        return Err(large());
    }
    let block = cells
        .into_iter()
        .map(|(row, column, kind, value)| {
            let edit = Edit {
                row,
                column,
                kind: Some(kind.to_owned()),
                value,
                ..Default::default()
            };
            ((row, column), edit)
        })
        .collect();
    let params = json!({"sheet":sheet,"editsAfterLayout":true});
    prepare(&data, name, &params, Some(block), Some(out))
}

pub fn calculate_store(store: &super::store::Store, edits: &Value) -> Result<Value> {
    let changes = collect_edits(edits)?;
    if let Some(layout) = &store.excel {
        layout.check_writes(changes.iter().filter_map(|(&pos, e)| e.kind.is_some().then_some(pos)))?;
    }
    calculate::store(store, &changes)
}
pub fn shift_formula(expression: &str, first: usize, row: usize) -> Result<String> {
    if expression.len() > 1024 || first == 0 || row == 0 || !expression.trim().starts_with('=') {
        return Err(invalid());
    }
    let mut result = String::new();
    let mut index = 0;
    let mut previous = 0;
    let mut quote = None;
    let bytes = expression.as_bytes();
    while index < bytes.len() {
        let byte = bytes[index];
        if let Some(c) = quote {
            if byte == c {
                quote = None;
            }
        } else if matches!(byte, b'\'' | b'"') {
            quote = Some(byte);
        } else if byte.is_ascii_alphabetic()
            && (index == 0 || !matches!(bytes[index-1],b'0'..=b'9'|b'a'..=b'z'|b'A'..=b'Z'|b'_'|b'.'))
        {
            let start = index;
            while bytes.get(index).is_some_and(u8::is_ascii_alphabetic) {
                index += 1;
            }
            let end = index;
            while bytes.get(index).is_some_and(u8::is_ascii_digit) {
                index += 1;
            }
            if index > end
                && !matches!(bytes.get(index), Some(b'!' | b'(' | b'.' | b'_'))
                && crate::builtin::xlsx::cell_at(&expression[start..index]).is_some()
            {
                let n = expression[end..index].parse::<usize>().map_err(|_| invalid())?;
                let shifted = n
                    .checked_add(row)
                    .and_then(|v| v.checked_sub(first))
                    .filter(|n| (1..=1048576).contains(n))
                    .ok_or_else(invalid)?;
                result.push_str(&expression[previous..end]);
                result.push_str(&shifted.to_string());
                previous = index;
            }
            continue;
        }
        index += 1;
    }
    result.push_str(&expression[previous..]);
    if quote.is_some() || result.len() > 1024 {
        return Err(invalid());
    }
    Ok(result)
}
pub fn fill_formula(
    store: &super::store::Store,
    expression: &str,
    first: usize,
    row: usize,
) -> Result<(String, String, &'static str)> {
    let shifted = shift_formula(expression, first, row)?;
    let v = calculate::fill(store, &shifted, row)?;
    Ok((shifted, v.canonical(store.late())?, v.kind()))
}

/// Replace a bounded worksheet fragment only after the worker validated the
/// complete edit layer. The caller retains sheet-level protection checks.
pub(crate) fn update_rows(
    xml: &str,
    edits: &Value,
    store: &crate::workbook::store::Store,
    styles: &mut styles::Styles,
) -> Result<String> {
    let changes = collect_edits(edits)?;
    let cached = |cell: &ff_core::SheetCell| result_of(cell, store.late());
    let mut results = HashMap::new();
    for (&(r, c), e) in &changes {
        if e.kind.as_deref() != Some("formula") {
            continue;
        }
        let row = store.source_index(r).ok_or_else(invalid)?;
        let cell = store.changed(row, c - 1).ok_or_else(invalid)?;
        let expr = e.value.trim().strip_prefix('=').ok_or_else(invalid)?;
        let upper = expr.to_ascii_uppercase();
        if cell.formula.as_deref() != Some(expr)
            || cell.doubtful
            || ["SEQUENCE", "SORT", "FILTER", "TRANSPOSE", "UNIQUE"]
                .iter()
                .any(|f| upper.contains(f))
        {
            return Err(unsupported());
        }
        results.insert((r, c), cached(cell)?);
    }
    // A changed input can update other formula cells on this streamed row.
    // Read only verified values from the same transactional edit layer.
    for r in changes.keys().map(|pos| pos.0).collect::<HashSet<_>>() {
        let index = store.source_index(r).ok_or_else(invalid)?;
        for (at, value) in solved_results(store, r)? {
            if !changes.contains_key(&at) {
                results.insert(at, value);
            }
        }
        for (c, cell) in store.changed_formulas(index) {
            if changes.get(&(r, c)).and_then(|e| e.kind.as_ref()).is_none() {
                results.insert((r, c), cached(cell)?);
            }
        }
    }
    update_sheet(xml, &changes, &results, styles)
}

fn result_of(cell: &ff_core::SheetCell, late: bool) -> Result<Data> {
    let number = || {
        let n = cell.raw.parse::<f64>().ok();
        n.filter(|v| v.is_finite() && v.abs() < 1e308)
    };
    match cell.kind {
        SheetKind::Number => number().map(Data::Num).ok_or_else(invalid),
        SheetKind::Text => Data::raw("text", &cell.raw, late),
        // A result of the file is a number of days, and one that was just calculated is a day in words.
        SheetKind::Date => number().map_or_else(|| Data::raw("date", &cell.raw, late), |n| Ok(Data::Date(n))),
        SheetKind::Boolean => Data::raw("boolean", &cell.raw, late),
        SheetKind::Error => Data::raw("error", &cell.raw, late),
    }
}
/// The results on a row that the file had none for, as they are now.
fn solved_results(store: &crate::workbook::store::Store, row: usize) -> Result<Vec<(Coord, Data)>> {
    let columns = store.solved_on(row);
    if columns.is_empty() {
        return Ok(vec![]);
    }
    let index = store.source_index(row).ok_or_else(invalid)?;
    // One that nobody could calculate again after a change stays out of the copy.
    let cells = columns.into_iter().map(|c| (c, store.details(index, c - 1)));
    let now = cells.filter(|(_, cell)| !cell.doubtful);
    now.map(|(c, cell)| Ok(((row, c), result_of(&cell, store.late())?)))
        .collect()
}
/// The same for a row that nobody changed but whose formulas had no result in the file.
pub(crate) fn solved_row(
    xml: &str,
    row: usize,
    store: &crate::workbook::store::Store,
    styles: &mut styles::Styles,
) -> Result<String> {
    let results = solved_results(store, row)?.into_iter().collect();
    let doc = tree(xml)?;
    patch(
        xml,
        results_of(xml, doc.root_element(), &BTreeMap::new(), &results, styles)?,
    )
}

/// Newer Excel functions are identified by their compatibility prefixes in
/// worksheet XML. Never rewrite a quoted string, a label, or a cell address.
pub(crate) fn excel_formula(source: &str) -> String {
    let mut output = String::new();
    let mut quoted = None;
    let bytes = source.as_bytes();
    let mut last = 0;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if let Some(q) = quoted {
            if c == q {
                quoted = None
            }
        } else if matches!(c, b'"' | b'\'') {
            quoted = Some(c)
        } else if c.is_ascii_alphabetic() || c == b'_' {
            let start = i;
            while bytes
                .get(i)
                .is_some_and(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.'))
            {
                i += 1;
            }
            if source[i..].trim_ascii_start().starts_with('(') {
                let prefix = match source[start..i].to_ascii_uppercase().as_str() {
                    "FILTER" | "SORT" => "_xlfn._xlws.",
                    "DAYS" | "IFNA" | "XOR" | "CONCAT" | "SWITCH" | "TEXTJOIN" | "XLOOKUP" | "XMATCH" | "UNIQUE"
                    | "SEQUENCE" | "MINIFS" | "MAXIFS" | "RANK.EQ" | "IFS" | "ISOWEEKNUM" | "MODE.SNGL" => "_xlfn.",
                    _ => "",
                };
                if !prefix.is_empty() {
                    output.push_str(&source[last..start]);
                    output.push_str(prefix);
                    last = start;
                }
            }
            continue;
        }
        i += 1;
    }
    output.push_str(&source[last..]);
    output
}

fn verify_saved_cells(path: &Path, name: &str, expected: &[SavedSheet]) -> Result<()> {
    let mismatch = || FfError::verify("The saved copy did not match the visible grid. Saving stopped.");
    for (sheet, edits, results) in expected {
        if edits.is_empty() {
            continue;
        }
        let store = super::store::Store::open(File::open(path)?, name, sheet, &Default::default())?;
        for (&(r, c), e) in edits {
            let Some(kind) = e.kind.as_deref() else {
                continue;
            };
            let idx = r - 1;
            let col = c - 1;
            let raw = store.raw(idx, col);
            match kind {
                "clear" => {
                    if !raw.is_empty() {
                        return Err(mismatch());
                    }
                }
                "text" | "date" | "error" => {
                    if raw != e.value {
                        return Err(mismatch());
                    }
                }
                "boolean" => {
                    let want = matches!(e.value.to_ascii_uppercase().as_str(), "TRUE" | "1");
                    let got = matches!(raw.to_ascii_uppercase().as_str(), "TRUE" | "1");
                    if got != want {
                        return Err(mismatch());
                    }
                }
                "number" => {
                    let want = formula::number(&e.value)?;
                    let got: f64 = raw.parse().map_err(|_| mismatch())?;
                    if (want - got).abs() > 1e-9 * want.abs().max(1.) {
                        return Err(mismatch());
                    }
                }
                "formula" => {
                    if let Some(data) = results.get(&(r, c)) {
                        let want = data.canonical(store.late())?;
                        match data {
                            Data::Num(n) => {
                                let got: f64 = raw.parse().map_err(|_| mismatch())?;
                                if (n - got).abs() > 1e-9 * n.abs().max(1.) {
                                    return Err(mismatch());
                                }
                            }
                            Data::Bool(_) => {
                                let w = matches!(want.to_ascii_uppercase().as_str(), "TRUE" | "1");
                                let g = matches!(raw.to_ascii_uppercase().as_str(), "TRUE" | "1");
                                if w != g {
                                    return Err(mismatch());
                                }
                            }
                            _ => {
                                if raw != want {
                                    return Err(mismatch());
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    Ok(())
}

/// True when a layout step shifts row or column coordinates.
pub fn is_movement_step(step: &Value) -> bool {
    matches!(
        step["op"].as_str(),
        Some("insertRow" | "deleteRow" | "moveRow" | "insertColumn" | "deleteColumn" | "moveColumn")
    )
}

pub(crate) fn step_change(step: &Value) -> Result<Option<Change>> {
    let op: metadata::Operation = serde_json::from_value(step.clone()).map_err(|_| invalid())?;
    metadata::movement(&op)
}

/// Move all live cell changes and shift formula references inside them when a
/// row/column layout step runs. Deleted rows/columns drop their cell changes.
pub fn shift_entries(entries: &Entries, step: &Value, sheet: &str) -> Result<Entries> {
    let Some(ch) = step_change(step)? else {
        return Ok(entries.clone());
    };
    let mut out = BTreeMap::new();
    for (&(r, c), entry) in entries {
        let nr = if ch.row { ch.remap(r)? } else { Some(r) };
        let nc = if !ch.row { ch.remap(c)? } else { Some(c) };
        let (Some(nr), Some(nc)) = (nr, nc) else {
            continue;
        };
        let mut next = entry.clone();
        next["row"] = json!(nr);
        next["column"] = json!(nc);
        if next["kind"] == "formula" {
            next["value"] = shift_own(&next["value"], step, sheet)?;
        }
        out.insert((nr, nc), next);
    }
    Ok(out)
}

/// The references of a formula to other sheets, and what stands between them.
pub fn pieces(formula: &str) -> Result<Vec<String>> {
    references(formula.trim().strip_prefix('=').unwrap_or(formula))
}
/// A formula of this sheet after one of its rows or columns moved.
pub fn shift_own(formula: &Value, step: &Value, sheet: &str) -> Result<Value> {
    let Some((ch, text)) = step_change(step)?.zip(formula.as_str()) else {
        return Ok(formula.clone());
    };
    let body = text.trim().strip_prefix('=').unwrap_or(text);
    Ok(json!(format!("={}", shift_formula_changes(body, &[ch], sheet)?)))
}
/// The formula of another sheet after a row or column of `sheet` moved, or nothing when it stays as it is.
pub fn shift_foreign(formula: &Value, step: &Value, sheet: &str) -> Result<Option<Value>> {
    let Some((ch, text)) = step_change(step)?.zip(formula.as_str().filter(|f| f.contains('!'))) else {
        return Ok(None);
    };
    let body = text.trim().strip_prefix('=').unwrap_or(text);
    let next = ch.scoped(body, sheet, false)?;
    Ok((next != body).then(|| json!(format!("={next}"))))
}
/// The step that puts rows or columns back where they were before this one.
pub fn reversed(step: &Value) -> Value {
    let mut back = step.clone();
    let op = match step["op"].as_str().unwrap_or("") {
        "insertRow" => "deleteRow",
        "deleteRow" => "insertRow",
        "insertColumn" => "deleteColumn",
        "deleteColumn" => "insertColumn",
        op => {
            back["at"] = step["to"].clone();
            back["to"] = step["at"].clone();
            op
        }
    };
    back["op"] = json!(op);
    back
}

/// Keep an earlier overlay step (hide, merge, freeze, rule, list, fill) at the
/// coordinates the user sees now after a row/column movement step.
pub fn shift_overlay_step(overlay: &Value, step: &Value, sheet: &str) -> Result<Option<Value>> {
    let Some(ch) = step_change(step)? else {
        return Ok(Some(overlay.clone()));
    };
    let mut next = overlay.clone();
    match overlay["op"].as_str() {
        Some("hideRow" | "unhideRow") if ch.row => {
            if let Some(at) = overlay.get("at").and_then(Value::as_u64) {
                match ch.remap(at as usize)? {
                    Some(n) => next["at"] = json!(n),
                    None => return Ok(None),
                }
            }
        }
        Some("hideColumn" | "unhideColumn") if !ch.row => {
            if let Some(at) = overlay.get("at").and_then(Value::as_u64) {
                match ch.remap(at as usize)? {
                    Some(n) => next["at"] = json!(n),
                    None => return Ok(None),
                }
            }
        }
        Some("group" | "fold") if overlay["rows"] == json!(ch.row) => {
            let at = |key: &str| overlay[key].as_u64().map(|n| n as usize).ok_or_else(invalid);
            let Some((first, last)) = ch.remap_range(at("first")?, at("last")?)? else {
                return Ok(None);
            };
            (next["first"], next["last"]) = (json!(first), json!(last));
        }
        Some("merge" | "unmerge" | "choiceList" | "colourRule" | "dataCheck" | "clearRules" | "link" | "note") => {
            let (k1, k2) = if ch.row {
                ("firstRow", "lastRow")
            } else {
                ("firstColumn", "lastColumn")
            };
            let lo = overlay[k1].as_u64().ok_or_else(invalid)? as usize;
            let hi = overlay[k2].as_u64().ok_or_else(invalid)? as usize;
            let Some((nlo, nhi)) = ch.remap_range(lo, hi)? else {
                return Ok(None);
            };
            if matches!(overlay["op"].as_str(), Some("merge")) {
                let other_lo = overlay[if ch.row { "firstColumn" } else { "firstRow" }]
                    .as_u64()
                    .ok_or_else(invalid)?;
                let other_hi = overlay[if ch.row { "lastColumn" } else { "lastRow" }]
                    .as_u64()
                    .ok_or_else(invalid)?;
                if nlo == nhi && other_lo == other_hi {
                    return Ok(None);
                }
            }
            next[k1] = json!(nlo);
            next[k2] = json!(nhi);
            if let Some(place) = overlay["address"].as_str().and_then(|a| a.strip_prefix('#')) {
                next["address"] = json!(format!("#{}", ch.scoped(place, sheet, false)?));
            }
        }
        Some("chart") => return figure::follow(overlay, ch),
        Some("picture") => return picture::follow(overlay, ch),
        Some("freeze") => {
            let key = if ch.row { "rows" } else { "columns" };
            let count = overlay[key].as_u64().unwrap_or(0) as usize;
            if count > 0 {
                let updated = if ch.to.is_some() {
                    count
                } else if ch.delete {
                    if ch.at <= count {
                        count - 1
                    } else {
                        count
                    }
                } else if ch.at <= count {
                    count + 1
                } else {
                    count
                };
                next[key] = json!(updated);
            }
        }
        Some("fill") if ch.row => {
            if let Some(lo) = overlay["start"].as_u64().map(|n| n as usize) {
                let hi = overlay["end"].as_u64().unwrap_or(lo as u64) as usize;
                let Some((nlo, nhi)) = ch.remap_range(lo, hi)? else {
                    return Ok(None);
                };
                next["start"] = json!(nlo);
                next["end"] = json!(nhi);
            }
        }
        _ => {}
    }
    Ok(Some(next))
}
