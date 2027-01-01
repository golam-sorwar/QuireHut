//! One Linux development tab, one reviewed HTTP origin, one fixed IPv4 socket.
//! Never resolve a hostname, follow a redirect, tunnel or share a cookie jar.
//! WebKit also needs its own isolated store, sandbox and navigation policy.
use super::address::{classify, Intent};
use super::public_proxy as auth;
use http_body_util::{Either, Full};
use hyper::{
    body::{Bytes, Incoming},
    client::conn::http1 as client,
    header::{self, HeaderValue},
    server::conn::http1 as server,
    service::service_fn,
    upgrade::OnUpgrade,
    HeaderMap, Method, Request, Response, StatusCode, Uri, Version,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use std::{
    convert::Infallible,
    io,
    net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener},
    sync::Arc,
    time::Duration,
};
use tauri::Url;
use tokio::{
    net::TcpStream,
    sync::{Mutex, RwLock},
    task::JoinSet,
    time::timeout,
};

// Bound simultaneous sockets and the HTTP parser, never buffer the response.
const PARALLEL: usize = 16;
const HEADER_BYTES: usize = 64 * 1024;
const CSP: &str = "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; \
    img-src 'self' data: blob:; object-src 'none'; worker-src 'none'; frame-src 'none'; frame-ancestors 'none'; \
    form-action 'self'; base-uri 'self'; media-src 'none'";
const UNAVAILABLE: &str = "This project is unavailable. Check the local server and open a new session.";
const BLOCKED: &str = "This request is outside the approved local project.";
const OPT_IN: &str = "This server has not opted in. Serve an HTML page with the QuireHut-Project: allow header on every response, then open a new session.";
type Reply = Response<Either<Incoming, Full<Bytes>>>;

pub(super) fn permitted(url: &Url) -> bool {
    url.scheme() == "http"
        && matches!(url.host_str(), Some("127.0.0.1" | "localhost"))
        && matches!(url.port(), Some(p) if p >= 1024 && p != 4801)
        && project_path(url.path())
        && matches!(classify(url.as_str(), ""), Intent::External(_))
}

fn project_path(path: &str) -> bool {
    // Do not address a harness started on a custom port. Refuse ambiguous
    // paths rather than relying on a server's decoding and normalisation.
    path.starts_with('/')
        && !path.contains(['%', '\\'])
        && !path.contains("//")
        && !path.split('/').any(|s| matches!(s, "." | ".."))
        && !matches!(
            path[1..]
                .split('/')
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str(),
            "call" | "take" | "events" | "shell" | "drop" | "log" | "open" | "ffmedia" | "clip"
        )
}

pub(super) struct LocalProxy {
    address: SocketAddr,
    password: String,
    task: tokio::task::JoinHandle<()>,
}

impl LocalProxy {
    pub(super) fn start(origin: &Url) -> io::Result<Self> {
        if !permitted(origin) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let port = origin.port().ok_or(io::ErrorKind::InvalidInput)?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        if addr.port() == port {
            return Err(io::ErrorKind::AddrInUse.into());
        }
        let password = auth::session_password()?;
        let grant = Arc::new(Grant {
            key: auth::authorization(&password),
            destination: SocketAddrV4::new(Ipv4Addr::LOCALHOST, port),
            first: origin.clone(),
            verified: RwLock::new(false),
        });
        let runtime = tauri::async_runtime::handle();
        let _guard = runtime.inner().enter();
        let listener = tokio::net::TcpListener::from_std(listener)?;
        let task = tokio::spawn(async move {
            let mut clients = JoinSet::new();
            loop {
                tokio::select! {
                    _ = clients.join_next(), if !clients.is_empty() => (),
                    inbound = listener.accept(), if clients.len() < PARALLEL => {
                        let Ok((stream, _)) = inbound else { break };
                        clients.spawn(serve(stream, grant.clone()));
                    }
                }
            }
        });
        Ok(Self {
            address: addr,
            password,
            task,
        })
    }

