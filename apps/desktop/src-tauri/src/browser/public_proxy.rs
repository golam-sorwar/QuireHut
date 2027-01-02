//! The guard: the only way from a website view to the internet, and never to this computer or a private network.
//! The engine owns TLS, certificate checks and site credentials. No private HTTP service, CONNECT target or proxy
//! credential is shared with the development profile.
use std::{
    io::ErrorKind,
    net::{IpAddr, SocketAddr},
};

pub(super) use guard::*;

const ANSWERS: usize = 64;

// Conservatively exclude special-use ranges, including translation, tunnel
// and documentation space, even if a particular address might be reachable.
fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => !matches!(
            v4.octets(),
            [0 | 10 | 127 | 224..=255, ..]
                | [100, 64..=127, ..]
                | [169, 254, ..]
                | [172, 16..=31, ..]
                | [192, 168, ..]
                | [192, 0, 0 | 2, _]
                | [192, 31, 196, _]
                | [192, 52, 193, _]
                | [192, 88, 99, _]
                | [192, 175, 48, _]
                | [198, 18 | 19, ..]
                | [198, 51, 100, _]
                | [203, 0, 113, _]
        ),
        IpAddr::V6(v6) => {
            let [a, b, c, ..] = v6.segments();
            (0x2000..=0x3fff).contains(&a)
                && !matches!(
                    (a, b, c),
                    (0x2001, 0..=0x1ff | 0xdb8, _) | (0x2002, _, _) | (0x2620, 0x4f, 0x8000) | (0x3fff, 0..=0xfff, _)
                )
        }
    }
}

/// Every address of one answer, or nothing at all when even one of them is not public.
fn destinations(addresses: impl Iterator<Item = SocketAddr>) -> Result<Vec<SocketAddr>, ErrorKind> {
    let found: Vec<_> = addresses.take(ANSWERS + 1).collect();
    if found.is_empty() {
        return Err(ErrorKind::NotFound);
    }
    if found.len() > ANSWERS || found.iter().any(|a| !public(a.ip())) {
        return Err(ErrorKind::PermissionDenied);
    }
    Ok(found)
}

