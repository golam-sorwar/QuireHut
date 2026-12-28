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
fn cover(value: &mut Value, known: &Secrets) {
    let hidden = match value {
        Value::Null => false,
        Value::Array(items) => {
            items.iter_mut().for_each(|item| cover(item, known));
            false
        }
        Value::Object(entries) => {
            *entries = std::mem::take(entries)
                .into_iter()
                .map(|(name, mut item)| {
                    cover_field(&name, &mut item, known);
                    (known.cover(&name, MASK).into_owned(), item)
                })
                .collect();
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
}
fn cover_field(name: &str, value: &mut Value, known: &Secrets) {
    let hidden = match &*value {
        Value::Null => false,
        Value::String(text) => hides(name, text),
        // A field that holds others has no value of its own.
        Value::Array(_) | Value::Object(_) => hides(name, ""),
        other => hides(name, &other.to_string()),
    };
    if hidden {
        *value = MASK.into();
    } else {
        cover(value, known);
    }
}

/// Where the cell that starts here ends. Signs between quotation marks are a part of it.
fn cell_end(text: &[u8], from: usize, sign: u8) -> usize {
    let mut to = from + text[from..].iter().take_while(|c| **c == b' ').count();
    if text.get(to) == Some(&b'"') {
        to += 1;
        while to < text.len() {
            if text[to] == b'"' {
                if text.get(to + 1) != Some(&b'"') {
                    break;
                }
                to += 1;
            }
            to += 1;
        }
    }
    let to = to.min(text.len());
    let end = |c: &&u8| **c != sign && !matches!(**c, b'\r' | b'\n');
    to + text[to..].iter().take_while(end).count()
}
fn write_columns(text: &str, known: &Secrets, out: &mut impl Write) -> Result<()> {
    let first = text.lines().next().unwrap_or_default();
    let count = |sign: &u8| first.bytes().filter(|c| c == sign).count();
    // The first of those that are used most.
    let sign = b"|\t;,".iter().copied().max_by_key(count).unwrap_or(b',');
    // A secret can hold such a sign, so it is looked for before the text is taken apart.
    let text = known.cover(text, MASK);
    let bytes = text.as_bytes();
    let mut names: Vec<String> = Vec::new();
    let (mut from, mut heading, mut column) = (0, true, 0);
    loop {
        let to = cell_end(bytes, from, sign);
        let cell = &text[from..to];
        let plain = cell.trim();
        let value: Cow<str> = match plain.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
            Some(inner) => inner.replace("\"\"", "\"").into(),
            None => plain.into(),
        };
        if heading {
            names.push(value.clone().into_owned());
        }
        let below = !heading && names.get(column).is_some_and(|name| hides(name, &value));
        if !value.is_empty() && (below || known.held_by(&value) || looks_secret(&value)) {
            write!(out, "\"{MASK}\"")?;
        } else {
            out.write_all(cell.as_bytes())?;
        }
        let Some(next) = bytes.get(to) else {
            return Ok(());
        };
        if *next == sign {
            column += 1;
        } else {
            column = 0;
            heading = false;
        }
        out.write_all(&[*next])?;
        from = to + 1;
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
                        cover_field(key, value, self.known);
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
        let mut writer = BufWriter::new(File::create(out)?);
        let mut line = String::new();
        for (i, key) in columns.iter().enumerate() {
            if i > 0 {
                line.push(',')
            }
            cell(&mut line, &known.cover(key, MASK))
        }
        writeln!(writer, "{line}")?;
        if pass(data.as_bytes(), &mut columns, Some(&mut writer), &known)? != count {
            return Err(invalid());
        }
        writer.flush()?;
    } else if !data.starts_with(['{', '<'])
        && !text.contains('\0')
        && data.lines().next().is_some_and(|s| s.contains(','))
    {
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
