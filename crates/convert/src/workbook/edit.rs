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
mod calculate;
mod statistics;
mod styles;
#[cfg(test)]
mod tests;
type Coord = (usize, usize);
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
}
fn invalid() -> FfError {
    FfError::invalid("Check the selected cells, numbers and formatting.")
}
fn unsupported() -> FfError {
    FfError::invalid("This workbook has protected or unsupported parts. Keep the original and export a table instead.")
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
    Ok(format!("{}{}>", patch(tag.trim_end_matches('/'), changes)?, insert))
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
fn cell_xml(src: &str, old: Option<El>, e: &Edit, value: Option<f64>, looks: &mut styles::Styles) -> Result<String> {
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
        if old.is_some_and(|c| {
            c.kid("f").is_some() || c.kid("extLst").is_some() || c.at("cm").is_some() || c.at("vm").is_some()
        }) {
            return Err(FfError::invalid(
                "An existing formula or linked cell is protected. Choose another cell.",
            ));
        }
        attrs.push(("t", (kind == "text").then(|| "inlineStr".into())));
        match kind {
            "text" => inline(&e.value)?,
            "clear" => String::new(),
            "number" => format!("<v>{}</v>", formula::number(&e.value)?),
            "formula" => format!(
                "<f>{}</f><v>{}</v>",
                x(e.value.trim().strip_prefix('=').ok_or_else(invalid)?),
                value.ok_or_else(invalid)?
            ),
            _ => return Err(invalid()),
        }
    } else if let Some(c) = old {
        let inner = inside(src, c)?;
        if let (Some(_), Some(v), Some(n)) = (c.kid("f"), c.kid("v"), value) {
            let at = c.range().start + src[c.range()].find('>').ok_or_else(unsupported)? + 1;
            let span = v.range();
            patch(inner, vec![(span.start - at..span.end - at, format!("<v>{n}</v>"))])?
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
    results: &HashMap<Coord, f64>,
    styles: &mut styles::Styles,
) -> Result<String> {
    let doc = tree(src)?;
    let root = doc.root_element();
    let data = root.kid("sheetData").ok_or_else(unsupported)?;
    if root.tag_name().namespace() != Some(NS)
        || data.lookup_namespace_uri(None) != Some(NS)
        || root.kid("sheetProtection").is_some()
    {
        return Err(unsupported());
    }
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
                let text = cell_xml(src, c, e, results.get(&(n, e.column)).copied(), styles)?;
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
            let mut line = format!(r#"<row r="{n}">"#);
            for e in items {
                line.push_str(&cell_xml(src, None, e, results.get(&(n, e.column)).copied(), styles)?);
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
    for (n, r) in &rows {
        let mut col = 0;
        for c in r.kids("c") {
            col = column_number(c, *n, col)?;
            if c.kid("f").is_none() || edits.contains_key(&(*n, col)) {
                continue;
            }
            if let (Some(value), Some(old)) = (results.get(&(*n, col)), c.kid("v")) {
                if c.at("t").is_none_or(|t| t == "n") && old.text().and_then(|v| v.parse::<f64>().ok()) != Some(*value)
                {
                    changes.push((old.range(), format!("<v>{value}</v>")));
                }
            }
        }
    }
    patch(src, changes)
}

// Reopen the private file and compare every unmodified part, including parts
// whose formats this program does not interpret.
fn write_checked(bytes: &[u8], path: &Path, changed: &HashMap<String, String>) -> Result<()> {
    let mut orig = ZipArchive::new(Cursor::new(bytes)).map_err(|_| missing())?;
    let mut writer = ZipWriter::new(File::create(path)?);
    let mut names = HashSet::new();
    for i in 0..orig.len() {
        let f = orig.by_index(i).map_err(|_| missing())?;
        let name = f.name().map_err(|_| missing())?.into_owned();
        if !names.insert(name.to_lowercase()) {
            return Err(unsupported());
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
    writer.finish().map_err(|_| missing())?.sync_all()?;
    let mut check = ZipArchive::new(File::open(path)?).map_err(|_| missing())?;
    if orig.len() != check.len() || !changed.keys().all(|n| check.by_name(n).is_ok()) {
        return Err(unsupported());
    }
    let mut a = [0u8; 16384];
    let mut b = [0u8; 16384];
    let mut budget = 256usize << 20;
    for i in 0..orig.len() {
        let old = orig.by_index(i).map_err(|_| missing())?;
        let name = old.name().map_err(|_| missing())?;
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
fn recalc(xml: &str) -> Result<String> {
    let doc = tree(xml)?;
    let root = doc.root_element();
    if root
        .kid("workbookProtection")
        .is_some_and(|p| p.attributes().len() != 0 || p.has_children())
    {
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
fn prepare(bytes: &[u8], name: &str, params: &Value, out: Option<&Path>) -> Result<Value> {
    let kind = super::kind(bytes, name)?;
    let edits: Vec<Edit> = serde_json::from_value(params["edits"].clone()).map_err(|_| invalid())?;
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
    let generated;
    let (bytes, sheet) = if kind == "xlsx" {
        (bytes, params["sheet"].as_str().ok_or_else(invalid)?)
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
    let target = book
        .sheets
        .iter()
        .find(|(s, _)| !s.hidden && s.name == sheet)
        .ok_or_else(missing)?
        .1
        .clone();
    let xml = read_text(&mut book, &target)?;
    let mut changed = HashMap::from([(main, recalc(&index)?)]);
    let style_path = book
        .rels
        .values()
        .find(|r| !r.outside && r.kind == "styles")
        .map(|r| r.target.clone());
    let style_src = if by_cell.values().any(|e| e.style.is_some()) {
        Some(read_text(&mut book, style_path.as_deref().ok_or_else(unsupported)?)?)
    } else {
        None
    };
    let mut styles = styles::Styles::new(style_src.as_deref())?;
    let calculate::Report {
        results,
        recalculated,
        pending,
        updated,
    } = calculate::evaluate(&mut book, sheet, &xml, &by_cell)?;
    let all = by_cell;
    let values: Vec<_> = results
        .iter()
        .filter(|(k, _)| all.get(k).is_some_and(|e| e.kind.as_deref() == Some("formula")))
        .map(|(&(row, column), &value)| json!({"row":row,"column":column,"value":value}))
        .collect();
    changed.insert(target, update_sheet(&xml, &all, &results, &mut styles)?);
    if let (Some(path), Some(text)) = (style_path, styles.finish()?) {
        changed.insert(path, text);
    }
    let mut reply = json!({"results":values,"recalculated":recalculated,"pending":pending,"updated":updated});
    if let Some(path) = out {
        write_checked(bytes, path, &changed)?;
        reply["bytes"] = json!(path.metadata()?.len());
    }
    Ok(reply)
}
pub fn run(source: &Path, name: &str, params: &Value, out: Option<&Path>) -> Result<Value> {
    let mut data = vec![];
    File::open(source)?.take((SIZE + 1) as u64).read_to_end(&mut data)?;
    if data.len() > SIZE || serde_json::to_vec(params).map_err(|_| invalid())?.len() > 900_000 {
        return Err(large());
    }
    prepare(&data, name, params, out)
}
