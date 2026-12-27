//! Translate only complete, recognized assertions. No interpreter or callbacks.
use super::{array, text, ApiCheck, Value};
use ff_convert::devtools::masking::{key_sensitive, text_has_secret};

fn literal(s: &str) -> Option<String> {
    let s = s.trim();
    if let Some(val) = s.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')) {
        return (!val.contains(['\'', '\\'])).then(|| val.to_owned());
    }
    let v: Value = serde_json::from_str(s).ok()?;
    match v {
        Value::Array(_) | Value::Object(_) => None,
        Value::String(v) => Some(v),
        other => Some(other.to_string()),
    }
}

fn property(path: &str) -> Option<&str> {
    let part = path.strip_prefix("pm.response.json()")?;
    let field = if part.is_empty() { "" } else { part.strip_prefix('.')? };
    (field.len() <= 256
        && field.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        && !field.split('.').any(key_sensitive))
    .then_some(field)
}

fn assertion(line: &str) -> Option<ApiCheck> {
    let mut line = line.trim().trim_end_matches(';').trim();
    if let Some(body) = line.strip_prefix("pm.test(") {
        let (_, body) = body.split_once('{')?;
        line = body.strip_suffix("})")?.trim().trim_end_matches(';').trim();
    }
    let check = |kind: &str, field: &str, value: String| {
        (!text_has_secret(&value) && value.len() <= 4096).then(|| ApiCheck {
            kind: kind.into(),
            field: field.into(),
            value,
        })
    };
    let status = |value: &str| {
        let code = value.trim().parse::<u16>().ok()?;
        (100..=599)
            .contains(&code)
            .then(|| check("status", "", code.to_string()))
            .flatten()
    };
    if let Some(s) = line.strip_prefix("pm.response.to.have.status(") {
        return status(s.strip_suffix(')')?);
    }
    if let Some(s) = line.strip_prefix("pm.response.to.have.header(") {
        let (name, value) = s.strip_suffix(')')?.split_once(',')?;
        let name = literal(name)?;
        if key_sensitive(&name) || text_has_secret(&name) {
            return None;
        }
        return check("header", &name, literal(value)?);
    }
    let (left, right) = line.strip_prefix("pm.expect(")?.split_once(").to.")?;
    if right == "exist" {
        return check("exists", property(left)?, "".into());
    }
    let (operation, arg) = right.strip_suffix(')')?.split_once('(')?;
    if left == "pm.response.code" && matches!(operation, "equal" | "eql") {
        return status(arg);
    }
    if left == "pm.response.responseTime" && operation == "be.below" {
        return check("time", "", arg.trim().parse::<u32>().ok()?.checked_sub(1)?.to_string());
    }
    let field = property(left)?;
    let kind = match operation {
        "equal" | "eql" => "equals",
        "include" | "contain" => "contains",
        "be.a" | "be.an" => "kind",
        "have.lengthOf" | "have.length" => "count",
        _ => return None,
    };
    check(kind, field, literal(arg)?)
}

pub(super) fn convert(
    events: &Value,
    request: Option<usize>,
    skipped: &mut usize,
    locations: &mut Vec<String>,
) -> Vec<ApiCheck> {
    let mut checks = vec![];
    for (event_index, event) in array(events).iter().enumerate() {
        let exec = &event["script"]["exec"];
        let lines = std::iter::once(exec)
            .chain(array(exec))
            .flat_map(|val| text(val).lines());
        for (number, line) in lines.map(str::trim).enumerate().filter(|(_, s)| !s.is_empty()) {
            if request.is_some() && event["listen"] == "test" && checks.len() < 100 {
                if let Some(rule) = assertion(line) {
                    checks.push(rule);
                    continue;
                }
            }
            *skipped += 1;
            // Do not echo names, assertion text, parameters or source contents.
            if locations.len() < 200 {
                let owner = request.map_or_else(|| "Collection or folder".to_owned(), |i| format!("Request {i}"));
                let event_type = match text(&event["listen"]) {
                    "test" => "Test",
                    "prerequest" => "Before request",
                    _ => "Script",
                };
                locations.push(format!(
                    "{owner} · {event_type} {} · line {}",
                    event_index + 1,
                    number + 1
                ));
            }
        }
    }
    checks
}
