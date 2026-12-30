use super::*;
use std::net::TcpListener;

pub(super) async fn local_reply(address: std::net::SocketAddr, request: &str) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut client = tokio::net::TcpStream::connect(address).await.unwrap();
    client.write_all(request.as_bytes()).await.unwrap();
    client.shutdown().await.unwrap();
    let mut reply = String::new();
    tokio::time::timeout(Duration::from_secs(2), client.read_to_string(&mut reply))
        .await
        .unwrap()
        .unwrap();
    reply
}

fn send() -> Action {
    serde_json::from_value(
        serde_json::json!({"intent":"send","target":"https://api.example.invalid","protected":false}),
    )
    .unwrap()
}

#[test]
fn no_permission_no_connection_and_no_implicit_actions() {
    let session = Access::default();
    let url = target("https://api.example.invalid/data").unwrap();
    assert!(session.review(&url, "GET", &send()).is_err());
    for intent in ["start", "type", "import", "open", "background", "history"] {
        assert!(serde_json::from_value::<Action>(
            serde_json::json!({"intent":intent,"target":"https://api.example.invalid","protected":false})
        )
        .is_err());
    }
}

#[test]
fn visible_target_must_match_and_never_contains_keys_or_paths() {
    let session = Access {
        enabled: true,
        ..Default::default()
    };
    let url = target("https://api.example.invalid/hidden?secret=synthetic").unwrap();
    let warning = session.review(&url, "GET", &send()).unwrap();
    assert!(warning.contains("api.example.invalid"));
    assert!(!warning.contains("synthetic") && !warning.contains("hidden"));
    assert!(session
        .review(&target("https://another.invalid/").unwrap(), "GET", &send())
        .is_err());
    for bad in [
        "https://name:key@example.invalid",
        "file:///tmp/x",
        "https://example.invalid/#secret",
        "http://127.0.0.1\\@outside.invalid",
    ] {
        assert!(target(bad).is_err())
    }
}

#[test]
fn all_run_hosts_are_shown_before_the_first_request() {
    let access = Access {
        enabled: true,
        ..Default::default()
    };
    let mut action = send();
    action.intent = Intent::Run;
    let url = target("https://api.example.invalid").unwrap();
    assert!(access.review(&url, "GET", &action).is_err());
    action.hosts = vec![
        "https://api.example.invalid".into(),
        "http://second.invalid:8090".into(),
    ];
    action.run_id = "a".into();
    let text = access.review(&url, "GET", &action).unwrap();
    for label in ["api.example.invalid", "second.invalid:8090", "Not encrypted"] {
        assert!(text.contains(label))
    }
    action.hosts.remove(0);
    assert!(access.review(&url, "GET", &action).is_err());
}

#[test]
fn http_and_protected_writes_require_a_warning() {
    let access = Access {
        enabled: true,
        ..Default::default()
    };
    let mut action = send();
    action.target = "http://api.example.invalid".into();
    action.protected = true;
    let url = target(&action.target).unwrap();
    for method in ["POST", "PUT", "PATCH", "DELETE"] {
        let warning = access.review(&url, method, &action).unwrap();
        assert!(warning.contains("Not encrypted") && warning.contains("protected") && warning.contains(method));
    }
    assert!(!access.review(&url, "GET", &action).unwrap().contains("protected"));
}

