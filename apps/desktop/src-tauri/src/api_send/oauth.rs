//! Only the system browser and the token endpoint see the authorization code.
//! Tokens never cross the desktop bridge.
use super::live::{local_request, serve_local, Endpoint};
use super::{confirm, denied, invalid, local, origin, shown, target, transport_error, Access, Session};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use ff_core::{ApiSignIn, FfError, Result};
use reqwest::{Client, Url};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};
use tauri_plugin_opener::OpenerExt;

pub(super) struct Token {
    value: String,
    expires: Option<Instant>,
}
fn failed() -> FfError {
    FfError::invalid("Sign-in did not finish. Check the client settings and try again.")
}
pub(super) fn random() -> Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| failed())?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn returned(path: &str, state: &str) -> Result<String> {
    if !path.starts_with("/return?") {
        return Err(failed());
    }
    let url = Url::parse(&format!("http://127.0.0.1{path}")).map_err(|_| failed())?;
    let mut nonce = None;
    let mut code = None;
    for (name, value) in url.query_pairs() {
        match name.as_ref() {
            "state" if nonce.is_none() => nonce = Some(value),
            "code" if code.is_none() => code = Some(value.into_owned()),
            "error" | "state" | "code" => return Err(failed()),
            _ => {}
        }
    }
    if nonce.as_deref() != Some(state) {
        return Err(failed());
    }
    code.filter(|s| !s.is_empty()).ok_or_else(failed)
}

async fn callback(listener: tokio::net::TcpListener, state: &str) -> Result<String> {
    use tokio::io::AsyncWriteExt;
    serve_local(listener, Duration::from_secs(3), |mut socket| async move {
        let code = local_request(&mut socket, Endpoint::SignIn)
            .await
            .and_then(|(_, path, ..)| returned(&path, state));
        let (status, message) = if code.is_ok() {
            ("200 OK", "Return to QuireHut to finish signing in.")
        } else {
            ("400 Bad Request", "No sign-in was accepted. Return to QuireHut.")
        };
        let reply = format!("HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{message}");
        let _ = socket.write_all(reply.as_bytes()).await;
        code.ok()
    })
    .await
    .map_err(|_| failed())
}

