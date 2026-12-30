//! Evaluate the local runner's checks on one complete answer. Keep number spelling and refuse ambiguous fields.
use super::{
    masking::{key_sensitive, text_has_secret},
    structured::{layout_json, unique_json, ExactJson as Node},
};
use ff_core::{field_steps, ApiCheck};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{borrow::Cow, collections::HashSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer<'a> {
    body: &'a str,
    status: u16,
    elapsed: u64,
    headers: Vec<(&'a str, &'a str)>,
    checks: Vec<ApiCheck>,
}

fn kind(node: &Node) -> &'static str {
    match node {
        Node::String(_) => "string",
        Node::Object(..) => "object",
        Node::Array(..) => "array",
        Node::Null => "null",
        Node::Bool(_) => "boolean",
        Node::Number(_) => "number",
    }
}

fn document(body: &str) -> Option<Node<'_>> {
    if body.len() > 2 << 20 {
        return None;
    }
    // Count containers and separators outside strings before allocating the tree, as on the page.
    if body.len() > 100_000 {
        let (mut quoted, mut escaped, mut count) = (false, false, 0);
        for byte in body.bytes() {
            if byte == b'"' && !escaped {
                quoted = !quoted;
            }
            escaped = byte == b'\\' && !escaped;
            if !quoted && matches!(byte, b',' | b'[' | b'{') {
                count += 1;
                if count > 200_000 {
                    return None;
                }
            }
        }
    }
    unique_json(body.strip_prefix('\u{feff}').unwrap_or(body), true).ok()
}

fn number(text: &str) -> Option<u64> {
    if !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok().filter(|n| *n <= 9_007_199_254_740_991)
}

fn at<'a>(mut node: &'a Node<'a>, field: &str) -> Option<&'a Node<'a>> {
    if !field.is_empty() {
        for step in field_steps(field) {
            node = match node {
                Node::Object(fields, _) => fields.get(&step)?,
                Node::Array(items, _) => items.get(usize::try_from(number(&step)?).ok()?)?,
                _ => return None,
            };
        }
    }
    Some(node)
}

fn text<'a>(node: &'a Node<'a>) -> Option<Cow<'a, str>> {
    Some(match node {
        Node::String(s) => Cow::Borrowed(s.as_str()),
        Node::Number(s) => Cow::Borrowed(s),
        Node::Bool(b) => Cow::Borrowed(if *b { "true" } else { "false" }),
        Node::Null => Cow::Borrowed("null"),
        Node::Array(_, raw) | Node::Object(_, raw) => {
            // The source retains object order. Normalise escapes without rewriting numbers.
            let compact = layout_json(raw, 0);
            if !compact.contains('\\') {
                return Some(Cow::Owned(compact));
            }
            let mut rest = compact.as_str();
            let mut out = String::with_capacity(rest.len());
            while let Some(start) = rest.find('"') {
                out.push_str(&rest[..start]);
                let mut strings = serde_json::Deserializer::from_str(&rest[start..]).into_iter::<String>();
                out.push_str(&serde_json::to_string(&strings.next()?.ok()?).ok()?);
                rest = &rest[start + strings.byte_offset()..];
            }
            out.push_str(rest);
            Cow::Owned(out)
        }
    })
}

// A decimal is integral if its exponent moves every non-zero digit to the left of the decimal point.
fn integer(raw: &str) -> bool {
    let (mantissa, exponent) = raw.split_once(['e', 'E']).unwrap_or((raw, "0"));
    let mantissa = mantissa.trim_start_matches('-');
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let last = fraction.trim_end_matches('0');
    let places = if last.is_empty() {
        let significant = whole.trim_end_matches('0');
        if significant.is_empty() {
            return true;
        }
        significant.len() as i64 - whole.len() as i64
    } else {
        last.len() as i64
    };
    exponent
        .parse::<i64>()
        .map_or_else(|_| !exponent.starts_with('-'), |n| n >= places)
}

fn valid_schema(rule: &Value, depth: usize) -> bool {
    let Some(fields) = rule.as_object() else { return false };
    let distinct = |list: &[Value]| {
        let mut seen = HashSet::new();
        list.iter().all(|v| v.as_str().is_some_and(|s| seen.insert(s)))
    };
    depth <= 64
        && fields.iter().all(|(key, value)| match key.as_str() {
            "$schema" => value == "https://json-schema.org/draft/2020-12/schema",
            "title" | "description" => true,
            "type" => {
                let types = value.as_array().map_or(std::slice::from_ref(value), Vec::as_slice);
                !types.is_empty()
                    && distinct(types)
                    && types.iter().all(|v| {
                        matches!(
                            v.as_str(),
                            Some("object" | "array" | "boolean" | "number" | "string" | "null" | "integer")
                        )
                    })
            }
            "properties" => value
                .as_object()
                .is_some_and(|p| p.values().all(|v| valid_schema(v, depth + 1))),
            "required" => value.as_array().is_some_and(|a| distinct(a)),
            "additionalProperties" => value.is_boolean(),
            "items" => valid_schema(value, depth + 1),
            _ => false,
        })
}

