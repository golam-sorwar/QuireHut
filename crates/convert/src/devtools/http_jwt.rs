//! Offline HAR 1.2 inspector and unverified local JWT decoder.
//!
//! No requests are replayed, no remote keys are fetched, and no tokens are stored.
//! Sensitive headers, query secrets, URL credentials, and request/response bodies are
//! redacted by default, and sanitized HAR exports enforce redaction unconditionally.

use crate::devtools::masking::{
    has_known_prefix, key_sensitive, name_looks_like_secret, plain_key, plain_query_value, private_segment,
    prose_secret_re, prose_value_is_benign, segment_looks_like_secret, text_has_secret, url_has_secret,
    value_has_credential_shape,
};
use base64::{engine::general_purpose, Engine as _};
use ff_core::{FfError, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::LazyLock;

/// Upper bound on accepted HAR file size (100 MiB).
const MAX_HAR_BYTES: usize = 100 * 1024 * 1024;
/// Upper bound on HAR entries processed from a single archive.
const MAX_HAR_ENTRIES: usize = 50_000;
/// Maximum characters kept in a body preview when `include_bodies` is enabled.
const MAX_BODY_PREVIEW_CHARS: usize = 4_096;
/// Maximum bytes accepted for a single JWT string.
const MAX_JWT_BYTES: usize = 64 * 1024;
/// Placeholder written for redacted values.
const REDACTED_VALUE: &str = "[REDACTED]";
/// Mandatory base warning attached to every decoded JWT.
const UNVERIFIED_JWT_WARNING: &str = "Unverified: signature was not checked. Do not trust these claims.";

/// Filtering and redaction options for [`inspect_har`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct HarFilter {
    pub method: Option<String>,
    pub status_min: Option<u16>,
    pub status_max: Option<u16>,
    pub search: Option<String>,
    pub include_bodies: bool,
    pub reveal_secrets: bool,
}

/// One HTTP header from a HAR request or response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarHeader {
    pub name: String,
    pub value: String,
    pub redacted: bool,
}

/// One query string parameter from a HAR request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarQueryParam {
    pub name: String,
    pub value: String,
    pub redacted: bool,
}

/// Individual phase timings (in milliseconds) for a HAR entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HarTimings {
    pub blocked: Option<f64>,
    pub dns: Option<f64>,
    pub connect: Option<f64>,
    pub ssl: Option<f64>,
    pub send: Option<f64>,
    pub wait: Option<f64>,
    pub receive: Option<f64>,
    pub total: f64,
}

/// Aggregate timing statistics across matched HAR entries.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TimingStats {
    pub count: usize,
    pub total_ms: f64,
    pub min_ms: f64,
    pub median_ms: f64,
    pub max_ms: f64,
    pub p95_ms: f64,
}

/// Timing summary across total duration and all seven HAR 1.2 timing phases.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct HarTimingsSummary {
    pub total: TimingStats,
    pub blocked: TimingStats,
    pub dns: TimingStats,
    pub connect: TimingStats,
    pub ssl: TimingStats,
    pub send: TimingStats,
    pub wait: TimingStats,
    pub receive: TimingStats,
}

/// Summarized and (by default) redacted view of a single HAR entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HarEntrySummary {
    pub index: usize,
    pub started_date_time: Option<String>,
    pub method: String,
    pub url: String,
    pub status: u16,
    pub status_text: String,
    pub mime_type: Option<String>,
    pub request_headers: Vec<HarHeader>,
    pub response_headers: Vec<HarHeader>,
    pub query_params: Vec<HarQueryParam>,
    pub request_body: Option<String>,
    pub response_body: Option<String>,
    pub request_body_size: i64,
    pub response_body_size: i64,
    pub timings: HarTimings,
}

/// Complete inspection report returned by [`inspect_har`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HarReport {
    pub version: Option<String>,
    pub total_entries: usize,
    pub matched_entries: usize,
    pub status_breakdown: BTreeMap<String, usize>,
    pub status_codes: BTreeMap<u16, usize>,
    pub timings_summary: HarTimingsSummary,
    pub entries: Vec<HarEntrySummary>,
    pub secrets_redacted: usize,
    pub bodies_omitted: usize,
    pub reveal_secrets: bool,
    pub include_bodies: bool,
}

