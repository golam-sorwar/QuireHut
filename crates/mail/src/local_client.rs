//! Send one bounded HTTP request directly to a numeric loopback socket. No resolver, proxy or redirect handling.
use crate::invalid;
use ff_core::{secrets::Secrets, ApiField, ApiRequest, FfError, Result};
use serde_json::{json, Value};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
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
/// The literal loopback origin is also the boundary for in-memory cookies.
pub fn location(address: &str) -> Result<(String, String, u16)> {
    let (addr, path) = destination(address)?;
    let host = address
        .trim_start_matches("http://")
        .split(['/', '?'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let host = host.strip_suffix(":80").unwrap_or(&host);
    Ok((
        format!("http://{host}"),
        path.split('?').next().unwrap_or("/").to_owned(),
        addr.port(),
    ))
}
pub fn encode(v: &str) -> String {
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
fn prepare(r: &ApiRequest, length: u64) -> Result<(SocketAddr, Vec<u8>)> {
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
        r.method, length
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
fn response(data: &[u8], head: bool, hide: &Redactor, elapsed: Duration) -> Result<Value> {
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
        headers.push([hide.text(name), if hidden { "*".into() } else { hide.text(value) }]);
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
    let body = hide.text(std::str::from_utf8(&bytes).map_err(|_| invalid("Choose a response with UTF-8 text."))?);
    Ok(json!({"status":status,"elapsed":elapsed.as_millis() as u64,"bytes":bytes.len(),"headers":headers,"body":body}))
}
pub fn send(request: ApiRequest, secrets: &[String], mock_port: Option<u16>) -> Result<Value> {
    let (addr, mut message) = prepare(&request, request.body.len() as u64)?;
    message.extend_from_slice(request.body.as_bytes());
    if secrets.len() > 128 || secrets.iter().map(String::len).sum::<usize>() > 65536 {
        return Err(invalid("Use fewer or shorter secret values."));
    }
    let hide = Redactor::new(secrets)?;
    // Mock tables retain edits across requests. Never put a secret in a record
    // that a subsequent request or another local client could read back.
    if Some(addr.port()) == mock_port && hide.holds(&request.body) {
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
    response(&data, request.method == "HEAD", &hide, start.elapsed())
}

/// Stream directly to a private sink. The caller owns the response and any cookies.
pub fn send_stream<W: Write>(
    request: &ApiRequest,
    body: impl Read,
    length: u64,
    cancelled: impl Fn() -> bool,
    sink: impl FnOnce(Vec<(String, String)>) -> Result<W>,
) -> Result<(W, u16, Duration)> {
    send_stream_observed(request, body, length, cancelled, sink, |_| {})
}

/// Report dispatch before the first write and the final status as soon as it is known.
/// A malformed header, interrupted body or failed sink must not erase that observation.
pub fn send_stream_observed<W: Write>(
    request: &ApiRequest,
    mut body: impl Read,
    length: u64,
    cancelled: impl Fn() -> bool,
    sink: impl FnOnce(Vec<(String, String)>) -> Result<W>,
    mut observe: impl FnMut(Option<u16>),
) -> Result<(W, u16, Duration)> {
    let (addr, header) = prepare(request, length)?;
    let seconds = request.timeout.unwrap_or(35);
    if !(1..=300).contains(&seconds) {
        return Err(invalid("Choose a wait limit of 1 to 300 seconds."));
    }
    if cancelled() {
        return Err(FfError::Cancelled);
    }
    let start = Instant::now();
    let socket = TcpStream::connect_timeout(&addr, Duration::from_millis(150))
        .map_err(|_| invalid("Start the local server and check its port."))?;
    let tick = Some(Duration::from_millis(60));
    socket.set_read_timeout(tick)?;
    socket.set_write_timeout(tick)?;
    let deadline = start + Duration::from_secs(seconds as u64);
    let expired = || cancelled() || Instant::now() >= deadline;
    let transfer = || -> Result<(W, u16, Duration)> {
        let mut connection = Connection {
            socket,
            expired: &expired,
        };
        if expired() {
            return Err(FfError::Cancelled);
        }
        observe(None);
        connection
            .write_all(&header)
            .map_err(|_| invalid("The local server did not accept the request. Check the address."))?;
        let mut buf = vec![0; 64 << 10];
        let mut left = length;
        while left > 0 {
            let size = left.min(buf.len() as u64) as usize;
            let n = body
                .read(&mut buf[..size])
                .map_err(|_| invalid("The file could not be read. Choose it again."))?;
            if n == 0 {
                return Err(FfError::InputChanged);
            }
            connection
                .write_all(&buf[..n])
                .map_err(|_| invalid("The local server stopped reading. Check the request size."))?;
            left -= n as u64;
        }
        let mut input = BufReader::with_capacity(64 << 10, connection);
        let mut budget = 65536;
        let (status, headers, length, chunked) = loop {
            let line = read_line(&mut input, &mut budget)?;
            let mut first = line.split_whitespace();
            if !matches!(first.next(), Some("HTTP/1.1" | "HTTP/1.0")) {
                return Err(malformed());
            }
            let status = first
                .next()
                .filter(|v| v.len() == 3 && v.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|v| v.parse::<u16>().ok())
                .filter(|n| (100..=599).contains(n))
                .ok_or_else(malformed)?;
            if status >= 200 || status == 101 {
                observe(Some(status));
            }
            let mut headers = vec![];
            let mut length = None;
            let mut chunked = false;
            loop {
                let text = read_line(&mut input, &mut budget)?;
                if text.is_empty() {
                    break;
                }
                let (name, value) = text.split_once(':').ok_or_else(malformed)?;
                let value = value.trim();
                if name.is_empty()
                    || !name.bytes().all(|v| v.is_ascii_graphic())
                    || value.chars().any(|c| c.is_control() && c != '\t')
                {
                    return Err(malformed());
                }
                if name.eq_ignore_ascii_case("content-length") {
                    if length.is_some() || chunked {
                        return Err(malformed());
                    }
                    length = Some(value.parse::<u64>().map_err(|_| malformed())?);
                }
                if name.eq_ignore_ascii_case("transfer-encoding") {
                    if length.is_some() || chunked || !value.eq_ignore_ascii_case("chunked") {
                        return Err(malformed());
                    }
                    chunked = true;
                }
                if headers.len() >= 1024 {
                    return Err(malformed());
                }
                headers.push((name.to_owned(), value.to_owned()));
            }
            if status >= 200 {
                break (status, headers, length, chunked);
            }
            if status == 101 {
                return Err(invalid("This request changed protocol. Open Live instead."));
            }
        };
        let empty = request.method == "HEAD" || matches!(status, 204 | 205 | 304);
        if !empty && length.is_some_and(|n| n > LIMIT) {
            return Err(too_large());
        }
        let mut output = sink(headers)?;
        if !empty {
            let mut total = 0u64;
            loop {
                let mut left = if chunked {
                    let text = read_line(&mut input, &mut 8192)?;
                    let n =
                        u64::from_str_radix(text.split(';').next().unwrap_or_default(), 16).map_err(|_| malformed())?;
                    if n == 0 {
                        while !read_line(&mut input, &mut budget)?.is_empty() {}
                        break;
                    }
                    if n > LIMIT - total {
                        return Err(too_large());
                    }
                    n
                } else {
                    length.unwrap_or(LIMIT + 1)
                };
                while left > 0 {
                    let take = left.min(buf.len() as u64) as usize;
                    let n = input.read(&mut buf[..take]).map_err(|_| malformed())?;
                    if n == 0 {
                        if chunked || length.is_some() {
                            return Err(malformed());
                        }
                        break;
                    }
                    total += n as u64;
                    if total > LIMIT {
                        return Err(too_large());
                    }
                    output
                        .write_all(&buf[..n])
                        .map_err(|_| invalid("The answer could not be kept. Check the available space."))?;
                    left -= n as u64;
                }
                if !chunked {
                    break;
                }
                let mut sep = [0; 2];
                input.read_exact(&mut sep).map_err(|_| malformed())?;
                if sep != *b"\r\n" {
                    return Err(malformed());
                }
            }
        }
        output
            .flush()
            .map_err(|_| invalid("The answer could not be kept. Check the available space."))?;
        Ok((output, status, start.elapsed()))
    };
    let reply = transfer();
    if cancelled() {
        Err(FfError::Cancelled)
    } else if Instant::now() >= deadline {
        Err(invalid(
            "The request timed out. Check the server or increase the wait limit.",
        ))
    } else {
        reply
    }
}

const LIMIT: u64 = 100 << 20;
fn too_large() -> FfError {
    invalid("The answer exceeds 100 MiB. Ask for a smaller response.")
}
fn read_line(input: &mut impl BufRead, budget: &mut usize) -> Result<String> {
    let mut bytes = Vec::new();
    let n = input
        .take(*budget as u64)
        .read_until(b'\n', &mut bytes)
        .map_err(|_| malformed())?;
    if n < 2 || !bytes.ends_with(b"\r\n") {
        return Err(malformed());
    }
    *budget -= n;
    bytes.truncate(n - 2);
    String::from_utf8(bytes).map_err(|_| malformed())
}

/// A short socket timeout is a cancellation opportunity, not the user's wait limit.
struct Connection<'a> {
    socket: TcpStream,
    expired: &'a dyn Fn() -> bool,
}
impl Connection<'_> {
    fn attempt(&mut self, mut action: impl FnMut(&mut TcpStream) -> io::Result<usize>) -> io::Result<usize> {
        while !(self.expired)() {
            match action(&mut self.socket) {
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
                    ) => {}
                other => return other,
            }
        }
        Err(io::ErrorKind::TimedOut.into())
    }
}
impl Read for Connection<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.attempt(|s| s.read(buf))
    }
}
impl Write for Connection<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.attempt(|s| s.write(buf))
    }
    fn flush(&mut self) -> io::Result<()> {
        self.socket.flush()
    }
}

