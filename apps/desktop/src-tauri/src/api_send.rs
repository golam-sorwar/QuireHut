//! Desktop-only permission and transport for explicit API Studio requests.
use ff_core::{ApiField, FfError, Result};
use reqwest::{
    header::{HeaderMap, HeaderName, HeaderValue},
    Client, Url,
};
use serde::Deserialize;
use std::{sync::Mutex, time::Duration};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

mod graphql;
#[path = "api_live.rs"]
pub(crate) mod live;
pub(crate) mod oauth;
#[cfg(test)]
mod tests;
mod webhook;

fn invalid() -> FfError {
    FfError::invalid("Check the server address and remove any embedded credentials.")
}
fn denied() -> FfError {
    FfError::invalid("No request sent. Review the destination and permissions in API Studio.")
}
fn transport_error(error: reqwest::Error) -> FfError {
    if error.is_timeout() {
        FfError::invalid("The server did not respond in time. Increase the wait limit or try again.")
    } else {
        FfError::invalid("Could not reach this server. Check the address, proxy and certificates.")
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Intent {
    Send,
    Run,
    SignIn,
    Connect,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Action {
    intent: Intent,
    target: String,
    protected: bool,
    #[serde(default)]
    hosts: Vec<String>,
    #[serde(default)]
    run_id: String,
}

fn target(raw: &str) -> Result<Url> {
    if raw.len() > 16384 || raw.chars().any(|c| c.is_control() || c.is_whitespace() || c == '\\') {
        return Err(invalid());
    }
    let url = Url::parse(raw).map_err(|_| invalid())?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || url.port() == Some(0)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(invalid());
    }
    Ok(url)
}
fn origin(url: &Url) -> String {
    url.origin().ascii_serialization()
}
fn local(url: &Url) -> bool {
    matches!(url.host_str(), Some("localhost" | "[::1]"))
        || url
            .host_str()
            .is_some_and(|s| s.parse::<std::net::Ipv4Addr>().is_ok_and(|ip| ip.is_loopback()))
}
fn shown(url: &Url) -> String {
    let warning = if url.scheme() == "http" && !local(url) {
        " · Not encrypted"
    } else {
        ""
    };
    format!("{}{warning}", origin(url))
}

#[derive(Default)]
struct Access {
    tokens: std::collections::HashMap<String, oauth::Token>,
    enabled: bool,
    transport: Transport,
    epoch: u64,
    approved: Option<(String, Vec<String>, bool)>,
}
impl Access {
    fn review(&self, url: &Url, method: &str, action: &Action) -> Result<String> {
        if !self.enabled && !local(url) || origin(url) != action.target {
            return Err(denied());
        }
        let write = matches!(method, "POST" | "PUT" | "PATCH" | "DELETE");
        let protection = if action.protected && write {
            " in a protected environment"
        } else {
            ""
        };
        if action.intent == Intent::Run {
            if action.run_id.is_empty()
                || action.run_id.len() > 128
                || action.hosts.len() > 128
                || !action.hosts.contains(&action.target)
            {
                return Err(denied());
            }
            let mut list = Vec::new();
            for host in &action.hosts {
                let item = target(host)?;
                if origin(&item) != *host || !self.enabled && !local(&item) {
                    return Err(denied());
                }
                list.push(shown(&item));
            }
            let changes = if action.protected {
                " This protected environment may receive POST, PUT, PATCH or DELETE requests."
            } else {
                ""
            };
            Ok(format!(
                "Run requests on these servers?{changes}\n\n{}",
                list.join("\n")
            ))
        } else {
            Ok(format!("Send {method}{protection} to {}?", shown(url)))
        }
    }
}

#[derive(Default)]
struct Transport {
    proxy: Option<String>,
    authority: Option<Vec<u8>>,
    identity: Option<Vec<u8>>,
}
impl Transport {
    fn client(&self, trusted: bool, timeout: u16) -> Result<Client> {
        if !(1..=300).contains(&timeout) {
            return Err(FfError::invalid("Choose a wait limit of 1 to 300 seconds."));
        }
        self.build(trusted, Some(timeout))
    }
    fn live_client(&self, trusted: bool) -> Result<Client> {
        self.build(trusted, None)
    }
    fn build(&self, trusted: bool, timeout: Option<u16>) -> Result<Client> {
        // The locked desktop graph uses ring as its sole rustls provider.
        #[expect(deprecated, reason = "ring is the provider available in the offline build")]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let mut builder = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .referer(false)
            .connect_timeout(Duration::from_secs(30))
            .retry(reqwest::retry::never());
        if let Some(seconds) = timeout {
            builder = builder.timeout(Duration::from_secs(seconds.into()))
        } else {
            builder = builder.http1_only()
        }
        match self.proxy.as_deref() {
            None | Some("none") => builder = builder.no_proxy(),
            Some("system") => {}
            Some(raw) => {
                let address = target(raw)?;
                if address.path() != "/" || address.query().is_some() {
                    return Err(invalid());
                }
                builder = builder.proxy(reqwest::Proxy::all(address).map_err(transport_error)?);
            }
        }
        if trusted {
            if let Some(pem) = &self.authority {
                let certs = reqwest::Certificate::from_pem_bundle(pem).map_err(transport_error)?;
                if certs.is_empty() {
                    return Err(FfError::invalid("No authority found. Choose a PEM certificate file."));
                }
                builder = builder.tls_certs_merge(certs);
            }
            if let Some(pem) = &self.identity {
                builder = builder.identity(reqwest::Identity::from_pem(pem).map_err(transport_error)?)
            }
        }
        builder.build().map_err(transport_error)
    }
}

struct Chain {
    url: Url,
    steps: Vec<String>,
    trusted: bool,
}
fn redirect_cookies(headers: &HeaderMap, secrets: &mut Vec<String>) {
    for value in headers.get_all("set-cookie") {
        if let Ok(cookie) = value.to_str() {
            if let Some((_, raw)) = cookie.split(';').next().and_then(|field| field.split_once('=')) {
                let value = raw.trim().trim_matches('"');
                if !value.is_empty() && !secrets.iter().any(|s| s == value) {
                    secrets.push(value.to_owned());
                }
            }
        }
    }
}

impl Chain {
    fn new(url: Url) -> Self {
        Self {
            url,
            steps: vec![],
            trusted: true,
        }
    }
    fn follow(&mut self, location: &str, secrets: &[String]) -> Result<()> {
        if self.steps.len() >= 10 {
            return Err(FfError::invalid(
                "Stopped after ten redirects. Check the server address.",
            ));
        }
        if location.len() > 16384 || location.contains('\\') {
            return Err(invalid());
        }
        let url = target(self.url.join(location).map_err(|_| invalid())?.as_str())?;
        // Decode the entire path as one value, including any escaped separators.
        let mut path = url.clone();
        path.set_query(Some(&format!(
            "p={}",
            url.path().replace('+', "%2B").replace('&', "%26")
        )));
        let decoded = path.query_pairs().next().ok_or_else(invalid)?.1;
        if secrets.iter().filter(|s| !s.is_empty()).any(|s| {
            url.as_str().contains(s)
                || decoded.contains(s.as_str())
                || url.query_pairs().any(|(k, v)| k.contains(s) || v.contains(s))
        }) {
            return Err(FfError::invalid(
                "The redirect contains private data. Check the server settings.",
            ));
        }
        self.trusted &= self.url.origin() == url.origin();
        self.steps.push(shown(&url));
        self.url = url;
        Ok(())
    }
}

fn outgoing(fields: &[ApiField], cookies: &str, trusted: bool) -> Result<HeaderMap> {
    let mut headers = HeaderMap::new();
    if !trusted {
        return Ok(headers);
    }
    let bad = || FfError::invalid("Check the request headers and enter any missing secret values.");
    if fields.len() > 256 {
        return Err(bad());
    }
    for field in fields {
        let ApiField::Plain { name, value } = field else {
            return Err(bad());
        };
        let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| bad())?;
        if matches!(
            name.as_str(),
            "host"
                | "connection"
                | "upgrade"
                | "content-length"
                | "transfer-encoding"
                | "te"
                | "trailer"
                | "proxy-authorization"
                | "proxy-connection"
                | "expect"
        ) {
            return Err(bad());
        }
        let mut value = HeaderValue::from_str(value).map_err(|_| bad())?;
        value.set_sensitive(true);
        headers.append(name, value);
    }
    if !cookies.is_empty() && !headers.contains_key("cookie") {
        let mut value = HeaderValue::from_str(cookies).map_err(|_| bad())?;
        value.set_sensitive(true);
        headers.insert("cookie", value);
    }
    Ok(headers)
}

fn redirect_method(status: u16, method: &str, trusted: bool) -> Result<&str> {
    if status == 303 && method != "HEAD" || matches!(status, 301 | 302) && method == "POST" {
        return Ok("GET");
    }
    if !trusted && !matches!(method, "GET" | "HEAD") {
        return Err(FfError::invalid(
            "Stopped a redirect to a different server. Review the address before sending this body.",
        ));
    }
    Ok(method)
}

#[derive(Default)]
pub(crate) struct Session {
    live: live::Hub,
    access: Mutex<Access>,
    prompt: tokio::sync::Mutex<()>,
}
impl Session {
    fn lock(&self) -> std::sync::MutexGuard<'_, Access> {
        self.access.lock().unwrap_or_else(|e| e.into_inner())
    }
    async fn approve(&self, window: &tauri::WebviewWindow, url: &Url, method: &str, action: &Action) -> Result<u64> {
        let _guard = self.prompt.lock().await;
        let (review, epoch) = {
            let state = self.lock();
            let text = state.review(url, method, action)?;
            if action.intent == Intent::Run
                && state.approved.as_ref().is_some_and(|(id, hosts, p)| {
                    id == &action.run_id && hosts == &action.hosts && *p == action.protected
                })
            {
                return Ok(state.epoch);
            }
            (text, state.epoch)
        };
        confirm(window, review).await?;
        let mut state = self.lock();
        if epoch != state.epoch {
            return Err(denied());
        }
        if action.intent == Intent::Run {
            state.approved = Some((action.run_id.clone(), action.hosts.clone(), action.protected));
        }
        Ok(epoch)
    }
}
async fn confirm(window: &tauri::WebviewWindow, message: String) -> Result<()> {
    if window.label() != "main" {
        return Err(denied());
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    window
        .dialog()
        .message(message)
        .title("API Studio")
        .buttons(MessageDialogButtons::OkCancel)
        .show(move |ok| {
            let _ = tx.send(ok);
        });
    if rx.await.unwrap_or(false) {
        Ok(())
    } else {
        Err(denied())
    }
}
#[derive(Deserialize)]
#[serde(tag = "act", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Settings {
    Enable,
    Clear,
    Proxy { address: String },
    Authority,
    Identity,
}

