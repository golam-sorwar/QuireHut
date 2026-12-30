//! Loopback REST API for the Email Sandbox, used by automated tests and the CLI.
use crate::mime::{safe_content_type, safe_filename};
use crate::service::MailService;
use crate::smtp::{wait_for_client, wait_for_clients};
use crate::*;
use ff_core::FfError;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_CONNECTIONS: usize = 128;
/// Only the rules for simulated failures are sent here, and they are small.
const MAX_BODY_BYTES: usize = 1 << 20;
const READ_TIMEOUT: Duration = Duration::from_secs(30);

pub fn serve(listener: TcpListener, service: Arc<MailService>, project: MailProject, stop: Arc<AtomicBool>) {
    if !listener.local_addr().is_ok_and(|a| a.ip().is_loopback()) || listener.set_nonblocking(true).is_err() {
        return;
    }
    let connections = Arc::new(());
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, peer)) => {
                if !peer.ip().is_loopback() {
                    continue;
                }
                if Arc::strong_count(&connections) > MAX_CONNECTIONS {
                    let mut stream = stream;
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
                    let busy = json!({"error": "too many connections, try again"});
                    json_reply(&mut stream, 503, &busy);
                    continue;
                }
                let slot = connections.clone();
                let svc = service.clone();
                let proj = project.clone();
                let flag = stop.clone();
                let _ = std::thread::Builder::new().spawn(move || {
                    let _slot = slot;
                    let _ = serve_request(stream, svc, proj, flag);
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    wait_for_clients(&connections);
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(crate) fn parse_query(q: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for pair in q.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        out.insert(percent_decode(k), percent_decode(v));
    }
    out
}

fn bool_param(q: &HashMap<String, String>, key: &str) -> bool {
    q.get(key)
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true") || v == "yes")
}

fn parse_header_filter(q: &HashMap<String, String>) -> (String, String) {
    if let Some(name) = q.get("headerName").filter(|v| !v.trim().is_empty()) {
        return (
            name.trim().to_string(),
            q.get("headerValue").cloned().unwrap_or_default(),
        );
    }
    if let Some(pair) = q.get("header").filter(|v| !v.trim().is_empty()) {
        if let Some((k, v)) = pair.split_once(':') {
            return (k.trim().to_string(), v.trim().to_string());
        }
        return (pair.trim().to_string(), String::new());
    }
    (String::new(), String::new())
}

fn query_to_inbox(q: &HashMap<String, String>) -> MailInboxQuery {
    let (header_name, header_value) = parse_header_filter(q);
    MailInboxQuery {
        folder: q.get("folder").cloned().unwrap_or_default(),
        search: q.get("search").or_else(|| q.get("q")).cloned().unwrap_or_default(),
        tag: q.get("tag").cloned().unwrap_or_default(),
        unread_only: bool_param(q, "unread") || bool_param(q, "unreadOnly"),
        starred_only: bool_param(q, "starred") || bool_param(q, "starredOnly"),
        has_attachments: bool_param(q, "hasAttachments") || bool_param(q, "attachments"),
        duplicates_only: bool_param(q, "duplicates") || bool_param(q, "duplicatesOnly"),
        from: q.get("from").cloned().unwrap_or_default(),
        subject: q.get("subject").cloned().unwrap_or_default(),
        after_id: q
            .get("afterId")
            .or_else(|| q.get("after_id"))
            .and_then(|v| v.parse().ok()),
        envelope_to: q
            .get("envelopeTo")
            .or_else(|| q.get("envelope_to"))
            .cloned()
            .unwrap_or_default(),
        header_name,
        header_value,
        limit: q.get("limit").and_then(|v| v.parse().ok()).unwrap_or(200),
        offset: q.get("offset").and_then(|v| v.parse().ok()).unwrap_or(0),
    }
}

pub fn test_connection(project: &MailProject, port_override: Option<u16>) -> Result<MailTestResult> {
    let port = port_override.unwrap_or(project.api_port);
    let url = format_api_url(&project.api_host, port);
    let addr = match crate::service::loopback_addr(&project.api_host, port) {
        Ok(a) => a,
        Err(e) => {
            return Ok(MailTestResult {
                ok: false,
                message: format!("Invalid local API address {url}: {e}"),
                steps: vec!["Loopback check failed".into()],
            })
        }
    };
    let mut stream = match TcpStream::connect_timeout(&addr, Duration::from_secs(3)) {
        Ok(s) => s,
        Err(e) => {
            return Ok(MailTestResult {
                ok: false,
                message: format!("Could not connect to {url}/api/health: {e}"),
                steps: vec!["Connection refused or timed out".into()],
            })
        }
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(4)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(4)));
    let host_hdr = format_host_port(&project.api_host, port);
    let req = format!("GET /api/health HTTP/1.1\r\nHost: {host_hdr}\r\nConnection: close\r\n\r\n");
    if let Err(e) = stream.write_all(req.as_bytes()).and_then(|_| stream.flush()) {
        return Ok(MailTestResult {
            ok: false,
            message: format!("Failed sending health check to {url}: {e}"),
            steps: vec!["Write failed".into()],
        });
    }
    let mut resp = String::new();
    let _ = stream.take(16 << 10).read_to_string(&mut resp);
    let status = resp
        .split_whitespace()
        .nth(1)
        .and_then(|v| v.parse::<u16>().ok())
        .unwrap_or(0);
    if status == 200 && resp.contains("\"ok\":true") {
        Ok(MailTestResult {
            ok: true,
            message: format!("Local API responded OK at {url}/api/health."),
            steps: vec![format!("GET {url}/api/health -> HTTP 200")],
        })
    } else {
        Ok(MailTestResult {
            ok: false,
            message: format!("Unexpected response from {url}/api/health (HTTP {status})."),
            steps: vec![format!("GET {url}/api/health -> HTTP {status}")],
        })
    }
}

fn reason(code: u16) -> &'static str {
    match code {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "OK",
    }
}