    pub(super) fn address(&self) -> String {
        format!("http://{}", self.address)
    }
    #[cfg(test)]
    pub(crate) fn credentials(&self) -> (&str, &str) {
        ("tab", &self.password)
    }
    #[cfg(all(target_os = "linux", feature = "project-preview"))]
    pub(super) fn install_auth(&self, view: &webkit2gtk::WebView) {
        auth::install_auth(view, self.address.port(), &self.password, |_, request| {
            webkit2gtk::AuthenticationRequestExt::cancel(request)
        });
    }
}

impl Drop for LocalProxy {
    fn drop(&mut self) {
        // Aborting the listener drops both nested JoinSets, including requests
        // waiting for headers or a long-running event stream.
        self.task.abort();
    }
}

struct Grant {
    key: String,
    destination: SocketAddrV4,
    first: Url,
    verified: RwLock<bool>,
}

async fn serve(stream: TcpStream, grant: Arc<Grant>) {
    // One exchange per connection prevents pipelining past the origin gate.
    let upstream = Mutex::new(JoinSet::new());
    let websocket = Mutex::new(None);
    let service = service_fn(|request| async {
        if !auth::authorized(&request, &grant.key) {
            let mut denied = Response::new(Either::Right(Full::new(Bytes::new())));
            auth::challenge(&mut denied);
            return Ok::<_, Infallible>(denied);
        }
        let response = match timeout(Duration::from_secs(30), grant.forward(request, &upstream, &websocket)).await {
            Ok(Ok(response)) => response,
            result => {
                let (status, text) = match result {
                    Ok(Err(BLOCKED)) => (StatusCode::FORBIDDEN, BLOCKED),
                    Ok(Err(OPT_IN)) => (StatusCode::FORBIDDEN, OPT_IN),
                    _ => (StatusCode::BAD_GATEWAY, UNAVAILABLE),
                };
                let mut response = Response::new(Either::Right(Full::new(Bytes::from_static(text.as_bytes()))));
                *response.status_mut() = status;
                response.headers_mut().insert(
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("text/plain; charset=utf-8"),
                );
                response
            }
        };
        Ok::<_, Infallible>(response)
    });
    let served = server::Builder::new()
        .keep_alive(false)
        .max_buf_size(HEADER_BYTES)
        .timer(TokioTimer::new())
        .header_read_timeout(Duration::from_secs(10))
        .serve_connection(TokioIo::new(stream), service)
        .with_upgrades()
        .await;
    if served.is_err() {
        return;
    }
    // Remain in the current bounded tab task. This also keeps the upstream
    // connection driver alive until both upgrades have flushed their headers.
    if let Some((client, project)) = websocket.into_inner() {
        if let Ok(Ok((client, project))) =
            timeout(Duration::from_secs(10), async { tokio::try_join!(client, project) }).await
        {
            let _ = tokio::io::copy_bidirectional(&mut TokioIo::new(client), &mut TokioIo::new(project)).await;
        }
    }
}

fn clean_hops(headers: &mut HeaderMap) -> Result<(), &'static str> {
    if headers.contains_key(header::UPGRADE)
        || headers.contains_key(header::TRAILER)
        || headers.get_all(header::CONTENT_LENGTH).iter().count() > 1
        || headers.contains_key(header::TRANSFER_ENCODING) && headers.contains_key(header::CONTENT_LENGTH)
    {
        return Err(BLOCKED);
    }
    for value in headers.get_all(header::CONNECTION) {
        for token in value.to_str().map_err(|_| BLOCKED)?.split(',') {
            if !matches!(token.trim().to_ascii_lowercase().as_str(), "close" | "keep-alive") {
                return Err(BLOCKED);
            }
        }
    }
    for key in [
        "connection",
        "keep-alive",
        "proxy-connection",
        "proxy-authorization",
        "proxy-authenticate",
        "te",
        "transfer-encoding",
    ] {
        headers.remove(key);
    }
    Ok(())
}

