//! Stream exports from physical coordinates in the current worker.
use super::store::Store;
use ff_core::{FfError, Result};
use serde_json::{json, Value};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
struct Slice<'a> {
    store: &'a Store,
    rows: &'a [u32],
    cols: &'a [usize],
    head: usize,
}
fn bad() -> FfError {
    FfError::invalid("Check the range and export format, then try again.")
}
fn point(o: &Value, k: &str) -> Result<usize> {
    o[k].as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .filter(|v| *v > 0)
        .ok_or_else(bad)
}
/// What an Excel file holds besides its cells, by the names of its parts. Nothing inside a part is read.
pub fn contents(path: &Path) -> Result<std::collections::BTreeMap<&'static str, usize>> {
    let zip = zip::ZipArchive::new(File::open(path)?).map_err(|_| bad())?;
    let mut out = std::collections::BTreeMap::new();
    for name in zip.file_names().take(100_000) {
        let name = name.map_err(|_| bad())?;
        let Some(name) = name.strip_prefix("xl/") else { continue };
        let (folder, file) = name.rsplit_once('/').unwrap_or(("", name));
        let what = match (folder, file) {
            (_, "vbaProject.bin") => "macros",
            ("", "connections.xml") => "connections",
            ("charts", f) if f.starts_with("chart") => "charts",
            ("media", _) => "pictures",
            ("pivotTables", _) => "pivots",
            ("tables", _) => "tables",
            ("externalLinks", _) => "links",
            ("embeddings", _) => "objects",
            ("" | "comments", f) if f.starts_with("comment") => "comments",
            _ => continue,
        };
        *out.entry(what).or_default() += 1;
    }
    Ok(out)
}
/// The sheet keeps its name in the copy, ready for XML. A text file has none, and Excel refuses some names of others.
fn sheet_name(s: &Store) -> String {
    let name = s.source_name();
    let fits = s.sheet().delimiter.is_none()
        && (1..=31).contains(&name.encode_utf16().count())
        && !name.contains(['[', ']', ':', '*', '?', '/', '\\'])
        && !name.contains(char::is_control)
        && !name.starts_with('\'')
        && !name.ends_with('\'');
    let name = if fits { name } else { "Data" };
    name.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
pub fn export(s: &Store, p: &Value, path: &Path, order: &[u32], cols: &[usize], heading: usize) -> Result<Value> {
    let (whole_rows, whole_cols);
    let (rows, cols, head) = match p["scope"].as_str() {
        Some("visible") => (order, cols, heading),
        Some("all") => {
            whole_rows = (0..u32::try_from(s.rows()).map_err(|_| bad())?).collect::<Vec<_>>();
            whole_cols = (0..s.columns()).collect::<Vec<_>>();
            (&whole_rows[..], &whole_cols[..], (s.heading() + 1).min(s.rows()))
        }
        Some("selection") => {
            let a = &p["selection"];
            let top = point(a, "firstRow")? - 1;
            let bottom = point(a, "lastRow")?;
            let left = point(a, "firstColumn")? - 1;
            let right = point(a, "lastColumn")?;
            (
                order.get(top..bottom).ok_or_else(bad)?,
                cols.get(left..right).ok_or_else(bad)?,
                heading.min(bottom).saturating_sub(top),
            )
        }
        _ => return Err(bad()),
    };
    if rows.is_empty()
        || cols.is_empty()
        || head > rows.len()
        || rows.iter().any(|&r| r as usize >= s.rows())
        || cols.iter().any(|&c| c >= s.columns())
    {
        return Err(bad());
    }
    let a = Slice {
        store: s,
        rows,
        cols,
        head,
    };
    let format = p["format"].as_str().ok_or_else(bad)?;
    match format {
        "xlsx" => a.xlsx(path)?,
        "html" => {
            let mut writer = BufWriter::new(File::create(path)?);
            a.html(&mut writer, p, false)?;
            writer.flush()?
        }
        "pdf" => {
            if rows.len().saturating_mul(cols.len()) > 120_000 || cols.len() > 32 {
                return Err(FfError::invalid(
                    "Choose up to 32 columns and 120,000 cells to print at a time.",
                ));
            }
            let mut html = Vec::new();
            a.html(&mut html, p, true)?;
            let width = (cols.len() as f64 * 95. + 52.).clamp(595., 3160.);
            let (mut doc, _) =
                crate::builtin::page(std::str::from_utf8(&html).map_err(|_| bad())?, Some([width, 842., 26.]))?;
            let bytes = doc.save()?;
            ff_pdf::Doc::open(&bytes, None)?;
            std::fs::write(path, bytes)?;
        }
        "csv" | "sql" | "md" | "json" => a.text(path, format)?,
        _ => return Err(bad()),
    }
    Ok(json!({"rows":rows.len(),"columns":cols.len()}))
}
fn html(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
impl Slice<'_> {
    fn text(&self, path: &Path, format: &str) -> Result<()> {
        let mut out = BufWriter::new(File::create(path)?);
        if format == "json" {
            write!(out, "[")?
        }
        if format == "sql" {
            write!(out, "BEGIN;\nCREATE TABLE \"Sheet\" (")?;
            for c in 0..self.cols.len() {
                if c > 0 {
                    write!(out, ",")?
                }
                write!(out, "\"{}\" TEXT", crate::ooxml::column(c))?
            }
            writeln!(out, ");")?;
        }
        for (i, &r) in self.rows.iter().enumerate() {
            match format {
                "json" => write!(out, "{}[", if i == 0 { "" } else { ",\n" })?,
                "sql" => write!(out, "INSERT INTO \"Sheet\" VALUES (")?,
                "md" => write!(out, "|")?,
                _ => {}
            }
            for (j, &col) in self.cols.iter().enumerate() {
                let val = self.store.value(r as usize, col);
                if j > 0 && format != "md" {
                    write!(out, ",")?
                }
                match format {
                    "json" => serde_json::to_writer(&mut out, &val).map_err(|_| bad())?,
                    "sql" => {
                        if val.contains(['\0', '\\']) {
                            write!(out, "CAST(X'")?;
                            for b in val.as_bytes() {
                                write!(out, "{b:02x}")?
                            }
                            write!(out, "' AS TEXT)")?
                        } else {
                            write!(out, "'{}'", val.replace('\'', "''"))?
                        }
                    }
                    "md" => {
                        let mut text = html(&val).replace('\r', "").replace('\n', "<br>");
                        for token in ['\\', '|', '*', '_', '[', ']', '~', char::from(96)] {
                            text = text.replace(token, &format!("\\{token}"))
                        }
                        write!(out, " {text} |")?
                    }
                    _ => {
                        let text = crate::data::safe_spreadsheet_text(&val);
                        if text.contains([',', '"', '\r', '\n']) {
                            write!(out, "\"{}\"", text.replace('"', "\"\""))?
                        } else {
                            out.write_all(text.as_bytes())?
                        }
                    }
                }
            }
            match format {
                "json" => write!(out, "]")?,
                "sql" => writeln!(out, ");")?,
                "md" if i == 0 => writeln!(out, "\n|{}", " --- |".repeat(self.cols.len()))?,
                "md" => writeln!(out)?,
                _ => write!(out, "\r\n")?,
            }
        }
        if format == "json" {
            writeln!(out, "]")?
        }
        if format == "sql" {
            writeln!(out, "COMMIT;")?
        }
        Ok(out.flush()?)
    }
    fn html(&self, out: &mut impl Write, p: &Value, print: bool) -> Result<()> {
        write!(out,"<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>Sheet</title><style>body{{font:10pt sans-serif}}table{{border-collapse:collapse;width:100%}}td,th{{text-align:left;padding:4px;border:1px solid #becdc7;white-space:pre-wrap;overflow-wrap:anywhere}}th{{background:#e0f2eb}}tr{{break-inside:avoid}}</style></head><body>")?;
        let size = p["breakEvery"].as_u64().unwrap_or(0) as usize;
        let size = if size == 0 { self.rows.len() } else { size };
        let repeat = p["repeatHeading"] != false;
        let mut total = 0usize;
        let mut row = |r: u32, tag: &str, out: &mut dyn Write| -> Result<()> {
            write!(out, "<tr>")?;
            for &c in self.cols {
                let text = self.store.value(r as usize, c);
                total = total.saturating_add(text.len() + 12);
                if print && total > 8 * 1024 * 1024 {
                    return Err(FfError::invalid("Shorten the print range or export HTML."));
                }
                write!(out, "<{tag}>{}</{tag}>", html(&text))?;
            }
            Ok(write!(out, "</tr>")?)
        };
        let body = &self.rows[self.head..];
        for page in 0..body.len().div_ceil(size).max(1) {
            if page > 0 {
                write!(out, "<p style=\"page-break-before:always;margin:0\">&#160;</p>")?
            }
            write!(out, "<table>")?;
            if self.head > 0 && (repeat || page == 0) {
                if repeat {
                    write!(out, "<thead>")?
                }
                for r in &self.rows[..self.head] {
                    row(*r, "th", out)?
                }
                if repeat {
                    write!(out, "</thead>")?
                }
            }
            write!(out, "<tbody>")?;
            for r in body.iter().skip(page * size).take(size) {
                row(*r, "td", out)?
            }
            write!(out, "</tbody></table>")?;
        }
        Ok(write!(out, "</body></html>")?)
    }
    fn xlsx(&self, path: &Path) -> Result<()> {
        use zip::{write::SimpleFileOptions, ZipWriter};
        if self.cols.len() > 16384 || self.rows.len() > 1048576 {
            return Err(FfError::invalid("Choose a smaller range to fit an Excel sheet."));
        }
        let mut zip = ZipWriter::new(BufWriter::new(File::create(path)?));
        let opts = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .compression_level(Some(1));
        let sheet = sheet_name(self.store);
        for (name, data) in super::save::parts() {
            let data = if name == "xl/workbook.xml" {
                data.replace("name=\"Data\"", &format!("name=\"{sheet}\""))
            } else {
                data
            };
            zip.start_file(name, opts).map_err(|_| bad())?;
            zip.write_all(data.as_bytes())?
        }
        zip.start_file("xl/worksheets/sheet1.xml", opts).map_err(|_| bad())?;
        let names = (0..self.cols.len()).map(crate::ooxml::column).collect::<Vec<_>>();
        write!(zip,"{}<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><dimension ref=\"A1:{}{}\"/><sheetData>",crate::ooxml::HEAD,names.last().ok_or_else(bad)?,self.rows.len())?;
        let mut buf = Vec::new();
        for (i, &r) in self.rows.iter().enumerate() {
            let n = i + 1;
            write!(buf, "<row r=\"{n}\">")?;
            for (name, &c) in names.iter().zip(self.cols) {
                let row = r as usize;
                let raw = self.store.raw(row, c);
                write!(buf, "<c r=\"{name}{n}\"")?;
                if !raw.is_empty()
                    && self.store.cell_kind(row, c) == ff_core::SheetKind::Number
                    && (super::formula::number(raw).is_ok() || self.store.exact(row, c).is_some())
                {
                    write!(buf, "><v>{}</v></c>", raw.trim_ascii())?
                } else {
                    super::save::literal(&mut buf, &self.store.value(row, c))?
                }
                if buf.len() > 65536 {
                    zip.write_all(&buf)?;
                    buf.clear()
                }
            }
            write!(buf, "</row>")?;
        }
        zip.write_all(&buf)?;
        write!(zip, "</sheetData></worksheet>")?;
        zip.finish().map_err(|_| bad())?.flush()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_copy_of_the_values_keeps_the_name_of_its_sheet() {
        let dir = tempfile::tempdir().unwrap();
        let blank = dir.path().join("blank.xlsx");
        super::super::save::blank(File::create(&blank).unwrap()).unwrap();
        for (given, expected) in [("Costs & \"more\" <1>", "Costs & \"more\" <1>"), ("Kosten", "Kosten")] {
            let named = dir.path().join("named.xlsx");
            let make = json!({"sheet":"Data","edits":[{"row":1,"column":1,"kind":"text","value":"Item"}],
                "steps":[{"op":"renameSheet","name":given}]});
            super::super::edit::run(&blank, "named.xlsx", &make, Some(&named)).unwrap();
            let store = Store::open(File::open(&named).unwrap(), "named.xlsx", "", &Default::default()).unwrap();
            let out = dir.path().join("values.xlsx");
            export(&store, &json!({"format":"xlsx","scope":"all"}), &out, &[], &[], 0).unwrap();
            let copy = Store::open(File::open(&out).unwrap(), "values.xlsx", "", &Default::default()).unwrap();
            assert_eq!(copy.source_name(), expected);
        }
    }
    #[test]
    fn a_filtered_excel_copy_keeps_amounts_numeric_and_identifiers_literal() {
        let bytes = b"ID,Amount,Version\n0001,450.00,1.01\n0002,125.01,1.10\n0003,-5.50,2.22\n";
        let store = Store::open(std::io::Cursor::new(bytes), "items.csv", "", &Default::default()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("amounts.xlsx");
        export(
            &store,
            &json!({"format":"xlsx","scope":"visible"}),
            &path,
            &[0, 3, 1],
            &[2, 1, 0],
            1,
        )
        .unwrap();
        let saved = Store::open(File::open(path).unwrap(), "amounts.xlsx", "", &Default::default()).unwrap();
        assert_eq!(saved.details(1, 0).kind, ff_core::SheetKind::Text);
        assert_eq!(saved.raw(2, 2), "0001");
        for (row, amount) in [(1, -5.5), (2, 450.)] {
            assert_eq!(saved.details(row, 1).kind, ff_core::SheetKind::Number);
            assert_eq!(saved.raw(row, 1).parse::<f64>().unwrap(), amount);
        }
    }

    #[test]
    fn scoped_excel_and_print_never_export_unselected_rows() {
        let bytes = b"ID,Note\n002,Other\n003,Chosen\n";
        let store = Store::open(std::io::Cursor::new(bytes), "items.csv", "", &Default::default()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut p = json!({"format":"xlsx","scope":"selection","selection":{"firstRow":3,"lastRow":3,"firstColumn":1,"lastColumn":2}});
        let path = dir.path().join("chosen.xlsx");
        export(&store, &p, &path, &[0, 1, 2], &[0, 1], 1).unwrap();
        let reopened = Store::open(
            std::fs::File::open(&path).unwrap(),
            "chosen.xlsx",
            "",
            &Default::default(),
        )
        .unwrap();
        assert_eq!(reopened.rows(), 1);
        assert_eq!(reopened.raw(0, 0), "003");
        assert_eq!(reopened.raw(0, 1), "Chosen");
        p["format"] = json!("pdf");
        p["scope"] = json!("all");
        p["breakEvery"] = json!(1);
        let path = dir.path().join("all.pdf");
        export(&store, &p, &path, &[0, 2], &[0, 1], 1).unwrap();
        let pdf = lopdf::Document::load(path).unwrap();
        assert_eq!(pdf.get_pages().len(), 2);
        p["scope"] = json!("selection");
        p["selection"]["lastRow"] = json!(300);
        assert!(export(&store, &p, &dir.path().join("bad"), &[0, 1, 2], &[0, 1], 1).is_err());
    }

    #[test]
    fn text_exports_follow_the_worker_view_and_escape_untrusted_input() {
        let bytes = b"ID,Note\n002,Other\n003,Quote's <b>|\n";
        let store = Store::open(std::io::Cursor::new(bytes), "items.csv", "", &Default::default()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        for (ext, detail) in [
            ("html", "&lt;b&gt;"),
            ("sql", "Quote''s"),
            ("md", "\\|"),
            ("json", "003"),
            ("csv", "003"),
        ] {
            let path = dir.path().join(ext);
            export(
                &store,
                &json!({"format":ext,"scope":"visible"}),
                &path,
                &[0, 2],
                &[0, 1],
                1,
            )
            .unwrap();
            let data = std::fs::read_to_string(path).unwrap();
            assert!(
                data.contains(detail) && data.contains("003") && !data.contains("Other"),
                "{ext} {data}"
            );
        }
    }
}
