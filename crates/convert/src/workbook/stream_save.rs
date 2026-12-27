//! Patch only addressed rows of large Excel worksheets, leaving other rows
//! byte-identical. Bound every row before parsing it and fail closed on
//! protection, ambiguous XML or a non-standard worksheet namespace.
use super::{edit, store::Store};
use ff_core::{FfError, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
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
struct Rows<'a> {
    edits: BTreeMap<usize, Vec<Value>>,
    store: &'a Store,
}
impl Rows<'_> {
    fn out(&mut self, source: impl Read, mut out: impl Write, styles: &mut edit::styles::Styles) -> Result<()> {
        let mut input = BufReader::with_capacity(128 << 10, source);
        let mut token = Vec::new();
        let mut header = String::new();
        let mut row_xml = Vec::new();
        let mut target = 0;
        let mut inside = false;
        let mut closed = false;
        let mut previous = 0;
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
                out.write_all(&token)?;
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
            if name == b"worksheet" {
                if !header.is_empty() {
                    return Err(unsupported());
                }
                header = std::str::from_utf8(&token[start..])
                    .map_err(|_| unsupported())?
                    .to_owned();
                header.push_str("<sheetData>");
            } else if name == b"sheetData" {
                if header.is_empty() || inside || closed {
                    return Err(unsupported());
                }
                inside = true;
            } else if name == b"/sheetData" {
                if !inside || target != 0 {
                    return Err(unsupported());
                }
                inside = false;
                closed = true;
            } else if inside && name == b"row" {
                if target != 0 {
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
                if self.edits.contains_key(&number) {
                    target = number;
                    out.write_all(&token[..start])?;
                    row_xml.extend_from_slice(&token[start..]);
                }
            } else if target != 0 {
                row_xml.extend_from_slice(&token);
                if row_xml.len() > MAX_ROW {
                    return Err(unsupported());
                }
            }
            if target == 0 {
                out.write_all(&token)?;
            } else if name == b"/row" || name == b"row" && tag.ends_with(b"/>") {
                let footer = "</sheetData></worksheet>";
                let raw = std::str::from_utf8(&row_xml).map_err(|_| unsupported())?;
                let xml = format!("{header}{raw}{footer}");
                let changes = Value::Array(self.edits.remove(&target).ok_or_else(unsupported)?);
                let patched = edit::update_rows(&xml, &changes, self.store, styles)?;
                let inner = patched
                    .strip_prefix(&header)
                    .and_then(|v| v.strip_suffix(footer))
                    .ok_or_else(unsupported)?;
                out.write_all(inner.as_bytes())?;
                row_xml.clear();
                target = 0;
            }
        }
        if !closed || !self.edits.is_empty() {
            return Err(unsupported());
        }
        Ok(())
    }
}
fn rows_for<'a>(store: &'a Store, changes: &Value) -> Result<Rows<'a>> {
    let layout = store.excel.as_ref().ok_or_else(unsupported)?;
    let mut rows = Rows {
        store,
        edits: BTreeMap::new(),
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
        if r == 0
            || r > store.rows()
            || c == 0
            || c > store.columns()
            || store.hidden_rows().contains(&r)
            || store.hidden_columns().contains(&c)
            || store
                .merged()
                .iter()
                .any(|&[a, b, d, f]| (a..=d).contains(&r) && (b..=f).contains(&c))
        {
            return Err(unsupported());
        }
        if !e["kind"].is_null() {
            values.push((r, c));
        }
        rows.edits.entry(r).or_default().push(e.clone());
    }
    layout.check_writes(values)?;
    if rows.edits.is_empty() {
        return Err(unsupported());
    }
    Ok(rows)
}

#[cfg(test)]
fn export(source: &Path, path: &Path, store: &Store, changes: &Value) -> Result<Value> {
    export_sheets(
        source,
        path,
        store,
        &[json!({"sheet":store.name(),"edits":changes,"steps":[]})],
        |_| Err(unsupported()),
    )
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
    let mut styles = edit::styles::Styles::new(style_source.as_deref())?;
    let file = BufWriter::new(File::create(path)?);
    let mut writer = ZipWriter::new(file);
    let options = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .compression_level(Some(1));
    let mut written = HashSet::new();
    let mut pending = 0usize;
    for patch in sheets {
        let name = patch["sheet"].as_str().ok_or_else(unsupported)?;
        if patch["steps"].as_array().is_none_or(|steps| !steps.is_empty()) {
            return Err(unsupported());
        }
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
        let mut rows = rows_for(store, &patch["edits"])?;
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
            )?;
            sink.flush()?;
            expected.insert(sheet.path.clone(), (sink.len, sink.crc.finalize()));
        }
    }
    let mut extra = HashMap::from([(layout.workbook_path.clone(), main)]);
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
}