#[tauri::command]
pub(crate) async fn api_settings(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, Session>,
    setting: Settings,
) -> Result<()> {
    if window.label() != "main" {
        return Err(denied());
    }
    if matches!(setting, Settings::Clear) {
        let mut access = state.lock();
        state.live.clear();
        *access = Access {
            epoch: access.epoch.wrapping_add(1),
            ..Default::default()
        };
        return Ok(());
    }
    let _guard = state.prompt.lock().await;
    let epoch = state.lock().epoch;
    match setting {
        Settings::Enable => {
            confirm(&window,"Allow requests to other servers? The selected address, headers, sign-in details, files and body will leave this computer when you send, run, connect or sign in. Permission lasts until this project closes.".into()).await?;
            let mut access = state.lock();
            if access.epoch != epoch {
                return Err(denied());
            }
            access.enabled = true;
        }
        Settings::Proxy { address } => {
            if !matches!(address.as_str(), "system" | "none") {
                let url = target(&address)?;
                if url.path() != "/" || url.query().is_some() {
                    return Err(invalid());
                }
                confirm(
                    &window,
                    format!(
                        "Route requests through {}? The proxy can see destinations and unencrypted data.",
                        shown(&url)
                    ),
                )
                .await?;
            }
            let mut access = state.lock();
            if !access.enabled || access.epoch != epoch {
                return Err(denied());
            }
            access.transport.proxy = Some(address);
            access.approved = None;
        }
        Settings::Authority | Settings::Identity => {
            use std::io::Read;
            let authority = matches!(setting, Settings::Authority);
            let bad =
                || FfError::invalid("Choose a valid PEM file up to 1 MiB. A client certificate needs its private key.");
            let (tx, rx) = tokio::sync::oneshot::channel();
            window
                .dialog()
                .file()
                .add_filter("PEM certificate", &["pem", "crt"])
                .pick_file(move |f| {
                    let _ = tx.send(f);
                });
            let file = rx
                .await
                .ok()
                .flatten()
                .and_then(|f| f.into_path().ok())
                .ok_or_else(denied)?;
            let mut bytes = Vec::new();
            let source = std::fs::File::open(file).map_err(|_| bad())?;
            if !source.metadata().is_ok_and(|m| m.is_file() && m.len() <= 1 << 20) {
                return Err(bad());
            }
            source.take((1 << 20) + 1).read_to_end(&mut bytes).map_err(|_| bad())?;
            if bytes.len() > 1 << 20 {
                return Err(bad());
            }
            let mut access = state.lock();
            if access.epoch != epoch || !access.enabled {
                return Err(denied());
            }
            if authority {
                if reqwest::Certificate::from_pem_bundle(&bytes)
                    .map_err(|_| bad())?
                    .is_empty()
                {
                    return Err(bad());
                }
                access.transport.authority = Some(bytes)
            } else {
                reqwest::Identity::from_pem(&bytes).map_err(|_| bad())?;
                access.transport.identity = Some(bytes)
            }
            access.approved = None;
        }
        Settings::Clear => unreachable!(),
    }
    Ok(())
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Exchange {
    action: Action,
    request: ff_core::ApiRequest,
    source: Option<ff_broker::ApiHistorySource>,
    secrets: Vec<String>,
    uploads: Vec<ff_broker::ApiUpload>,
    environment: String,
    operation: String,
    #[serde(default)]
    omit_session_cookies: bool,
}

impl Exchange {
    fn prepare(&mut self) -> Result<Url> {
        if !matches!(self.action.intent, Intent::Run | Intent::Send)
            || !matches!(
                self.request.method.as_str(),
                "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS"
            )
        {
            return Err(invalid());
        }
        ff_broker::ApiOperation::request_secrets(&self.request.headers, &mut self.secrets)?;
        let mut url = target(&self.request.address)?;
        for item in &self.request.query {
            let ApiField::Plain { name, value } = item else {
                return Err(invalid());
            };
            url.query_pairs_mut().append_pair(name, value);
        }
        if url.as_str().len() > 16384 || self.secrets.iter().any(|s| !s.is_empty() && origin(&url).contains(s)) {
            return Err(invalid());
        }
        Ok(url)
    }
}

#[tauri::command]
pub(crate) async fn api_confirm_local(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, Session>,
    action: Action,
    method: String,
) -> Result<()> {
    let url = target(&action.target)?;
    if !local(&url) || !matches!(method.as_str(), "POST" | "PUT" | "PATCH" | "DELETE") {
        return Err(invalid());
    }
    state.approve(&window, &url, &method, &action).await?;
    Ok(())
}

#[tauri::command]
pub(crate) async fn api_send(
    window: tauri::WebviewWindow,
    app: crate::App<'_>,
    state: tauri::State<'_, Session>,
    mut exchange: Exchange,
) -> Result<serde_json::Value> {
    if window.label() != "main" {
        return Err(denied());
    }
    let url = match exchange.prepare() {
        Ok(url) => url,
        Err(error) => return Ok(serde_json::json!({"failure": error, "outcome": "notSent", "status": null})),
    };
    let mut attempt = app
        .api_attempt(&exchange.request.method, local(&url))
        .with_source(exchange.source);
    let result = send_checked(&window, app.inner(), &state, exchange, url, &mut attempt).await;
    attempt.finish(result)
}

async fn send_checked(
    window: &tauri::WebviewWindow,
    app: &std::sync::Arc<ff_broker::Broker>,
    state: &Session,
    mut exchange: Exchange,
    url: Url,
    attempt: &mut ff_broker::ApiAttempt<'_>,
) -> Result<serde_json::Value> {
    let seconds = exchange.request.timeout.unwrap_or(35);
    let epoch = state
        .approve(window, &url, &exchange.request.method, &exchange.action)
        .await?;
    if let Some(config) = exchange
        .request
        .sign_in
        .as_ref()
        .filter(|s| matches!(s.kind.as_str(), "client" | "pkce"))
    {
        let token = oauth::token(&state.lock(), config, &exchange.environment, &origin(&url))?;
        exchange.request.headers.retain(|f|!matches!(f,ApiField::Plain{name,..}|ApiField::Secret{name} if name.eq_ignore_ascii_case("authorization")));
        exchange.request.headers.push(ApiField::Plain {
            name: "Authorization".into(),
            value: format!("Bearer {token}"),
        });
        exchange.secrets.push(token);
    }
    if local(&url) && url.scheme() == "http" {
        attempt.delegate();
        let app = app.clone();
        let ask = ff_broker::ApiStudioAsk::Send {
            request: Box::new(exchange.request),
            source: exchange.source,
            secrets: exchange.secrets,
            uploads: Some(exchange.uploads),
            environment: Some(exchange.environment),
            operation: Some(exchange.operation),
            omit_session_cookies: Some(exchange.omit_session_cookies),
        };
        let result =
            tauri::async_runtime::spawn_blocking(move || app.run(ff_broker::Command::ApiStudio { ask: Box::new(ask) }))
                .await
                .map_err(|_| FfError::WorkerCrashed)??;
        return match result {
            ff_broker::Reply::Json(value) => Ok(value),
            _ => Err(invalid()),
        };
    }
    let operation = app.api_begin(
        &exchange.operation,
        &exchange.environment,
        exchange.omit_session_cookies,
    )?;
    let request = perform(
        window,
        app,
        (state, epoch),
        &operation,
        exchange,
        Chain::new(url),
        |status| attempt.observe(status),
    );
    let cancelled = async {
        loop {
            if operation.cancelled() || state.lock().epoch != epoch {
                return;
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
    };
    tokio::select! {
        biased;
        _ = cancelled => Err(FfError::Cancelled),
        reply = tokio::time::timeout(Duration::from_secs(seconds.into()), request) => {
            reply.unwrap_or_else(|_| Err(FfError::invalid("The request timed out. Check the wait limit.")))
        },
    }
}

fn streaming(body: ff_broker::ApiBody) -> reqwest::Body {
    let stream = futures_util::stream::try_unfold(body, |mut reader| async move {
        tokio::task::spawn_blocking(move || {
            use std::io::Read;
            let mut bytes = vec![0; 64 << 10];
            let n = reader.read(&mut bytes)?;
            bytes.truncate(n);
            Ok::<_, std::io::Error>((n != 0).then_some((bytes, reader)))
        })
        .await
        .map_err(std::io::Error::other)?
    });
    reqwest::Body::wrap_stream(stream)
}

async fn perform(
    window: &tauri::WebviewWindow,
    broker: &ff_broker::Broker,
    (session, epoch): (&Session, u64),
    op: &ff_broker::ApiOperation,
    mut exchange: Exchange,
    mut chain: Chain,
    mut observe: impl FnMut(Option<u16>),
) -> Result<serde_json::Value> {
    use std::io::Write;
    let start = std::time::Instant::now();
    let r = &exchange.request;
    let mut method = r.method.as_str();
    let mut secrets = std::mem::take(&mut exchange.secrets);
    for field in r.headers.iter().chain(&r.query) {
        if let ApiField::Plain { name, value } = field {
            let name = name.to_ascii_lowercase();
            if ["authorization", "cookie", "token", "key", "password", "secret"]
                .iter()
                .any(|key| name.contains(key))
            {
                secrets.push(value.clone());
                if let Some((_, key)) = value.split_once(' ') {
                    secrets.push(key.into())
                }
            }
        }
    }
    loop {
        let server = origin(&chain.url);
        let path = chain.url.path();
        let client = {
            let state = session.lock();
            if state.epoch != epoch || !state.enabled && !local(&chain.url) || op.cancelled() {
                return Err(FfError::Cancelled);
            }
            if local(&chain.url) {
                Transport::default().client(false, r.timeout.unwrap_or(35))?
            } else {
                state.transport.client(chain.trusted, r.timeout.unwrap_or(35))?
            }
        };
        let cookies = if chain.trusted {
            op.cookie_header(&server, path, Some(&mut secrets))
        } else {
            String::new()
        };
        let mut headers = outgoing(&r.headers, &cookies, chain.trusted)?;
        let mut send = client.request(
            reqwest::Method::from_bytes(method.as_bytes()).map_err(|_| invalid())?,
            chain.url.clone(),
        );
        if chain.trusted && !matches!(method, "GET" | "HEAD") {
            let body = broker.api_body(r, &exchange.uploads)?;
            if let Some(mime) = &body.content_type {
                if r.format == "multipart" || !headers.contains_key("content-type") {
                    headers.insert("content-type", HeaderValue::from_str(mime).map_err(|_| invalid())?);
                }
            }
            send = send.header("content-length", body.length).body(streaming(body));
        }
        observe(None);
        // Permission or cancellation can change while the private history file is being saved.
        if op.cancelled() || session.lock().epoch != epoch {
            return Err(FfError::Cancelled);
        }
        let mut answer = send.headers(headers).send().await.map_err(transport_error)?;
        let status = answer.status().as_u16();
        observe(Some(status));
        let fields: Vec<_> = answer
            .headers()
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_str().unwrap_or("").to_string()))
            .collect();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if let Some(next) = answer.headers().get("location") {
                if chain.trusted {
                    op.capture(&server, path, &fields, &secrets)?;
                }
                redirect_cookies(answer.headers(), &mut secrets);
                chain.follow(next.to_str().map_err(|_| invalid())?, &secrets)?;
                method = redirect_method(status, method, chain.trusted)?;
                if !local(&chain.url) && !session.lock().enabled {
                    return Err(denied());
                }
                if exchange.action.intent == Intent::Run && !exchange.action.hosts.contains(&origin(&chain.url)) {
                    return Err(FfError::invalid("The redirect points outside the approved server list. Review the project before running it again."));
                }
                if server != origin(&chain.url) {
                    confirm(
                        window,
                        format!(
                            "Redirect to {}? Sign-in data, cookies and request headers will be left out.",
                            shown(&chain.url)
                        ),
                    )
                    .await?;
                }
                continue;
            }
        }
        let mut sink = op.sink(&server, path, fields, &secrets)?;
        while let Some(bytes) = answer.chunk().await.map_err(transport_error)? {
            if op.cancelled() {
                return Err(FfError::Cancelled);
            }
            sink.write_all(&bytes).map_err(|_| {
                FfError::invalid("Could not save this response. Check free space and keep the answer under 100 MiB.")
            })?;
        }
        let mut result = sink.finish(status, start.elapsed())?;
        result["redirects"] = serde_json::json!(chain.steps);
        return Ok(result);
    }
}
/// Asks for a WebSocket. The key comes back changed in the answer of a server that knows them.
fn upgrade(request: reqwest::RequestBuilder, graphql: bool) -> Result<(reqwest::RequestBuilder, String)> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let mut nonce = [0; 16];
    getrandom::fill(&mut nonce).map_err(|_| invalid())?;
    let key = STANDARD.encode(nonce);
    let mut request = request
        .header("connection", "Upgrade")
        .header("upgrade", "websocket")
        .header("sec-websocket-version", "13")
        .header("sec-websocket-key", &key);
    if graphql {
        request = request.header("sec-websocket-protocol", graphql::PROTOCOL);
    }
    Ok((request, key))
}
async fn open_live(
    window: &tauri::WebviewWindow,
    state: &Session,
    address: Url,
    headers: Vec<ApiField>,
    mut secrets: Vec<String>,
    protected: bool,
    protocol: &str,
) -> Result<(reqwest::Response, String, u64)> {
    if secrets.iter().any(|s| !s.is_empty() && origin(&address).contains(s)) {
        return Err(invalid());
    }
    let mut chain = Chain::new(address);
    let mut key = String::new();
    let initial = state.lock().epoch;
    loop {
        // The subscription and its variables were written for the first server.
        if protocol == "graphql" && !chain.trusted {
            return Err(FfError::invalid(
                "Stopped a redirect to a different server. Review the address before subscribing there.",
            ));
        }
        let action = Action {
            intent: Intent::Connect,
            target: origin(&chain.url),
            protected,
            hosts: vec![],
            run_id: String::new(),
        };
        let epoch = state.approve(window, &chain.url, "GET", &action).await?;
        if epoch != initial {
            return Err(denied());
        }
        let client = if local(&chain.url) {
            Transport::default().live_client(false)?
        } else {
            state.lock().transport.live_client(chain.trusted)?
        };
        let mut send = client
            .get(chain.url.clone())
            .headers(outgoing(&headers, "", chain.trusted)?);
        if protocol == "sse" {
            send = send.header("accept", "text/event-stream")
        } else {
            (send, key) = upgrade(send, protocol == "graphql")?;
        }
        let answer = tokio::time::timeout(Duration::from_secs(30), send.send())
            .await
            .map_err(|_| FfError::invalid("The server did not connect. Check the address."))?
            .map_err(transport_error)?;
        if matches!(answer.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
            let next = answer
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .ok_or_else(invalid)?;
            redirect_cookies(answer.headers(), &mut secrets);
            chain.follow(next, &secrets)?;
            continue;
        }
        return Ok((answer, key, epoch));
    }
}