fn safe_attachment_content_type(declared: &str) -> String {
    let base = declared.split(';').next().unwrap_or("").trim();
    let is_token = |s: &str| {
        !s.is_empty()
            && s.len() <= 64
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'+' | b'_'))
    };
    if let Some((ty, sub)) = base.split_once('/') {
        if is_token(ty) && is_token(sub) {
            return format!("{}/{}", ty.to_ascii_lowercase(), sub.to_ascii_lowercase());
        }
    }
    "application/octet-stream".to_string()
}

pub(crate) fn respond(stream: &mut TcpStream, code: u16, kind: &str, body: &[u8], extra: &str) {
    let head = format!(
        "HTTP/1.1 {code} {}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\
         Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
         Content-Security-Policy: default-src 'none'; sandbox; frame-ancestors 'none'; base-uri 'none'; form-action 'none'\r\n\
         Cross-Origin-Resource-Policy: same-origin\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\n{extra}\r\n",
        reason(code),
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

/// The name for programs that only read ASCII, and the full name beside it (RFC 6266).
fn disposition(name: &str) -> String {
    let name = safe_filename(name);
    let plain: String = name.chars().map(|c| if c.is_ascii() { c } else { '_' }).collect();
    let mut full = String::with_capacity(name.len());
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            full.push(b as char);
        } else {
            full.push_str(&format!("%{b:02X}"));
        }
    }
    format!("Content-Disposition: attachment; filename=\"{plain}\"; filename*=UTF-8''{full}\r\n")
}

fn json_reply(stream: &mut TcpStream, code: u16, value: &Value) {
    let body = serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec());
    respond(stream, code, "application/json; charset=utf-8", &body, "");
}

fn error_reply(stream: &mut TcpStream, code: u16, e: &FfError) {
    json_reply(
        stream,
        code,
        &json!({"error": e.to_string(), "code": e.code(), "detail": e}),
    );
}

fn local_authority(value: &str, local: SocketAddr) -> bool {
    let host = value.strip_suffix(&format!(":{}", local.port())).unwrap_or(value);
    if host.eq_ignore_ascii_case("localhost") {
        return local.ip().is_loopback();
    }
    match local.ip() {
        IpAddr::V4(ip) => ip.is_loopback() && host.parse() == Ok(ip),
        IpAddr::V6(ip) => {
            ip.is_loopback()
                && host
                    .strip_prefix('[')
                    .and_then(|s| s.strip_suffix(']'))
                    .is_some_and(|s| s.parse() == Ok(ip))
        }
    }
}