/// Parses and inspects a HAR 1.2 archive locally without network activity.
/// Sensitive headers, URL query secrets, URL credentials, and bodies are redacted by default.
pub fn inspect_har(bytes: &[u8], filter: &HarFilter) -> Result<HarReport> {
    if bytes.len() > MAX_HAR_BYTES {
        let needed_mib = (bytes.len() as u64).div_ceil(1024 * 1024);
        return Err(FfError::MemoryBudget {
            needed_mib,
            budget_mib: 100,
        });
    }

    let root: Value = serde_json::from_slice(bytes).map_err(|_| FfError::damaged("invalid HAR JSON"))?;
    let log = root
        .get("log")
        .and_then(Value::as_object)
        .ok_or_else(|| FfError::damaged("missing HAR log object"))?;
    let raw_entries = log
        .get("entries")
        .and_then(Value::as_array)
        .ok_or_else(|| FfError::damaged("missing HAR entries array"))?;

    if raw_entries.len() > MAX_HAR_ENTRIES {
        return Err(FfError::invalid(format!(
            "HAR contains {} entries; maximum supported is {MAX_HAR_ENTRIES}",
            raw_entries.len()
        )));
    }

    let version = log
        .get("version")
        .and_then(Value::as_str)
        .map(|version| mask_scalar_field(version, filter.reveal_secrets));
    let method_filter = filter
        .method
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(str::to_ascii_uppercase);
    let search_filter = filter
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);

    let mut entries = Vec::new();
    let mut status_breakdown: BTreeMap<String, usize> = BTreeMap::new();
    let mut status_codes: BTreeMap<u16, usize> = BTreeMap::new();
    let mut secrets_redacted: usize = 0;
    let mut bodies_omitted: usize = 0;

    let mut total_vals = Vec::new();
    let mut blocked_vals = Vec::new();
    let mut dns_vals = Vec::new();
    let mut connect_vals = Vec::new();
    let mut ssl_vals = Vec::new();
    let mut send_vals = Vec::new();
    let mut wait_vals = Vec::new();
    let mut receive_vals = Vec::new();

    for (index, raw) in raw_entries.iter().enumerate() {
        let obj = raw.as_object().ok_or_else(|| FfError::damaged("invalid HAR entry"))?;
        let req = obj.get("request").and_then(Value::as_object);
        let resp = obj.get("response").and_then(Value::as_object);

        for side in [req, resp].into_iter().flatten() {
            if let Some(headers) = side.get("headers") {
                if !headers.as_array().is_some_and(|items| {
                    items.iter().all(|h| {
                        h.get("name").is_some_and(Value::is_string) && h.get("value").is_some_and(Value::is_string)
                    })
                }) {
                    return Err(FfError::damaged("invalid HAR header"));
                }
            }
        }
        let raw_method = req
            .and_then(|r| r.get("method"))
            .and_then(Value::as_str)
            .unwrap_or("UNKNOWN")
            .to_ascii_uppercase();

        let status_u64 = resp.and_then(|r| r.get("status")).and_then(Value::as_u64).unwrap_or(0);
        let status = u16::try_from(status_u64).unwrap_or(0);

        if method_filter.as_deref().is_some_and(|want| want != raw_method) {
            continue;
        }
        if filter.status_min.is_some_and(|min| status < min) {
            continue;
        }
        if filter.status_max.is_some_and(|max| status > max) {
            continue;
        }
        let method = mask_scalar_field(&raw_method, filter.reveal_secrets);

        let raw_url = req.and_then(|r| r.get("url")).and_then(Value::as_str).unwrap_or("");
        let (url, url_redactions) = if filter.reveal_secrets {
            (raw_url.to_owned(), 0)
        } else {
            sanitize_url(raw_url)
        };

        let (request_headers, req_hdr_redactions) = parse_headers(
            req.and_then(|r| r.get("headers")).and_then(Value::as_array),
            filter.reveal_secrets,
        );
        let (response_headers, resp_hdr_redactions) = parse_headers(
            resp.and_then(|r| r.get("headers")).and_then(Value::as_array),
            filter.reveal_secrets,
        );
        let (query_params, qp_redactions) = parse_query_params(
            req.and_then(|r| r.get("queryString")).and_then(Value::as_array),
            raw_url,
            filter.reveal_secrets,
        );

        let status_text = mask_scalar_field(
            resp.and_then(|r| r.get("statusText"))
                .and_then(Value::as_str)
                .unwrap_or(""),
            filter.reveal_secrets,
        );
        let mime_type = resp
            .and_then(|r| r.get("content"))
            .and_then(Value::as_object)
            .and_then(|c| c.get("mimeType"))
            .and_then(Value::as_str)
            .map(|mime| mask_scalar_field(mime, filter.reveal_secrets));

        // Apply search against sanitized fields only so search cannot probe redacted secrets.
        if let Some(ref needle) = search_filter {
            let matched = url.to_lowercase().contains(needle)
                || method.to_lowercase().contains(needle)
                || status_text.to_lowercase().contains(needle)
                || mime_type.as_deref().is_some_and(|m| m.to_lowercase().contains(needle))
                || request_headers
                    .iter()
                    .any(|h| h.name.to_lowercase().contains(needle) || h.value.to_lowercase().contains(needle))
                || response_headers
                    .iter()
                    .any(|h| h.name.to_lowercase().contains(needle) || h.value.to_lowercase().contains(needle));
            if !matched {
                continue;
            }
        }

        secrets_redacted = secrets_redacted
            .saturating_add(url_redactions)
            .saturating_add(req_hdr_redactions)
            .saturating_add(resp_hdr_redactions)
            .saturating_add(qp_redactions);

        let raw_req_body = extract_request_body(req);
        let raw_resp_body = resp
            .and_then(|r| r.get("content"))
            .and_then(Value::as_object)
            .and_then(|c| c.get("text"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);

        let (request_body, omitted_req) = select_body(raw_req_body, filter.include_bodies, filter.reveal_secrets);
        let (response_body, omitted_resp) = select_body(raw_resp_body, filter.include_bodies, filter.reveal_secrets);
        bodies_omitted = bodies_omitted
            .saturating_add(usize::from(omitted_req))
            .saturating_add(usize::from(omitted_resp));

        let request_body_size = req
            .and_then(|r| r.get("bodySize"))
            .and_then(Value::as_i64)
            .unwrap_or(-1);
        let response_body_size = resp
            .and_then(|r| r.get("bodySize"))
            .and_then(Value::as_i64)
            .unwrap_or(-1);

        let timings = parse_timings(obj);
        total_vals.push(timings.total);
        if let Some(v) = timings.blocked {
            blocked_vals.push(v);
        }
        if let Some(v) = timings.dns {
            dns_vals.push(v);
        }
        if let Some(v) = timings.connect {
            connect_vals.push(v);
        }
        if let Some(v) = timings.ssl {
            ssl_vals.push(v);
        }
        if let Some(v) = timings.send {
            send_vals.push(v);
        }
        if let Some(v) = timings.wait {
            wait_vals.push(v);
        }
        if let Some(v) = timings.receive {
            receive_vals.push(v);
        }

        *status_breakdown.entry(status_bucket(status).to_owned()).or_insert(0) += 1;
        *status_codes.entry(status).or_insert(0) += 1;

        let started_date_time = obj
            .get("startedDateTime")
            .and_then(Value::as_str)
            .map(|started| mask_scalar_field(started, filter.reveal_secrets));

        entries.push(HarEntrySummary {
            index,
            started_date_time,
            method,
            url,
            status,
            status_text,
            mime_type,
            request_headers,
            response_headers,
            query_params,
            request_body,
            response_body,
            request_body_size,
            response_body_size,
            timings,
        });
    }

    let matched_entries = entries.len();
    let timings_summary = HarTimingsSummary {
        total: compute_timing_stats(&mut total_vals),
        blocked: compute_timing_stats(&mut blocked_vals),
        dns: compute_timing_stats(&mut dns_vals),
        connect: compute_timing_stats(&mut connect_vals),
        ssl: compute_timing_stats(&mut ssl_vals),
        send: compute_timing_stats(&mut send_vals),
        wait: compute_timing_stats(&mut wait_vals),
        receive: compute_timing_stats(&mut receive_vals),
    };

    Ok(HarReport {
        version,
        total_entries: raw_entries.len(),
        matched_entries,
        status_breakdown,
        status_codes,
        timings_summary,
        entries,
        secrets_redacted,
        bodies_omitted,
        reveal_secrets: filter.reveal_secrets,
        include_bodies: filter.include_bodies,
    })
}

