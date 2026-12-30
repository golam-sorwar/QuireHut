//! An explicitly started loopback listener. Request values never enter its activity list.
#[path = "mock_rules.rs"]
mod rules;
use crate::{
    api::{parse_query, read_local_head, respond},
    invalid,
};
use ff_core::{ApiField, MockRoute, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    io::{BufReader, Read},
    net::{Ipv4Addr, TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Table {
    pub name: String,
    pub rows: Vec<Value>,
}
type Rows = HashMap<String, Vec<Value>>;
struct Data {
    tables: Rows,
    written: usize,
    /// How many calls each route has answered, so a sequence can serve its steps in order.
    calls: Vec<u32>,
    activity: VecDeque<Value>,
}
struct Server {
    routes: Vec<MockRoute>,
    initial: Rows,
    data: Mutex<Data>,
    stop: AtomicBool,
}
pub struct Mock {
    port: u16,
    server: Arc<Server>,
    listener: Option<JoinHandle<()>>,
}
impl Mock {
    pub fn start(port: u16, routes: Vec<MockRoute>, tables: Vec<Table>) -> Result<Self> {
        let initial: Rows = tables.into_iter().map(|t| (t.name, t.rows)).collect();
        if routes.is_empty() || routes.len() > 200 {
            return Err(invalid("Add between 1 and 200 routes."));
        }
        for r in &routes {
            rules::validate(r.when.as_deref().unwrap_or_default())?;
            if !matches!(
                r.method.as_str(),
                "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS"
            ) || !r.path.starts_with('/')
                || r.path.starts_with("//")
                || r.path.len() > 2048
                || r.path.contains(['?', '#', '\\'])
                || r.path.chars().any(|c| c.is_control() || c.is_whitespace())
                || !(200..=599).contains(&r.status)
                || r.delay > 30000
                || r.body.len() > 1 << 20
            {
                return Err(invalid("Check the method, path, status, delay and response size."));
            }
            if r.table.as_ref().is_some_and(|t| !initial.contains_key(t)) {
                return Err(invalid("Create the sample table before starting the server."));
            }
            if let Some(steps) = &r.sequence {
                if r.table.is_some() {
                    return Err(invalid("Choose either a sequence or a sample table for a route."));
                }
                let size = steps.iter().map(|s| s.body.len()).sum::<usize>();
                if steps.is_empty()
                    || steps.len() > 20
                    || size > 1 << 20
                    || steps.iter().any(|s| !(200..=599).contains(&s.status))
                {
                    return Err(invalid(
                        "Use 1 to 20 sequence steps, each with a status from 200 to 599 and up to 1 MiB of responses.",
                    ));
                }
            }
            for field in &r.headers {
                let ApiField::Plain { name, value } = field else {
                    return Err(invalid("Remove secret headers from mock responses."));
                };
                let key = name.to_ascii_lowercase();
                if name.is_empty()
                    || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    || value.chars().any(char::is_control)
                    || key.starts_with("access-control-")
                    || key.starts_with("cross-origin-")
                    || matches!(
                        key.as_str(),
                        "connection"
                            | "content-length"
                            | "transfer-encoding"
                            | "set-cookie"
                            | "authorization"
                            | "proxy-authorization"
                            | "cache-control"
                            | "content-security-policy"
                            | "content-security-policy-report-only"
                            | "x-content-type-options"
                            | "x-frame-options"
                            | "referrer-policy"
                            | "quirehut-project"
                            | "link"
                            | "alt-svc"
                            | "report-to"
                            | "reporting-endpoints"
                            | "nel"
                            | "refresh"
                            | "location"
                            | "upgrade"
                    )
                {
                    return Err(invalid(
                        "Use a plain response header. The server manages connections and privacy.",
                    ));
                }
            }
        }
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
            .map_err(|_| invalid("This port is unavailable. Choose a free port."))?;
        let port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        let calls = vec![0u32; routes.len()];
        let server = Arc::new(Server {
            routes,
            data: Mutex::new(Data {
                tables: initial.clone(),
                written: 0,
                calls,
                activity: VecDeque::new(),
            }),
            initial,
            stop: AtomicBool::new(false),
        });
        let shared = server.clone();
        let listener = thread::Builder::new().spawn(move || {
            let slots = Arc::new(());
            while !shared.stop.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((socket, peer)) => {
                        if !peer.ip().is_loopback() || Arc::strong_count(&slots) > 128 {
                            continue;
                        }
                        let slot = slots.clone();
                        let svc = shared.clone();
                        let _ = thread::Builder::new().spawn(move || {
                            svc.handle(socket);
                            drop(slot);
                        });
                    }
                    Err(_) => thread::park_timeout(Duration::from_millis(8)),
                }
            }
        })?;
        Ok(Self {
            port,
            server,
            listener: Some(listener),
        })
    }
    pub fn port(&self) -> u16 {
        self.port
    }
    pub fn status(&self) -> Value {
        let d = self.server.data.lock().unwrap_or_else(|e| e.into_inner());
        json!({"port":self.port,"activity":d.activity})
    }
    pub fn reset(&self) {
        let mut d = self.server.data.lock().unwrap_or_else(|e| e.into_inner());
        d.tables.clone_from(&self.server.initial);
        d.written = 0;
        // A scenario starts again from its first answer.
        d.calls.iter_mut().for_each(|count| *count = 0);
    }
}
impl Drop for Mock {
    fn drop(&mut self) {
        self.server.stop.store(true, Ordering::Release);
        if let Some(listener) = self.listener.take() {
            listener.thread().unpark();
            let _ = listener.join();
        }
    }
}
struct Request {
    method: String,
    path: String,
    query: HashMap<String, String>,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}