// A WebSocket upgrade is not an HTTP CONNECT tunnel. Both endpoints must
// negotiate RFC 6455 within the one verified origin, including its exact port.
// Carry no proxy credentials, extensions, content bodies or fallback protocol.
struct WebSocket {
    client: OnUpgrade,
    accept: String,
    protocol: Option<HeaderValue>,
}

fn single<'a>(headers: &'a HeaderMap, key: &'static str) -> Result<&'a str, &'static str> {
    let mut values = headers.get_all(key).iter();
    let value = values.next().ok_or(BLOCKED)?.to_str().map_err(|_| BLOCKED)?;
    if values.next().is_some() {
        return Err(BLOCKED);
    }
    Ok(value)
}

fn upgrade_headers(headers: &mut HeaderMap) -> Result<(), &'static str> {
    if !single(headers, "connection")?.eq_ignore_ascii_case("upgrade")
        || !single(headers, "upgrade")?.eq_ignore_ascii_case("websocket")
        || headers.contains_key(header::TRANSFER_ENCODING)
        || headers.contains_key(header::CONTENT_LENGTH)
    {
        return Err(BLOCKED);
    }
    headers.remove(header::UPGRADE);
    headers.remove(header::CONNECTION);
    clean_hops(headers)?;
    headers.insert(header::UPGRADE, HeaderValue::from_static("websocket"));
    headers.insert(header::CONNECTION, HeaderValue::from_static("Upgrade"));
    Ok(())
}

impl WebSocket {
    fn request(req: &mut Request<Incoming>, url: &Url) -> Result<Self, &'static str> {
        let mut endpoint = url.clone();
        // Keep Vite's one-use query string on the wire, out of navigation
        // history and logs. Apply the private-service checks to the path.
        endpoint.set_query(None);
        if req.method() != Method::GET || !permitted(&endpoint) {
            return Err(BLOCKED);
        }
        let headers = req.headers_mut();
        upgrade_headers(headers)?;
        if single(headers, "origin")? != endpoint.origin().ascii_serialization()
            || single(headers, "sec-websocket-version")? != "13"
            || headers.contains_key("sec-websocket-accept")
        {
            return Err(BLOCKED);
        }
        headers.remove("sec-websocket-extensions");
        let protocol = if headers.contains_key("sec-websocket-protocol") {
            let value = single(headers, "sec-websocket-protocol")?;
            header::HeaderName::from_bytes(value.as_bytes()).map_err(|_| BLOCKED)?;
            Some(HeaderValue::from_str(value).map_err(|_| BLOCKED)?)
        } else {
            None
        };
        let key = single(headers, "sec-websocket-key")?;
        if key.len() != 24 {
            return Err(BLOCKED);
        }
        let nonce = auth::base64_decode(key).ok_or(BLOCKED)?;
        if nonce.len() != 16 || auth::base64_encode(&nonce).as_str() != key {
            return Err(BLOCKED);
        }
        // RFC 6455 section 4.2.2 uses this value for protocol confirmation.
        let mut payload = Vec::with_capacity(key.len() + 36);
        payload.extend_from_slice(key.as_bytes());
        payload.extend_from_slice(b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
        let digest = sha1(&payload);
        Ok(Self {
            client: hyper::upgrade::on(req),
            accept: auth::base64_encode(&digest),
            protocol,
        })
    }

    fn accept(self, response: &mut Response<Incoming>) -> Result<(OnUpgrade, OnUpgrade), &'static str> {
        if response.status() != StatusCode::SWITCHING_PROTOCOLS || response.version() != Version::HTTP_11 {
            return Err(BLOCKED);
        }
        let headers = response.headers_mut();
        upgrade_headers(headers)?;
        if single(headers, "sec-websocket-accept")? != self.accept
            || headers.contains_key("sec-websocket-extensions")
            || headers
                .get_all("sec-websocket-protocol")
                .iter()
                .ne(self.protocol.iter())
        {
            return Err(BLOCKED);
        }
        // Only the negotiated fields reach WebKit. An upgrade cannot set
        // cookies, initiate redirects or add speculative connection hints.
        let accept = HeaderValue::from_str(&self.accept).map_err(|_| BLOCKED)?;
        headers.clear();
        headers.insert(header::UPGRADE, HeaderValue::from_static("websocket"));
        headers.insert(header::CONNECTION, HeaderValue::from_static("Upgrade"));
        headers.insert("sec-websocket-accept", accept);
        if let Some(protocol) = self.protocol {
            headers.insert("sec-websocket-protocol", protocol);
        }
        Ok((self.client, hyper::upgrade::on(response)))
    }
}