/// Exports a HAR report as sanitized JSON, unconditionally redacting sensitive headers,
/// query secrets, URL credentials, and all request/response bodies.
pub fn export_sanitized_har_json(report: &HarReport) -> Result<String> {
    let mut safe = report.clone();
    safe.reveal_secrets = false;
    safe.include_bodies = false;
    if let Some(version) = safe.version.as_mut() {
        *version = mask_scalar_field(version, false);
    }

    for entry in &mut safe.entries {
        entry.method = mask_scalar_field(&entry.method, false);
        if let Some(started) = entry.started_date_time.as_mut() {
            *started = mask_scalar_field(started, false);
        }
        entry.status_text = mask_scalar_field(&entry.status_text, false);
        if let Some(mime) = entry.mime_type.as_mut() {
            *mime = mask_scalar_field(mime, false);
        }
        let (clean_url, url_hits) = sanitize_url(&entry.url);
        entry.url = clean_url;
        safe.secrets_redacted = safe.secrets_redacted.saturating_add(url_hits);

        for hdr in entry.request_headers.iter_mut().chain(&mut entry.response_headers) {
            let name_is_secret = !valid_header_name(&hdr.name) || name_looks_like_secret(&hdr.name);
            let clean_value = mask_header(&hdr.name, &hdr.value);
            if name_is_secret || clean_value.is_some() {
                if !hdr.redacted {
                    safe.secrets_redacted = safe.secrets_redacted.saturating_add(1);
                }
                if name_is_secret {
                    hdr.name = REDACTED_VALUE.to_owned();
                    hdr.value = REDACTED_VALUE.to_owned();
                } else if let Some(clean) = clean_value {
                    hdr.value = clean;
                }
                hdr.redacted = true;
            }
        }
        for qp in &mut entry.query_params {
            if mask_query(qp) {
                safe.secrets_redacted = safe.secrets_redacted.saturating_add(1);
            }
        }
        if entry.request_body.take().is_some() {
            safe.bodies_omitted = safe.bodies_omitted.saturating_add(1);
        }
        if entry.response_body.take().is_some() {
            safe.bodies_omitted = safe.bodies_omitted.saturating_add(1);
        }
    }

    serde_json::to_string_pretty(&safe).map_err(|_| FfError::invalid("could not serialize HAR report"))
}