fn read(socket: &TcpStream) -> std::result::Result<Request, u16> {
    let local = socket.local_addr().map_err(|_| 400u16)?;
    let mut input = BufReader::new(socket);
    let mut headers = HashMap::new();
    let (method, target, length) = read_local_head(&mut input, local, |key, value| {
        if !rules::private(&key) {
            headers.entry(key).or_insert_with(|| value.to_owned());
        }
    })?;
    if length > 1 << 20 {
        return Err(413);
    }
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let mut body = vec![0; length];
    input.read_exact(&mut body).map_err(|_| 400u16)?;
    Ok(Request {
        method,
        path: path.into(),
        query: parse_query(query),
        headers,
        body,
    })
}
fn captures(pattern: &str, path: &str) -> Option<HashMap<String, String>> {
    let mut params = HashMap::new();
    let mut pieces = path.split('/');
    for part in pattern.split('/') {
        let value = pieces.next()?;
        if let Some(key) = part
            .strip_prefix(':')
            .or_else(|| part.strip_prefix('{')?.strip_suffix('}'))
        {
            if value.is_empty() || key.is_empty() {
                return None;
            }
            params.insert(key.to_owned(), value.to_owned());
        } else if part != value {
            return None;
        }
    }
    pieces.next().is_none().then_some(params)
}
impl Server {
    fn handle(&self, mut socket: TcpStream) {
        let _ = socket.set_nonblocking(false);
        let _ = socket.set_read_timeout(Some(Duration::from_secs(3)));
        let _ = socket.set_write_timeout(Some(Duration::from_secs(3)));
        let request = match read(&socket) {
            Ok(r) => r,
            Err(status) => {
                respond(&mut socket, status, "text/plain", b"Request refused", "");
                return;
            }
        };
        if self.stop.load(Ordering::Acquire) {
            return;
        }
        let parsed = rules::Body::default();
        let mut first_miss = None;
        let found = self.routes.iter().enumerate().find_map(|(i, r)| {
            if r.method != request.method {
                return None;
            }
            let params = captures(&r.path, &request.path)?;
            let conditions = r.when.as_deref().unwrap_or_default();
            if let Some(at) = rules::first_mismatch(conditions, &request, &params, &parsed) {
                // Keep one diagnostic per request, never field names or either side of a comparison.
                first_miss.get_or_insert_with(
                    || json!({"route": i + 1, "condition": at + 1, "source": conditions[at].source}),
                );
                return None;
            }
            Some((i + 1, r, params, conditions.len()))
        });
        let Some((matched, route, args, conditions)) = found else {
            let reason = if first_miss.is_some() {
                "condition"
            } else if self
                .routes
                .iter()
                .any(|r| r.method != request.method && captures(&r.path, &request.path).is_some())
            {
                "method"
            } else {
                "path"
            };
            let decision = json!({"reason": reason, "firstMiss": first_miss});
            self.record("Other", "No matching route", 404, decision);
            respond(
                &mut socket,
                404,
                "application/json",
                br#"{"error":"No matching route"}"#,
                "",
            );
            return;
        };
        let until = Instant::now() + Duration::from_millis(route.delay.into());
        while Instant::now() < until {
            if self.stop.load(Ordering::Acquire) {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        if self.stop.load(Ordering::Acquire) {
            return;
        }
        let mut served = 0usize;
        // A route with a sequence answers each call with the next step. The last step repeats.
        let (mut code, mut body) = if let Some(steps) = route.sequence.as_ref().filter(|s| !s.is_empty()) {
            let mut d = self.data.lock().unwrap_or_else(|e| e.into_inner());
            let at = d
                .calls
                .get_mut(matched - 1)
                .map(|count| {
                    let at = (*count).min(steps.len() as u32 - 1) as usize;
                    *count = count.saturating_add(1);
                    at
                })
                .unwrap_or(0);
            served = at + 1;
            (steps[at].status, steps[at].body.clone())
        } else {
            (route.status, route.body.clone())
        };
        let mut kind = "text/plain; charset=utf-8";
        let mut extra = String::new();
        for h in &route.headers {
            if let ApiField::Plain { name, value } = h {
                if name.eq_ignore_ascii_case("content-type") {
                    kind = value
                } else {
                    extra.push_str(&format!("{name}: {value}\r\n"))
                }
            }
        }
        if let Some(table) = route.table.as_ref().filter(|_| code < 400) {
            kind = "application/json; charset=utf-8";
            let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
            match data.answer(table, &request, &args) {
                Ok(text) => body = text,
                Err(status) => {
                    code = status;
                    body = r#"{"error":"Check the record or request"}"#.into()
                }
            }
        } else {
            for (key, value) in args {
                let needle = format!("{{{key}}}");
                let added = body.matches(&needle).count().saturating_mul(value.len());
                if body.len().saturating_add(added) > 2 << 20 {
                    code = 413;
                    body.clear();
                    break;
                }
                body = body.replace(&needle, &value);
            }
        }
        // Only a sequence route reports which step answered, so older activity stays as it was.
        let mut decision = json!({"matched": matched, "conditions": conditions, "firstMiss": first_miss});
        if served > 0 {
            decision["step"] = json!(served);
        }
        self.record(&route.method, &route.path, code, decision);
        if code == 204 || route.method == "HEAD" {
            body.clear()
        }
        respond(&mut socket, code, kind, body.as_bytes(), &extra)
    }
    fn record(&self, method: &str, route: &str, status: u16, decision: Value) {
        let mut d = self.data.lock().unwrap_or_else(|e| e.into_inner());
        d.activity
            .push_front(json!({"method":method,"route":route,"status":status,"decision": decision}));
        d.activity.truncate(200);
    }
}
impl Data {
    fn answer(
        &mut self,
        table: &str,
        req: &Request,
        args: &HashMap<String, String>,
    ) -> std::result::Result<String, u16> {
        let rows = self.tables.get_mut(table).ok_or(404u16)?;
        let id = args.get("id").or_else(|| args.values().next());
        let index = id.and_then(|id| {
            rows.iter().position(|row| match &row["id"] {
                Value::Number(n) => n.to_string() == *id,
                Value::String(s) => s == id,
                _ => false,
            })
        });
        match req.method.as_str() {
            "GET" | "HEAD" if id.is_none() => {
                let page = req.query.get("page").and_then(|v| v.parse::<usize>().ok()).unwrap_or(1);
                let limit = req
                    .query
                    .get("limit")
                    .or_else(|| req.query.get("per_page"))
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(100)
                    .clamp(1, 1000);
                let start = page.saturating_sub(1).saturating_mul(limit).min(rows.len());
                let slice = &rows[start..(start + limit).min(rows.len())];
                serde_json::to_string(slice).map_err(|_| 500u16)
            }
            "GET" | "HEAD" => Ok(rows[index.ok_or(404u16)?].to_string()),
            "DELETE" => Ok(rows.remove(index.ok_or(404u16)?).to_string()),
            "POST" | "PATCH" | "PUT" => {
                if self.written + req.body.len() > 16 << 20 {
                    return Err(413);
                }
                let mut record: Value = serde_json::from_slice(&req.body).map_err(|_| 400u16)?;
                if !record.is_object() {
                    return Err(400);
                }
                if req.method == "POST" {
                    if rows.len() >= 100000 {
                        return Err(413);
                    }
                    if record["id"].is_null() {
                        let max = rows.iter().filter_map(|r| r["id"].as_u64()).max().unwrap_or(0);
                        record["id"] = Value::from(max.checked_add(1).ok_or(409u16)?);
                    } else if rows.iter().any(|r| r["id"] == record["id"]) {
                        return Err(409);
                    }
                    self.written += req.body.len();
                    rows.push(record);
                    Ok(rows.last().unwrap().to_string())
                } else {
                    let current = &mut rows[index.ok_or(404u16)?];
                    record["id"] = current["id"].clone();
                    self.written += req.body.len();
                    if req.method == "PATCH" {
                        if let (Value::Object(target), Value::Object(input)) = (&mut *current, record) {
                            target.extend(input)
                        }
                    } else {
                        *current = record
                    }
                    Ok(current.to_string())
                }
            }
            _ => Err(405),
        }
    }
}
