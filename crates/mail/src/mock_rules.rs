//! Ordered, exact matches only. No scripts, regular expressions or interpolation.
use super::Request;
use crate::{api::parse_query, invalid, local_client::encode};
use ff_core::{field_steps, ApiMockRule, Result};
use serde_json::Value;
use std::{cell::OnceCell, collections::HashMap};

pub(super) fn private(field: &str) -> bool {
    let key = field.to_ascii_lowercase().replace(['-', '_', ' '], "");
    [
        "authorization",
        "cookie",
        "password",
        "passwd",
        "apikey",
        "token",
        "secret",
        "sessionid",
        "privatekey",
    ]
    .iter()
    .any(|name| key.ends_with(name))
}

pub(super) fn validate(rules: &[ApiMockRule]) -> Result<()> {
    if rules.len() > 32 {
        return Err(invalid("Use at most 32 conditions per route."));
    }
    for rule in rules {
        let name = rule.field.as_str();
        let kind = rule.source.as_str();
        if !matches!(kind, "path" | "query" | "header" | "body")
            || matches!(kind, "query" | "header") && name.trim().is_empty()
            || kind == "header" && !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || name.chars().any(char::is_control)
            || name.len() > 512
            || rule.equals.len() > 4096
        {
            return Err(invalid(
                "Check the condition source and field. Keep fields within 512 bytes and values within 4096 bytes.",
            ));
        }
        let prefix = rule.equals.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
        if field_steps(name).iter().any(|step| private(step))
            || matches!(
                prefix.as_str(),
                "basic" | "bearer" | "token" | "digest" | "oauth" | "api-key" | "apikey"
            ) && rule.equals.split_whitespace().nth(1).is_some()
        {
            return Err(invalid(
                "Remove credentials from mock conditions. Match a public field instead.",
            ));
        }
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct Body {
    json: OnceCell<Option<Value>>,
    form: OnceCell<HashMap<String, String>>,
}

impl Body {
    // At most one parse per incoming request, even with many candidate routes.
    fn matches(&self, req: &Request, field: &str, expected: &str) -> bool {
        if field.is_empty() {
            return req.body == expected.as_bytes();
        }
        if req.headers.get("content-type").is_some_and(|s| {
            s.split(';')
                .next()
                .is_some_and(|s| s.trim().eq_ignore_ascii_case("application/x-www-form-urlencoded"))
        }) {
            return self
                .form
                .get_or_init(|| {
                    std::str::from_utf8(&req.body)
                        .ok()
                        .filter(|s| s.split('&').take(2049).count() <= 2048)
                        .map(parse_query)
                        .unwrap_or_default()
                })
                .get(field)
                .is_some_and(|v| v == expected);
        }
        let Some(mut item) = self
            .json
            .get_or_init(|| serde_json::from_slice(&req.body).ok())
            .as_ref()
        else {
            return false;
        };
        for part in field_steps(field) {
            let Some(child) = (match item {
                Value::Array(a) => part.parse::<usize>().ok().and_then(|i| a.get(i)),
                Value::Object(o) => o.get(&part),
                _ => None,
            }) else {
                return false;
            };
            item = child;
        }
        match item {
            Value::String(s) => s == expected,
            Value::Number(n) => n.to_string() == expected,
            Value::Bool(b) => expected == if *b { "true" } else { "false" },
            Value::Null => expected == "null",
            _ => false,
        }
    }
}

pub(super) fn first_mismatch(
    rules: &[ApiMockRule],
    request: &Request,
    params: &HashMap<String, String>,
    body: &Body,
) -> Option<usize> {
    rules.iter().position(|rule| {
        let expected = rule.equals.as_str();
        let key = rule.field.as_str();
        !match rule.source.as_str() {
            "path" if key.is_empty() => request.path == expected,
            "path" => params.get(key).is_some_and(|v| v == expected || *v == encode(expected)),
            "query" => request.query.get(key).is_some_and(|v| v == expected),
            "header" => request
                .headers
                .get(&key.to_ascii_lowercase())
                .is_some_and(|v| v == expected),
            "body" => body.matches(request, key, expected),
            _ => false,
        }
    })
}