mod guard {
    use super::destinations;
    use futures_util::{stream::FuturesUnordered, StreamExt};
    use http_body_util::{Either, Empty};
    use hyper::{
        body::{Bytes, Incoming},
        client::conn::http1 as client,
        header::{self, HeaderName, HeaderValue},
        http::uri::PathAndQuery,
        server::conn::http1,
        service::service_fn,
        HeaderMap, Method, Request, Response, StatusCode, Uri, Version,
    };
    use hyper_util::rt::{TokioIo, TokioTimer};
    use std::{
        collections::VecDeque,
        convert::Infallible,
        future::Future,
        io::{self, ErrorKind},
        net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, ToSocketAddrs, UdpSocket},
        pin::Pin,
        sync::{
            atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
            Arc, Mutex, MutexGuard, PoisonError,
        },
        task::{Context, Poll},
        time::Duration,
    };
    use tauri::Url;
    use tokio::{
        io::{split, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf},
        net::TcpStream,
        sync::{Notify, OwnedSemaphorePermit, Semaphore},
        task::{spawn_blocking, JoinSet},
        time::{sleep, timeout, Instant},
    };
    use web_engine::{site_policy::host_problem, Failure, Guard};
    #[cfg(target_os = "linux")]
    use webkit2gtk::{
        glib::translate::{ToGlibPtr, ToGlibPtrMut},
        AuthenticationRequest, AuthenticationRequestExt, AuthenticationScheme, Credential, CredentialPersistence,
        WebView, WebViewExt,
    };

    /// Connections that are being opened or are still young.
    const PLACES: usize = 256;
    /// Connections that wait for one of those places. Further ones stay in the queue of the system.
    const WAITING: usize = 256;
    /// Connections that stay open longer, such as live updates. They have room of their own.
    const SETTLED: usize = 512;
    /// From here on a connection counts as one that stays. Short, because most of them are soon silent
    /// and a window that opens many tabs needs their places.
    const SETTLE: Duration = Duration::from_secs(2);
    const HANDSHAKE: Duration = Duration::from_secs(10);
    /// Looking up the name and connecting, together.
    const CONNECT: Duration = Duration::from_secs(20);
    /// Every place is free again after CONNECT and SETTLE, so the whole line has had its turn by then.
    const WAIT: Duration = Duration::from_secs(30);
    const IDLE: Duration = Duration::from_secs(5 * 60);
    const HEAD_START: Duration = Duration::from_millis(250);
    /// Addresses of one name to try. Each is a socket while it waits for an answer.
    const ATTEMPTS: usize = 8;
    /// One for each direction of a connection. There can be hundreds of them, and most stay short.
    const BUFFER: usize = 8 * 1024;
    /// From here on a transfer is a long one, and gets more room. It then takes a third of the time.
    const LONG: usize = 1024 * 1024;
    const LARGE_BUFFER: usize = 64 * 1024;
    const HEAD_BYTES: usize = 64 * 1024;
    const REASONS: usize = 32;
    /// The first byte of SOCKS 5, its answer for a place that is not allowed, and its way in with a password.
    const SOCKS: u8 = 5;
    const NOT_ALLOWED: u8 = 2;
    const PASSWORD: u8 = 2;
    /// The first byte of an encrypted connection.
    const TLS: u8 = 22;

    /// The system looks a name up on a thread of its own. This is the number of those for all guards together.
    static LOOKUPS: Semaphore = Semaphore::const_new(32);
    /// Of one guard, so that a page with slow names cannot stop the other profiles.
    const OWN_LOOKUPS: usize = 12;

    pub struct PublicProxy {
        address: SocketAddr,
        password: String,
        shared: Arc<Shared>,
        task: tokio::task::JoinHandle<()>,
    }

    // Local project and public HTTPS sessions use independent random credentials.
    // WebKit can satisfy only a proxy challenge on the listener assigned to that view.
    pub fn base64_encode(input: &[u8]) -> String {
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

    #[cfg(target_os = "linux")]
    pub fn base64_decode(input: &str) -> Option<Vec<u8>> {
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

    pub fn session_password() -> io::Result<String> {
        let mut bytes = [0; 32];
        #[expect(deprecated, reason = "Reuse the reader’s ring provider only for OS randomness")]
        rustls::crypto::ring::default_provider()
            .secure_random
            .fill(&mut bytes)
            .map_err(|_| io::Error::other("Could not initialise this session."))?;
        Ok(base64_encode(&bytes))
    }

    #[cfg(all(target_os = "linux", feature = "project-preview"))]
    pub fn install_auth(view: &WebView, port: u16, password: &str) {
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
                answer(r, "tab", &password);
            } else {
                r.cancel();
            }
            true
        });
    }

    /// Gives a password once. The engine must not keep it.
    #[cfg(target_os = "linux")]
    pub fn answer(request: &AuthenticationRequest, user: &str, password: &str) {
        request.set_can_save_credentials(false);
        let mut credential = Credential::new(user, password, CredentialPersistence::None);
        // SAFETY: webkit2gtk 3.1 omits the safe authenticate wrapper.
        // WebKit only borrows both objects, which are alive during the call.
        unsafe {
            webkit2gtk::ffi::webkit_authentication_request_authenticate(
                request.to_glib_none().0,
                credential.to_glib_none_mut().0,
            );
        }
    }

    pub fn authorized<T>(request: &Request<T>, key: &str) -> bool {
        let mut credentials = request.headers().get_all(header::PROXY_AUTHORIZATION).iter();
        credentials.next().is_some_and(|v| v.as_bytes() == key.as_bytes()) && credentials.next().is_none()
    }

    pub fn challenge<T>(response: &mut Response<T>) {
        *response.status_mut() = StatusCode::PROXY_AUTHENTICATION_REQUIRED;
        response.headers_mut().insert(
            header::PROXY_AUTHENTICATE,
            HeaderValue::from_static("Basic realm=\"qh-session\""),
        );
    }

    pub fn authorization(password: &str) -> String {
        format!("Basic {}", base64_encode(format!("tab:{password}").as_bytes()))
    }

    impl PublicProxy {
        pub fn start() -> io::Result<Self> {
            let own = Arc::new(Semaphore::new(OWN_LOOKUPS));
            Self::listen(move |name, port| connect(name, port, own.clone()))
        }

        fn listen<F, D>(dial: F) -> io::Result<Self>
        where
            F: Fn(String, u16) -> D + Send + Sync + Clone + 'static,
            D: Future<Output = Result<TcpStream, Failure>> + Send + 'static,
        {
            let password = session_password()?;
            let shared = Arc::new(Shared {
                key: authorization(&password),
                start: Instant::now(),
                entries: Arc::new(Semaphore::new(PLACES + WAITING)),
                places: Arc::new(Semaphore::new(PLACES)),
                settled: Mutex::default(),
                reasons: Mutex::default(),
                unencrypted: AtomicBool::new(false),
            });
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
            listener.set_nonblocking(true)?;
            let address = listener.local_addr()?;
            let runtime = tauri::async_runtime::handle();
            let _guard = runtime.inner().enter();
            let listener = tokio::net::TcpListener::from_std(listener)?;
            let common = shared.clone();
            let task = tokio::spawn(async move {
                let mut clients = JoinSet::new();
                loop {
                    tokio::select! {
                        Some(_) = clients.join_next() => (),
                        (stream, entry) = common.admit(&listener) => {
                            clients.spawn(serve(stream, entry, common.clone(), dial.clone()));
                        }
                    }
                }
            });
            Ok(Self {
                address,
                password,
                shared,
                task,
            })
        }

        #[cfg(target_os = "linux")]
        pub fn address(&self) -> String {
            // The characters of base64 that mean something else in an address.
            let password = self
                .password
                .replace('+', "%2B")
                .replace('/', "%2F")
                .replace('=', "%3D");
            format!("socks5://tab:{password}@{}", self.address)
        }

        #[cfg(test)]
        pub(crate) fn credentials(&self) -> (&str, &str) {
            ("tab", &self.password)
        }
    }

    #[expect(dead_code, reason = "Each engine and the pages about failures ask for these")]
    impl PublicProxy {
        /// What an engine needs to send everything through here.
        pub fn guard(&self) -> Guard {
            Guard {
                port: self.address.port(),
                user: "tab".into(),
                password: self.password.clone(),
            }
        }

        /// Why the newest connection to the host of this address failed. Nothing once a later one worked.
        pub fn failure(&self, url: &Url) -> Option<Failure> {
            let host = url.host_str()?;
            let reasons = lock(&self.shared.reasons);
            reasons.iter().find(|(name, _)| name == host).map(|(_, reason)| *reason)
        }

        /// Whether `http://` addresses pass. Off until the person agrees to a page without encryption.
        pub fn allow_unencrypted(&self, allow: bool) {
            self.shared.unencrypted.store(allow, Relaxed);
        }
    }

    impl Drop for PublicProxy {
        fn drop(&mut self) {
            // The JoinSet owns every socket, including upgraded tunnels.
            self.task.abort();
        }
    }

    fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
        value.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What the connections of one guard have in common.
    struct Shared {
        key: String,
        start: Instant,
        entries: Arc<Semaphore>,
        places: Arc<Semaphore>,
        settled: Mutex<Vec<Arc<Pulse>>>,
        reasons: Mutex<VecDeque<(String, Failure)>>,
        unencrypted: AtomicBool,
    }

    impl Shared {
        async fn admit(&self, listener: &tokio::net::TcpListener) -> (TcpStream, OwnedSemaphorePermit) {
            loop {
                if let Ok(entry) = self.entries.clone().acquire_owned().await {
                    if let Ok((stream, _)) = listener.accept().await {
                        return (stream, entry);
                    }
                }
                // Usually too many open files. The guard has to outlive that, so it tries again a little later.
                sleep(Duration::from_millis(100)).await;
            }
        }

        async fn open<F, D>(&self, target: &Target, pulse: &Pulse, dial: F) -> Result<TcpStream, StatusCode>
        where
            F: Fn(String, u16) -> D,
            D: Future<Output = Result<TcpStream, Failure>>,
        {
            let Ok(Ok(place)) = timeout(WAIT, self.places.clone().acquire_owned()).await else {
                return Err(StatusCode::SERVICE_UNAVAILABLE);
            };
            match timeout(CONNECT, dial(target.name.clone(), target.port)).await {
                Ok(Ok(remote)) => {
                    self.remember(&target.name, None);
                    lock(&pulse.held).push(place);
                    pulse.opened.notify_one();
                    Ok(remote)
                }
                failed => Err(self.refuse(
                    &target.name,
                    failed.ok().and_then(Result::err).unwrap_or(Failure::Other),
                )),
            }
        }

        fn refuse(&self, name: &str, reason: Failure) -> StatusCode {
            self.remember(name, Some(reason));
            match reason {
                Failure::NotFound => StatusCode::NOT_FOUND,
                Failure::OwnNetwork | Failure::Numbers | Failure::Unsupported | Failure::NoSecureConnection => {
                    StatusCode::FORBIDDEN
                }
                _ => StatusCode::BAD_GATEWAY,
            }
        }

        /// Only names that failed are kept, and only the newest of them, so this never becomes a history.
        fn remember(&self, name: &str, reason: Option<Failure>) {
            let mut reasons = lock(&self.reasons);
            reasons.retain(|(known, _)| known != name);
            if let Some(reason) = reason {
                reasons.truncate(REASONS - 1);
                reasons.push_front((name.to_owned(), reason));
            }
        }

        /// Ends when the connection has to close: after a long silence, or to make room for one that stays too.
        async fn watch(&self, pulse: &Arc<Pulse>) {
            pulse.opened.notified().await;
            sleep(SETTLE).await;
            let _seat = self.settle(pulse);
            lock(&pulse.held).clear();
            tokio::select! {
                () = pulse.silent() => (),
                () = pulse.close.notified() => (),
            }
        }

        /// Without this, live updates of many tabs would take all places in the end. The most silent one
        /// gives way, because an engine opens such a connection again when it needs it.
        fn settle<'a>(&'a self, pulse: &'a Arc<Pulse>) -> Seat<'a> {
            let mut settled = lock(&self.settled);
            if settled.len() >= SETTLED {
                if let Some(at) = (0..settled.len()).max_by_key(|&i| settled[i].quiet()) {
                    settled.swap_remove(at).close.notify_one();
                }
            }
            settled.push(pulse.clone());
            Seat { shared: self, pulse }
        }
    }

    struct Seat<'a> {
        shared: &'a Shared,
        pulse: &'a Arc<Pulse>,
    }

    impl Drop for Seat<'_> {
        fn drop(&mut self) {
            lock(&self.shared.settled).retain(|other| !Arc::ptr_eq(other, self.pulse));
        }
    }

    /// What one connection tells about itself.
    struct Pulse {
        start: Instant,
        /// Milliseconds from `start` to the newest byte in either direction.
        last: AtomicU64,
        opened: Notify,
        close: Notify,
        /// Its entry and its place, until it settles.
        held: Mutex<Vec<OwnedSemaphorePermit>>,
    }

    impl Pulse {
        fn beat(&self) {
            self.last.store(self.start.elapsed().as_millis() as u64, Relaxed);
        }

        fn quiet(&self) -> Duration {
            self.start
                .elapsed()
                .saturating_sub(Duration::from_millis(self.last.load(Relaxed)))
        }

        async fn silent(&self) {
            // Wakes once for each quiet period, not at a fixed pace.
            while let Some(left) = IDLE.checked_sub(self.quiet()).filter(|left| !left.is_zero()) {
                sleep(left).await;
            }
        }
    }

    /// The website's end of a connection. What passes here in either direction is a sign of life.
    struct Watched {
        stream: TcpStream,
        pulse: Arc<Pulse>,
    }

    impl AsyncRead for Watched {
        fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
            let before = buf.filled().len();
            let done = Pin::new(&mut self.stream).poll_read(cx, buf);
            if buf.filled().len() > before {
                self.pulse.beat();
            }
            done
        }
    }

    impl AsyncWrite for Watched {
        fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
            let done = Pin::new(&mut self.stream).poll_write(cx, buf);
            if matches!(done, Poll::Ready(Ok(1..))) {
                self.pulse.beat();
            }
            done
        }

        fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            Pin::new(&mut self.stream).poll_flush(cx)
        }

        fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            Pin::new(&mut self.stream).poll_shutdown(cx)
        }
    }

    /// Where a request wants to go. Nothing is known yet about the addresses behind the name.
    #[derive(Debug, PartialEq)]
    struct Target {
        name: String,
        port: u16,
        /// Encrypted by the engine, so only bytes pass. Otherwise one `http://` request.
        tunnel: bool,
    }

    #[derive(Debug, PartialEq)]
    enum Denied {
        Password,
        Malformed,
        Host(String, Failure),
    }

    fn destination<T>(request: &Request<T>, key: &str) -> Result<Target, Denied> {
        // First of all, so that another program on this computer learns nothing here.
        if !authorized(request, key) {
            return Err(Denied::Password);
        }
        let uri = request.uri();
        let headers = request.headers();
        let count = |name| headers.get_all(name).iter().count();
        let coded = headers.contains_key(header::TRANSFER_ENCODING);
        let tunnel = request.method() == Method::CONNECT;
        let malformed = if tunnel {
            uri.scheme().is_some()
                || uri.path_and_query().is_some()
                || coded
                || headers.contains_key(header::EXPECT)
                || headers.get_all(header::CONTENT_LENGTH).iter().any(|v| v != "0")
        } else {
            uri.scheme_str() != Some("http")
                || request.method() == Method::TRACE
                || count(header::CONTENT_LENGTH) > usize::from(!coded)
        };
        let authority = uri.authority().ok_or(Denied::Malformed)?;
        let name = authority.host();
        let port = authority.port_u16().or((!tunnel).then_some(80)).unwrap_or(0);
        let full = format!("{name}:{port}");
        // Two spellings of one place could be read in two ways. Names with an underscore are valid.
        if malformed
            || port == 0
            || headers.contains_key(header::UPGRADE)
            || count(header::HOST) > 1
            || headers.get(header::HOST).is_some_and(|host| {
                ![name, &full]
                    .iter()
                    .any(|n| host.as_bytes().eq_ignore_ascii_case(n.as_bytes()))
            })
            || !(authority.as_str() == full || !tunnel && authority.as_str() == name)
            || name.len() > 253
        {
            return Err(Denied::Malformed);
        }
        Ok(Target {
            name: website(name)?,
            port,
            tunnel,
        })
    }

    /// The name of a website in its only accepted spelling.
    fn website(name: &str) -> Result<String, Denied> {
        let url = Url::parse(&format!("http://{name}/")).map_err(|_| Denied::Malformed)?;
        let host = url.host_str().ok_or(Denied::Malformed)?;
        if let Some(problem) = host_problem(&url) {
            return Err(Denied::Host(host.to_owned(), problem));
        }
        if !host.eq_ignore_ascii_case(name)
            || !host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'))
        {
            return Err(Denied::Malformed);
        }
        Ok(host.to_owned())
    }

    async fn connect(name: String, port: u16, own: Arc<Semaphore>) -> Result<TcpStream, Failure> {
        let own = own.acquire_owned().await.map_err(|_| Failure::Other)?;
        let turn = LOOKUPS.acquire().await.map_err(|_| Failure::Other)?;
        // Absolute DNS name, no suffix search. Reject the entire answer set if
        // even one candidate is private. Never re-resolve by name on connection.
        let absolute = format!("{}.", name.strip_suffix('.').unwrap_or(&name));
        let answers = spawn_blocking(move || {
            // Kept here, because the thread goes on when nobody waits for it any more.
            let _turns = (own, turn);
            (absolute, port).to_socket_addrs()
        })
        .await
        .map_err(|_| Failure::Other)?
        .map_err(|_| offline().unwrap_or(Failure::NotFound))?;
        let addresses = destinations(answers).map_err(|kind| match kind {
            ErrorKind::NotFound => Failure::NotFound,
            _ => Failure::OwnNetwork,
        })?;
        if addresses.iter().any(|a| nearby(a.ip())) {
            return Err(Failure::OwnNetwork);
        }
        race(addresses).await.map_err(|_| offline().unwrap_or(Failure::Other))
    }

    /// The address that this computer would use towards another one. Asks only its own routes and sends nothing.
    fn source(to: IpAddr) -> Option<IpAddr> {
        let any = match to {
            IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
            IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
        };
        let socket = UdpSocket::bind((any, 0)).ok()?;
        socket.connect((to, 9)).ok()?;
        Some(socket.local_addr().ok()?.ip())
    }

    /// With IPv6 this computer and its neighbours have public addresses too. They share the first half of it.
    fn nearby(ip: IpAddr) -> bool {
        match (source(ip), ip) {
            (Some(IpAddr::V6(own)), IpAddr::V6(ip)) => own.octets()[..8] == ip.octets()[..8],
            (own, ip) => own == Some(ip),
        }
    }

    /// Whether there is no way out at all. Both addresses are reserved for examples and belong to nobody.
    fn offline() -> Option<Failure> {
        let examples = [
            IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)),
            IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1)),
        ];
        examples
            .iter()
            .all(|ip| source(*ip).is_none())
            .then_some(Failure::Offline)
    }

    /// Starts with the kind of address that the system prefers and takes turns between IPv6 and IPv4. The next
    /// one starts when the one before failed or had its head start. The first that answers wins.
    async fn race(addresses: Vec<SocketAddr>) -> io::Result<TcpStream> {
        let sixth = addresses.first().is_some_and(SocketAddr::is_ipv6);
        let (first, second): (Vec<_>, Vec<_>) = addresses.into_iter().partition(|a| a.is_ipv6() == sixth);
        let (mut first, mut second) = (first.into_iter(), second.into_iter());
        let mut next = std::iter::from_fn(|| {
            std::mem::swap(&mut first, &mut second);
            second.next().or_else(|| first.next())
        })
        .take(ATTEMPTS)
        .peekable();
        let mut attempts = FuturesUnordered::new();
        let mut error = ErrorKind::NotFound.into();
        loop {
            if let Some(address) = next.next() {
                attempts.push(TcpStream::connect(address));
            }
            tokio::select! {
                done = attempts.next() => match done {
                    Some(Ok(stream)) => return Ok(stream),
                    Some(Err(failed)) => error = failed,
                    None => return Err(error),
                },
                () = sleep(HEAD_START), if next.peek().is_some() => (),
            }
        }
    }

    /// Passes bytes both ways until both sides have ended.
    async fn pass(
        engine: &mut (impl AsyncRead + AsyncWrite + Unpin),
        remote: &mut (impl AsyncRead + AsyncWrite + Unpin),
    ) -> io::Result<()> {
        async fn way(mut from: impl AsyncRead + Unpin, mut to: impl AsyncWrite + Unpin) -> io::Result<()> {
            let (mut buffer, mut passed) = (vec![0; BUFFER], 0);
            loop {
                let count = from.read(&mut buffer).await?;
                if count == 0 {
                    return to.shutdown().await;
                }
                to.write_all(&buffer[..count]).await?;
                if passed < LONG {
                    passed += count;
                    if passed >= LONG {
                        buffer = vec![0; LARGE_BUFFER];
                    }
                }
            }
        }
        let (from_engine, to_engine) = split(engine);
        let (from_remote, to_remote) = split(remote);
        tokio::try_join!(way(from_engine, to_remote), way(from_remote, to_engine))?;
        Ok(())
    }

    type Reply = Response<Either<Incoming, Empty<Bytes>>>;

    fn empty(status: StatusCode) -> Reply {
        let mut response = Response::new(Either::Right(Empty::new()));
        *response.status_mut() = status;
        if status == StatusCode::PROXY_AUTHENTICATION_REQUIRED {
            challenge(&mut response);
        }
        response
    }

    async fn serve<F, D>(stream: TcpStream, entry: OwnedSemaphorePermit, shared: Arc<Shared>, dial: F)
    where
        F: Fn(String, u16) -> D,
        D: Future<Output = Result<TcpStream, Failure>>,
    {
        let pulse = Arc::new(Pulse {
            start: shared.start,
            last: AtomicU64::new(0),
            opened: Notify::new(),
            close: Notify::new(),
            held: Mutex::new(vec![entry]),
        });
        let talk = async {
            let mut first = [0];
            match timeout(HANDSHAKE, stream.peek(&mut first)).await {
                Ok(Ok(1)) if first[0] == SOCKS => drop(relay(stream, &shared, &pulse, dial).await),
                Ok(Ok(1)) => exchange(stream, &shared, &pulse, dial).await,
                _ => (),
            }
        };
        tokio::select! {
            () = talk => (),
            () = shared.watch(&pulse) => (),
        }
    }

    /// WebKitGTK comes in as SOCKS 5 (RFC 1928 and 1929), where the password goes first and only once. With HTTP
    /// every page could spoil it for its whole profile: libsoup answers the guard with the name and password of an
    /// address such as `https://name:word@host/`, and never asks again once such a question was cancelled.
    async fn relay<F, D>(mut engine: TcpStream, shared: &Shared, pulse: &Arc<Pulse>, dial: F) -> io::Result<()>
    where
        F: Fn(String, u16) -> D,
        D: Future<Output = Result<TcpStream, Failure>>,
    {
        let _ = engine.set_nodelay(true);
        let (name, port) = timeout(HANDSHAKE, greet(&mut engine, &shared.key)).await??;
        let plain = shared.unencrypted.load(Relaxed);
        let opened = match website(&name) {
            Ok(name) if port == 80 && !plain => Err(shared.refuse(&name, Failure::NoSecureConnection)),
            Ok(name) if port != 0 => {
                let target = Target {
                    name,
                    port,
                    tunnel: true,
                };
                shared
                    .open(&target, pulse, dial)
                    .await
                    .map(|remote| (target.name, remote))
            }
            Err(Denied::Host(name, reason)) => Err(shared.refuse(&name, reason)),
            _ => Err(StatusCode::FORBIDDEN),
        };
        let done = if opened.is_ok() { 0 } else { NOT_ALLOWED };
        engine.write_all(&[SOCKS, done, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
        let Ok((name, stream)) = opened else {
            return Ok(());
        };
        let _ = stream.set_nodelay(true);
        pulse.beat();
        let mut first = [0];
        if engine.peek(&mut first).await? == 0 {
            return Ok(());
        }
        // Other ports carry both kinds, and only the first byte tells them apart.
        if first[0] != TLS && !plain {
            shared.refuse(&name, Failure::NoSecureConnection);
            return Ok(());
        }
        let pulse = pulse.clone();
        let mut remote = Watched { stream, pulse };
        pass(&mut engine, &mut remote).await
    }

    /// Checks the password before anything else and returns the name and the port that the engine asks for.
    async fn greet(engine: &mut TcpStream, key: &str) -> io::Result<(String, u16)> {
        async fn text(engine: &mut TcpStream) -> io::Result<String> {
            let mut text = vec![0; engine.read_u8().await?.into()];
            engine.read_exact(&mut text).await?;
            String::from_utf8(text).map_err(|_| ErrorKind::InvalidData.into())
        }
        let refused = || io::Error::from(ErrorKind::PermissionDenied);
        let mut ways = [0; 2];
        engine.read_exact(&mut ways).await?;
        let mut offered = vec![0; ways[1].into()];
        engine.read_exact(&mut offered).await?;
        if !offered.contains(&PASSWORD) {
            engine.write_all(&[SOCKS, 0xff]).await?;
            return Err(refused());
        }
        engine.write_all(&[SOCKS, PASSWORD]).await?;
        let version = engine.read_u8().await?;
        let (user, password) = (text(engine).await?, text(engine).await?);
        if version != 1 || user != "tab" || authorization(&password) != key {
            engine.write_all(&[1, 1]).await?;
            return Err(refused());
        }
        engine.write_all(&[1, 0]).await?;
        let mut wish = [0; 4];
        engine.read_exact(&mut wish).await?;
        let name = match wish {
            [SOCKS, 1, 0, 1] => Ipv4Addr::from(engine.read_u32().await?).to_string(),
            [SOCKS, 1, 0, 3] => text(engine).await?,
            [SOCKS, 1, 0, 4] => format!("[{}]", Ipv6Addr::from(engine.read_u128().await?)),
            _ => return Err(refused()),
        };
        Ok((name, engine.read_u16().await?))
    }

    /// One request for each connection of the engine, so that no answer can end up at another host.
    async fn exchange<F, D>(stream: TcpStream, shared: &Shared, pulse: &Arc<Pulse>, dial: F)
    where
        F: Fn(String, u16) -> D,
        D: Future<Output = Result<TcpStream, Failure>>,
    {
        let _ = stream.set_nodelay(true);
        let tunnel = Mutex::new(None);
        let driver = Mutex::new(JoinSet::new());
        let service = service_fn(|mut request: Request<Incoming>| {
            let (dial, tunnel, driver) = (&dial, &tunnel, &driver);
            async move {
                let target = match destination(&request, &shared.key) {
                    Ok(target) if target.tunnel || shared.unencrypted.load(Relaxed) => target,
                    Ok(target) => return Ok(empty(shared.refuse(&target.name, Failure::NoSecureConnection))),
                    Err(Denied::Host(name, reason)) => return Ok(empty(shared.refuse(&name, reason))),
                    Err(Denied::Malformed) => return Ok(empty(StatusCode::FORBIDDEN)),
                    Err(Denied::Password) => return Ok(empty(StatusCode::PROXY_AUTHENTICATION_REQUIRED)),
                };
                let remote = match shared.open(&target, pulse, dial).await {
                    Ok(stream) => {
                        let _ = stream.set_nodelay(true);
                        pulse.beat();
                        Watched {
                            stream,
                            pulse: pulse.clone(),
                        }
                    }
                    Err(status) => return Ok(empty(status)),
                };
                if target.tunnel {
                    *lock(tunnel) = Some((hyper::upgrade::on(&mut request), remote));
                    return Ok(empty(StatusCode::OK));
                }
                let answer = forward(request, remote, driver).await;
                Ok::<_, Infallible>(answer.unwrap_or_else(|| empty(shared.refuse(&target.name, Failure::Other))))
            }
        });
        let accepted = http1::Builder::new()
            .keep_alive(false)
            .auto_date_header(false)
            .max_buf_size(HEAD_BYTES)
            .timer(TokioTimer::new())
            .header_read_timeout(HANDSHAKE)
            .serve_connection(TokioIo::new(stream), service)
            .with_upgrades()
            .await;
        let opened = lock(&tunnel).take();
        if let (Ok(()), Some((upgrade, mut remote))) = (accepted, opened) {
            if let Ok(client) = upgrade.await {
                // Forward only the upgraded stream. The CONNECT headers, including
                // the guard's own credentials, never reach the destination.
                let mut client = TokioIo::new(client);
                let _ = pass(&mut client, &mut remote).await;
            }
        }
    }

    /// Passes one unencrypted request on, over a connection that serves nothing else.
    async fn forward(mut request: Request<Incoming>, remote: Watched, driver: &Mutex<JoinSet<()>>) -> Option<Reply> {
        let host = HeaderValue::from_str(request.uri().authority()?.as_str()).ok()?;
        let path = request.uri().path_and_query().cloned();
        *request.uri_mut() = Uri::from(path.unwrap_or(PathAndQuery::from_static("/")));
        *request.version_mut() = Version::HTTP_11;
        let headers = request.headers_mut();
        drop_hops(headers);
        headers.remove(header::EXPECT);
        headers.insert(header::HOST, host);
        headers.insert(header::CONNECTION, HeaderValue::from_static("close"));
        let (mut sender, connection) = client::Builder::new()
            .max_buf_size(HEAD_BYTES)
            .handshake(TokioIo::new(remote))
            .await
            .ok()?;
        lock(driver).spawn(async move {
            let _ = connection.await;
        });
        let mut response = sender.send_request(request).await.ok()?;
        // A website that asks for the password of a proxy would be asking for the guard's.
        if matches!(
            response.status(),
            StatusCode::PROXY_AUTHENTICATION_REQUIRED | StatusCode::SWITCHING_PROTOCOLS
        ) {
            return None;
        }
        drop_hops(response.headers_mut());
        Some(response.map(Either::Left))
    }

    /// Removes what belongs to one connection only, and with it the password of the guard.
    fn drop_hops(headers: &mut HeaderMap) {
        let named: Vec<HeaderName> = headers
            .get_all(header::CONNECTION)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(','))
            .filter_map(|name| name.trim().parse().ok())
            .collect();
        for name in named {
            headers.remove(name);
        }
        for name in [
            "connection",
            "keep-alive",
            "proxy-connection",
            "proxy-authorization",
            "proxy-authenticate",
            "proxy-authentication-info",
            "te",
            "trailer",
            "transfer-encoding",
            "upgrade",
        ] {
            headers.remove(name);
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
            let target = |port| {
                Ok(Target {
                    name: "docs.example.org".into(),
                    port,
                    tunnel: true,
                })
            };
            assert_eq!(
                destination(&request(valid, "docs.example.org"), "Basic valid"),
                target(443)
            );
            let other = "docs.example.org:8443";
            assert_eq!(destination(&request(other, other), "Basic valid"), target(8443));
            for blocked in [
                "https://docs.example.org:443/",
                "docs.example.org:0",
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
            let proxy = PublicProxy::listen(|_, _| async { Err(Failure::Other) }).unwrap();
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

        /// Signs in the way WebKitGTK does and returns the answers to the password and to the wish.
        fn socks(proxy: &PublicProxy, password: &str, name: &str, port: u16) -> (Socket, [u8; 2], Option<u8>) {
            let mut client = Socket::connect_timeout(&proxy.address, WAIT).unwrap();
            client.set_read_timeout(Some(WAIT)).unwrap();
            client.write_all(&[5, 2, 0, 2]).unwrap();
            let mut answer = [0; 2];
            client.read_exact(&mut answer).unwrap();
            assert_eq!(answer, [5, 2], "never without a password");
            let text = |text: &str| [&[text.len() as u8], text.as_bytes()].concat();
            client
                .write_all(&[vec![1], text("tab"), text(password)].concat())
                .unwrap();
            client.read_exact(&mut answer).unwrap();
            if answer != [1, 0] {
                return (client, answer, None);
            }
            client
                .write_all(&[vec![5, 1, 0, 3], text(name), port.to_be_bytes().to_vec()].concat())
                .unwrap();
            let mut reply = [0; 10];
            client.read_exact(&mut reply).unwrap();
            (client, answer, Some(reply[1]))
        }

        #[test]
        fn socks_opens_only_encrypted_connections_to_websites_for_the_right_password() {
            let sink = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            let addr = sink.local_addr().unwrap();
            let proxy = PublicProxy::listen(move |name, port| async move {
                assert_eq!((name.as_str(), port), ("docs.example.org", 443), "dialled");
                TcpStream::connect(addr).await.map_err(|_| Failure::Other)
            })
            .unwrap();
            let password = proxy.password.clone();
            assert_eq!(socks(&proxy, "wrong", "docs.example.org", 443).1, [1, 1]);
            for (name, port) in [
                ("127.0.0.1", 443),
                ("localhost", 443),
                ("docs.example.org", 0),
                ("docs.example.org", 80),
                ("user@docs.example.org", 443),
            ] {
                let (mut client, _, reply) = socks(&proxy, &password, name, port);
                assert_eq!(reply, Some(NOT_ALLOWED), "{name}:{port}");
                assert_eq!(client.read(&mut [0]).unwrap(), 0);
            }
            for (sent, passes) in [([TLS, 3, 1, 0], true), (*b"GET ", false)] {
                let (mut client, _, reply) = socks(&proxy, &password, "docs.example.org", 443);
                assert_eq!(reply, Some(0));
                let (upstream, _) = sink.accept().unwrap();
                upstream.set_read_timeout(Some(WAIT)).unwrap();
                client.write_all(&sent).unwrap();
                let mut bytes = Vec::new();
                upstream.take(4).read_to_end(&mut bytes).unwrap();
                assert_eq!(bytes, if passes { &sent[..] } else { &[] });
                if !passes {
                    let url = "https://docs.example.org/".parse().unwrap();
                    assert_eq!(proxy.failure(&url), Some(Failure::NoSecureConnection));
                }
            }
        }

        #[test]
        fn a_long_answer_arrives_complete_and_after_the_engine_has_said_everything() {
            let sink = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            let addr = sink.local_addr().unwrap();
            let proxy =
                PublicProxy::listen(
                    move |_, _| async move { TcpStream::connect(addr).await.map_err(|_| Failure::Other) },
                )
                .unwrap();
            let (mut client, _, _) = socks(&proxy, &proxy.password, "docs.example.org", 443);
            client.write_all(&[TLS]).unwrap();
            client.shutdown(std::net::Shutdown::Write).unwrap();
            let sent: Vec<u8> = (0..3 * LONG + 7).map(|n| (n % 251) as u8).collect();
            let answer = sent.clone();
            let website = std::thread::spawn(move || {
                let (mut upstream, _) = sink.accept().unwrap();
                let mut asked = Vec::new();
                upstream.read_to_end(&mut asked).unwrap();
                upstream.write_all(&answer).unwrap();
                asked
            });
            let mut came = Vec::new();
            client.read_to_end(&mut came).unwrap();
            assert!(came == sent, "{} of {} bytes", came.len(), sent.len());
            assert_eq!(website.join().unwrap(), [TLS]);
        }

        #[test]
        fn only_stream_bytes_cross_and_dropping_the_tab_closes_both_ends() {
            // Substitute a local sink for DNS and the approved public peer.
            let sink = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            let addr = sink.local_addr().unwrap();
            let proxy = PublicProxy::listen(move |name, port| async move {
                assert_eq!((name.as_str(), port), ("docs.example.org", 443));
                TcpStream::connect(addr).await.map_err(|_| Failure::Other)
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn even_one_private_dns_answer_blocks_the_entire_request() {
        let good = "1.1.1.1:443".parse::<SocketAddr>().unwrap();
        assert_eq!(destinations([good].into_iter()).unwrap(), [good]);
        assert!(public("2606:4700:4700::1111".parse().unwrap()));
        assert_eq!(destinations(std::iter::empty()), Err(ErrorKind::NotFound));
        assert_eq!(destinations([good; 65].into_iter()), Err(ErrorKind::PermissionDenied));
        for address in [
            "0.0.0.0",
            "127.0.0.1",
            "10.0.0.1",
            "169.254.169.254",
            "172.20.1.1",
            "192.168.1.1",
            "100.64.1.1",
            "198.18.0.1",
            "203.0.113.1",
            "224.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "fe80::1",
            "fd00::1",
            "::ffff:7f00:1",
            "64:ff9b::a00:1",
            "2001:db8::1",
            "2002::1",
        ] {
            let other = SocketAddr::new(address.parse().unwrap(), 443);
            assert_eq!(
                destinations([good, other].into_iter()),
                Err(ErrorKind::PermissionDenied),
                "{address}"
            );
        }
    }
}