// Navigations need not send Origin. Reject browser metadata even for a same-origin request.
fn browser_header(key: &str, value: &str) -> bool {
    matches!(
        key,
        "origin" | "referer" | "upgrade" | "upgrade-insecure-requests" | "forwarded"
    ) || key.starts_with("sec-")
        || key.starts_with("access-control-request-")
        || key.starts_with("x-forwarded-")
        || key == "user-agent" && value.to_ascii_lowercase().starts_with("mozilla/")
}

/// Both local servers check the complete request head before reading a body or choosing a route.
pub(crate) fn read_local_head(
    reader: &mut impl BufRead,
    local: SocketAddr,
    mut header: impl FnMut(String, &str),
) -> std::result::Result<(String, String, usize), u16> {
    let start = Instant::now();
    let mut line = || {
        let mut text = String::new();
        (&mut *reader).take(16 << 10).read_line(&mut text).map_err(|_| 400u16)?;
        if !text.ends_with("\r\n") || start.elapsed() > Duration::from_secs(5) {
            return Err(400u16);
        }
        text.truncate(text.len() - 2);
        Ok(text)
    };
    let first = line()?;
    let mut parts = first.split(' ');
    let (Some(method), Some(target), Some("HTTP/1.1" | "HTTP/1.0"), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(400);
    };
    if method.is_empty() || !method.bytes().all(|c| c.is_ascii_uppercase()) {
        return Err(400);
    }
    if !target.starts_with('/')
        || target.starts_with("//")
        || target.contains(['#', '\\'])
        || target.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(403);
    }
    let mut host = false;
    let mut length = None;
    let mut bytes = 0;
    loop {
        let field = line()?;
        bytes += field.len() + 2;
        if bytes > 64 << 10 {
            return Err(400);
        }
        if field.is_empty() {
            break;
        }
        let (name, value) = field.split_once(':').ok_or(400u16)?;
        if name.is_empty()
            || !name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            || value.chars().any(|c| c.is_control() && c != '\t')
        {
            return Err(400);
        }
        let key = name.to_ascii_lowercase();
        let value = value.trim_matches([' ', '\t']);
        if browser_header(&key, value) || key.contains('_') && browser_header(&key.replace('_', "-"), value) {
            return Err(403);
        }
        match key.as_str() {
            "host" => {
                if host || !local_authority(value, local) {
                    return Err(403);
                }
                host = true;
            }
            "transfer-encoding" | "expect" => return Err(400),
            "content-length" => {
                if length.is_some() || !value.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(400);
                }
                length = Some(value.parse().map_err(|_| 400u16)?);
            }
            _ => {}
        }
        header(key, value);
    }
    if !host {
        return Err(403);
    }
    Ok((method.into(), target.into(), length.unwrap_or_default()))
}

