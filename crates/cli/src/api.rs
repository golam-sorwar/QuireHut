//! Run a trusted, explicitly selected project against loopback servers only.
use super::{canonical_input, scratch, worker};
use ff_core::{
    protocol::{Answer, Ask},
    ApiCheck, ApiField, ApiProject, ApiRequest, FfError, Result,
};
use ff_jobs::Viewer;
use serde_json::{json, Value};
use std::{collections::HashMap, io::Write, path::PathBuf};

fn invalid() -> FfError {
    FfError::invalid("Check the API project, selected environment and local server addresses.")
}
fn missing() -> FfError {
    FfError::invalid("Set the missing QUIREHUT_SECRET_ variable or check the project variables.")
}
type Variables = HashMap<String, String>;
fn secret(name: &str) -> Result<String> {
    let key: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    std::env::var(format!("QUIREHUT_SECRET_{key}"))
        .ok()
        .filter(|v| !v.is_empty())
        .ok_or_else(missing)
}
fn substitute(text: &str, variables: &Variables) -> Result<String> {
    let mut rest = text;
    let mut out = String::new();
    while let Some((before, tail)) = rest.split_once("{{") {
        let (name, after) = tail.split_once("}}").ok_or_else(missing)?;
        out.push_str(before);
        out.push_str(variables.get(name.trim()).ok_or_else(missing)?);
        if out.len() > 1 << 20 {
            return Err(invalid());
        }
        rest = after;
    }
    out.push_str(rest);
    Ok(out)
}

fn prepare(project: &ApiProject, index: usize, vars: &Variables, hidden: &mut Vec<String>) -> Result<ApiRequest> {
    let mut r = project.requests[index].clone();
    r.address = substitute(&r.address, vars)?;
    ff_mail::local_client::location(&r.address)?;
    r.body = substitute(&r.body, vars)?;
    if let Some(value) = &mut r.variables {
        *value = substitute(value, vars)?;
    }
    for field in r
        .query
        .iter_mut()
        .chain(&mut r.headers)
        .chain(r.fields.iter_mut().flatten())
    {
        *field = match field {
            ApiField::Plain { name, value } => ApiField::Plain {
                name: substitute(name, vars)?,
                value: substitute(value, vars)?,
            },
            ApiField::Secret { name } => {
                let value = secret(name)?;
                hidden.push(value.clone());
                ApiField::Plain {
                    name: name.clone(),
                    value,
                }
            }
        };
    }
    let folder = project
        .folders
        .as_ref()
        .and_then(|f| f.get(index))
        .map_or(&[][..], Vec::as_slice);
    let sign = r.sign_in.as_ref().or_else(|| {
        project
            .groups
            .iter()
            .flatten()
            .filter(|g| g.sign_in.is_some() && folder.starts_with(&g.path))
            .max_by_key(|g| g.path.len())
            .and_then(|g| g.sign_in.as_ref())
    });
    if let Some(s) = sign.filter(|s| s.kind != "none") {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let slot = secret(&s.slot)?;
        hidden.push(slot.clone());
        let (name, value) = match s.kind.as_str() {
            "key" => (s.header.as_deref().unwrap_or("X-API-Key"), slot),
            "bearer" => ("Authorization", format!("Bearer {slot}")),
            "basic" => (
                "Authorization",
                format!(
                    "Basic {}",
                    STANDARD.encode(format!("{}:{slot}", s.username.as_deref().unwrap_or_default()))
                ),
            ),
            _ => {
                return Err(FfError::invalid(
                    "Use a local API key, Basic or Bearer slot for this command.",
                ))
            }
        };
        hidden.push(value.clone());
        r.headers
            .retain(|f| !matches!(f,ApiField::Plain{name:key,..} if key.eq_ignore_ascii_case(name)));
        r.headers.push(ApiField::Plain {
            name: name.into(),
            value,
        });
    }
    Ok(r)
}

fn kind(node: &Value) -> &'static str {
    match node {
        Value::String(_) => "string",
        Value::Object(_) => "object",
        Value::Array(_) => "array",
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
    }
}
fn fits(node: &Value, schema: &Value, depth: usize, budget: &mut usize) -> bool {
    if depth > 64 || *budget == 0 {
        return false;
    }
    *budget -= 1;
    let Some(rule) = schema.as_object() else { return false };
    if rule.keys().any(|k| {
        !matches!(
            k.as_str(),
            "$schema" | "title" | "description" | "type" | "properties" | "items" | "required" | "additionalProperties"
        )
    }) {
        return false;
    }
    if let Some(expected) = schema.get("type") {
        let one = |v: &Value| v == kind(node) || (v == "integer" && node.as_f64().is_some_and(|n| n.fract() == 0.0));
        if !one(expected) && !expected.as_array().is_some_and(|a| a.iter().any(one)) {
            return false;
        }
    }
    if let (Some(list), Some(items)) = (node.as_array(), schema.get("items")) {
        return list.iter().all(|v| fits(v, items, depth + 1, budget));
    }
    if let Some(fields) = node.as_object() {
        if let Some(required) = schema.get("required") {
            if !required
                .as_array()
                .is_some_and(|a| a.iter().all(|key| key.as_str().is_some_and(|k| fields.contains_key(k))))
            {
                return false;
            }
        }
        for (name, item) in fields {
            match schema.get("properties").and_then(|p| p.get(name)) {
                Some(r) if !fits(item, r, depth + 1, budget) => return false,
                None if schema.get("additionalProperties") == Some(&Value::Bool(false)) => return false,
                _ => {}
            }
        }
    }
    true
}