fn fits(node: &Node, rule: &Value, budget: &mut usize) -> bool {
    if *budget == 0 {
        return false;
    }
    *budget -= 1;
    if let Some(expected) = rule.get("type") {
        let one = |v: &Value| v == kind(node) || (v == "integer" && matches!(node, Node::Number(s) if integer(s)));
        if !one(expected) && !expected.as_array().is_some_and(|a| a.iter().any(one)) {
            return false;
        }
    }
    match node {
        Node::Array(list, _) => rule
            .get("items")
            .is_none_or(|items| list.iter().all(|v| fits(v, items, budget))),
        Node::Object(fields, _) => {
            if let Some(required) = rule["required"].as_array() {
                if *budget < required.len()
                    || !required
                        .iter()
                        .all(|k| k.as_str().is_some_and(|k| fields.contains_key(k)))
                {
                    return false;
                }
                *budget -= required.len();
            }
            fields.iter().all(|(name, item)| match rule["properties"].get(name) {
                Some(r) => fits(item, r, budget),
                None => rule["additionalProperties"] != false,
            })
        }
        _ => true,
    }
}

fn sensitive(name: &str) -> bool {
    key_sensitive(name)
        || matches!(
            name.trim().to_ascii_lowercase().as_str(),
            "link" | "refresh" | "content-security-policy" | "content-security-policy-report-only" | "authorization"
        )
}

impl Answer<'_> {
    /// Return only the first failing position or the transient scalars to pass to the next request.
    pub fn evaluate(&self) -> Value {
        let doc = std::cell::OnceCell::new();
        let mut captured = vec![];
        let mut capture_bytes = 0;
        for (i, check) in self.checks.iter().enumerate() {
            let field = check.field.trim();
            let value = check.value.as_str();
            let ok = match check.kind.as_str() {
                "status" => number(value) == Some(u64::from(self.status)),
                "time" => number(value).is_some_and(|n| self.elapsed <= n),
                "header" => self
                    .headers
                    .iter()
                    .any(|(k, v)| k.eq_ignore_ascii_case(field) && *v == value),
                other => doc
                    .get_or_init(|| document(self.body))
                    .as_ref()
                    .and_then(|root| at(root, field))
                    .is_some_and(|node| match other {
                        "exists" => true,
                        "kind" => kind(node) == value,
                        "count" => matches!(node, Node::Array(items, _) if number(value) == Some(items.len() as u64)),
                        "equals" => text(node).is_some_and(|t| t == value),
                        "contains" => !value.is_empty() && text(node).is_some_and(|t| t.contains(value)),
                        "schema" => {
                            value.encode_utf16().count() <= 65536
                                && unique_json(value, false).is_ok()
                                && serde_json::from_str(value)
                                    .is_ok_and(|s| valid_schema(&s, 0) && fits(node, &s, &mut 250_000))
                        }
                        "capture" if matches!(node, Node::Number(_) | Node::Bool(_) | Node::String(_)) => {
                            let Some(t) = text(node) else { return false };
                            if t.is_empty()
                                || t.encode_utf16().count() > 4096
                                || t == "•••••••• (masked)"
                                || t.eq_ignore_ascii_case("[redacted]")
                                || t.bytes().all(|b| b == b'*')
                                || value.is_empty()
                                || value.len() > 128
                                || !value.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
                                || sensitive(value)
                                || field_steps(field).iter().any(|step| sensitive(step))
                                || text_has_secret(&t)
                            {
                                return false;
                            }
                            // Repeated checks on one field must not expand a small answer beyond the message budget.
                            capture_bytes += t.len();
                            if capture_bytes > 8 << 20 {
                                return false;
                            }
                            captured.push((i, t.into_owned()));
                            true
                        }
                        _ => false,
                    }),
            };
            if !ok {
                return json!({"failed":i, "captured":[]});
            }
        }
        json!({"failed":null, "captured":captured})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_checks_match_the_shared_desktop_cases() {
        let cases: Vec<Value> = serde_json::from_str(include_str!("../../../cli/tests/api-checks.json")).unwrap();
        for case in cases {
            let input = json!({"body":case["body"],"headers":[["x-test","first"],["x-test","second"]],"status":200,"elapsed":12,
                "checks":[{"kind":case["kind"],"field":case["field"],"value":case["value"]}]});
            let result = Answer::deserialize(&input).unwrap().evaluate();
            assert_eq!(result["failed"].is_null(), case["ok"].as_bool().unwrap(), "{case}");
            assert_eq!(result["captured"][0][1], case["captured"], "{case}");
        }
    }
}
