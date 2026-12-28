//! Calendar interchange uses a local file only. Never follow an attachment or open a URL.
use ff_core::{protocol::Input, FfError, Result};
use serde_json::Value;
use std::{io::Read, path::Path};

const LIMIT: usize = 2 * 1024 * 1024;
fn invalid() -> FfError {
    FfError::invalid("Choose a UTF-8 calendar file up to 2 MB.")
}
fn validate(text: &str) -> Result<()> {
    let text = text.trim_start_matches('\u{feff}').trim();
    if text.len() > LIMIT
        || text.contains('\0')
        || !text
            .lines()
            .next()
            .is_some_and(|s| s.eq_ignore_ascii_case("BEGIN:VCALENDAR"))
        || !text
            .lines()
            .last()
            .is_some_and(|s| s.eq_ignore_ascii_case("END:VCALENDAR"))
    {
        return Err(invalid());
    }
    Ok(())
}
pub(crate) fn run(kind: &str, inputs: &[Input], params: &Value, out: Option<&Path>) -> Result<Value> {
    match (kind, inputs, out) {
        ("calendar.read", [file], None) if file.name.to_ascii_lowercase().ends_with(".ics") => {
            let mut s = String::new();
            std::fs::File::open(&file.path)?
                .take((LIMIT + 1) as u64)
                .read_to_string(&mut s)
                .map_err(|_| invalid())?;
            if s.len() > LIMIT {
                return Err(invalid());
            }
            validate(&s)?;
            Ok(Value::String(s))
        }
        ("calendar.write", [], Some(to)) => {
            let text = params["text"]
                .as_str()
                .filter(|s| s.len() <= LIMIT)
                .ok_or_else(invalid)?;
            validate(text)?;
            std::fs::write(to, text)?;
            Ok(Value::Null)
        }
        _ => Err(invalid()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn calendar_interchange_uses_a_bounded_private_copy() {
        let dir = tempfile::tempdir().unwrap();
        let file = Input {
            path: dir.path().join("tasks.ics"),
            name: "tasks.ics".into(),
            password: Default::default(),
        };
        let text =
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTODO\r\nSUMMARY:First visit\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";
        let write = |s: &str| run("calendar.write", &[], &json!({"text":s}), Some(&file.path));
        assert!(write("not a calendar").is_err());
        assert!(write(&"a".repeat(LIMIT + 1)).is_err());
        assert!(!file.path.exists());
        write(text).unwrap();
        assert_eq!(run("calendar.read", &[file], &Value::Null, None).unwrap(), text);
    }
}
