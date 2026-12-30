//! Make a private, handle-backed table from an already redacted response.
//! Visit a JSON array twice. The second pass knows every column, even one
//! that first appears on the final record. Only one row is held at a time.
//!
//! The table is a plain file, so a value that is a secret of the project, or looks like one, is covered. The page does the
//! same in `cover.ts` for an answer that fits there.
use ff_convert::devtools::masking::{key_sensitive, text_has_secret, value_has_credential_shape};
use ff_core::{secrets::Secrets, FfError, Result};
use serde::de::{Error, SeqAccess, Visitor};
use serde::Deserializer;
use serde_json::Value;
use std::{
    borrow::Cow,
    collections::BTreeSet,
    fmt,
    fs::File,
    io::{BufWriter, Read, Write},
    path::Path,
};

const LIMIT: usize = 100 << 20;
const MASK: &str = "•••••••• (masked)";
fn invalid() -> FfError {
    FfError::invalid("Choose a CSV response or a JSON array of records with up to 512 fields.")
}
fn cell(out: &mut String, text: &str) {
    out.push('"');
    for piece in text.split_inclusive('"') {
        out.push_str(piece);
        if piece.ends_with('"') {
            out.push('"')
        }
    }
    out.push('"');
}
/// Whether what a field or a column holds is covered for its name. A product code or the state of an order stays, unless it
/// is as long as a key.
fn hides(name: &str, value: &str) -> bool {
    let text = name.trim();
    if text.eq_ignore_ascii_case("authorization") {
        return true;
    }
    if !key_sensitive(text) {
        return false;
    }
    let mut others = String::new();
    let mut last = ' ';
    for c in text.chars() {
        if c.is_ascii_uppercase() && (last.is_ascii_lowercase() || last.is_ascii_digit()) {
            others.push('_');
        }
        others.push(if c.is_alphabetic() || c.is_ascii_digit() {
            c
        } else {
            '_'
        });
        last = c;
    }
    let ordinary = |word: &&str| {
        !["code", "codes", "state", "states"]
            .iter()
            .any(|w| w.eq_ignore_ascii_case(word))
    };
    let others: Vec<&str> = others.split('_').filter(ordinary).collect();
    let everyday = [
        "key",
        "keys",
        "ticket",
        "tickets",
        "seed",
        "license",
        "certificate",
        "basic",
        "confirm",
        "api",
    ];
    let value = value.trim();
    (key_sensitive(&others.join("_")) && !everyday.iter().any(|w| w.eq_ignore_ascii_case(text)))
        || (value.encode_utf16().count() >= 16 && !value.contains(char::is_whitespace))
}
fn looks_secret(text: &str) -> bool {
    // Most cells are short words and numbers.
    let plain = text.len() < 7 && text.bytes().all(|c| c.is_ascii_alphanumeric());
    !plain && (value_has_credential_shape(text) || text_has_secret(text))
}
fn covered_name(name: &str, known: &Secrets) -> String {
    if looks_secret(name) {
        MASK.to_owned()
    } else {
        known.cover(name, MASK).into_owned()
    }
}
fn cover(value: &mut Value, known: &Secrets) -> Result<()> {
    let hidden = match value {
        Value::Null => false,
        Value::Array(items) => {
            for item in items {
                cover(item, known)?;
            }
            false
        }
        Value::Object(entries) => {
            for (name, mut item) in std::mem::take(entries) {
                cover_field(&name, &mut item, known)?;
                if entries.insert(covered_name(&name, known), item).is_some() {
                    return Err(invalid());
                }
            }
            false
        }
        Value::String(text) => {
            let hidden = looks_secret(text);
            if let Cow::Owned(clean) = known.cover(text, MASK) {
                *text = clean;
            }
            hidden
        }
        Value::Bool(_) | Value::Number(_) => known.held_by(&value.to_string()),
    };
    if hidden {
        *value = MASK.into();
    }
    Ok(())
}
fn cover_field(name: &str, value: &mut Value, known: &Secrets) -> Result<()> {
    let hidden = match &*value {
        Value::Null => false,
        Value::String(text) => hides(name, text),
        // A field that holds others has no value of its own.
        Value::Array(_) | Value::Object(_) => hides(name, ""),
        other => hides(name, &other.to_string()),
    };
    if hidden {
        *value = MASK.into();
        Ok(())
    } else {
        cover(value, known)
    }
}