fn parse_headers(raw: Option<&Vec<Value>>, reveal_secrets: bool) -> (Vec<HarHeader>, usize) {
    let mut out = Vec::new();
    let mut redactions = 0usize;
    let Some(items) = raw else {
        return (out, 0);
    };
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(name) = obj.get("name").and_then(Value::as_str) else {
            continue;
        };
        let raw_val = obj.get("value").and_then(Value::as_str).unwrap_or("");
        let name_is_secret = !reveal_secrets && (!valid_header_name(name) || name_looks_like_secret(name));
        let clean = if reveal_secrets {
            None
        } else {
            mask_header(name, raw_val)
        };
        let redacted = clean.is_some() || name_is_secret;
        redactions += usize::from(redacted);
        out.push(HarHeader {
            name: if reveal_secrets || !name_is_secret {
                name.to_owned()
            } else {
                REDACTED_VALUE.to_owned()
            },
            value: if name_is_secret {
                REDACTED_VALUE.to_owned()
            } else {
                clean.unwrap_or_else(|| raw_val.to_owned())
            },
            redacted,
        });
    }
    (out, redactions)
}

// A malformed capture may put the entire line in the name, including a credential.
fn valid_header_name(name: &str) -> bool {
    let key = name.strip_prefix(':').unwrap_or(name);
    !key.is_empty()
        && key
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&c))
}

fn is_ip_header(lower: &str) -> bool {
    matches!(lower, "forwarded" | "x-forwarded-for" | "ip") || lower.ends_with("-ip") || lower.ends_with("_ip")
}

fn mask_header(name: &str, value: &str) -> Option<String> {
    let lower = name.trim().to_ascii_lowercase();
    let scheme = value.split_whitespace().next().unwrap_or_default();
    let auth_scheme = matches!(
        scheme.to_ascii_lowercase().as_str(),
        "bearer" | "basic" | "token" | "apikey" | "api-key" | "digest" | "negotiate" | "hmac" | "oauth"
    );
    if !valid_header_name(name)
        || name_looks_like_secret(name)
        || auth_scheme
        || key_sensitive(name)
        || is_ip_header(&lower)
        || matches!(lower.as_str(), "link" | "refresh")
        || value.contains(['\n', '\r'])
    {
        return Some(REDACTED_VALUE.to_owned());
    }
    static MEDIA: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^[a-z*]+/[a-z0-9*.+-]+(?:;\s*q=[01](?:\.\d{1,3})?)?$").expect("media range"));
    static POLICY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:[a-z-]+-src|'self'|'none'|https?://[a-z0-9.-]+|)$").expect("policy directive")
    });
    if lower == "accept"
        && value.split(',').all(|item| {
            MEDIA.is_match(item.trim())
                && !has_known_prefix(item)
                && !segment_looks_like_secret(
                    item.split('/')
                        .nth(1)
                        .unwrap_or_default()
                        .split(';')
                        .next()
                        .unwrap_or_default(),
                )
        })
    {
        return None;
    }
    if lower == "content-security-policy"
        && value
            .split(|c: char| c.is_whitespace() || c == ';')
            .all(|item| POLICY.is_match(item) && !has_known_prefix(item) && !url_has_secret(item))
    {
        return None;
    }
    if matches!(
        lower.as_str(),
        "content-security-policy" | "content-security-policy-report-only"
    ) {
        return Some(REDACTED_VALUE.to_owned());
    }
    let named_url = matches!(
        lower.as_str(),
        "referer" | "referrer" | "location" | "content-location" | "origin" | ":path"
    ) || lower.ends_with("url")
        || lower.ends_with("uri");
    if named_url
        || value.contains(['?', '#', '@', '%'])
        || value.starts_with('/')
        || value.starts_with("//")
        || value.contains("://")
    {
        let (clean, hits) = sanitize_url(value);
        if hits > 0 {
            return Some(clean);
        }
        if clean != value {
            return Some(clean);
        }
    }
    if text_has_secret(value) || value_has_credential_shape(value) {
        return Some(REDACTED_VALUE.to_owned());
    }
    None
}

