//! A new Excel workbook from a delimited file. The broker owns the destination.
//! It must verify the private copy and never replace the source.
use super::{
    formula::{number, Formula},
    store::Store,
};
use crate::ooxml::{column, rels, types, HEAD, REL};
use ff_core::{FfError, Result};
use std::io::{BufRead, BufReader, Read, Seek, Write};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

#[path = "save_changes.rs"]
mod changes;
pub use changes::edited;
use changes::Changes;

const NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const SHEET: &str = "xl/worksheets/sheet1.xml";
const BLOCK: usize = 64 * 1024;
const MAX_XML: usize = (2 << 30) - BLOCK;

pub(super) fn parts() -> [(&'static str, String); 5] {
    [
        (
            "[Content_Types].xml",
            types(&[
                ("/xl/workbook.xml".into(), "spreadsheetml.sheet.main"),
                ("/xl/styles.xml".into(), "spreadsheetml.styles"),
                ("/xl/worksheets/sheet1.xml".into(), "spreadsheetml.worksheet"),
            ]),
        ),
        ("_rels/.rels", rels(&[("d1", "officeDocument", "xl/workbook.xml")])),
        (
            "xl/workbook.xml",
            format!(
                r#"{HEAD}<workbook xmlns="{NS}" xmlns:r="{REL}"><sheets><sheet name="Data" sheetId="1" r:id="r1"/></sheets><calcPr calcId="0" fullCalcOnLoad="1"/></workbook>"#
            ),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            rels(&[
                ("r1", "worksheet", "worksheets/sheet1.xml"),
                ("st", "styles", "styles.xml"),
            ]),
        ),
        (
            "xl/styles.xml",
            format!(
                r#"{HEAD}<styleSheet xmlns="{NS}"><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#
            ),
        ),
    ]
}

fn limit() -> FfError {
    FfError::invalid("This view is too large for one Excel sheet. Filter the rows or save a CSV copy.")
}

fn check(
    store: &Store,
    order: &[u32],
    heading: usize,
    calculated: Option<(&str, &Formula)>,
    edited: bool,
) -> Result<Vec<bool>> {
    // A copy with edits keeps what is hidden. One of the visible rows can't.
    let hides = !store.hidden_rows().is_empty() || !store.hidden_columns().is_empty();
    if !matches!(store.summary().kind.as_str(), "csv" | "tsv" | "ods") || hides && !edited {
        return Err(FfError::invalid("Choose a CSV or TSV file to make an Excel copy."));
    }
    let columns = store.columns() + usize::from(calculated.is_some());
    if order.len() > 1_048_576 || columns > 16_384 || order.len().saturating_mul(columns) > super::store::MAX_SPANS {
        return Err(limit());
    }
    if store.columns() == 0 || heading == 0 || heading > order.len() || heading != store.heading() + 1 {
        return Err(FfError::invalid("Choose a sheet with a heading row."));
    }
    let mut seen = vec![false; store.rows()];
    for (i, &r) in order.iter().enumerate() {
        let r = r as usize;
        if r >= store.rows() || seen[r] || i < heading && r != i {
            return Err(FfError::invalid("Reopen the sheet and try the export again."));
        }
        seen[r] = true;
    }
    let mut numeric = vec![false; store.columns()];
    if let Some((title, formula)) = calculated {
        if title.trim().is_empty() || title.len() > 512 {
            return Err(FfError::invalid("Choose a short heading for the formula."));
        }
        for c in formula.references() {
            *numeric
                .get_mut(c)
                .ok_or_else(|| FfError::invalid("Check the formula columns."))? = true;
        }
    }
    Ok(numeric)
}

pub(super) fn escape(buf: &mut Vec<u8>, text: &str) -> Result<()> {
    if text.len() > 32_767 && text.encode_utf16().count() > 32_767 {
        return Err(FfError::invalid(
            "One value is too long for Excel. Save a CSV copy instead.",
        ));
    }
    let bytes = text.as_bytes();
    let mut start = 0;
    let mut breaks = 0;
    for (i, &ch) in bytes.iter().enumerate() {
        let replacement: &[u8] = match ch {
            b'&' => b"&amp;",
            b'<' => b"&lt;",
            b'>' => b"&gt;",
            b'\r' => b"&#13;",
            b'\n' => {
                breaks += 1;
                if breaks > 253 {
                    return Err(limit());
                }
                continue;
            }
            b'\t' => continue,
            b'_' if bytes.get(i + 1) == Some(&b'x')
                && bytes.get(i + 6) == Some(&b'_')
                && bytes[i + 2..i + 6].iter().all(u8::is_ascii_hexdigit) =>
            {
                b"_x005F_"
            }
            _ if ch < 32 || ch == 0xef && matches!(bytes.get(i..i + 3), Some([0xef, 0xbf, 0xbe | 0xbf])) => {
                return Err(FfError::invalid(
                    "A cell contains a character Excel cannot keep. Save a CSV copy instead.",
                ))
            }
            _ => continue,
        };
        buf.extend_from_slice(&bytes[start..i]);
        buf.extend_from_slice(replacement);
        start = i + 1;
    }
    buf.extend_from_slice(&bytes[start..]);
    Ok(())
}

pub(super) fn literal(buf: &mut Vec<u8>, text: &str) -> Result<()> {
    if text.is_empty() {
        buf.extend_from_slice(b"/>");
        return Ok(());
    }
    buf.extend_from_slice(br#" t="inlineStr"><is><t xml:space="preserve">"#);
    escape(buf, text)?;
    buf.extend_from_slice(b"</t></is></c>");
    Ok(())
}

fn sheet(
    store: &Store,
    order: &[u32],
    heading: usize,
    calculated: Option<(&str, &Formula)>,
    numeric: &[bool],
    changes: Option<&Changes>,
    mut send: impl FnMut(&[u8]) -> Result<()>,
) -> Result<()> {
    let labels: Vec<_> = (0..store.columns()).map(column).collect();
    let extra = column(store.columns());
    let last = if calculated.is_some() {
        &extra
    } else {
        &labels[labels.len() - 1]
    };
    let mut buf = Vec::with_capacity(BLOCK);
    let mut left = MAX_XML;
    // A quoted CSV field may span physical lines. In an edited workbook,
    // formula addresses must still identify the same source cells.
    let preserve_rows = changes.is_some_and(|c| !c.formulas.is_empty());
    let last_row = if preserve_rows {
        store.source_row(order.len() - 1)
    } else {
        order.len()
    };
    if last_row > 1_048_576 {
        return Err(limit());
    }
    write!(
        buf,
        r#"{HEAD}<worksheet xmlns="{NS}"><dimension ref="A1:{last}{}"/>"#,
        last_row
    )?;
    if !store.hidden_columns().is_empty() {
        buf.extend_from_slice(b"<cols>");
        for c in store.hidden_columns() {
            write!(buf, r#"<col min="{c}" max="{c}" hidden="1"/>"#)?;
        }
        buf.extend_from_slice(b"</cols>");
    }
    buf.extend_from_slice(b"<sheetData>");
    for (i, &row) in order.iter().enumerate() {
        let source = row as usize;
        let dest = if preserve_rows { store.source_row(source) } else { i + 1 };
        let hide = if store.hides_row(store.source_row(source)) {
            r#" hidden="1""#
        } else {
            ""
        };
        write!(buf, r#"<row r="{dest}"{hide}>"#)?;
        for (c, label) in labels.iter().enumerate() {
            write!(buf, r#"<c r="{label}{dest}""#)?;
            let raw = store.raw(source, c);
            // Referenced values must be actual numbers: Excel SUM ignores strings.
            // Every other source field is literal, even if it starts with '='.
            if let Some((changes, cell)) = changes.zip(store.changed(source, c)) {
                changes.write(&mut buf, cell, source, c, false)?;
            } else if let Some((changes, cell)) = changes.zip(store.filled(source, c)) {
                changes.write(&mut buf, &cell, source, c, true)?;
            } else if changes.is_some()
                && i >= heading
                && store.inferred.get(c) == Some(&ff_core::SheetKind::Number)
                && number(raw).is_ok()
            {
                write!(buf, "><v>{}</v></c>", raw.trim())?;
            } else if dest > heading && numeric[c] {
                let n = number(raw)?;
                write!(buf, "><v>{n}</v></c>")?;
            } else {
                literal(&mut buf, raw)?;
            }
            if buf.len() >= BLOCK {
                left = left.checked_sub(buf.len()).ok_or_else(limit)?;
                send(&buf)?;
                buf.clear()
            }
        }
        if let Some((title, formula)) = calculated {
            if dest == heading {
                write!(buf, r#"<c r="{extra}{dest}""#)?;
                literal(&mut buf, title)?;
            } else if dest > heading {
                let value = formula.value(store, source)?;
                let expression = formula.excel(dest);
                if !value.is_finite() || expression.len() > 8192 || expression.starts_with('=') {
                    return Err(FfError::invalid("Check the calculated column before exporting."));
                }
                write!(buf, r#"<c r="{extra}{dest}"><f>"#)?;
                escape(&mut buf, &expression)?;
                write!(buf, "</f><v>{value}</v></c>")?;
            }
        }
        buf.extend_from_slice(b"</row>");
    }
    buf.extend_from_slice(b"</sheetData></worksheet>");
    if buf.len() > left {
        return Err(limit());
    }
    send(&buf)
}

pub fn export(
    out: impl Write + Seek,
    store: &Store,
    order: &[u32],
    heading: usize,
    calculated: Option<(&str, &Formula)>,
) -> Result<()> {
    export_inner(out, store, order, heading, calculated, None)
}
fn export_inner(
    out: impl Write + Seek,
    store: &Store,
    order: &[u32],
    heading: usize,
    calculated: Option<(&str, &Formula)>,
    changes: Option<&Changes>,
) -> Result<()> {
    let numeric = check(store, order, heading, calculated, changes.is_some())?;
    let mut writer = ZipWriter::new(out);
    let opt = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .compression_level(Some(1))
        .last_modified_time(zip::DateTime::default());
    let failed = |_| FfError::invalid("Could not write the Excel copy. Check free space and try again.");
    for (name, body) in changes.map_or_else(|| parts().to_vec(), Changes::files) {
        writer.start_file(name, opt).map_err(failed)?;
        writer.write_all(body.as_bytes())?;
    }
    writer.start_file(SHEET, opt).map_err(failed)?;
    sheet(store, order, heading, calculated, &numeric, changes, |bytes| {
        Ok(writer.write_all(bytes)?)
    })?;
    writer.finish().map_err(failed)?.flush()?;
    Ok(())
}

fn mismatch() -> FfError {
    FfError::verify("The Excel copy did not match the selected rows. Try a new copy.")
}

/// Check the entire decompressed worksheet, including formulas and cached results,
/// without holding another million-row table in memory.
pub fn verify(
    input: impl Read + Seek,
    store: &Store,
    order: &[u32],
    heading: usize,
    calculated: Option<(&str, &Formula)>,
) -> Result<()> {
    verify_inner(input, store, order, heading, calculated, None)
}
fn verify_inner(
    input: impl Read + Seek,
    store: &Store,
    order: &[u32],
    heading: usize,
    calculated: Option<(&str, &Formula)>,
    changes: Option<&Changes>,
) -> Result<()> {
    let numeric = check(store, order, heading, calculated, changes.is_some())?;
    let mut zip = ZipArchive::new(input).map_err(|_| mismatch())?;
    let metadata = changes.map_or_else(|| parts().to_vec(), Changes::files);
    if zip.len() != metadata.len() + 1 {
        return Err(mismatch());
    }
    for (name, expected) in metadata {
        let mut part = zip.by_name(name).map_err(|_| mismatch())?;
        let mut bytes = Vec::new();
        (&mut part)
            .take(expected.len() as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| mismatch())?;
        if bytes != expected.as_bytes() {
            return Err(mismatch());
        }
    }
    let mut reader = BufReader::with_capacity(BLOCK, zip.by_name(SHEET).map_err(|_| mismatch())?);
    sheet(store, order, heading, calculated, &numeric, changes, |mut want| {
        while !want.is_empty() {
            let got = reader.fill_buf().map_err(|_| mismatch())?;
            let n = got.len().min(want.len());
            if n == 0 || got[..n] != want[..n] {
                return Err(mismatch());
            }
            reader.consume(n);
            want = &want[n..];
        }
        Ok(())
    })?;
    if !reader.fill_buf().map_err(|_| mismatch())?.is_empty() {
        return Err(mismatch());
    }
    Ok(())
}
/// Only the last blank cell is stored. The reader fills in intervening empty rows.
/// An empty sheet with room to write.
pub(super) fn blank_sheet() -> String {
    format!(
        r#"{HEAD}<worksheet xmlns="{NS}"><dimension ref="A1:AZ1000"/><sheetData><row r="1"><c r="A1"/></row><row r="1000"><c r="AZ1000"/></row></sheetData></worksheet>"#
    )
}
pub fn blank(out: impl Write + Seek) -> Result<()> {
    let mut writer = ZipWriter::new(out);
    let opt = SimpleFileOptions::default();
    let failed = |_| FfError::invalid("Could not create a blank workbook.");
    for (name, body) in parts() {
        writer.start_file(name, opt).map_err(failed)?;
        writer.write_all(body.as_bytes())?;
    }
    writer.start_file(SHEET, opt).map_err(failed)?;
    writer.write_all(blank_sheet().as_bytes())?;
    writer.finish().map_err(failed)?.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn sample(text: &str, name: &str) -> Store {
        Store::open(Cursor::new(text.as_bytes()), name, "", &Default::default()).unwrap()
    }

    #[test]
    fn formatting_an_imported_value_never_authorizes_its_original_formula() {
        let mut store = sample("Task,Cost\nBill,12\n", "orders.csv");
        let mut imported = store.details(1, 1);
        imported.formula = Some("unknown_imported_function()".into());
        store.changes(std::collections::HashMap::from([((1, 1), imported)]));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("copy.xlsx");
        edited(
            &path,
            &store,
            &serde_json::json!([{"row":2,"column":2,"style":{"bold":true}}]),
        )
        .unwrap();
        let copy = Store::open(std::fs::File::open(path).unwrap(), "copy.xlsx", "", &Default::default()).unwrap();
        assert_eq!(copy.raw(1, 1), "12");
        assert!(copy.details(1, 1).formula.is_none());
        assert!(copy.looks()[copy.details(1, 1).look].bold);
    }

    #[test]
    fn reopens_filtered_tsv_with_live_formulas_literal_inputs_and_precise_codes() {
        let input=sample("ID\tQty\tPrice\tNote\n000123\t4\t2.25\t=SUM(9)\n000124\t1\t1\tHidden\n000125\t3\t0.5\t\"  <&>\nOrder 5  \"\n","orders.tsv");
        let formula = Formula::compile("B2*C2", 2, 4).unwrap();
        let calc = Some(("Amount", &formula));
        let order = [0, 3, 1];
        let mut out = Cursor::new(Vec::new());
        export(&mut out, &input, &order, 1, calc).unwrap();
        verify(Cursor::new(out.get_ref()), &input, &order, 1, calc).unwrap();
        assert!(verify(Cursor::new(out.get_ref()), &input, &[0, 1, 3], 1, calc).is_err());
        let copy = Store::open(Cursor::new(out.get_ref()), "review.xlsx", "", &Default::default()).unwrap();
        assert_eq!((copy.rows(), copy.columns()), (3, 5));
        assert_eq!(copy.raw(0, 4), "Amount");
        assert_eq!(copy.raw(1, 0), "000125");
        assert_eq!(copy.raw(1, 3), "  <&>\nOrder 5  ");
        assert_eq!(copy.raw(2, 3), "=SUM(9)");
        assert_eq!(copy.details(2, 3).formula, None);
        assert_eq!(copy.details(1, 4).formula.as_deref(), Some(formula.excel(2).as_str()));
        assert_eq!(copy.details(2, 4).formula.as_deref(), Some(formula.excel(3).as_str()));
        assert_eq!(copy.raw(1, 4), "1.5");
        assert_eq!(copy.raw(2, 4), "9");
        assert!(export(Cursor::new(Vec::new()), &copy, &order, 1, None).is_err());
        out.get_mut().truncate(100);
        assert!(verify(Cursor::new(out.into_inner()), &input, &order, 1, calc).is_err());
    }

    #[test]
    fn quoted_csv_codes_and_empty_cells_are_literal_without_a_calculated_column() {
        let input = sample(
            "Text,Data\n\"1,020\",\n+SUM(1),0001\n1234567890123456789,0.10\n",
            "codes.csv",
        );
        let mut out = Cursor::new(Vec::new());
        export(&mut out, &input, &[0, 1, 2, 3], 1, None).unwrap();
        let copy = Store::open(Cursor::new(out.into_inner()), "records.xlsx", "", &Default::default()).unwrap();
        for r in 0..4 {
            for c in 0..2 {
                assert_eq!(copy.raw(r, c), input.raw(r, c));
                assert_eq!(copy.details(r, c).formula, None);
            }
        }
    }

    #[test]
    fn unsupported_numeric_inputs_and_unsafe_sizes_never_pass_export() {
        let formula = Formula::compile("B2*2", 2, 2).unwrap();
        for value in ["", "\"1,200\"", "000123", "1234567890123456789", "=1+1"] {
            let input = sample(&format!("Label,Value\nID,{value}\n"), "codes.csv");
            assert!(export(Cursor::new(Vec::new()), &input, &[0, 1], 1, Some(("Total", &formula))).is_err());
        }
        let input = sample("ID,Qty\n0001,1\n", "orders.csv");
        for rows in [&[0, 2][..], &[0, 1, 1][..], &[1, 0][..]] {
            assert!(export(Cursor::new(Vec::new()), &input, rows, 1, None).is_err());
        }
        let input = sample(&format!("ID,Note\n1,{}\n", "x".repeat(32_768)), "orders.csv");
        assert!(export(Cursor::new(Vec::new()), &input, &[0, 1], 1, None).is_err());
    }
}