/// Read a whole record before writing any of it. Only unquoted separators in the heading identify columns.
fn record<'a>(text: &'a str, signs: &[u8], cells: &mut Vec<&'a str>) -> Result<(usize, bool)> {
    let bytes = text.as_bytes();
    let mut from = 0;
    let mut uncertain = false;
    cells.clear();
    loop {
        // Do not buffer more columns than the receiving sheet can hold.
        if cells.len() >= 16_384 {
            return Err(invalid());
        }
        let mut to = from + bytes[from..].iter().take_while(|c| **c == b' ').count();
        let quoted = bytes.get(to) == Some(&b'"');
        if quoted {
            to += 1;
            while to < bytes.len() {
                if bytes[to] == b'"' {
                    if bytes.get(to + 1) != Some(&b'"') {
                        break;
                    }
                    to += 1;
                }
                to += 1;
            }
            if to == bytes.len() {
                uncertain = true;
            } else {
                to += 1;
            }
        }
        while to < bytes.len() && !matches!(bytes[to], b'\r' | b'\n') && !signs.contains(&bytes[to]) {
            uncertain |= if quoted { bytes[to] != b' ' } else { bytes[to] == b'"' };
            to += 1;
        }
        cells.push(&text[from..to]);
        if to == bytes.len() || matches!(bytes[to], b'\r' | b'\n') {
            return Ok((to, uncertain));
        }
        uncertain |= bytes[to] != bytes[cells[0].len()];
        from = to + 1;
    }
}
fn write_columns(text: &str, known: &Secrets, out: &mut impl Write) -> Result<()> {
    // An Excel separator line is not the heading. The sheet reader detects the separator from the actual columns.
    let start = text.trim_start_matches([' ', '\r', '\n']);
    let text = match start.split_once(['\r', '\n']) {
        Some((line, rows))
            if line
                .trim()
                .trim_matches('"')
                .split_once('=')
                .is_some_and(|(key, value)| {
                    key.trim_end().eq_ignore_ascii_case("sep") && value.trim_start_matches(' ').chars().count() <= 1
                }) =>
        {
            rows.trim_start_matches([' ', '\r', '\n', '\u{feff}'])
        }
        _ => text,
    };
    // A secret can hold a separator, so it is looked for before the text is taken apart.
    let text = known.cover(text, MASK);
    let mut rest = text.as_ref();
    let mut names: Vec<String> = Vec::new();
    let mut cells = Vec::new();
    let mut sign = b',';
    let mut protect = false;
    loop {
        let row = rest.trim_start_matches(['\r', '\n']);
        out.write_all(&rest.as_bytes()[..rest.len() - row.len()])?;
        let heading = names.is_empty();
        if row.is_empty() && !heading {
            return Ok(());
        }
        let signs: &[u8] = if heading { b",;\t|" } else { std::slice::from_ref(&sign) };
        let (end, uncertain) = record(row, signs, &mut cells)?;
        if heading {
            if uncertain || cells.len() < 2 {
                return Err(invalid());
            }
            sign = row.as_bytes()[cells[0].len()];
        } else if protect && (uncertain || cells.len() != names.len()) {
            // A missing or extra cell can put the secret under an ordinary name.
            return Err(invalid());
        }
        for (column, cell) in cells.iter().enumerate() {
            if column > 0 {
                out.write_all(&[sign])?;
            }
            let plain = cell.trim();
            let value: Cow<str> = match plain.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
                Some(inner) => inner.replace("\"\"", "\"").into(),
                None => plain.into(),
            };
            let below = !heading
                && names
                    .get(column)
                    .is_some_and(|name| name.contains(MASK) || hides(name, &value));
            let hidden = !value.is_empty() && (below || known.held_by(&value) || looks_secret(&value));
            if heading {
                let name = if hidden { MASK.to_owned() } else { value.into_owned() };
                protect |= name.contains(MASK) || key_sensitive(&name);
                names.push(name);
            }
            if hidden {
                write!(out, "\"{MASK}\"")?;
            } else {
                out.write_all(cell.as_bytes())?;
            }
        }
        if heading {
            // Ordinary CSV headings may repeat. Only masking can make distinct names here coincide.
            let mut masked = BTreeSet::new();
            if names.iter().any(|name| name.contains(MASK) && !masked.insert(name)) {
                return Err(invalid());
            }
        }
        rest = &row[end..];
    }
}
struct Rows<'a> {
    known: &'a Secrets,
    keys: &'a mut BTreeSet<String>,
    out: Option<&'a mut BufWriter<File>>,
}
impl<'de> Visitor<'de> for Rows<'_> {
    type Value = usize;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("records")
    }
    fn visit_seq<A: SeqAccess<'de>>(mut self, mut seq: A) -> std::result::Result<usize, A::Error> {
        let mut count = 0;
        let mut total = 0usize;
        let mut line = String::new();
        while let Some(mut row) = seq.next_element::<Value>()? {
            let record = row.as_object_mut().ok_or_else(|| A::Error::custom("record"))?;
            count += 1;
            if count > 5_000_000 || record.len() > 512 {
                return Err(A::Error::custom("rows"));
            }
            if let Some(writer) = self.out.as_deref_mut() {
                line.clear();
                for (i, key) in self.keys.iter().enumerate() {
                    if i > 0 {
                        line.push(',')
                    }
                    if let Some(value) = record.get_mut(key) {
                        cover_field(key, value, self.known).map_err(|_| A::Error::custom("duplicate field"))?;
                    }
                    match record.get(key) {
                        Some(Value::String(s)) => cell(&mut line, s),
                        None | Some(Value::Null) => {}
                        Some(v) => cell(&mut line, &v.to_string()),
                    }
                }
                line.push('\n');
                total = total.saturating_add(line.len());
                if total > 256 << 20 {
                    return Err(A::Error::custom("size"));
                }
                writer.write_all(line.as_bytes()).map_err(A::Error::custom)?;
            } else {
                for key in record.keys() {
                    if key.len() > 512 || key.trim().is_empty() {
                        return Err(A::Error::custom("field"));
                    }
                    if !self.keys.contains(key) {
                        self.keys.insert(key.clone());
                    }
                }
                if self.keys.len() > 512 {
                    return Err(A::Error::custom("columns"));
                }
            }
        }
        Ok(count)
    }
}
fn pass(
    bytes: &[u8],
    keys: &mut BTreeSet<String>,
    out: Option<&mut BufWriter<File>>,
    known: &Secrets,
) -> Result<usize> {
    let mut des = serde_json::Deserializer::from_slice(bytes);
    let count = (&mut des)
        .deserialize_seq(Rows { known, keys, out })
        .map_err(|_| invalid())?;
    des.end().map_err(|_| invalid())?;
    Ok(count)
}
pub(super) fn write(source: &Path, out: &Path, secrets: &[String]) -> Result<()> {
    let known = Secrets::new(secrets);
    let mut bytes = Vec::new();
    File::open(source)?.take(LIMIT as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > LIMIT {
        return Err(invalid());
    }
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| invalid())?
        .trim_start_matches('\u{feff}');
    let data = text.trim_start();
    if data.starts_with('[') {
        let mut columns = BTreeSet::new();
        let count = pass(data.as_bytes(), &mut columns, None, &known)?;
        if columns.is_empty() || columns.len().saturating_mul(count) > 50_000_000 {
            return Err(invalid());
        }
        let mut line = String::new();
        let mut headings = BTreeSet::new();
        for (i, key) in columns.iter().enumerate() {
            if i > 0 {
                line.push(',')
            }
            let name = covered_name(key, &known);
            cell(&mut line, &name);
            if !headings.insert(name) {
                return Err(invalid());
            }
        }
        let mut writer = BufWriter::new(File::create(out)?);
        writeln!(writer, "{line}")?;
        if pass(data.as_bytes(), &mut columns, Some(&mut writer), &known)? != count {
            return Err(invalid());
        }
        writer.flush()?;
    } else if !data.starts_with(['{', '<']) && !text.contains('\0') {
        let mut writer = BufWriter::new(File::create(out)?);
        write_columns(text, &known, &mut writer)?;
        writer.flush()?;
    } else {
        return Err(invalid());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_fields_quoted_text_and_leading_zeroes_survive_the_handoff() {
        let dir = tempfile::tempdir().unwrap();
        let (src, dest) = (dir.path().join("answer"), dir.path().join("data.csv"));
        std::fs::write(&src, br#"[{"id":"0001","text":"a,\"b\""},{"id":"0002","late":true}]"#).unwrap();
        write(&src, &dest, &[]).unwrap();
        assert_eq!(
            std::fs::read_to_string(&dest).unwrap(),
            "\"id\",\"late\",\"text\"\n\"0001\",,\"a,\"\"b\"\"\"\n\"0002\",\"true\",\n"
        );
        for bad in [
            "[]",
            "[1,2]",
            "[{\"a\":7}] hidden",
            "[{\"a\":2},null]",
            "<html>a,b</html>",
        ] {
            std::fs::write(&src, bad).unwrap();
            assert!(write(&src, &dest, &[]).is_err());
        }
    }
    #[test]
    fn the_name_of_an_everyday_field_does_not_hide_it() {
        let names: Value = serde_json::from_str(include_str!("../../../tests/fixtures/answer-names.json")).unwrap();
        for (list, expected) in [("covered", true), ("plain", false)] {
            for name in names[list].as_array().unwrap() {
                assert_eq!(hides(name.as_str().unwrap(), "B-12"), expected, "{name}");
            }
        }
    }
    #[test]
    fn a_credential_used_as_a_column_name_is_covered_even_in_a_sparse_table() {
        let dir = tempfile::tempdir().unwrap();
        let (src, dest) = (dir.path().join("answer"), dir.path().join("data.csv"));
        let rows = (0..2001)
            .map(|i| {
                let key = match i % 500 {
                    0 => "Bearer synthetic-unregistered-value".to_owned(),
                    n => format!("v{n}"),
                };
                format!(r#"{{"{key}":{i}}}"#)
            })
            .collect::<Vec<_>>();
        std::fs::write(&src, format!("[{}]", rows.join(","))).unwrap();
        write(&src, &dest, &[]).unwrap();
        let text = std::fs::read_to_string(&dest).unwrap();
        assert!(!text.contains("synthetic-unregistered-value"));
        assert!(text.starts_with(&format!("\"{MASK}\",\"v1\",")));
        assert_eq!(text.lines().count(), 2002);
        assert!(text.lines().nth(2).unwrap().starts_with(",\"1\","));
    }
    #[test]
    fn nested_names_and_quoted_csv_headings_cannot_expose_credentials() {
        let dir = tempfile::tempdir().unwrap();
        let (src, dest) = (dir.path().join("answer"), dir.path().join("data.csv"));
        for body in [
            r#"[{"data":[{"Bearer synthetic-unregistered-value":1,"id":"kept"}]}]"#,
            "\"Bearer synthetic-unregistered-value\",id\r\n1,kept\r\n",
            "sep=,\r\nid,passwd\r\nkept,synthetic-unregistered-value\r\n",
            "\"SEP=;\"\nid;passwd\nkept;synthetic-unregistered-value\n",
        ] {
            std::fs::write(&src, body).unwrap();
            write(&src, &dest, &[]).unwrap();
            let text = std::fs::read_to_string(&dest).unwrap();
            assert!(!text.contains("synthetic-unregistered-value"));
            assert!(text.contains(MASK));
            assert!(text.contains("kept"));
        }
    }
    #[test]
    fn masking_cannot_merge_distinct_names() {
        let dir = tempfile::tempdir().unwrap();
        let (src, dest) = (dir.path().join("answer"), dir.path().join("data.csv"));
        for body in [
            r#"[{"Bearer first":1},{"Bearer second":2}]"#,
            r#"[{"data":[{"Bearer first":1,"Bearer second":2}]}]"#,
            r#"[{"left-blue":1,"left-gold":2}]"#,
            r#"[{"data":{"left-blue":1,"left-gold":2}}]"#,
            "Bearer first,\"Bearer second\"\n1,2",
            "left-blue,left-gold\n1,2",
        ] {
            std::fs::write(&src, body).unwrap();
            assert!(write(&src, &dest, &["blue".into(), "gold".into()]).is_err());
        }
    }
    #[test]
    fn quoted_separators_and_line_breaks_do_not_move_a_password_column() {
        let dir = tempfile::tempdir().unwrap();
        let (src, dest) = (dir.path().join("answer"), dir.path().join("data.csv"));
        let table = |body: &str| {
            std::fs::write(&src, body).unwrap();
            write(&src, &dest, &[]).unwrap();
            std::fs::read_to_string(&dest).unwrap().replace(MASK, "#")
        };
        assert_eq!(
            table("\"City;State;Zip\",password\r\nTown;XX;01234,synthetic-value\r\n"),
            "\"City;State;Zip\",password\r\nTown;XX;01234,\"#\"\r\n"
        );
        for s in [',', ';', '\t', '|'] {
            let header = format!("\"City,;\t|\r\n\"\"District\"\"\"{s}\"password\"{s}id");
            let body = format!("{header}\r\n\"Town\nEast\"{s}\"synthetic-value\nmore\"{s}001\r\n\r\nWest{s}{s}002");
            assert_eq!(
                table(&body),
                format!("{header}\r\n\"Town\nEast\"{s}\"#\"{s}001\r\n\r\nWest{s}{s}002")
            );
        }
    }
    #[test]
    fn uncertain_sensitive_rows_are_refused_before_their_cells_are_written() {
        let known = Secrets::new::<&str>([]);
        for body in [
            "name,password\nTown,extra,synthetic-value",
            "name,password\nsynthetic-value",
            "name,password\n\"Town,synthetic-value",
            "name,password\n\"Town\"synthetic-value,other",
            "name,password\nTown,broken\"quote\nsynthetic-value,other",
            "name;id,password\nTown;synthetic-value,other",
            "\"name,password\nTown,synthetic-value",
        ] {
            let mut out = Vec::new();
            assert!(write_columns(body, &known, &mut out).is_err());
            assert!(!String::from_utf8(out).unwrap().contains("synthetic-value"));
        }
    }
    #[test]
    fn secrets_are_covered_in_records_and_in_columns() {
        let dir = tempfile::tempdir().unwrap();
        let (src, dest) = (dir.path().join("answer"), dir.path().join("data.csv"));
        let table = |text: &str| {
            std::fs::write(&src, text).unwrap();
            write(&src, &dest, &["ab/cdEFgh99".into(), "98765".into(), "abc".into()]).unwrap();
            std::fs::read_to_string(&dest).unwrap().replace(MASK, "#")
        };
        let lines = [
            r#""in","n","name","note","password","short","word""#,
            r##","#","lily","at #!","#","#","xabcx""##,
            r##""{""ok"":true,""token"":""#""}",,"anna",,,,"##,
            "",
        ];
        assert_eq!(
            table(
                r#"[{"name":"lily","n":1987651,"note":"at ab\/cdEFgh99!","password":"hunter2","short":"abc","word":"xabcx"},
                {"name":"anna","in":{"token":"x1","ok":true},"password":null}]"#
            ),
            lines.join("\n")
        );
        assert_eq!(
            table("name,password,n\r\nlily,hunter2,007\r\n\r\n\"a, b\",\"two\nlines, \"\"x\"\"\",abc\r\nanna,,ab%2FcdEFgh99"),
            "name,password,n\r\nlily,\"#\",007\r\n\r\n\"a, b\",\"#\",\"#\"\r\nanna,,#"
        );
        // What holds no secret stays as it is.
        let plain = "id,text\n0001,\"a \"\"b\"\"\"\n\n2, spaced ,\"open";
        assert_eq!(table(plain), plain);
    }
}