fn parse_query_params(raw: Option<&Vec<Value>>, url: &str, reveal_secrets: bool) -> (Vec<HarQueryParam>, usize) {
    let mut out = Vec::new();
    let mut redactions = 0usize;
    let mut add = |name: &str, value: &str| {
        let mut param = HarQueryParam {
            name: name.to_owned(),
            value: value.to_owned(),
            redacted: false,
        };
        if !reveal_secrets && mask_query(&mut param) {
            redactions += 1;
        }
        out.push(param);
    };
    if let Some(items) = raw {
        for item in items {
            if let Some(name) = item.get("name").and_then(Value::as_str) {
                add(name, item.get("value").and_then(Value::as_str).unwrap_or(""));
            }
        }
    } else if let Some((_, query)) = url.split('#').next().unwrap_or(url).split_once('?') {
        for pair in query.split('&').filter(|p| !p.is_empty()) {
            if let Some((name, value)) = pair.split_once('=') {
                add(name, value);
            } else if reveal_secrets {
                add(pair, "");
            } else {
                add("", "");
            }
        }
    }
    (out, redactions)
}

fn mask_query(param: &mut HarQueryParam) -> bool {
    if !plain_key(&param.name) || name_looks_like_secret(&param.name) {
        param.name = REDACTED_VALUE.to_owned();
    } else if !private_pair(&param.name, &param.value) {
        return false;
    }
    param.value = REDACTED_VALUE.to_owned();
    let changed = !param.redacted;
    param.redacted = true;
    changed
}

fn private_path(base: &str) -> bool {
    let without_scheme = base.split_once("://").map_or(base, |(_, s)| s);
    let after = if without_scheme != base || base.starts_with("//") {
        without_scheme.trim_start_matches('/')
    } else {
        base
    };
    let host = after.split('/').next().unwrap_or(after);
    if host.contains(['[', ']']) {
        let Some((addr, port)) = host.strip_prefix('[').and_then(|h| h.split_once(']')) else {
            return true;
        };
        if addr.parse::<std::net::Ipv6Addr>().is_err()
            || (!port.is_empty() && !port.strip_prefix(':').is_some_and(|p| p.parse::<u16>().is_ok()))
        {
            return true;
        }
    }
    crate::devtools::masking::host_is_webhook(host)
}
fn sanitize_url(url: &str) -> (String, usize) {
    let (before_frag, fragment) = url.split_once('#').map_or((url, false), |(s, _)| (s, true));
    let (base, query) = before_frag
        .split_once('?')
        .map_or((before_frag, None), |(b, q)| (b, Some(q)));
    // Ambiguous authorities, opaque schemes and compound URLs have no safe split.
    let scheme = base.split('/').next().unwrap_or_default();
    if base.contains(['@', '=', ';', '%', '\\', '<', '>'])
        || private_path(base)
        || url.chars().any(char::is_whitespace)
        || (scheme.contains(':')
            && !matches!(
                scheme.to_ascii_lowercase().as_str(),
                "http:" | "https:" | "ws:" | "wss:"
            ))
        || query.is_some_and(|q| q.contains('?'))
    {
        return (REDACTED_VALUE.to_owned(), 1);
    }
    let path = base
        .split_once("://")
        .map(|(_, rest)| rest)
        .or_else(|| base.strip_prefix("//"))
        .map_or(base, |rest| &rest[rest.find('/').unwrap_or(rest.len())..]);
    let segments: Vec<_> = path.split('/').filter(|s| !s.is_empty()).collect();
    let mut out = base.to_owned();
    let mut hits = 0;
    if let Some(i) = (0..segments.len()).find(|&i| private_segment(&segments, i)) {
        // Keep the host and route. A webhook or reset may contain several secret pieces.
        let route = matches!(
            segments[i].to_ascii_lowercase().as_str(),
            "reset"
                | "reset-password"
                | "login"
                | "signin"
                | "sso"
                | "verify"
                | "invite"
                | "invitations"
                | "unsubscribe"
                | "join"
                | "share"
                | "webhook"
                | "webhooks"
                | "session"
                | "sessions"
                | "auth"
                | "password"
                | "token"
        );
        out.truncate(base.len() - path.len());
        if path.starts_with('/') {
            out.push('/');
        }
        for item in &segments[..i + usize::from(route)] {
            out.push_str(item);
            out.push('/');
        }
        out.push_str(REDACTED_VALUE);
        hits += 1;
    }
    if let Some(query) = query {
        out.push('?');
        for (i, pair) in query.split('&').enumerate() {
            if i > 0 {
                out.push('&');
            }
            if pair.is_empty() {
                continue;
            }
            if let Some((key, value)) = pair
                .split_once('=')
                .filter(|(k, _)| plain_key(k) && !name_looks_like_secret(k))
            {
                if private_pair(key, value) {
                    out.push_str(key);
                    out.push('=');
                    out.push_str(REDACTED_VALUE);
                    hits += usize::from(value != REDACTED_VALUE);
                } else {
                    out.push_str(pair);
                }
            } else {
                out.push_str(REDACTED_VALUE);
                hits += usize::from(pair != REDACTED_VALUE);
            }
        }
    }
    if fragment {
        out.push('#');
        out.push_str(REDACTED_VALUE);
        hits += usize::from(!url.ends_with("#[REDACTED]"));
    }
    (out, hits)
}

