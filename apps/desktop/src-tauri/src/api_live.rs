//! A bounded in-memory log, WebSocket framing, event streams and loopback webhooks.
use super::{denied, invalid, Session};
use ff_broker::ApiRedactor;
use ff_core::{ApiField, FfError, Result};
use futures_util::{stream::FuturesUnordered, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::mpsc,
};

const MAX: usize = 1 << 20;
fn bad() -> FfError {
    FfError::invalid("The live connection stopped. Check the server and reconnect.")
}
fn too_big() -> FfError {
    FfError::invalid("Use a message of 1 MiB or less and connect again.")
}

#[derive(Default)]
struct Buffer {
    rows: VecDeque<(u64, Value, usize)>,
    last: u64,
    size: usize,
    closed: bool,
    error: Option<&'static str>,
    port: Option<u16>,
}
#[derive(Clone)]
pub(super) struct Log {
    data: Arc<Mutex<Buffer>>,
    scrub: Arc<ApiRedactor>,
}

fn private(text: &str) -> bool {
    let s = text.to_ascii_lowercase();
    [
        "bearer ",
        "authorization",
        "access_token",
        "api_key",
        "api-key",
        "apikey",
        "password",
        "passwd",
        "secret",
        "token",
        "set-cookie",
        "private key",
        "cookie:",
    ]
    .iter()
    .any(|key| s.contains(key))
}
impl Log {
    pub(super) fn new(secrets: &[String]) -> Result<Self> {
        Ok(Self {
            data: Arc::default(),
            scrub: Arc::new(ApiRedactor::new(secrets)?),
        })
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, Buffer> {
        self.data.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub(super) fn push(&self, kind: &str, text: &str, request: Option<(&str, &str)>) {
        let hidden = private(text) || request.is_some_and(|(_, path)| private(path));
        let text = if hidden {
            "[private message]".into()
        } else {
            self.scrub.text(text)
        };
        let mut b = self.lock();
        b.last += 1;
        let id = b.last;
        let mut row = json!({"id":id,"kind":kind,"text":text,"at":SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64});
        if let Some((method, path)) = request.filter(|_| !hidden) {
            row["method"] = json!(method);
            row["path"] = json!(self.scrub.text(path));
        }
        let size = text.len() + row["path"].as_str().map_or(0, str::len);
        b.size += size;
        b.rows.push_back((id, row, size));
        while b.rows.len() > 10000 || b.size > 32 << 20 {
            if let Some((_, _, n)) = b.rows.pop_front() {
                b.size -= n
            }
        }
    }
    fn read(&self, after: u64) -> Value {
        let b = self.lock();
        let offset = b.rows.front().map_or(0, |(first, _, _)| {
            after.saturating_add(1).saturating_sub(*first) as usize
        });
        let mut total = 0;
        let messages = b
            .rows
            .iter()
            .skip(offset)
            .take(256)
            .take_while(|(_, _, size)| {
                let take = total < MAX;
                total += size;
                take
            })
            .map(|(_, v, _)| v)
            .collect::<Vec<_>>();
        json!({"connected":!b.closed,"messages":messages,"port":b.port,"error":b.error,"latest":b.last})
    }
}

#[derive(Default)]
struct Events {
    line: Vec<u8>,
    event: String,
    cr: bool,
}
impl Events {
    fn add(&mut self, chunk: &[u8], log: &Log) -> Result<()> {
        for byte in chunk {
            if *byte == b'\n' && self.cr {
                self.cr = false;
                continue;
            }
            self.cr = *byte == b'\r';
            if self.cr || *byte == b'\n' {
                let line = std::str::from_utf8(&self.line).map_err(|_| bad())?;
                if line.is_empty() {
                    if !self.event.is_empty() {
                        self.event.pop();
                        log.push("event", &self.event, None);
                        self.event.clear()
                    }
                } else if let Some(value) = line.strip_prefix("data:") {
                    self.event.push_str(value.strip_prefix(' ').unwrap_or(value));
                    self.event.push('\n')
                }
                self.line.clear();
            } else {
                self.line.push(*byte)
            }
            if self.line.len() + self.event.len() > MAX {
                return Err(too_big());
            }
        }
        Ok(())
    }
}
pub(super) async fn events(mut response: reqwest::Response, log: &Log) -> Result<()> {
    if !response.status().is_success()
        || response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_none_or(|v| !v.starts_with("text/event-stream"))
    {
        return Err(bad());
    }
    let mut parser = Events::default();
    while let Some(bytes) = response.chunk().await.map_err(super::transport_error)? {
        parser.add(&bytes, log)?
    }
    Ok(())
}

async fn write_frame<W: AsyncWrite + Unpin>(writer: &mut W, opcode: u8, value: &[u8]) -> Result<()> {
    if value.len() > MAX {
        return Err(too_big());
    }
    let mut frame = vec![0x80 | opcode];
    match value.len() {
        n @ 0..=125 => frame.push(0x80 | n as u8),
        n @ 126..=65535 => {
            frame.push(0xfe);
            frame.extend_from_slice(&(n as u16).to_be_bytes())
        }
        n => {
            frame.push(0xff);
            frame.extend_from_slice(&(n as u64).to_be_bytes())
        }
    }
    let mut mask = [0; 4];
    getrandom::fill(&mut mask).map_err(|_| bad())?;
    frame.extend_from_slice(&mask);
    frame.extend(value.iter().enumerate().map(|(i, b)| *b ^ mask[i % 4]));
    writer.write_all(&frame).await.map_err(|_| bad())
}

async fn read_frame<R: AsyncRead + Unpin>(reader: &mut R) -> Result<(bool, u8, Vec<u8>)> {
    let mut start = [0; 2];
    reader.read_exact(&mut start).await.map_err(|_| bad())?;
    if start[0] & 0x70 != 0 || start[1] & 0x80 != 0 {
        return Err(bad());
    }
    let fin = start[0] & 0x80 != 0;
    let op = start[0] & 15;
    let n = match start[1] {
        126 => reader.read_u16().await.map_err(|_| bad())? as u64,
        127 => reader.read_u64().await.map_err(|_| bad())?,
        v => u64::from(v),
    };
    if n > MAX as u64 {
        return Err(too_big());
    }
    if op >= 8 && (!fin || n > 125) {
        return Err(bad());
    }
    let mut bytes = vec![0; n as usize];
    reader.read_exact(&mut bytes).await.map_err(|_| bad())?;
    Ok((fin, op, bytes))
}

pub(super) fn accept(key: &str) -> String {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use sha1::{Digest, Sha1};
    STANDARD.encode(Sha1::digest(format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11")))
}
pub(super) async fn socket(
    response: reqwest::Response,
    key: &str,
    log: &Log,
    mut outgoing: mpsc::Receiver<String>,
) -> Result<()> {
    if response.status() != 101
        || response
            .headers()
            .get("sec-websocket-accept")
            .and_then(|v| v.to_str().ok())
            != Some(accept(key).as_str())
        || !response
            .headers()
            .get("upgrade")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|s| s.eq_ignore_ascii_case("websocket"))
    {
        return Err(bad());
    }
    let stream = response.upgrade().await.map_err(|_| bad())?;
    let (mut reader, mut writer) = tokio::io::split(stream);
    let mut fragment = Vec::new();
    let mut data_opcode = None;
    loop {
        let reading = read_frame(&mut reader);
        tokio::pin!(reading);
        let (fin, op, bytes) = loop {
            tokio::select! {
              result=&mut reading=>break result?,
              msg=outgoing.recv()=>{
                 let Some(text)=msg else{return Ok(())};
                 write_frame(&mut writer,1,text.as_bytes()).await?;
                 log.push("sent",&text,None);
              }
            }
        };
        match op {
            8 => {
                let _ = write_frame(&mut writer, 8, &bytes).await;
                return Ok(());
            }
            9 => {
                write_frame(&mut writer, 10, &bytes).await?;
                continue;
            }
            10 => continue,
            1 | 2 if data_opcode.is_none() => data_opcode = Some(op),
            0 if data_opcode.is_some() => {}
            _ => return Err(bad()),
        }
        if fragment.len() + bytes.len() > MAX {
            return Err(too_big());
        }
        fragment.extend_from_slice(&bytes);
        if fin {
            if data_opcode.take() == Some(1) {
                log.push("received", std::str::from_utf8(&fragment).map_err(|_| bad())?, None)
            } else {
                log.push("binary", &format!("{} binary bytes", fragment.len()), None)
            }
            fragment.clear()
        }
    }
}

// A browser can open an idle socket before making the real request. Bound the
// work per client and drop every outstanding socket when the listener stops.
pub(super) async fn serve_local<T, F: std::future::Future<Output = Option<T>>>(
    listener: TcpListener,
    limit: Duration,
    handle: impl Fn(TcpStream) -> F,
) -> Result<T> {
    let mut clients = FuturesUnordered::new();
    loop {
        tokio::select! {
            result = clients.next(), if !clients.is_empty() => {
                if let Some(Ok(Some(value))) = result {
                    return Ok(value);
                }
            }
            accepted = listener.accept(), if clients.len() < 8 => {
                let (client, _) = accepted?;
                clients.push(tokio::time::timeout(limit, handle(client)));
            }
        }
    }
}

pub(super) enum Endpoint<'a> {
    Inbox(&'a str),
    SignIn,
}

pub(super) async fn local_request(stream: &mut TcpStream, endpoint: Endpoint<'_>) -> Result<(String, String, Vec<u8>)> {
    if !stream.peer_addr()?.ip().is_loopback() {
        return Err(denied());
    }
    let address = stream.local_addr()?;
    let inbox = matches!(endpoint, Endpoint::Inbox(_));
    let limit = if inbox { 32768 } else { 16384 };
    let mut bytes = Vec::new();
    let mut buffer = [0; 4096];
    let end = loop {
        let n = stream.read(&mut buffer).await?;
        if n == 0 {
            return Err(bad());
        }
        let from = bytes.len().saturating_sub(3);
        bytes.extend_from_slice(&buffer[..n]);
        if let Some(i) = bytes[from..].windows(4).position(|s| s == b"\r\n\r\n") {
            break from + i + 4;
        }
        if bytes.len() >= limit {
            return Err(too_big());
        }
    };
    if end > limit {
        return Err(too_big());
    }
    let head = std::str::from_utf8(&bytes[..end - 4]).map_err(|_| bad())?;
    let mut lines = head.split("\r\n");
    let mut first = lines.next().ok_or_else(bad)?.split(' ');
    let method = first.next().ok_or_else(bad)?.to_owned();
    let target = first.next().ok_or_else(bad)?;
    let version = first.next();
    if !(version == Some("HTTP/1.1") || inbox && version == Some("HTTP/1.0"))
        || first.next().is_some()
        || !target.starts_with('/')
        || target.starts_with("//")
        || target.contains(['\\', '#'])
        || !target.bytes().all(|b| b.is_ascii_graphic())
    {
        return Err(bad());
    }
    let target = match endpoint {
        Endpoint::SignIn if method == "GET" => target.to_owned(),
        Endpoint::Inbox(_)
            if matches!(
                method.as_str(),
                "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS"
            ) =>
        {
            let path = target.split_once('?').map_or(target, |(path, _)| path);
            if path.len() > 4096 {
                return Err(too_big());
            }
            path.to_owned()
        }
        _ => return Err(bad()),
    };
    let mut length = None;
    let mut host = false;
    let mut token = None;
    for line in lines {
        let (key, value) = line.split_once(':').ok_or_else(bad)?;
        let key = super::HeaderName::from_bytes(key.as_bytes()).map_err(|_| bad())?;
        if value.bytes().any(|b| b.is_ascii_control() && b != b'\t') {
            return Err(bad());
        }
        let value = value.trim_matches([' ', '\t']);
        match key.as_str() {
            "host" if !host => {
                host = value == address.to_string()
                    || (inbox && value.eq_ignore_ascii_case(&format!("localhost:{}", address.port())))
                    || (address.port() == 80 && value == "127.0.0.1");
                if !host {
                    return Err(denied());
                }
            }
            "x-quirehut-token" if token.is_none() => token = Some(value),
            "content-length" if length.is_none() && value.bytes().all(|b| b.is_ascii_digit()) => {
                length = Some(value.parse::<usize>().map_err(|_| bad())?)
            }
            "host" | "x-quirehut-token" | "content-length" | "transfer-encoding" | "expect" => return Err(bad()),
            // Only sign-in expects a browser navigation, often from another site.
            name if inbox && (matches!(name, "origin" | "referer") || name.starts_with("sec-fetch-")) => {
                return Err(denied())
            }
            _ => {}
        }
    }
    if !host || matches!(endpoint, Endpoint::Inbox(expected) if token != Some(expected)) {
        return Err(denied());
    }
    let n = length.unwrap_or_default();
    if n > MAX || (!inbox && n != 0) || bytes.len() > end + n {
        return Err(too_big());
    }
    let mut payload = bytes.split_off(end);
    let start = payload.len();
    payload.resize(n, 0);
    stream.read_exact(&mut payload[start..]).await?;
    Ok((method, target, payload))
}

async fn receive(stream: &mut TcpStream, token: &str, log: &Log, status: u16, body: &str) -> Result<()> {
    let (method, path, payload) = local_request(stream, Endpoint::Inbox(token)).await?;
    let message = std::str::from_utf8(&payload).unwrap_or("[binary message]");
    // A partially redacted delivery must not become a different request on replay.
    if log.scrub.holds(message) || log.scrub.holds(&path) {
        log.push("webhook", "[private message]", None);
    } else {
        log.push("webhook", message, Some((&method, &path)));
    }
    let body = if method == "HEAD" || matches!(status, 204 | 304) {
        ""
    } else {
        body
    };
    let reply=format!("HTTP/1.1 {status} Reply\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\n\r\n{body}",body.len());
    stream.write_all(reply.as_bytes()).await?;
    Ok(())
}
async fn inbox(listener: TcpListener, token: String, log: Log, status: u16, body: String) -> Result<()> {
    let (token, log, body) = (token.as_str(), &log, body.as_str());
    serve_local(listener, Duration::from_secs(5), |mut client| async move {
        if receive(&mut client, token, log, status, body).await.is_err() {
            let _ = client
                .write_all(b"HTTP/1.1 400 Bad request\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")
                .await;
        }
        None
    })
    .await
}

#[derive(Deserialize)]
#[serde(tag = "act", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Ask {
    Connect {
        protocol: String,
        url: String,
        environment: String,
        operation: String,
        headers: Vec<ApiField>,
        secrets: Vec<String>,
        protected: bool,
    },
    Inbox {
        operation: String,
        port: u16,
        status: u16,
        body: String,
    },
    Read {
        operation: String,
        after: u64,
    },
    Send {
        operation: String,
        text: String,
    },
    Stop {
        operation: String,
    },
}

struct Connection {
    log: Log,
    sender: Option<mpsc::Sender<String>>,
    job: tokio::task::JoinHandle<()>,
}
impl Drop for Connection {
    fn drop(&mut self) {
        self.job.abort()
    }
}
#[derive(Default)]
pub(super) struct Hub(Mutex<HashMap<String, Connection>>);
impl Hub {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Connection>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub(super) fn clear(&self) {
        self.lock().clear()
    }
    fn start_inbox(&self, id: String, listener: TcpListener, status: u16, body: String) -> Result<Value> {
        let token = super::oauth::random().map_err(|_| bad())?;
        let log = Log::new(std::slice::from_ref(&token))?;
        log.lock().port = Some(listener.local_addr()?.port());
        let task = inbox(listener, token.clone(), log.clone(), status, body);
        let mut summary = self.start(id, log, None, task)?;
        // Return it once to the initiating view, never in a log snapshot.
        summary["inboxToken"] = Value::String(token);
        Ok(summary)
    }
    fn start(
        &self,
        id: String,
        log: Log,
        sender: Option<mpsc::Sender<String>>,
        task: impl std::future::Future<Output = Result<()>> + Send + 'static,
    ) -> Result<Value> {
        let mut hub = self.lock();
        if id.is_empty() || id.len() > 160 || hub.len() >= 8 || hub.contains_key(&id) {
            return Err(FfError::invalid("Stop another live connection before connecting."));
        }
        let monitor = log.clone();
        let job = tokio::spawn(async move {
            let result = task.await;
            let mut b = monitor.lock();
            b.closed = true;
            if result.is_err() {
                b.error = Some("The connection stopped. Check the address and reconnect.")
            }
        });
        let summary = log.read(0);
        hub.insert(id, Connection { log, sender, job });
        Ok(summary)
    }
}
#[tauri::command]
pub(crate) async fn api_live(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, Session>,
    ask: Ask,
) -> Result<Value> {
    if window.label() != "main" {
        return Err(denied());
    }
    let hub = &state.live;
    match ask {
        Ask::Read { operation, after } => Ok(hub.lock().get(&operation).ok_or_else(bad)?.log.read(after)),
        Ask::Send { operation, text } => {
            if text.len() > MAX || private(&text) {
                return Err(FfError::invalid(
                    "Remove credentials from the message and keep it within 1 MiB.",
                ));
            }
            let hub = hub.lock();
            let entry = hub.get(&operation).ok_or_else(bad)?;
            if entry.log.scrub.text(&text) != text {
                return Err(denied());
            }
            entry
                .sender
                .as_ref()
                .ok_or_else(bad)?
                .try_send(text)
                .map_err(|_| bad())?;
            Ok(json!({"connected":true,"messages":[]}))
        }
        Ask::Stop { operation } => {
            hub.lock().remove(&operation);
            Ok(json!({"connected":false,"messages":[]}))
        }
        Ask::Inbox {
            operation,
            port,
            status,
            body,
        } => {
            if !(200..=599).contains(&status) || body.len() > MAX || private(&body) {
                return Err(FfError::invalid(
                    "Choose a response status from 200 to 599 and remove private values.",
                ));
            }
            let listener = TcpListener::bind(("127.0.0.1", port))
                .await
                .map_err(|_| FfError::invalid("This port is unavailable. Choose a different port."))?;
            hub.start_inbox(operation, listener, status, body)
        }
        Ask::Connect {
            protocol,
            url,
            environment,
            operation,
            headers,
            secrets,
            protected,
        } => {
            if environment.len() > 256 || !matches!(protocol.as_str(), "ws" | "sse") {
                return Err(invalid());
            }
            let socket = protocol == "ws";
            let address = if socket {
                let tail = url
                    .strip_prefix("ws")
                    .filter(|s| s.starts_with("://") || s.starts_with("s://"))
                    .ok_or_else(invalid)?;
                format!("http{tail}")
            } else {
                url
            };
            let address = super::target(&address)?;
            let log = Log::new(&secrets)?;
            let (tx, rx) = mpsc::channel(32);
            let response = super::open_live(&window, &state, address, headers, secrets, protected, socket).await?;
            let (response, key, epoch) = response;
            let guard = state.lock();
            if guard.epoch != epoch {
                return Err(denied());
            }
            let reader = log.clone();
            hub.start(operation, log, socket.then_some(tx), async move {
                if socket {
                    self::socket(response, &key, &reader, rx).await
                } else {
                    events(response, &reader).await
                }
            })
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn native_streams_read_real_loopback_upgrades_and_server_events() {
        let client = super::super::Transport::default().live_client(false).unwrap();
        let log = Log::new(&[]).unwrap();
        for ws in [true, false] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let key = "dGhlIHNhbXBsZSBub25jZQ==";
            let server = tokio::spawn(async move {
                let (mut peer, _) = listener.accept().await.unwrap();
                let mut header = Vec::new();
                while !header.ends_with(b"\r\n\r\n") && header.len() < 4096 {
                    header.push(peer.read_u8().await.unwrap());
                }
                if ws {
                    assert!(header.windows(key.len()).any(|s| s == key.as_bytes()));
                    peer.write_all(b"HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n\r\n\x81\x02ok\x88\x00").await.unwrap();
                    assert_eq!(peer.read_u8().await.unwrap(), 0x88);
                } else {
                    peer.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: event\n\n").await.unwrap();
                }
            });
            let request = client.get(format!("http://{address}"));
            if ws {
                let reply = request
                    .header("connection", "Upgrade")
                    .header("upgrade", "websocket")
                    .header("sec-websocket-version", "13")
                    .header("sec-websocket-key", key)
                    .send()
                    .await
                    .unwrap();
                let (_tx, rx) = mpsc::channel(1);
                tokio::time::timeout(Duration::from_secs(5), socket(reply, key, &log, rx))
                    .await
                    .unwrap()
                    .unwrap();
            } else {
                events(request.send().await.unwrap(), &log).await.unwrap();
            }
            server.await.unwrap();
        }
        let messages = log.read(0);
        assert_eq!(messages["messages"][0]["text"], "ok");
        assert_eq!(messages["messages"][1]["text"], "event");
    }
    #[test]
    fn password_columns_and_form_parts_are_private_before_sending_or_logging() {
        let log = Log::new(&[]).unwrap();
        for text in [
            "sep=,\r\nname,passwd\r\na,marker-fixture",
            "--boundary\r\nContent-Disposition: form-data; name=\"Passwd\"\r\n\r\nmarker-fixture\r\n--boundary--",
        ] {
            assert!(private(text));
            assert!(!private(&text.to_ascii_lowercase().replace("passwd", "colour")));
            log.push("webhook", text, Some(("POST", "/events")));
        }
        log.push("webhook", "marker-fixture", Some(("POST", "/passwd/marker-fixture")));
        let data = log.read(0);
        let messages = data["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 3);
        for message in messages {
            assert_eq!(message["text"], "[private message]");
            assert!(message.get("method").is_none());
            assert!(message.get("path").is_none());
        }
        assert!(!data.to_string().contains("marker-fixture"));
    }
    #[test]
    fn ten_thousand_messages_are_bounded_paged_and_redacted() {
        let log = Log::new(&["synthetic-value".into()]).unwrap();
        for i in 0..10001 {
            log.push("received", &format!("row {i} synthetic-value"), None);
        }
        let data = log.read(0);
        assert_eq!(data["messages"][0]["id"], 2);
        assert_eq!(data["messages"].as_array().unwrap().len(), 256);
        assert!(!data.to_string().contains("synthetic-value"));
        assert_eq!(log.read(10000)["messages"][0]["id"], 10001);
    }
    #[test]
    fn split_events_join_and_drop_unfinished_data() {
        let log = Log::new(&[]).unwrap();
        let mut parser = Events::default();
        parser.add(b": comment\ndata: hel", &log).unwrap();
        parser.add(b"lo\r\ndata: world\n\ndata: unfinished", &log).unwrap();
        assert_eq!(log.read(0)["messages"][0]["text"], "hello\nworld");
        assert_eq!(log.read(0)["messages"].as_array().unwrap().len(), 1);
    }
    #[tokio::test]
    async fn inbox_accepts_only_local_clients_with_its_current_token_and_hides_credentials() {
        use super::super::tests::local_reply;
        let hub = Hub::default();
        let first = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let previous = hub.start_inbox("test".into(), first, 200, String::new()).unwrap();
        let old = previous["inboxToken"].as_str().unwrap();
        hub.clear();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let summary = hub
            .start_inbox("test".into(), listener, 202, "accepted".into())
            .unwrap();
        let token = summary["inboxToken"].as_str().unwrap();
        assert!(token != old && token.len() >= 32);
        let log = hub.lock()["test"].log.clone();
        let _idle = TcpStream::connect(address).await.unwrap();
        let host = format!("Host: {address}");
        let auth = format!("X-QuireHut-Token: {token}");
        let headers = format!("{host}\r\n{auth}");
        for fields in [
            host.clone(),
            auth.clone(),
            format!("{host}\r\nX-QuireHut-Token: {old}"),
            format!("Host: example.invalid\r\n{auth}"),
            format!("Host: 127.0.0.1:0\r\n{auth}"),
            format!("{headers}\r\n{host}"),
            format!("{headers}\r\n{auth}"),
            format!("{headers}\r\nOrigin: null"),
            format!("{headers}\r\nReferer: http://example.invalid/"),
            format!("{headers}\r\nsEc-Fetch-Site: same-origin"),
            format!("{headers}\r\nSec-Fetch-Mode: navigate"),
            format!("{headers}\r\nContent-Length: 0\r\nContent-Length: 0"),
            format!("{headers}\r\nTransfer-Encoding: chunked"),
        ] {
            let request = format!("POST /hook HTTP/1.1\r\n{fields}\r\n\r\n");
            let reply = local_reply(address, &request).await;
            assert!(reply.starts_with("HTTP/1.1 400"));
            assert!(!reply.contains(token) && !reply.contains("accepted"));
        }
        assert_eq!(log.read(0)["latest"], 0);
        let request = format!("POST /hook?token=synthetic HTTP/1.1\r\nAuthorization: Bearer synthetic\r\n{headers}\r\nContent-Length: 3\r\n\r\none");
        let reply = local_reply(address, &request).await;
        assert!(reply.starts_with("HTTP/1.1 202") && reply.ends_with("accepted"));
        let first = token.as_bytes()[0];
        let rest = &token[1..];
        for (path, payload) in [
            ("/hook".to_owned(), token.to_owned()),
            (format!("/{token}"), "one".to_owned()),
            (format!("/{token}"), token.to_owned()),
            ("/hook".to_owned(), format!("{{\"value\":\"{token}\"}}")),
            (format!("/%{first:02X}{rest}"), "one".to_owned()),
            ("/hook".to_owned(), format!(r#"{{"value":"\u{first:04x}{rest}"}}"#)),
        ] {
            let echo = format!(
                "POST {path} HTTP/1.1\r\n{headers}\r\nContent-Length: {}\r\n\r\n{payload}",
                payload.len()
            );
            assert!(local_reply(address, &echo).await.starts_with("HTTP/1.1 202"));
        }
        let snapshot = log.read(0);
        assert!(!snapshot.to_string().contains("synthetic"));
        assert!(!snapshot.to_string().contains(token));
        assert_eq!(snapshot["messages"][0]["path"], "/hook");
        assert_eq!(snapshot["messages"][0]["text"], "one");
        for message in snapshot["messages"].as_array().unwrap().iter().skip(1) {
            assert_eq!(message["text"], "[private message]");
            assert!(message.get("method").is_none());
            assert!(message.get("path").is_none());
        }
        assert_eq!(snapshot["messages"].as_array().unwrap().len(), 7);
        let legacy = request.replace("HTTP/1.1", "HTTP/1.0");
        assert!(local_reply(address, &legacy).await.starts_with("HTTP/1.1 202"));
    }
    #[tokio::test]
    async fn websocket_client_masks_frames_and_rejects_bad_server_frames() {
        let (mut client, mut server) = tokio::io::duplex(128);
        write_frame(&mut client, 1, b"hello").await.unwrap();
        let mut bytes = [0; 11];
        server.read_exact(&mut bytes).await.unwrap();
        assert_eq!(&bytes[..2], &[0x81, 0x85]);
        for (i, b) in b"hello".iter().enumerate() {
            assert_eq!(bytes[6 + i] ^ bytes[2 + i % 4], *b)
        }
        server.write_all(&[0x81, 2, b'o', b'k']).await.unwrap();
        assert_eq!(read_frame(&mut client).await.unwrap(), (true, 1, b"ok".to_vec()));
        server.write_all(&[0x81, 0x82]).await.unwrap();
        assert!(read_frame(&mut client).await.is_err());
    }
}