fn key(config: &ApiSignIn, environment: &str, resource: &str) -> Result<String> {
    if config.slot.is_empty() || config.slot.len() > 128 {
        return Err(failed());
    }
    serde_json::to_string(&(config, environment, resource)).map_err(|_| failed())
}
pub(super) fn token(state: &Access, config: &ApiSignIn, environment: &str, resource: &str) -> Result<String> {
    let key = key(config, environment, resource)?;
    state
        .tokens
        .get(&key)
        .filter(|v| v.expires.is_none_or(|end| end > Instant::now()))
        .map(|t| t.value.clone())
        .ok_or_else(|| FfError::invalid("There is no active token for this server. Sign in again."))
}
async fn exchange(client: &Client, url: Url, form: String) -> Result<Token> {
    let mut reply = client
        .post(url)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(form)
        .send()
        .await
        .map_err(transport_error)?;
    if !reply.status().is_success() {
        return Err(failed());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = reply.chunk().await.map_err(transport_error)? {
        if chunk.len() + bytes.len() > 1 << 20 {
            return Err(failed());
        }
        bytes.extend_from_slice(&chunk);
    }
    #[derive(serde::Deserialize)]
    struct Response {
        access_token: String,
        token_type: String,
        expires_in: Option<u64>,
    }
    let r: Response = serde_json::from_slice(&bytes).map_err(|_| failed())?;
    if !r.token_type.eq_ignore_ascii_case("bearer")
        || r.access_token.is_empty()
        || r.access_token.len() > 16384
        || !r.access_token.bytes().all(|b| b.is_ascii_graphic())
    {
        return Err(failed());
    }
    Ok(Token {
        value: r.access_token,
        expires: r
            .expires_in
            .map(|n| Instant::now() + Duration::from_secs(n.min(86400 * 365))),
    })
}

#[tauri::command]
pub(crate) async fn api_sign_in(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, Session>,
    config: ApiSignIn,
    secret: String,
    environment: String,
    resource: String,
) -> Result<()> {
    if window.label() != "main" || !matches!(config.kind.as_str(), "client" | "pkce") {
        return Err(denied());
    }
    let recipient = target(&resource)?;
    let token_url = target(config.token_url.as_deref().ok_or_else(failed)?)?;
    let client_id = config
        .client_id
        .as_deref()
        .filter(|v| !v.is_empty())
        .ok_or_else(failed)?;
    let slot = key(&config, &environment, &origin(&recipient))?;
    let mut auth = if config.kind == "pkce" {
        Some(target(config.authorize_url.as_deref().ok_or_else(failed)?)?)
    } else {
        None
    };
    let mut endpoints = vec![&recipient, &token_url];
    endpoints.extend(auth.iter());
    let _guard = state.prompt.lock().await;
    let epoch = {
        let access = state.lock();
        if endpoints
            .iter()
            .any(|u| (!access.enabled && !local(u)) || u.query().is_some())
        {
            return Err(denied());
        }
        access.epoch
    };
    let names = endpoints.iter().map(|u| shown(u)).collect::<Vec<_>>().join("\n");
    confirm(
        &window,
        format!(
            "Sign in for {}? Sign-in will use these servers.\n\n{names}",
            shown(&recipient)
        ),
    )
    .await?;
    let mut params = vec![("client_id", client_id.to_owned())];
    if let Some(url) = auth.as_mut() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|_| failed())?;
        let redirect = format!("http://{}/return", listener.local_addr().map_err(|_| failed())?);
        let verifier = random()?;
        let nonce = random()?;
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        url.query_pairs_mut().extend_pairs([
            ("response_type", "code"),
            ("client_id", client_id),
            ("redirect_uri", &redirect),
            ("state", &nonce),
            ("code_challenge_method", "S256"),
            ("code_challenge", &challenge),
            ("scope", config.scope.as_deref().unwrap_or_default()),
        ]);
        if state.lock().epoch != epoch {
            return Err(denied());
        }
        window
            .opener()
            .open_url(url.to_string(), None::<&str>)
            .map_err(|_| failed())?;
        let code = tokio::time::timeout(Duration::from_secs(120), callback(listener, &nonce))
            .await
            .map_err(|_| failed())??;
        params.extend([
            ("grant_type", "authorization_code".into()),
            ("code", code),
            ("redirect_uri", redirect),
            ("code_verifier", verifier),
        ]);
    } else {
        if secret.is_empty() {
            return Err(failed());
        }
        params.extend([
            ("grant_type", "client_credentials".into()),
            ("scope", config.scope.unwrap_or_default()),
        ]);
    }
    if !secret.is_empty() {
        params.push(("client_secret", secret))
    }
    let mut form = Url::parse("http://127.0.0.1").map_err(|_| invalid())?;
    form.query_pairs_mut().extend_pairs(params);
    let client = {
        let access = state.lock();
        if access.epoch != epoch {
            return Err(denied());
        }
        if local(&token_url) {
            super::Transport::default().client(false, 35)?
        } else {
            access.transport.client(true, 35)?
        }
    };
    let token = exchange(&client, token_url, form.query().unwrap_or("").into()).await?;
    let mut access = state.lock();
    if access.epoch != epoch {
        return Err(denied());
    }
    access.tokens.insert(slot, token);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_browser_return_checks_state_and_rejects_repeated_fields() {
        assert_eq!(returned("/return?state=nonce&code=sample", "nonce").unwrap(), "sample");
        for url in [
            "/return?state=wrong&code=a",
            "/return?code=a",
            "/return?state=nonce&code=",
            "/return?state=nonce&code=a&code=b",
            "/return?state=nonce&%73tate=nonce&code=a",
            "/return?state=nonce&code=a&error=denied",
            "/return/?state=nonce&code=a",
        ] {
            assert!(returned(url, "nonce").is_err())
        }
    }
    #[tokio::test]
    async fn idle_or_invalid_clients_do_not_consume_the_browser_return() {
        use super::super::tests::local_reply;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let sign_in = tokio::spawn(callback(listener, "nonce"));
        let _idle = tokio::net::TcpStream::connect(address).await.unwrap();
        let path = "/return?state=nonce&code=sample";
        let host = format!("Host: {address}");
        for request in [
            format!("GET {path} HTTP/1.1\r\n\r\n"),
            format!("GET {path} HTTP/1.1\r\nHost: example.invalid\r\n\r\n"),
            format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:0\r\n\r\n"),
            format!("GET {path} HTTP/1.1\r\n{host}\r\n{host}\r\n\r\n"),
            format!("GET {path} HTTP/1.1\r\n{host}\r\n"),
            format!("POST {path} HTTP/1.1\r\n{host}\r\n\r\n"),
            format!("GET {path}#extra HTTP/1.1\r\n{host}\r\n\r\n"),
            format!("GET /other{path} HTTP/1.1\r\n{host}\r\n\r\n"),
            format!("GET /return?state=wrong&code=sample HTTP/1.1\r\n{host}\r\n\r\n"),
        ] {
            let reply = local_reply(address, &request).await;
            assert!(reply.starts_with("HTTP/1.1 400"));
            assert!(!reply.contains("nonce") && !reply.contains("sample"));
        }
        let request = format!("GET {path} HTTP/1.1\r\n{host}\r\nSec-Fetch-Site: cross-site\r\nSec-Fetch-Mode: navigate\r\nReferer: https://example.invalid/\r\n\r\n");
        let reply = local_reply(address, &request).await;
        assert!(reply.starts_with("HTTP/1.1 200"));
        assert!(!reply.contains("nonce") && !reply.contains("sample"));
        assert_eq!(sign_in.await.unwrap().unwrap(), "sample");
    }
    #[test]
    fn tokens_are_bound_to_environment_resource_and_slot() {
        let mut state = Access::default();
        let config:ApiSignIn=serde_json::from_value(serde_json::json!({"kind":"pkce","slot":"session","clientId":"college","tokenUrl":"https://auth.invalid/token"})).unwrap();
        let key = key(&config, "campus", "https://api.invalid").unwrap();
        state.tokens.insert(
            key,
            Token {
                value: "sample".into(),
                expires: None,
            },
        );
        assert_eq!(
            token(&state, &config, "campus", "https://api.invalid").unwrap(),
            "sample"
        );
        assert!(token(&state, &config, "other", "https://api.invalid").is_err());
        assert!(token(&state, &config, "campus", "https://other.invalid").is_err());
    }
    #[tokio::test]
    async fn oauth_exchanges_on_loopback_only_and_rejects_a_redirect() {
        use std::io::{Read, Write};
        for (status, ok) in [("200 OK", true), ("302 Found", false)] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            let server = std::thread::spawn(move || {
                let (mut socket, _) = listener.accept().unwrap();
                let mut input = [0; 1024];
                let n = socket.read(&mut input).unwrap();
                assert!(String::from_utf8_lossy(&input[..n]).starts_with("POST /token HTTP/1.1"));
                let body = r#"{"access_token":"synthetic","token_type":"Bearer","expires_in":300}"#;
                write!(socket,"HTTP/1.1 {status}\r\nLocation: /other\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
            });
            let client = super::super::Transport::default().client(false, 4).unwrap();
            let result = exchange(
                &client,
                target(&format!("http://{address}/token")).unwrap(),
                "grant_type=client_credentials".into(),
            )
            .await;
            assert_eq!(result.is_ok(), ok);
            if let Ok(result) = result {
                assert_eq!(result.value, "synthetic");
                assert!(result.expires.is_some())
            }
            server.join().unwrap();
        }
    }
}