struct Report {
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    status: u16,
    elapsed: u128,
}
impl Write for Report {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.body.len() <= 2 << 20 {
            self.body.extend_from_slice(buf)
        }
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
impl Report {
    fn evaluate(&self, checks: &[ApiCheck], vars: &mut Variables, hidden: &[String]) -> bool {
        if checks.is_empty() {
            return (200..300).contains(&self.status);
        }
        let doc = if self.body.len() <= 2 << 20 {
            serde_json::from_slice::<Value>(&self.body).ok()
        } else {
            None
        };
        checks.iter().all(|c| {
            let mut node = doc.as_ref();
            if !c.field.is_empty() {
                for part in c.field.split('.') {
                    node = node.and_then(|v| {
                        if v.is_array() {
                            v.get(part.parse::<usize>().ok()?)
                        } else {
                            v.get(part)
                        }
                    });
                }
            }
            let value = c.value.as_str();
            let number = value.parse().ok();
            match c.kind.as_str() {
                "status" => Some(u128::from(self.status)) == number,
                "time" => number.is_some_and(|n| self.elapsed <= n),
                "header" => self
                    .headers
                    .iter()
                    .any(|(name, v)| name.eq_ignore_ascii_case(c.field.trim()) && v == value),
                "exists" => node.is_some(),
                "count" => node
                    .and_then(Value::as_array)
                    .is_some_and(|a| Some(a.len() as u128) == number),
                "kind" => node.is_some_and(|n| kind(n) == value),
                "schema" => node.is_some_and(|n| {
                    value.len() <= 65536 && serde_json::from_str(value).is_ok_and(|s| fits(n, &s, 0, &mut 250000))
                }),
                _ => node.is_some_and(|n| {
                    let text = n.as_str().map_or_else(|| n.to_string(), str::to_owned);
                    match c.kind.as_str() {
                        "equals" => text == value,
                        "contains" => !value.is_empty() && text.contains(value),
                        "capture"
                            if !n.is_null()
                                && !n.is_object()
                                && !n.is_array()
                                && !text.is_empty()
                                && text.len() <= 4096
                                && !hidden.iter().any(|s| text.contains(s))
                                && !value.is_empty()
                                && value.len() <= 128
                                && value.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
                                && !["token", "key", "secret", "password", "auth", "cookie"]
                                    .iter()
                                    .any(|word| {
                                        [c.field.as_str(), value]
                                            .iter()
                                            .any(|s| s.to_ascii_lowercase().contains(word))
                                    }) =>
                        {
                            vars.insert(value.to_owned(), text);
                            true
                        }
                        _ => false,
                    }
                }),
            }
        })
    }
}

pub(super) fn run(file: &PathBuf, env: Option<&str>, allow_writes: bool) -> Result<bool> {
    let dir = scratch()?;
    let viewer = Viewer::new(worker()?, dir.0.clone());
    let Answer::Tool(data) = viewer
        .ask(
            None,
            Ask::RunTool {
                kind: "api.project.open".into(),
                inputs: vec![canonical_input(file)?],
                params: json!({}),
                out: None,
            },
        )?
        .0
    else {
        return Err(FfError::WorkerCrashed);
    };
    let project: ApiProject = serde_json::from_value(data).map_err(|_| invalid())?;
    let selected = project
        .environments
        .iter()
        .find(|e| env.is_none_or(|name| name == e.name))
        .ok_or_else(invalid)?;
    if selected.protected == Some(true)
        && !allow_writes
        && project
            .requests
            .iter()
            .any(|r| matches!(r.method.as_str(), "POST" | "PUT" | "PATCH" | "DELETE"))
    {
        return Err(FfError::invalid(
            "Review this protected environment. Add --allow-writes to approve changes.",
        ));
    }
    let mut vars = Variables::new();
    let mut hidden = Vec::new();
    for f in &selected.variables {
        let (name, value) = match f {
            ApiField::Plain { name, value } => (name, value.clone()),
            ApiField::Secret { name } => {
                let value = secret(name)?;
                hidden.push(value.clone());
                (name, value)
            }
        };
        vars.insert(name.trim().to_owned(), value);
    }
    for i in 0..project.requests.len() {
        let mut r = prepare(&project, i, &vars, &mut hidden)?;
        let body = ff_broker::ApiBody::for_cli(&r)?;
        if let Some(mime) = &body.content_type {
            if !r
                .headers
                .iter()
                .any(|f| matches!(f,ApiField::Plain{name,..} if name.eq_ignore_ascii_case("content-type")))
            {
                r.headers.push(ApiField::Plain {
                    name: "Content-Type".into(),
                    value: mime.clone(),
                })
            }
        }
        let length = body.length;
        let (mut report, status, elapsed) = ff_mail::local_client::send_stream(
            &r,
            body,
            length,
            || false,
            |headers| {
                Ok(Report {
                    headers,
                    body: vec![],
                    status: 0,
                    elapsed: 0,
                })
            },
        )?;
        report.status = status;
        report.elapsed = elapsed.as_millis();
        let checks = project
            .checks
            .as_ref()
            .and_then(|v| v.get(i))
            .map_or(&[][..], Vec::as_slice);
        let passed = report.evaluate(checks, &mut vars, &hidden);
        println!(
            "Request {} · {} · {} ms · {}",
            i + 1,
            status,
            report.elapsed,
            if passed { "passed" } else { "failed" }
        );
        if !passed {
            return Ok(false);
        }
    }
    Ok(true)
}