fn serve_request(
    stream: TcpStream,
    service: Arc<MailService>,
    project: MailProject,
    stop: Arc<AtomicBool>,
) -> std::io::Result<()> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let _ = stream.set_nodelay(true);
    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::new(stream);
    if !wait_for_client(&mut reader, &stop, READ_TIMEOUT)? {
        return Ok(());
    }
    let (method, target, length) = match read_local_head(&mut reader, writer.local_addr()?, |_, _| {}) {
        Ok(head) => head,
        Err(status) => {
            json_reply(
                &mut writer,
                status,
                &json!({"error":"Use the loopback address and a local test client."}),
            );
            return Ok(());
        }
    };
    let (path, query_text) = target.split_once('?').unwrap_or((&target, ""));
    let query = parse_query(query_text);
    if length > MAX_BODY_BYTES {
        json_reply(&mut writer, 400, &json!({"error": "request body too large"}));
        return Ok(());
    }
    let mut body = vec![0u8; length];
    if length > 0 {
        reader.read_exact(&mut body)?;
    }
    if method == "OPTIONS" {
        json_reply(
            &mut writer,
            405,
            &json!({"error": "browser preflight requests are not allowed"}),
        );
        return Ok(());
    }
    let project = match service.project(&project.id) {
        Ok(p) => p,
        Err(e) => {
            error_reply(&mut writer, 404, &e);
            return Ok(());
        }
    };
    let path = path.trim_end_matches('/');
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    match (method.as_str(), segments.as_slice()) {
        ("GET", ["api", "health"]) => json_reply(
            &mut writer,
            200,
            &json!({"ok": true, "project": project.id, "name": project.name}),
        ),
        ("GET", ["api", "checkpoint"]) => match service.checkpoint(&project.id) {
            Ok(cp) => json_reply(&mut writer, 200, &serde_json::to_value(cp).unwrap_or(json!({}))),
            Err(e) => error_reply(&mut writer, 500, &e),
        },
        ("GET", ["api", "messages"]) => {
            let q = query_to_inbox(&query);
            match service.inbox(&project.id, q) {
                Ok(page) => json_reply(&mut writer, 200, &serde_json::to_value(page).unwrap_or(json!({}))),
                Err(e) => error_reply(&mut writer, 500, &e),
            }
        }
        ("GET", ["api", "messages", "wait"]) => {
            let timeout = query
                .get("timeoutMs")
                .or_else(|| query.get("timeout"))
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(10_000)
                .min(120_000);
            let deadline = Instant::now() + Duration::from_millis(timeout);
            let subject = query.get("subject").cloned().unwrap_or_default();
            let from = query.get("from").cloned().unwrap_or_default();
            let to = query.get("to").cloned().unwrap_or_default();
            let contains = query.get("contains").cloned().unwrap_or_default();
            let after_id = query
                .get("afterId")
                .or_else(|| query.get("after_id"))
                .and_then(|v| v.parse::<i64>().ok());
            let envelope_to = query
                .get("envelopeTo")
                .or_else(|| query.get("envelope_to"))
                .cloned()
                .unwrap_or_default();
            let (header_name, header_value) = parse_header_filter(&query);
            loop {
                let found = {
                    let store = service.store();
                    store.find_matching_filtered(
                        &project.id,
                        &contains,
                        &subject,
                        &from,
                        &to,
                        after_id,
                        &envelope_to,
                        &header_name,
                        &header_value,
                    )
                };
                match found {
                    Ok(Some(msg)) => match service.message(&project.id, msg.id, false) {
                        Ok(detail) => {
                            json_reply(&mut writer, 200, &serde_json::to_value(detail).unwrap_or(json!({})));
                            return Ok(());
                        }
                        Err(e) => {
                            error_reply(&mut writer, 500, &e);
                            return Ok(());
                        }
                    },
                    Ok(None) => {}
                    Err(e) => {
                        error_reply(&mut writer, 500, &e);
                        return Ok(());
                    }
                }
                if Instant::now() >= deadline || stop.load(Ordering::Relaxed) {
                    json_reply(
                        &mut writer,
                        404,
                        &json!({"error": "timed out waiting for a matching email"}),
                    );
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        ("GET", ["api", "messages", id]) => match id.parse::<i64>() {
            Ok(id) => match service.message(&project.id, id, false) {
                Ok(detail) => json_reply(&mut writer, 200, &serde_json::to_value(detail).unwrap_or(json!({}))),
                Err(e) => error_reply(&mut writer, 404, &e),
            },
            Err(_) => json_reply(&mut writer, 400, &json!({"error": "message id must be a number"})),
        },
        ("GET", ["api", "messages", id, "raw"]) => match id.parse::<i64>() {
            Ok(id) => match service.raw_bytes(&project.id, id) {
                Ok(bytes) => respond(
                    &mut writer,
                    200,
                    "message/rfc822",
                    &bytes,
                    &format!("Content-Disposition: inline; filename=\"message-{id}.eml\"\r\n"),
                ),
                Err(e) => error_reply(&mut writer, 404, &e),
            },
            Err(_) => json_reply(&mut writer, 400, &json!({"error": "message id must be a number"})),
        },
        ("GET", ["api", "messages", id, "attachments"]) => match id.parse::<i64>() {
            Ok(id) => match service.message(&project.id, id, false) {
                Ok(detail) => json_reply(
                    &mut writer,
                    200,
                    &serde_json::to_value(detail.attachments).unwrap_or(json!([])),
                ),
                Err(e) => error_reply(&mut writer, 404, &e),
            },
            Err(_) => json_reply(&mut writer, 400, &json!({"error": "message id must be a number"})),
        },
        ("GET", ["api", "messages", id, "attachments", index]) => match (id.parse::<i64>(), index.parse::<u32>()) {
            (Ok(id), Ok(index)) => match service.attachment_bytes(&project.id, id, index) {
                Ok((name, kind, bytes)) => {
                    let kind = safe_attachment_content_type(&safe_content_type(&kind));
                    respond(&mut writer, 200, &kind, &bytes, &disposition(&name));
                }
                Err(e) => error_reply(&mut writer, 404, &e),
            },
            _ => json_reply(
                &mut writer,
                400,
                &json!({"error": "message id and attachment index must be numbers"}),
            ),
        },
        ("GET", ["api", "messages", id, "codes"]) => match id.parse::<i64>() {
            Ok(id) => match service.message(&project.id, id, false) {
                Ok(detail) => json_reply(
                    &mut writer,
                    200,
                    &json!({
                        "codes": detail.verification_codes,
                        "verificationCodes": detail.verification_codes,
                        "resetLinks": detail.reset_links,
                        "activationLinks": detail.activation_links,
                        "links": detail.links,
                    }),
                ),
                Err(e) => error_reply(&mut writer, 404, &e),
            },
            Err(_) => json_reply(&mut writer, 400, &json!({"error": "message id must be a number"})),
        },
        ("DELETE", ["api", "messages", id]) => match id.parse::<i64>() {
            Ok(id) => match service.delete_messages(&project.id, &[id]) {
                Ok(n) => json_reply(&mut writer, 200, &json!({"deleted": n})),
                Err(e) => error_reply(&mut writer, 500, &e),
            },
            Err(_) => json_reply(&mut writer, 400, &json!({"error": "message id must be a number"})),
        },
        ("POST", ["api", "messages", "clear"]) => match service.clear_messages(&project.id) {
            Ok(n) => json_reply(&mut writer, 200, &json!({"cleared": n})),
            Err(e) => error_reply(&mut writer, 500, &e),
        },
        ("POST", ["api", "attempts", "clear"]) => match service.clear_attempts(&project.id) {
            Ok(n) => json_reply(&mut writer, 200, &json!({"cleared": n})),
            Err(e) => error_reply(&mut writer, 500, &e),
        },
        ("GET", ["api", "simulations", "stats"]) => match service.workspace() {
            Ok(ws) => match ws.projects.into_iter().find(|v| v.project.id == project.id) {
                Some(view) => json_reply(
                    &mut writer,
                    200,
                    &serde_json::to_value(&view.stats.simulation_stats).unwrap_or(json!([])),
                ),
                None => json_reply(&mut writer, 404, &json!({"error": "project not found"})),
            },
            Err(e) => error_reply(&mut writer, 500, &e),
        },
        ("GET", ["api", "attempts"]) => {
            let limit = query.get("limit").and_then(|v| v.parse().ok()).unwrap_or(100);
            match service.attempts(&project.id, limit) {
                Ok(list) => json_reply(&mut writer, 200, &serde_json::to_value(list).unwrap_or(json!([]))),
                Err(e) => error_reply(&mut writer, 500, &e),
            }
        }
        ("GET", ["api", "stats"]) => match service.workspace() {
            Ok(ws) => match ws.projects.into_iter().find(|v| v.project.id == project.id) {
                Some(mut view) => {
                    // Statistics never need the credentials from connection setup.
                    view.project.smtp_password.clear();
                    json_reply(&mut writer, 200, &serde_json::to_value(view).unwrap_or(json!({})));
                }
                None => json_reply(&mut writer, 404, &json!({"error": "project not found"})),
            },
            Err(e) => error_reply(&mut writer, 500, &e),
        },
        ("GET", ["api", "simulations"]) => json_reply(
            &mut writer,
            200,
            &serde_json::to_value(&project.simulations).unwrap_or(json!([])),
        ),
        ("PUT", ["api", "simulations"]) => match serde_json::from_slice::<Vec<MailSimulationRule>>(&body) {
            Ok(rules) => match service.edit_simulations(&project.id, |current| *current = rules) {
                Ok(view) => json_reply(
                    &mut writer,
                    200,
                    &serde_json::to_value(&view.project.simulations).unwrap_or(json!([])),
                ),
                Err(e) => error_reply(&mut writer, 400, &e),
            },
            Err(e) => json_reply(&mut writer, 400, &json!({"error": format!("invalid simulations: {e}")})),
        },
        ("POST", ["api", "simulations", "disable"]) => match service.disable_simulations(&project.id) {
            Ok(view) => json_reply(
                &mut writer,
                200,
                &serde_json::to_value(&view.project.simulations).unwrap_or(json!([])),
            ),
            Err(e) => error_reply(&mut writer, 400, &e),
        },
        _ => json_reply(&mut writer, 404, &json!({"error": "not found"})),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_requests_match_the_listener_and_leave_the_body_for_the_route() {
        for (address, host) in [
            ("127.0.0.1:8100", "LOCALHOST"),
            ("127.0.0.2:8100", "127.0.0.2:8100"),
            ("[::1]:8100", "[::1]:8100"),
        ] {
            let text = format!(
                "POST /a?q=b HTTP/1.1\r\nHost: {host}\r\nUser-Agent: quirehut-cli\r\nX_Test_Run: 1\r\nContent-Length: 2\r\n\r\n{{}}"
            );
            let mut input = text.as_bytes();
            let head = read_local_head(&mut input, address.parse().unwrap(), |_, _| {}).unwrap();
            assert_eq!(head, ("POST".into(), "/a?q=b".into(), 2));
            assert_eq!(input, b"{}");
        }
    }

    #[test]
    fn only_complete_local_requests_without_browser_or_proxy_metadata_are_accepted() {
        let local = "127.0.0.1:8100".parse().unwrap();
        for field in [
            "Referer: http://localhost:8100/",
            "sEC-FEtch-Dest: document",
            "Sec-Fetch-User: ?1",
            "Sec-CH-UA: test",
            "Upgrade-Insecure-Requests: 1",
            "User-Agent: Mozilla/5.0",
            "Access-Control-Request-Method: GET",
            "Upgrade: websocket",
            "Forwarded: host=example.invalid",
            "X-Forwarded-For: 127.0.0.1",
            "X_Forwarded_For: 127.0.0.1",
            "Sec_Fetch_Site: cross-site",
        ] {
            let text = format!("GET / HTTP/1.1\r\nHost: localhost:8100\r\n{field}\r\n\r\n");
            assert_eq!(
                read_local_head(&mut text.as_bytes(), local, |_, _| {}),
                Err(403),
                "{field}"
            );
        }
        for head in [
            "GET //example.invalid/ HTTP/1.1\r\nHost: localhost",
            "GET http://localhost/ HTTP/1.1\r\nHost: localhost",
            "GET / HTTP/1.1 extra\r\nHost: localhost",
            "GET / HTTP/1.1\r\nHost: 127.0.0.2",
            "GET / HTTP/1.1\r\nHost: localhost\r\nContent-Length: +1",
            "GET / HTTP/1.1\r\nHost: localhost\r\nTransfer-Encoding: chunked",
            "GET / HTTP/1.1\r\nHost: localhost\r\nX-Test: x\ry",
        ] {
            let text = format!("{head}\r\n\r\n");
            assert!(
                read_local_head(&mut text.as_bytes(), local, |_, _| {}).is_err(),
                "{head}"
            );
        }
    }

    #[test]
    fn safe_attachment_content_type_rejects_header_injection_and_invalid_values() {
        assert_eq!(safe_attachment_content_type("text/plain; charset=utf-8"), "text/plain");
        assert_eq!(safe_attachment_content_type("application/pdf"), "application/pdf");
        assert_eq!(
            safe_attachment_content_type("text/plain\r\nX-Injected: 1"),
            "application/octet-stream"
        );
        assert_eq!(
            safe_attachment_content_type("text/html\nSet-Cookie: a=b"),
            "application/octet-stream"
        );
        assert_eq!(safe_attachment_content_type(""), "application/octet-stream");
        assert_eq!(safe_attachment_content_type("not-a-mime"), "application/octet-stream");
    }
}