fn private_pair(key: &str, value: &str) -> bool {
    if plain_query_value(key, value) {
        return false;
    }
    key_sensitive(key)
        || name_looks_like_secret(key)
        || value.contains(['%', '=', ';', '@', '?', '#', ':'])
        || value.chars().any(char::is_whitespace)
        || url_has_secret(value)
        || value_has_credential_shape(value)
}
fn extract_request_body(req: Option<&serde_json::Map<String, Value>>) -> Option<String> {
    let post = req?.get("postData")?.as_object()?;
    if let Some(text) = post.get("text").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        return Some(text.to_owned());
    }
    if let Some(params) = post.get("params").and_then(Value::as_array).filter(|p| !p.is_empty()) {
        let mut pairs = Vec::with_capacity(params.len());
        for p in params {
            if let Some(obj) = p.as_object() {
                let k = obj.get("name").and_then(Value::as_str).unwrap_or("");
                let v = obj.get("value").and_then(Value::as_str).unwrap_or("");
                pairs.push(format!("{k}={v}"));
            }
        }
        if !pairs.is_empty() {
            return Some(pairs.join("&"));
        }
    }
    None
}

fn select_body(raw: Option<String>, include_bodies: bool, reveal_secrets: bool) -> (Option<String>, bool) {
    let Some(body) = raw else {
        return (None, false);
    };
    if !include_bodies {
        return (None, true);
    }
    let display = if reveal_secrets {
        truncate_chars(&body, MAX_BODY_PREVIEW_CHARS)
    } else {
        // When bodies are shown without revealing secrets, redact JSON secret fields defensively.
        let cleaned = redact_body_secrets(&body);
        truncate_chars(&cleaned, MAX_BODY_PREVIEW_CHARS)
    };
    (Some(display), false)
}

static JWT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]*").expect("valid JWT pattern"));
static TOKEN_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?s)(?:sk_(?:live|test)_|sk-proj-|sk-[A-Za-z0-9_-]{16,}|rk_(?:live|test)_|gh[pousr]_|github_pat_|glpat-|xox[baprs]-|dop_v1_|npm_|pypi-|hf_)[A-Za-z0-9_./+=-]{4,}|(?:AKIA|ASIA)[A-Z0-9]{12,}|AIza[A-Za-z0-9_-]{16,}|ya29\.[A-Za-z0-9_-]{8,}|SG\.[A-Za-z0-9_-]{8,}|-----BEGIN [A-Z ]+-----.*?-----END [A-Z ]+-----",
    )
    .expect("valid token pattern")
});
static AUTH_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:bearer|basic|token|apikey|api-key|digest|negotiate|hmac|oauth)\s+[A-Za-z0-9._~+/=-]{4,}")
        .expect("valid auth pattern")
});
static URL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)[a-z][a-z0-9+.-]*://[^\s"'<>]+"#).expect("valid URL pattern"));
static PATH_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(^|[\s"'=(,;:])(/[^\s"'<>]+)"#).expect("valid path pattern"));
static ASSIGN_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)([A-Za-z0-9_.-]+)(\s*[:=]\s*)("[^"]*"|'[^']*'|[^\s&;,<>"']+)"#).expect("valid assignment pattern")
});

fn redact_body_secrets(body: &str) -> String {
    if let Ok(mut val) = serde_json::from_str::<Value>(body) {
        redact_json_secrets(&mut val);
        return serde_json::to_string(&val).unwrap_or_else(|_| REDACTED_VALUE.to_owned());
    }
    if let Some(out) = redact_form_body(body) {
        return out;
    }
    redact_free_text(body)
}

fn redact_form_body(body: &str) -> Option<String> {
    let trimmed = body.trim();
    if trimmed.is_empty()
        || !trimmed.contains('=')
        || trimmed.contains(['\n', '\r', '<', '>'])
        || trimmed.chars().any(char::is_whitespace)
    {
        return None;
    }
    let pairs: Vec<&str> = trimmed.split('&').filter(|p| !p.is_empty()).collect();
    if pairs.is_empty() || pairs.iter().any(|p| !p.contains('=')) {
        return None;
    }
    if pairs.iter().any(|p| {
        p.split_once('=')
            .is_some_and(|(k, _)| !plain_key(k) || name_looks_like_secret(k))
    }) {
        return Some(REDACTED_VALUE.to_owned());
    }
    let mut out = String::with_capacity(trimmed.len());
    for (i, pair) in pairs.iter().enumerate() {
        if i > 0 {
            out.push('&');
        }
        let (key, value) = pair.split_once('=').unwrap_or(("", pair));
        if key_sensitive(key) || private_pair(key, value) {
            out.push_str(key);
            out.push('=');
            out.push_str(REDACTED_VALUE);
        } else {
            out.push_str(pair);
        }
    }
    Some(out)
}