#[test]
fn every_redirect_is_listed_and_a_boundary_change_drops_credentials_permanently() {
    let from = target("https://example.invalid/orders").unwrap();
    for next in [
        "https://other.invalid/",
        "http://example.invalid/",
        "https://example.invalid:8443/",
    ] {
        let mut chain = Chain::new(from.clone());
        chain.follow(next, &[]).unwrap();
        assert!(!chain.trusted);
        chain.follow(from.as_str(), &[]).unwrap();
        assert!(!chain.trusted);
        assert_eq!(chain.steps.len(), 2);
    }
    let mut chain = Chain::new(from);
    for _ in 0..10 {
        chain.follow("/other", &[]).unwrap()
    }
    assert!(chain.trusted);
    assert!(chain.follow("/eleven", &[]).is_err());
    assert_eq!(chain.steps.len(), 10);
    let mut secrets = Vec::new();
    let mut headers = HeaderMap::new();
    headers.insert("set-cookie", HeaderValue::from_static("session=sensitive123; Path=/"));
    redirect_cookies(&headers, &mut secrets);
    let mut next = Chain::new(target("https://example.invalid").unwrap());
    assert!(next.follow("https://other.invalid/%73ensitive123", &secrets).is_err());
    assert!(next.follow("/safe?key=sensitive123", &secrets).is_err());
    let mut chain = Chain::new(target("https://example.invalid").unwrap());
    assert!(chain
        .follow("https://other.invalid/?token=S%45CRET", &["SECRET".into()])
        .is_err());
}

#[test]
fn a_redirect_cannot_forward_an_explicit_header_credential_even_without_page_secrets() {
    let mut exchange: Exchange = serde_json::from_value(serde_json::json!({
        "action":{"intent":"send","target":"https://api.example.invalid","protected":false},
        "request":{
            "name":"Orders", "address":"https://api.example.invalid/orders", "method":"GET",
            "query":[], "body":"", "format":"text", "headers":[
                {"kind":"plain", "name":"Cookie", "value":"first=value; second=synthetic-cookie"},
                {"kind":"plain", "name":"Authorization", "value":"Bearer synthetic-token"}
            ]
        },
        "secrets":[], "uploads":[], "environment":"local", "operation":"one"
    }))
    .unwrap();
    let mut chain = Chain::new(exchange.prepare().unwrap());
    for path in ["/synthetic%2Dcookie", "?id=synthetic-token"] {
        let location = format!("https://other.invalid/{path}");
        assert!(chain.follow(&location, &exchange.secrets).is_err());
    }
    assert!(chain.steps.is_empty());
    chain.follow("https://other.invalid/item", &exchange.secrets).unwrap();
}

#[test]
fn untrusted_redirect_gets_no_headers_cookies_or_request_body() {
    let headers = vec![
        ApiField::Plain {
            name: "X-Custom".into(),
            value: "synthetic".into(),
        },
        ApiField::Plain {
            name: "Authorization".into(),
            value: "Bearer synthetic".into(),
        },
    ];
    assert!(outgoing(&headers, "a=synthetic", false).unwrap().is_empty());
    assert_eq!(outgoing(&headers, "a=synthetic", true).unwrap().len(), 3);
    assert!(redirect_method(307, "POST", false).is_err());
    assert_eq!(redirect_method(303, "POST", false).unwrap(), "GET");
}

#[tokio::test]
async fn tls_is_required_and_no_transport_error_contains_a_secret() {
    use std::io::{Read, Write};
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut input = [0; 512];
        let _ = socket.read(&mut input);
        let _ = socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
    });
    let client = Transport::default().client(false, 3).unwrap();
    let error = client
        .get(format!("https://{address}/?value=synthetic"))
        .send()
        .await
        .unwrap_err();
    assert!(!transport_error(error).to_string().contains("synthetic"));
    server.join().unwrap();
    assert!(Transport {
        authority: Some(b"not a certificate".to_vec()),
        ..Default::default()
    }
    .client(true, 3)
    .is_err());
}
#[tokio::test]
async fn the_transport_never_follows_a_redirect_before_review() {
    use std::io::{Read, Write};
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let destination = TcpListener::bind("127.0.0.1:0").unwrap();
    let other = destination.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut input = [0; 512];
        let _ = socket.read(&mut input);
        write!(
            socket,
            "HTTP/1.1 302 Found\r\nLocation: http://{other}/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
    });
    let client = Transport::default().client(false, 3).unwrap();
    let response = client.get(format!("http://{address}/")).send().await.unwrap();
    assert_eq!(response.status(), 302);
    server.join().unwrap();
    destination.set_nonblocking(true).unwrap();
    assert_eq!(destination.accept().unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
}