/// Covers secrets in every usual spelling. Unfinished suffixes stay in memory.
pub struct Redactor {
    known: Secrets,
}
impl Redactor {
    pub fn new(secrets: &[String]) -> Result<Self> {
        if secrets.len() > 512 || secrets.iter().map(String::len).sum::<usize>() > 256 << 10 {
            return Err(invalid("Use fewer or shorter secret values."));
        }
        Ok(Self {
            known: Secrets::new(secrets),
        })
    }
    /// Whether a text is one of the secrets, or holds one that is long enough to tell.
    pub fn holds(&self, text: &str) -> bool {
        self.known.held_by(text)
    }
    pub fn text(&self, value: &str) -> String {
        let mut data = value.as_bytes().to_vec();
        let mut out = Vec::with_capacity(data.len());
        match self.write_ready(&mut data, true, &mut out) {
            Ok(()) => String::from_utf8_lossy(&out).into_owned(),
            // Writing to memory doesn't fail. If it did, nothing may be shown.
            Err(_) => "*".into(),
        }
    }
    pub fn write_ready(&self, pending: &mut Vec<u8>, done: bool, out: &mut impl Write) -> io::Result<()> {
        let mut cut = pending.len();
        if !done && !self.known.is_empty() {
            // What is kept back is read again with the next part, so the next part has to be as long.
            let tail = self.known.widest();
            if pending.len() < 2 * tail {
                return Ok(());
            }
            cut -= tail;
            // The backslash before a letter decides what the letter is.
            cut -= pending[..cut].iter().rev().take_while(|c| **c == b'\\').count() % 2;
        }
        let mut at = 0;
        for found in self.known.find(pending) {
            if found.start >= cut {
                break;
            }
            if found.end > cut && found.start > 0 && !done {
                // Another secret can begin inside this one and go on after the end.
                cut = found.start;
                break;
            }
            out.write_all(&pending[at..found.start])?;
            out.write_all(b"*")?;
            at = found.end;
        }
        if at < cut {
            out.write_all(&pending[at..cut])?;
        }
        pending.drain(..at.max(cut));
        Ok(())
    }
}