fn redact_free_text(text: &str) -> String {
    let mut out = JWT_RE.replace_all(text, REDACTED_VALUE).into_owned();
    out = TOKEN_RE.replace_all(&out, REDACTED_VALUE).into_owned();
    out = AUTH_RE.replace_all(&out, REDACTED_VALUE).into_owned();
    out = URL_RE
        .replace_all(&out, |caps: &regex::Captures| {
            let url = &caps[0];
            let (clean, hits) = sanitize_url(url);
            if hits > 0 || clean != url {
                clean
            } else {
                url.to_owned()
            }
        })
        .into_owned();
    out = PATH_RE
        .replace_all(&out, |caps: &regex::Captures| {
            let path = &caps[2];
            if url_has_secret(path) {
                let (clean, _) = sanitize_url(path);
                format!("{}{}", &caps[1], clean)
            } else {
                caps[0].to_owned()
            }
        })
        .into_owned();
    out = ASSIGN_RE
        .replace_all(&out, |caps: &regex::Captures| {
            let key = &caps[1];
            let sep = &caps[2];
            let raw = &caps[3];
            let val = raw.trim_matches(['"', '\'']);
            if name_looks_like_secret(key) {
                REDACTED_VALUE.to_owned()
            } else if val != REDACTED_VALUE
                && (key_sensitive(key) || value_has_credential_shape(val) || text_has_secret(val))
            {
                format!("{key}{sep}{REDACTED_VALUE}")
            } else {
                caps[0].to_owned()
            }
        })
        .into_owned();
    out = prose_secret_re()
        .replace_all(&out, |caps: &regex::Captures| {
            let label = &caps[1];
            let sep = &caps[2];
            let val = &caps[3];
            let is_verb = !sep.contains(':') && !sep.contains('=');
            if prose_value_is_benign(val, is_verb) {
                caps[0].to_owned()
            } else {
                format!("{label}{sep}{REDACTED_VALUE}")
            }
        })
        .into_owned();
    if text_has_secret(&out) {
        REDACTED_VALUE.to_owned()
    } else {
        out
    }
}

fn redact_json_secrets(val: &mut Value) {
    match val {
        Value::Object(map) => {
            let old = std::mem::take(map);
            for (k, mut v) in old {
                if name_looks_like_secret(&k) {
                    map.insert(REDACTED_VALUE.to_owned(), Value::String(REDACTED_VALUE.to_owned()));
                    continue;
                }
                if key_sensitive(&k) {
                    map.insert(k, Value::String(REDACTED_VALUE.to_owned()));
                    continue;
                }
                redact_json_secrets(&mut v);
                if let Value::String(s) = &mut v {
                    if text_has_secret(s) || value_has_credential_shape(s) {
                        *s = REDACTED_VALUE.to_owned();
                    }
                }
                map.insert(k, v);
            }
        }
        Value::Array(items) => {
            for item in items {
                redact_json_secrets(item);
            }
        }
        Value::String(s) if text_has_secret(s) || value_has_credential_shape(s) => {
            *s = REDACTED_VALUE.to_owned();
        }
        _ => {}
    }
}

fn mask_scalar_field(value: &str, reveal_secrets: bool) -> String {
    if reveal_secrets {
        return value.to_owned();
    }
    if name_looks_like_secret(value) {
        return REDACTED_VALUE.to_owned();
    }
    let cleaned = redact_free_text(value);
    if cleaned != value {
        cleaned
    } else {
        value.to_owned()
    }
}
fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut iter = s.chars();
    let head: String = iter.by_ref().take(max_chars).collect();
    if iter.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

fn parse_timings(entry: &serde_json::Map<String, Value>) -> HarTimings {
    let t = entry.get("timings").and_then(Value::as_object);
    let phase = |name: &str| -> Option<f64> {
        t.and_then(|m| m.get(name))
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite() && *v >= 0.0)
    };
    let blocked = phase("blocked");
    let dns = phase("dns");
    let connect = phase("connect");
    let ssl = phase("ssl");
    let send = phase("send");
    let wait = phase("wait");
    let receive = phase("receive");

    let total = entry
        .get("time")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v >= 0.0)
        .unwrap_or_else(|| {
            [blocked, dns, connect, ssl, send, wait, receive]
                .into_iter()
                .flatten()
                .sum()
        });

    HarTimings {
        blocked,
        dns,
        connect,
        ssl,
        send,
        wait,
        receive,
        total,
    }
}

