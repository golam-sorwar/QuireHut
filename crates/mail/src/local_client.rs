//! Send one bounded HTTP request directly to a numeric loopback socket. No resolver, proxy or redirect handling.
use crate::invalid;
use ff_core::{ApiField, ApiRequest, FfError, Result};
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream},
    time::{Duration, Instant},
};

const MAX: usize = 4 << 20;
const LOCAL: &str = "QuireHut sends requests only to this computer.";
fn destination(address: &str) -> Result<(SocketAddr, String)> {
    let rest = address.strip_prefix("http://").ok_or_else(|| invalid(LOCAL))?;
    if rest.len() > 16384 || rest.bytes().any(|b| b <= 32 || b >= 127 || b == b'\\') || rest.contains('#') {
        return Err(invalid(LOCAL));
    }
    let split = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, path) = rest.split_at(split);
    let addr = if let Ok(socket) = authority.parse::<SocketAddr>() {
        socket
    } else {
        let (name, port) = match authority.split_once(':') {
            Some((name, port)) => (name, port.parse::<u16>().map_err(|_| invalid(LOCAL))?),
            None => (authority, 80),
        };
        let host = if name.eq_ignore_ascii_case("localhost") {
            IpAddr::V4(Ipv4Addr::LOCALHOST)
        } else {
            name.parse::<IpAddr>().map_err(|_| invalid(LOCAL))?
        };
        SocketAddr::new(host, port)
    };
    if !addr.ip().is_loopback() || addr.port() == 0 || path.starts_with("//") {
        return Err(invalid(LOCAL));
    }
    Ok((
        addr,
        if path.starts_with('/') {
            path.to_owned()
        } else {
            format!("/{path}")
        },
    ))
}
fn encode(v: &str) -> String {
    use std::fmt::Write;
    let mut text = String::new();
    for b in v.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            text.push(char::from(b))
        } else {
            let _ = write!(text, "%{b:02X}");
        }
    }
    text
}
fn prepare(r: &ApiRequest) -> Result<(SocketAddr, Vec<u8>)> {
    let (addr, mut path) = destination(&r.address)?;
    if !matches!(
        r.method.as_str(),
        "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS"
    ) || r.body.len() > 1 << 20
    {
        return Err(invalid("Check the method and keep the request within 1 MiB."));
    }
    for field in &r.query {
        let ApiField::Plain { name, value } = field else {
            return Err(invalid("Enter the missing value."));
        };
        path.push(if path.contains('?') { '&' } else { '?' });
        path.push_str(&format!("{}={}", encode(name), encode(value)));
        if path.len() > 16384 {
            return Err(invalid("Shorten the address or query."));
        }
    }
    let mut message = format!(
        "{} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: {}\r\n",
        r.method,
        r.body.len()
    );
    for field in &r.headers {
        let ApiField::Plain { name, value } = field else {
            return Err(invalid("Enter the missing header value."));
        };
        if name.is_empty()
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
            || value.chars().any(char::is_control)
            || matches!(
                name.to_ascii_lowercase().as_str(),
                "host"
                    | "transfer-encoding"
                    | "connection"
                    | "content-length"
                    | "expect"
                    | "upgrade"
                    | "proxy-authorization"
                    | "proxy-connection"
            )
        {
            return Err(invalid(
                "Check the headers. QuireHut sets the host, connection and body length.",
            ));
        }
        message.push_str(&format!("{name}: {value}\r\n"));
        if message.len() > 65536 {
            return Err(invalid("Use shorter headers."));
        }
    }
    message.push_str("\r\n");
    message.push_str(&r.body);
    Ok((addr, message.into_bytes()))
}
fn malformed() -> FfError {
    invalid("The response is incomplete or too large. Check the local server.")
}
fn chunks(mut input: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let end = input.windows(2).position(|w| w == b"\r\n").ok_or_else(malformed)?;
        let line = std::str::from_utf8(&input[..end]).map_err(|_| malformed())?;
        let n = usize::from_str_radix(line.split(';').next().unwrap_or(""), 16).map_err(|_| malformed())?;
        if n == 0 {
            return Ok(out);
        }
        input = &input[end + 2..];
        if n > MAX || input.get(n..n + 2) != Some(b"\r\n") {
            return Err(malformed());
        }
        out.extend_from_slice(&input[..n]);
        input = &input[n + 2..];
    }
}
fn redact(mut text: String, secrets: &[String]) -> String {
    for secret in secrets.iter().filter(|s| !s.is_empty()) {
        let encoded = encode(secret);
        let escaped = Value::String(secret.clone()).to_string();
        for value in [secret.as_str(), &encoded, &escaped[1..escaped.len() - 1]] {
            if text.contains(value) {
                text = text.replace(value, "*")
            }
        }
    }
    text
}
fn response(data: &[u8], head: bool, secrets: &[String], elapsed: Duration) -> Result<Value> {
    let split = data
        .windows(4)
        .position(|v| v == b"\r\n\r\n")
        .filter(|n| *n <= 65536)
        .ok_or_else(malformed)?;
    let mut lines = std::str::from_utf8(&data[..split])
        .map_err(|_| malformed())?
        .split("\r\n");
    let mut first = lines.next().ok_or_else(malformed)?.split_whitespace();
    if !matches!(first.next(), Some("HTTP/1.1" | "HTTP/1.0")) {
        return Err(malformed());
    }
    let status = first
        .next()
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|n| (100..=599).contains(n))
        .ok_or_else(malformed)?;
    let mut headers = vec![];
    let mut length = None;
    let mut chunked = false;
    for line in lines {
        let (name, value) = line.split_once(':').ok_or_else(malformed)?;
        let value = value.trim();
        let key = name.to_ascii_lowercase();
        if key == "content-length" {
            length = Some(value.parse::<usize>().map_err(|_| malformed())?)
        }
        if key == "transfer-encoding" {
            chunked = value.eq_ignore_ascii_case("chunked")
        }
        let hidden = matches!(
            key.as_str(),
            "set-cookie" | "cookie" | "authorization" | "proxy-authorization"
        ) || key.contains("token")
            || key.contains("api-key");
        headers.push([
            redact(name.into(), secrets),
            if hidden {
                "*".into()
            } else {
                redact(value.into(), secrets)
            },
        ]);
    }
    let input = &data[split + 4..];
    let bytes = if head || matches!(status, 204 | 304) {
        vec![]
    } else if chunked {
        chunks(input)?
    } else {
        input
            .get(..length.unwrap_or(input.len()))
            .ok_or_else(malformed)?
            .to_vec()
    };
    if bytes.len() > MAX {
        return Err(malformed());
    }
    let body = redact(
        String::from_utf8(bytes.clone()).map_err(|_| invalid("Choose a response with UTF-8 text."))?,
        secrets,
    );
    Ok(json!({"status":status,"elapsed":elapsed.as_millis() as u64,"bytes":bytes.len(),"headers":headers,"body":body}))
}
pub fn send(request: ApiRequest, secrets: &[String], mock_port: Option<u16>) -> Result<Value> {
    let (addr, message) = prepare(&request)?;
    if secrets.len() > 128 || secrets.iter().map(String::len).sum::<usize>() > 65536 {
        return Err(invalid("Use fewer or shorter secret values."));
    }
    // Mock tables retain edits across requests. Never put a secret in a record
    // that a subsequent request or another local client could read back.
    if Some(addr.port()) == mock_port && secrets.iter().any(|s| !s.is_empty() && request.body.contains(s)) {
        return Err(invalid("Keep secrets out of mock data. Use a request header instead."));
    }
    let start = Instant::now();
    let mut socket = TcpStream::connect_timeout(&addr, Duration::from_secs(3))
        .map_err(|_| invalid("Start the local server and check its port."))?;
    socket.set_write_timeout(Some(Duration::from_secs(5)))?;
    socket
        .write_all(&message)
        .map_err(|_| invalid("The local server did not accept the request."))?;
    let mut data = vec![];
    let mut buf = [0; 16384];
    loop {
        let remaining = Duration::from_secs(35).saturating_sub(start.elapsed());
        if remaining.is_zero() {
            return Err(malformed());
        }
        socket.set_read_timeout(Some(remaining))?;
        let n = socket.read(&mut buf).map_err(|_| malformed())?;
        if n == 0 {
            break;
        }
        if data.len() + n > MAX + 65536 {
            return Err(malformed());
        }
        data.extend_from_slice(&buf[..n]);
    }
    response(&data, request.method == "HEAD", secrets, start.elapsed())
}
