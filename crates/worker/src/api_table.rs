//! Make a private, handle-backed table from an already redacted response.
//! Visit a JSON array twice. The second pass knows every column, even one
//! that first appears on the final record. Only one row is held at a time.
use ff_core::{FfError, Result};
use serde::de::{Error, SeqAccess, Visitor};
use serde::Deserializer;
use serde_json::Value;
use std::{
    collections::BTreeSet,
    fmt,
    fs::File,
    io::{BufWriter, Read, Write},
    path::Path,
};

const LIMIT: usize = 100 << 20;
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
struct Rows<'a> {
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
        while let Some(row) = seq.next_element::<Value>()? {
            let record = row.as_object().ok_or_else(|| A::Error::custom("record"))?;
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
fn pass(bytes: &[u8], columns: &mut BTreeSet<String>, out: Option<&mut BufWriter<File>>) -> Result<usize> {
    let mut des = serde_json::Deserializer::from_slice(bytes);
    let count = (&mut des)
        .deserialize_seq(Rows { keys: columns, out })
        .map_err(|_| invalid())?;
    des.end().map_err(|_| invalid())?;
    Ok(count)
}
pub(super) fn write(source: &Path, out: &Path) -> Result<()> {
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
        let count = pass(data.as_bytes(), &mut columns, None)?;
        if columns.is_empty() || columns.len().saturating_mul(count) > 50_000_000 {
            return Err(invalid());
        }
        let mut writer = BufWriter::new(File::create(out)?);
        let mut line = String::new();
        for (i, key) in columns.iter().enumerate() {
            if i > 0 {
                line.push(',')
            }
            cell(&mut line, key)
        }
        writeln!(writer, "{line}")?;
        if pass(data.as_bytes(), &mut columns, Some(&mut writer))? != count {
            return Err(invalid());
        }
        writer.flush()?;
    } else if !data.starts_with(['{', '<'])
        && !text.contains('\0')
        && data.lines().next().is_some_and(|s| s.contains(','))
    {
        std::fs::write(out, text)?;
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
        write(&src, &dest).unwrap();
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
            assert!(write(&src, &dest).is_err());
        }
    }
}