fn compute_timing_stats(values: &mut [f64]) -> TimingStats {
    if values.is_empty() {
        return TimingStats::default();
    }
    values.sort_by(f64::total_cmp);
    let n = values.len();
    let total_ms: f64 = values.iter().copied().sum();
    let min_ms = values[0];
    let max_ms = values[n - 1];
    let median_ms = if n.is_multiple_of(2) {
        (values[n / 2 - 1] + values[n / 2]) / 2.0
    } else {
        values[n / 2]
    };
    let p95_idx = ((0.95 * n as f64).ceil() as usize).saturating_sub(1).min(n - 1);
    let p95_ms = values[p95_idx];

    TimingStats {
        count: n,
        total_ms,
        min_ms,
        median_ms,
        max_ms,
        p95_ms,
    }
}

fn status_bucket(status: u16) -> &'static str {
    match status {
        100..=199 => "1xx",
        200..=299 => "2xx",
        300..=399 => "3xx",
        400..=499 => "4xx",
        500..=599 => "5xx",
        _ => "other",
    }
}

// ---------------------------------------------------------------------------
// Unverified local JWT decoder
// ---------------------------------------------------------------------------

/// Decoded JSON Web Token header and claims. Signature verification is never performed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecodedJwt {
    /// Always `false`; this tool never verifies JWT signatures.
    pub verified: bool,
    pub warning: String,
    pub header: Value,
    pub claims: Value,
    pub signature_present: bool,
    pub algorithm: Option<String>,
    pub expires_at: Option<i64>,
    pub issued_at: Option<i64>,
    pub not_before: Option<i64>,
}

/// Decodes a JWT locally from Base64URL without verifying its signature.
/// Always marks `verified: false` and includes an explicit unverified warning.
pub fn decode_jwt_unverified(token: &str) -> Result<DecodedJwt> {
    let mut trimmed = token.trim();
    if trimmed
        .as_bytes()
        .get(..7)
        .is_some_and(|head| head.eq_ignore_ascii_case(b"bearer "))
    {
        trimmed = trimmed[7..].trim();
    }
    if trimmed.is_empty() {
        return Err(FfError::invalid("JWT input is empty"));
    }
    if trimmed.len() > MAX_JWT_BYTES {
        return Err(FfError::invalid("JWT input exceeds maximum supported length"));
    }

    let mut segments = trimmed.split('.');
    let (Some(header_seg), Some(payload_seg), Some(sig_seg), None) =
        (segments.next(), segments.next(), segments.next(), segments.next())
    else {
        return Err(FfError::invalid(
            "JWT must contain exactly three dot-separated segments",
        ));
    };

    if header_seg.is_empty() || payload_seg.is_empty() {
        return Err(FfError::invalid("JWT header and payload segments must not be empty"));
    }

    let header_bytes = general_purpose::URL_SAFE_NO_PAD_INDIFFERENT
        .decode(header_seg)
        .map_err(|_| FfError::invalid("JWT header is not valid Base64URL"))?;
    let payload_bytes = general_purpose::URL_SAFE_NO_PAD_INDIFFERENT
        .decode(payload_seg)
        .map_err(|_| FfError::invalid("JWT payload is not valid Base64URL"))?;

    let header: Value =
        serde_json::from_slice(&header_bytes).map_err(|_| FfError::invalid("JWT header is not valid JSON"))?;
    if !header.is_object() {
        return Err(FfError::invalid("JWT header must be a JSON object"));
    }

    let claims: Value =
        serde_json::from_slice(&payload_bytes).map_err(|_| FfError::invalid("JWT payload is not valid JSON"))?;
    if !claims.is_object() {
        return Err(FfError::invalid("JWT payload must be a JSON object"));
    }

    let signature_present = !sig_seg.is_empty();
    if signature_present
        && !sig_seg
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'=')
    {
        return Err(FfError::invalid("JWT signature segment contains invalid characters"));
    }

    let algorithm = header.get("alg").and_then(Value::as_str).map(ToOwned::to_owned);
    let expires_at = extract_claim_i64(&claims, "exp");
    let issued_at = extract_claim_i64(&claims, "iat");
    let not_before = extract_claim_i64(&claims, "nbf");

    let warning = if algorithm.as_deref().is_some_and(|a| a.eq_ignore_ascii_case("none")) {
        format!("{UNVERIFIED_JWT_WARNING} Algorithm is 'none' (unsigned token).")
    } else if !signature_present {
        format!("{UNVERIFIED_JWT_WARNING} No signature segment is present.")
    } else {
        UNVERIFIED_JWT_WARNING.to_owned()
    };

    Ok(DecodedJwt {
        verified: false,
        warning,
        header,
        claims,
        signature_present,
        algorithm,
        expires_at,
        issued_at,
        not_before,
    })
}

fn extract_claim_i64(claims: &Value, key: &str) -> Option<i64> {
    let val = claims.get(key)?;
    if let Some(i) = val.as_i64() {
        return Some(i);
    }
    val.as_f64().filter(|f| f.is_finite()).map(|f| f as i64)
}

#[cfg(test)]
mod tests;
