//! A single temporary WebKit profile's HTTPS transport. WebKit owns TLS,
//! certificate checks and site credentials. No private HTTP service, CONNECT
//! target, or proxy credential is shared with the development profile.
use super::reader;
use http_body_util::Empty;
use hyper::{
    body::Bytes,
    header::{self, HeaderValue},
    server::conn::http1,
    service::service_fn,
    Method, Request, Response, StatusCode,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use std::{
    convert::Infallible,
    future::Future,
    io,
    net::{Ipv4Addr, SocketAddr, TcpListener},
    sync::Arc,
    time::Duration,
};
use tauri::Url;
use tokio::{
    net::{lookup_host, TcpStream},
    sync::Mutex,
    task::JoinSet,
    time::timeout,
};
#[cfg(all(target_os = "linux", feature = "project-preview"))]
use webkit2gtk::{
    glib::translate::{ToGlibPtr, ToGlibPtrMut},
    AuthenticationRequestExt, AuthenticationScheme, Credential, CredentialPersistence, WebView, WebViewExt,
};

const PARALLEL: usize = 32;
const HANDSHAKE: Duration = Duration::from_secs(10);

pub(super) struct PublicProxy {
    address: SocketAddr,
    password: String,
    task: tokio::task::JoinHandle<()>,
}

// Local project and public HTTPS sessions use independent random credentials.
// WebKit can satisfy only a proxy challenge on the listener assigned to that view.
pub(super) fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 { u32::from(chunk[1]) } else { 0 };
        let b2 = if chunk.len() > 2 { u32::from(chunk[2]) } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

pub(super) fn base64_decode(input: &str) -> Option<Vec<u8>> {
    let bytes = input.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let val = |b: u8| -> Option<u32> {
        match b {
            b'A'..=b'Z' => Some(u32::from(b - b'A')),
            b'a'..=b'z' => Some(u32::from(b - b'a' + 26)),
            b'0'..=b'9' => Some(u32::from(b - b'0' + 52)),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    for (idx, chunk) in bytes.as_chunks::<4>().0.iter().enumerate() {
        let last = idx + 1 == bytes.len() / 4;
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        if chunk[2] == b'=' {
            if !last || chunk[3] != b'=' {
                return None;
            }
            out.push(((a << 2) | (b >> 4)) as u8);
        } else if chunk[3] == b'=' {
            if !last {
                return None;
            }
            let c = val(chunk[2])?;
            out.push(((a << 2) | (b >> 4)) as u8);
            out.push((((b & 0x0f) << 4) | (c >> 2)) as u8);
        } else {
            let c = val(chunk[2])?;
            let d = val(chunk[3])?;
            out.push(((a << 2) | (b >> 4)) as u8);
            out.push((((b & 0x0f) << 4) | (c >> 2)) as u8);
            out.push((((c & 0x03) << 6) | d) as u8);
        }
    }
    Some(out)
}

pub(super) fn session_password() -> io::Result<String> {
    let mut bytes = [0; 32];
    #[expect(deprecated, reason = "Reuse the reader’s ring provider only for OS randomness")]
    rustls::crypto::ring::default_provider()
        .secure_random
        .fill(&mut bytes)
        .map_err(|_| io::Error::other("Could not initialise this session."))?;
    Ok(base64_encode(&bytes))
}

#[cfg(all(target_os = "linux", feature = "project-preview"))]
pub(super) fn install_auth(view: &WebView, port: u16, password: &str) {
    let port = u32::from(port);
    let password = password.to_owned();
    view.connect_authenticate(move |_, r| {
        if r.is_for_proxy()
            && !r.is_retry()
            && r.scheme() == AuthenticationScheme::HttpBasic
            && r.host().as_deref() == Some("127.0.0.1")
            && r.port() == port
            && r.realm().as_deref() == Some("qh-session")
        {
            r.set_can_save_credentials(false);
            let mut credential = Credential::new("tab", &password, CredentialPersistence::None);
            // SAFETY: webkit2gtk 3.1 omits the safe authenticate wrapper.
            // WebKit borrows both live objects during this GTK signal.
            unsafe {
                webkit2gtk::ffi::webkit_authentication_request_authenticate(
                    r.to_glib_none().0,
                    credential.to_glib_none_mut().0,
                );
            }
        } else {
            r.cancel();
        }
        true
    });
}

pub(super) fn authorized<T>(request: &Request<T>, key: &str) -> bool {
    let mut credentials = request.headers().get_all(header::PROXY_AUTHORIZATION).iter();
    credentials.next().is_some_and(|v| v.as_bytes() == key.as_bytes()) && credentials.next().is_none()
}

pub(super) fn challenge<T>(response: &mut Response<T>) {
    *response.status_mut() = StatusCode::PROXY_AUTHENTICATION_REQUIRED;
    response.headers_mut().insert(
        header::PROXY_AUTHENTICATE,
        HeaderValue::from_static("Basic realm=\"qh-session\""),
    );
}

pub(super) fn authorization(password: &str) -> String {
    format!("Basic {}", base64_encode(format!("tab:{password}").as_bytes()))
}

impl PublicProxy {
    pub(super) fn start() -> io::Result<Self> {
        Self::listen(connect)
    }

    fn listen<F, D>(dial: F) -> io::Result<Self>
    where
        F: Fn(String) -> D + Send + Sync + Copy + 'static,
        D: Future<Output = io::Result<TcpStream>> + Send + 'static,
    {
        let password = session_password()?;
        let key = Arc::new(authorization(&password));
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let address = listener.local_addr()?;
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
                        clients.spawn(serve(stream, key.clone(), dial));
                    }
                }
            }
        });
        Ok(Self {
            address,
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
    pub(super) fn install_auth(&self, view: &WebView) {
        install_auth(view, self.address.port(), &self.password);
    }
}

impl Drop for PublicProxy {
    fn drop(&mut self) {
        // The JoinSet owns every socket, including upgraded tunnels.
        self.task.abort();
    }
}

fn destination<T>(request: &Request<T>, key: &str) -> Result<String, StatusCode> {
    let uri = request.uri();
    let headers = request.headers();
    let denied = StatusCode::FORBIDDEN;
    if request.method() != Method::CONNECT
        || uri.scheme().is_some()
        || uri.path_and_query().is_some()
        || headers.contains_key(header::TRANSFER_ENCODING)
        || headers.contains_key(header::UPGRADE)
        || headers.contains_key(header::EXPECT)
        || headers.get_all(header::CONTENT_LENGTH).iter().any(|v| v != "0")
    {
        return Err(denied);
    }
    let authority = uri.authority().ok_or(denied)?.as_str();
    let name = authority.strip_suffix(":443").ok_or(denied)?;
    let host = headers.get(header::HOST).and_then(|v| v.to_str().ok()).ok_or(denied)?;
    if headers.get_all(header::HOST).iter().count() != 1
        || !(host.eq_ignore_ascii_case(authority) || host.eq_ignore_ascii_case(name))
        || name.len() > 253
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.'))
    {
        return Err(denied);
    }
    let url = Url::parse(&format!("https://{name}/")).map_err(|_| denied)?;
    if !reader::allowed(&url) || !url.domain().is_some_and(|d| d.eq_ignore_ascii_case(name)) {
        return Err(denied);
    }
    if !authorized(request, key) {
        return Err(StatusCode::PROXY_AUTHENTICATION_REQUIRED);
    }
    Ok(name.to_ascii_lowercase())
}

async fn connect(name: String) -> io::Result<TcpStream> {
    // Absolute DNS name, no suffix search. Reject the entire answer set if
    // even one candidate is private. Never re-resolve by name on connection.
    let answers = lookup_host((format!("{name}."), 443)).await?;
    let addresses = reader::destinations(answers).map_err(|_| io::ErrorKind::PermissionDenied)?;
    TcpStream::connect(&addresses[..]).await
}

async fn serve<F, D>(stream: TcpStream, key: Arc<String>, dial: F)
where
    F: Fn(String) -> D,
    D: Future<Output = io::Result<TcpStream>>,
{
    let tunnel = Mutex::new(None);
    let service = service_fn(|mut request| {
        let (key, dial, tunnel) = (&key, &dial, &tunnel);
        async move {
            let status = match destination(&request, key) {
                Ok(name) => match timeout(HANDSHAKE, dial(name)).await {
                    Ok(Ok(remote)) => {
                        *tunnel.lock().await = Some((hyper::upgrade::on(&mut request), remote));
                        StatusCode::OK
                    }
                    _ => StatusCode::BAD_GATEWAY,
                },
                Err(status) => status,
            };
            let mut response = Response::new(Empty::<Bytes>::new());
            *response.status_mut() = status;
            if status == StatusCode::PROXY_AUTHENTICATION_REQUIRED {
                challenge(&mut response);
            }
            Ok::<_, Infallible>(response)
        }
    });
    let accepted = http1::Builder::new()
        .keep_alive(false)
        .max_buf_size(16384)
        .timer(TokioTimer::new())
        .header_read_timeout(HANDSHAKE)
        .serve_connection(TokioIo::new(stream), service)
        .with_upgrades()
        .await;
    if accepted.is_err() {
        return;
    }
    if let Some((upgrade, mut remote)) = tunnel.into_inner() {
        if let Ok(client) = upgrade.await {
            // Forward only the upgraded stream. The CONNECT headers, including
            // the one-view proxy credentials, never reach the destination.
            let mut client = TokioIo::new(client);
            let _ = tokio::io::copy_bidirectional(&mut client, &mut remote).await;
        }
    }
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn public_proxy_credentials_expose_tab_username_and_password() {
        let proxy = super::PublicProxy::start().unwrap();
        let (user, pass) = proxy.credentials();
        assert_eq!(user, "tab");
        assert!(!pass.is_empty());
        assert!(super::authorization(pass).starts_with("Basic "));
    }
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpStream as Socket,
    };

    const WAIT: Duration = Duration::from_secs(5);

    #[test]
    fn only_canonical_external_connect_authorities_are_eligible() {
        let request = |target: &str, host: &str| {
            Request::connect(target)
                .header(header::HOST, host)
                .header(header::PROXY_AUTHORIZATION, "Basic valid")
                .body(())
                .unwrap()
        };
        let valid = "Docs.example.org:443";
        assert_eq!(
            destination(&request(valid, "docs.example.org"), "Basic valid").unwrap(),
            "docs.example.org"
        );
        for blocked in [
            "https://docs.example.org:443/",
            "docs.example.org:80",
            "docs.example.org:0443",
            "localhost:443",
            "127.0.0.1:443",
            "2130706433:443",
            "[::1]:443",
            "169.254.169.254:443",
            "host.local:443",
            "metadata.internal:443",
            "sub.localhost:443",
            "user@docs.example.org:443",
        ] {
            assert!(
                destination(&request(blocked, blocked), "Basic valid").is_err(),
                "{blocked}"
            );
        }
        assert!(destination(&request(valid, "other.example.org"), "Basic valid").is_err());
        for (header, value) in [
            (header::HOST, valid),
            (header::PROXY_AUTHORIZATION, "Basic valid"),
            (header::TRANSFER_ENCODING, "chunked"),
            (header::CONTENT_LENGTH, "1"),
            (header::UPGRADE, "h2c"),
        ] {
            let mut ambiguous = request(valid, valid);
            ambiguous.headers_mut().append(header, HeaderValue::from_static(value));
            assert!(destination(&ambiguous, "Basic valid").is_err());
        }
    }

    fn send(proxy: &PublicProxy, method: &str, credentials: &str) -> (Socket, String) {
        let mut client = Socket::connect_timeout(&proxy.address, WAIT).unwrap();
        client.set_read_timeout(Some(WAIT)).unwrap();
        client.set_write_timeout(Some(WAIT)).unwrap();
        write!(
            client,
            "{method} docs.example.org:443 HTTP/1.1\r\nHost: docs.example.org:443\r\n{credentials}\r\n"
        )
        .unwrap();
        let mut reader = BufReader::new(&client);
        let mut reply = String::new();
        while !reply.ends_with("\r\n\r\n") {
            assert_ne!(reader.read_line(&mut reply).unwrap(), 0);
        }
        (client, reply)
    }

    #[test]
    fn challenge_precedes_dial_and_grant_is_scoped_to_one_tab() {
        let proxy = PublicProxy::listen(|_| async { Err(io::ErrorKind::ConnectionRefused.into()) }).unwrap();
        let other = PublicProxy::start().unwrap();
        let (_, challenge) = send(&proxy, "CONNECT", "");
        assert!(challenge.starts_with("HTTP/1.1 407"));
        assert!(challenge
            .to_lowercase()
            .contains("proxy-authenticate: basic realm=\"qh-session\""));
        let wrong = format!("Proxy-Authorization: {}\r\n", authorization(&other.password));
        assert!(send(&proxy, "CONNECT", &wrong).1.starts_with("HTTP/1.1 407"));
        let right = format!("Proxy-Authorization: {}\r\n", authorization(&proxy.password));
        assert!(send(&proxy, "GET", &right).1.starts_with("HTTP/1.1 403"));
        assert!(send(&proxy, "CONNECT", &right).1.starts_with("HTTP/1.1 502"));
    }

    #[test]
    fn only_stream_bytes_cross_and_dropping_the_tab_closes_both_ends() {
        // Substitute a local sink for DNS and the approved public peer.
        let sink = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = sink.local_addr().unwrap();
        let proxy = PublicProxy::listen(move |name| async move {
            assert_eq!(name, "docs.example.org");
            TcpStream::connect(addr).await
        })
        .unwrap();
        let key = format!("Proxy-Authorization: {}\r\n", authorization(&proxy.password));
        let (mut client, response) = send(&proxy, "CONNECT", &key);
        assert!(response.starts_with("HTTP/1.1 200"));
        let (mut upstream, _) = sink.accept().unwrap();
        upstream.set_read_timeout(Some(WAIT)).unwrap();
        upstream.set_write_timeout(Some(WAIT)).unwrap();
        let mut bytes = [0; 4];
        client.write_all(b"ping").unwrap();
        upstream.read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes, b"ping");
        upstream.write_all(b"pong").unwrap();
        client.read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes, b"pong");
        drop(proxy);
        assert_eq!(client.read(&mut bytes).unwrap(), 0);
        assert_eq!(upstream.read(&mut bytes).unwrap(), 0);
    }
}