impl Grant {
    fn validate<B>(&self, req: &Request<B>) -> Result<Url, &'static str> {
        let uri = req.uri();
        let headers = req.headers();
        let authority = self.first.authority();
        let mut hosts = headers.get_all(header::HOST).iter();
        if req.version() != Version::HTTP_11
            || !matches!(
                *req.method(),
                Method::GET
                    | Method::HEAD
                    | Method::POST
                    | Method::OPTIONS
                    | Method::PUT
                    | Method::PATCH
                    | Method::DELETE
            )
            || uri.scheme_str() != Some("http")
            || uri.authority().map(|a| a.as_str()) != Some(authority)
            || hosts.next().and_then(|h| h.to_str().ok()) != Some(authority)
            || hosts.next().is_some()
            || !project_path(uri.path())
            || headers.contains_key("x-take")
            || headers.contains_key("x-http-method-override")
            || headers.contains_key("x-http-method")
            || headers.contains_key("x-method-override")
            || headers.contains_key("service-worker")
            || headers.contains_key(header::EXPECT)
        {
            return Err(BLOCKED);
        }
        let url = Url::parse(&uri.to_string()).map_err(|_| BLOCKED)?;
        if url.origin() != self.first.origin() || url.path() != uri.path() {
            return Err(BLOCKED);
        }
        for key in [header::ORIGIN, header::REFERER] {
            for value in headers.get_all(key) {
                let source = Url::parse(value.to_str().map_err(|_| BLOCKED)?).map_err(|_| BLOCKED)?;
                if source.origin() != url.origin() {
                    return Err(BLOCKED);
                }
            }
        }
        Ok(url)
    }

    async fn forward(
        &self,
        mut req: Request<Incoming>,
        upstream: &Mutex<JoinSet<()>>,
        relay: &Mutex<Option<(OnUpgrade, OnUpgrade)>>,
    ) -> Result<Reply, &'static str> {
        let upgrading = req.headers().contains_key(header::UPGRADE);
        if upgrading && req.uri().scheme_str() == Some("ws") {
            let mut parts = req.uri().clone().into_parts();
            parts.scheme = Some(hyper::http::uri::Scheme::HTTP);
            *req.uri_mut() = Uri::from_parts(parts).map_err(|_| BLOCKED)?;
        }
        let url = self.validate(&req)?;
        // Reject parallel requests during initial review. After opt-in, ordinary
        // asset requests may validate concurrently without queuing or failing.
        let verified = *self.verified.try_read().map_err(|_| BLOCKED)?;
        let approval = if verified {
            None
        } else {
            if upgrading
                || req.method() != Method::GET
                || url != self.first
                || req.headers().contains_key(header::TRANSFER_ENCODING)
                || req.headers().get(header::CONTENT_LENGTH).is_some_and(|v| v != "0")
            {
                return Err(BLOCKED);
            }
            Some(self.verified.try_write().map_err(|_| BLOCKED)?)
        };
        let handshake = if upgrading {
            Some(WebSocket::request(&mut req, &url)?)
        } else {
            clean_hops(req.headers_mut())?;
            req.headers_mut()
                .insert(header::CONNECTION, HeaderValue::from_static("close"));
            None
        };
        let path = req.uri().path_and_query().ok_or(BLOCKED)?.clone();
        *req.uri_mut() = Uri::from(path);
        let headers = req.headers_mut();
        for key in [
            "forwarded",
            "x-forwarded-for",
            "x-forwarded-host",
            "x-forwarded-port",
            "x-forwarded-proto",
            "x-original-url",
            "x-rewrite-url",
        ] {
            headers.remove(key);
        }
        // The local mail API rejects browser fetches even on a custom port.
        headers
            .entry("sec-fetch-site")
            .or_insert(HeaderValue::from_static("none"));
        let socket = TcpStream::connect(self.destination).await.map_err(|_| UNAVAILABLE)?;
        let (mut sender, connection) = client::Builder::new()
            .max_buf_size(HEADER_BYTES)
            .handshake(TokioIo::new(socket))
            .await
            .map_err(|_| UNAVAILABLE)?;
        upstream.lock().await.spawn(async move {
            let _ = connection.with_upgrades().await;
        });
        let mut response = sender.send_request(req).await.map_err(|_| UNAVAILABLE)?;
        let status = response.status();
        let headers = response.headers_mut();
        if headers.get_all("quirehut-project").iter().count() != 1
            || headers.get("quirehut-project").is_none_or(|value| value != "allow")
            || approval.is_some()
                && (status != StatusCode::OK
                    || !headers
                        .get(header::CONTENT_TYPE)
                        .and_then(|value| value.to_str().ok())
                        .and_then(|s| s.split(';').next())
                        .is_some_and(|s| s.trim().eq_ignore_ascii_case("text/html")))
        {
            return Err(OPT_IN);
        }
        if let Some(ws) = handshake {
            *relay.lock().await = Some(ws.accept(&mut response)?);
            return Ok(response.map(Either::Left));
        }
        if status.is_informational() || status == StatusCode::PROXY_AUTHENTICATION_REQUIRED {
            return Err(BLOCKED);
        }
        if headers.get_all(header::LOCATION).iter().count() > 1 {
            return Err(BLOCKED);
        }
        if let Some(location) = headers.get(header::LOCATION) {
            let target = url.join(location.to_str().map_err(|_| BLOCKED)?).map_err(|_| BLOCKED)?;
            if target.origin() != url.origin()
                || !target.username().is_empty()
                || target.password().is_some()
                || !project_path(target.path())
            {
                return Err(BLOCKED);
            }
        }
        clean_hops(headers)?;
        for key in [
            "refresh",
            "alt-svc",
            "link",
            "nel",
            "report-to",
            "reporting-endpoints",
            "www-authenticate",
            "content-security-policy-report-only",
        ] {
            headers.remove(key);
        }
        // Keep all site restrictions. A reporting directive could itself send
        // data off origin, so reject it instead of deleting the site's policy.
        if headers.get_all(header::CONTENT_SECURITY_POLICY).iter().any(|value| {
            value.to_str().map_or(true, |text| {
                text.split([';', ',']).any(|item| {
                    matches!(
                        item.split_ascii_whitespace()
                            .next()
                            .unwrap_or_default()
                            .to_ascii_lowercase()
                            .as_str(),
                        "report-to" | "report-uri"
                    )
                })
            })
        }) {
            return Err(BLOCKED);
        }
        let csp = format!("{CSP}; connect-src 'self' ws://{}", self.first.authority());
        headers.append(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_str(&csp).map_err(|_| BLOCKED)?,
        );
        headers.insert("x-dns-prefetch-control", HeaderValue::from_static("off"));
        headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
        headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("same-origin"));
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        if let Some(mut approval) = approval {
            *approval = true;
        }
        Ok(response.map(Either::Left))
    }
}

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let bit_len = (data.len() as u64) * 8;
    let mut padded = data.to_vec();
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());
    for block in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([block[i * 4], block[i * 4 + 1], block[i * 4 + 2], block[i * 4 + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &word) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn credentials_expose_tab_username_and_matching_password() {
        let proxy = super::LocalProxy::start(&tauri::Url::parse("http://127.0.0.1:45123/").unwrap()).unwrap();
        let (user, pass) = proxy.credentials();
        assert_eq!(user, "tab");
        assert!(!pass.is_empty());
        assert!(super::auth::authorization(pass).starts_with("Basic "));
    }
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpStream as Socket,
        thread,
    };

    const WAIT: Duration = Duration::from_secs(5);
    const MARKER: &str = "QuireHut-Project: allow\r\n";

    fn start() -> (LocalProxy, TcpListener, String) {
        let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let host = server.local_addr().unwrap().to_string();
        let origin = Url::parse(&format!("http://{host}/class")).unwrap();
        (LocalProxy::start(&origin).unwrap(), server, host)
    }

    fn connect(proxy: &LocalProxy) -> Socket {
        let addr = proxy.address();
        let client = Socket::connect(addr.strip_prefix("http://").unwrap()).unwrap();
        client.set_read_timeout(Some(WAIT)).unwrap();
        client
    }

    fn credentials(proxy: &LocalProxy) -> String {
        format!("Proxy-Authorization: {}\r\n", auth::authorization(&proxy.password))
    }

    #[test]
    fn local_credentials_are_unique_and_required_before_the_first_request() {
        let (proxy, server, host) = start();
        let (other, _, _) = start();
        for auth in [String::new(), credentials(&other), credentials(&proxy).repeat(2)] {
            let mut client = connect(&proxy);
            write!(client, "GET http://{host}/class HTTP/1.1\r\nHost: {host}\r\n{auth}\r\n").unwrap();
            let challenge = header(&mut client);
            assert!(challenge.starts_with("HTTP/1.1 407"));
            assert!(challenge
                .to_ascii_lowercase()
                .contains("proxy-authenticate: basic realm=\"qh-session\""));
        }
        server.set_nonblocking(true).unwrap();
        assert_eq!(server.accept().unwrap_err().kind(), io::ErrorKind::WouldBlock);
    }

    fn send(proxy: &LocalProxy, line: &str, host: &str, extra: &str) -> String {
        let mut socket = connect(proxy);
        write!(
            socket,
            "{line} HTTP/1.1\r\nHost: {host}\r\n{extra}{}Connection: close\r\n\r\n",
            credentials(proxy)
        )
        .unwrap();
        let mut output = String::new();
        socket.read_to_string(&mut output).unwrap();
        output
    }

    #[test]
    fn only_the_reviewed_local_project_can_receive_requests() {
        for url in [
            "http://localhost:1025/",
            "http://localhost:1420/",
            "http://localhost:4801/",
            "http://localhost:8025/",
            "http://127.0.0.1:11434/",
            "http://localhost:9000/take",
            "http://localhost:9000/api/",
            "http://localhost:9000/open",
            "http://localhost/",
            "http://127.0.0.2:9000/",
            "https://127.0.0.1:9000/",
            "http://example.org:9000/",
        ] {
            assert!(!permitted(&Url::parse(url).unwrap()), "{url}");
        }
        assert!(permitted(&Url::parse("http://localhost:8000/class").unwrap()));
        let (proxy, server, host) = start();
        let get = format!("GET http://{host}/class");
        for (line, authority, extra) in [
            ("GET /class", host.as_str(), ""),
            ("GET http://127.0.0.1:11434/class", &host, ""),
            (&get, "localhost:8000", ""),
            (&get, &host, "X-Take: item\r\n"),
            (&get, &host, "X-HTTP-Method-Override: POST\r\n"),
            (&get, &host, "Origin: https://example.org\r\n"),
            (&get, &host, "Upgrade: websocket\r\n"),
            (&get, &host, "Host: localhost:8080\r\n"),
            (&format!("POST http://{host}/class"), &host, ""),
            (&format!("GET http://{host}/class?extra=1"), &host, ""),
            (&format!("GET http://{host}/elsewhere"), &host, ""),
            (&format!("GET http://user@{host}/class"), &host, ""),
            (&format!("CONNECT {host}"), &host, ""),
        ] {
            let output = send(&proxy, line, authority, extra);
            assert!(output.starts_with("HTTP/1.1 4"), "{line}: {output}");
        }
        server.set_nonblocking(true).unwrap();
        assert_eq!(server.accept().unwrap_err().kind(), io::ErrorKind::WouldBlock);
    }

    fn receive(server: &TcpListener) -> (Socket, String) {
        server.set_nonblocking(true).unwrap();
        let deadline = std::time::Instant::now() + WAIT;
        let socket = loop {
            match server.accept() {
                Ok((socket, _)) => break socket,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock && std::time::Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(5))
                }
                Err(e) => panic!("Project failed to receive a request: {e}"),
            }
        };
        socket.set_nonblocking(false).unwrap();
        socket.set_read_timeout(Some(WAIT)).unwrap();
        let mut reader = BufReader::new(&socket);
        let mut headers = String::new();
        while !headers.ends_with("\r\n\r\n") {
            assert!(reader.read_line(&mut headers).unwrap() > 0);
        }
        (socket, headers.to_ascii_lowercase())
    }

    #[test]
    fn a_marked_html_response_unlocks_only_its_own_project() {
        let (proxy, server, host) = start();
        let peer = thread::spawn(move || {
            for (path, status, extra) in [
                ("/class", "200 OK", "Set-Cookie: refused=1\r\n".into()),
                ("/class", "200 OK", format!("{MARKER}Set-Cookie: role=student\r\nLink: <https://example.org/>; rel=prefetch\r\nContent-Security-Policy: frame-src 'none'\r\n")),
                ("/lesson", "200 OK", MARKER.into()),
                (
                    "/bad",
                    "302 Found",
                    format!("{MARKER}Location: http://localhost:11434/\r\n"),
                ),
                ("/report", "200 OK", format!("{MARKER}Content-Security-Policy: script-src 'none'; report-uri https://example.org/\r\n")),
                ("/lost", "200 OK", String::new()),
            ] {
                let (mut socket, headers) = receive(&server);
                assert!(headers.starts_with(&format!("get {path} http/1.1\r\n")));
                assert!(headers.contains("sec-fetch-site: none\r\n"));
                assert!(!headers.contains("proxy-authorization"));
                if path == "/lesson" {
                    assert!(headers.contains("cookie: role=student\r\n"));
                }
                write!(socket, "HTTP/1.1 {status}\r\n{extra}Content-Type: text/html; charset=utf-8\r\nContent-Length: 4\r\nConnection: close\r\n\r\nTEST").unwrap();
            }
        });
        let request = |path: &str, extra| send(&proxy, &format!("GET http://{host}/{path}"), &host, extra);
        let refused = request("class", "");
        assert!(refused.contains(OPT_IN));
        assert!(!refused.contains("refused=1") && !refused.contains("TEST"));
        assert!(request("lesson", "").contains(BLOCKED));
        let allowed = request("class", "");
        assert!(allowed.ends_with("TEST") && allowed.contains("role=student") && allowed.contains(CSP));
        assert!(!allowed.contains("example.org") && allowed.contains("x-dns-prefetch-control: off"));
        assert_eq!(allowed.matches("content-security-policy:").count(), 2);
        for path in [
            "call",
            "take",
            "events",
            "shell",
            "drop",
            "log",
            "open",
            "ffmedia/item",
            "clip",
            "%63all",
            "a/../call",
        ] {
            assert!(request(path, "").contains(BLOCKED), "{path}");
        }
        assert!(request("lesson", "Cookie: role=student\r\n").ends_with("TEST"));
        let blocked = request("bad", "");
        assert!(blocked.contains(BLOCKED) && !blocked.contains("11434"));
        assert!(request("report", "").contains(BLOCKED));
        assert!(request("lost", "").contains(OPT_IN));
        peer.join().unwrap();
    }

    const WS_REQUEST: &str = "Connection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Protocol: vite-hmr\r\n";
    const WS_RESPONSE: &str = "HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\nSec-WebSocket-Protocol: vite-hmr\r\n";

    fn open_socket(proxy: &LocalProxy, host: &str, origin: &str, path: &str) -> Socket {
        let mut client = connect(proxy);
        write!(
            client,
            "GET http://{host}/{path} HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\n{WS_REQUEST}{}\r\n",
            credentials(proxy)
        )
        .unwrap();
        client
    }

    fn header(socket: &mut Socket) -> String {
        let mut result = Vec::new();
        while !result.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            socket.read_exact(&mut byte).unwrap();
            result.push(byte[0]);
        }
        String::from_utf8(result).unwrap()
    }

    #[test]
    fn only_a_verified_project_can_accept_same_origin_websockets() {
        let (proxy, server, host) = start();
        let origin = format!("http://{host}");
        // No upgrade can double as the original HTML opt-in.
        assert!(header(&mut open_socket(&proxy, &host, &origin, "class")).starts_with("HTTP/1.1 403"));
        let peer = thread::spawn(move || {
            let (mut socket, _) = receive(&server);
            write!(
                socket,
                "HTTP/1.1 200 OK\r\n{MARKER}Content-Type: text/html\r\nContent-Length: 4\r\n\r\nTEST"
            )
            .unwrap();
            for reply in [
                WS_RESPONSE.to_owned(),
                format!("{WS_RESPONSE}{MARKER}").replace("s3pPL", "wrong"),
                format!("{WS_RESPONSE}{MARKER}").replace("vite-hmr", "not-offered"),
                format!("{WS_RESPONSE}{MARKER}"),
            ] {
                let (mut socket, headers) = receive(&server);
                assert!(headers.starts_with("get /hmr?token=test http/1.1\r\n"));
                assert!(headers.contains("upgrade: websocket\r\n"));
                assert!(!headers.contains("proxy-authorization"));
                write!(socket, "{reply}\r\n").unwrap();
                if reply == format!("{WS_RESPONSE}{MARKER}") {
                    let mut frame = [0; 8];
                    socket.read_exact(&mut frame).unwrap();
                    assert_eq!(&frame, b"\x81\x82\x01\x02\x03\x04ik");
                    socket.write_all(b"\x81\x02ok").unwrap();
                    // Closing a tab must tear down the upgraded stream too.
                    assert_eq!(socket.read(&mut [0]).unwrap(), 0);
                }
            }
        });
        let start = send(&proxy, &format!("GET {origin}/class"), &host, "");
        assert!(start.ends_with("TEST") && start.contains(&format!("ws://{host}")));
        for (request_origin, path) in [
            ("https://example.org", "hmr"),
            ("null", "hmr"),
            (&*origin, "call"),
            (&*origin, "api/anything"),
        ] {
            assert!(header(&mut open_socket(&proxy, &host, request_origin, path)).starts_with("HTTP/1.1 403"));
        }
        for _ in 0..3 {
            let mut refused = open_socket(&proxy, &host, &origin, "hmr?token=test");
            assert!(header(&mut refused).starts_with("HTTP/1.1 403"));
        }
        let mut browser = open_socket(&proxy, &host, &origin, "hmr?token=test");
        assert!(header(&mut browser).starts_with("HTTP/1.1 101"));
        browser.write_all(b"\x81\x82\x01\x02\x03\x04ik").unwrap();
        let mut frame = [0; 4];
        browser.read_exact(&mut frame).unwrap();
        assert_eq!(&frame, b"\x81\x02ok");
        drop(proxy);
        assert_eq!(browser.read(&mut [0]).unwrap(), 0);
        peer.join().unwrap();
    }

    #[test]
    fn closing_a_tab_disconnects_pending_project_requests() {
        let (proxy, server, host) = start();
        let mut client = connect(&proxy);
        write!(
            client,
            "GET http://{host}/class HTTP/1.1\r\nHost: {host}\r\n{}\r\n",
            credentials(&proxy)
        )
        .unwrap();
        let (mut upstream, _) = receive(&server);
        drop(proxy);
        assert_eq!(upstream.read(&mut [0; 1]).unwrap(), 0);
        assert_eq!(client.read(&mut [0; 1]).unwrap(), 0);
    }
}
