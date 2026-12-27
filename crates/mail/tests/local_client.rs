use ff_core::{ApiField, ApiRequest};
use ff_mail::local_client::send;
use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
};
fn request(address: &str) -> ApiRequest {
    ApiRequest {
        description: None,
        sign_in: None,
        fields: None,
        variables: None,
        timeout: None,
        name: "List".into(),
        method: "GET".into(),
        address: address.into(),
        query: vec![],
        headers: vec![],
        body: String::new(),
        format: "text".into(),
    }
}
#[test]
fn rejects_nonlocal_addresses_before_dns_or_connection() {
    for url in [
        "http://example.invalid",
        "http://192.0.2.1:8000",
        "http://localhost.example.invalid",
        "http://127.0.0.1@example.invalid",
        "http://127.0.0.1\\@outside",
        "http://[2001:db8::1]/",
        "http://[::ffff:192.0.2.1]/",
        "http://2130706433/",
        "https://example.invalid/",
        "http://localhost:80\r\nHost: elsewhere",
        "file:///tmp/test",
    ] {
        assert!(send(request(url), &[], None)
            .unwrap_err()
            .to_string()
            .contains("only to this computer"));
    }
}
#[test]
fn local_address_does_not_allow_a_different_host_or_a_second_request() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    for (name, value) in [
        ("Host", "other"),
        ("X-Test", "x\r\nX-Other: second"),
        ("Content-length", "9999"),
        ("Transfer-Encoding", "chunked"),
    ] {
        let mut req = request(&url);
        req.headers.push(ApiField::Plain {
            name: name.into(),
            value: value.into(),
        });
        assert!(send(req, &[], None).is_err());
    }
    assert!(listener.accept().is_err());
}
fn reply(raw: &'static str) -> (String, thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://localhost:{}/orders", listener.local_addr().unwrap().port());
    (
        url,
        thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut buf = [0; 4096];
            let n = socket.read(&mut buf).unwrap();
            socket.write_all(raw.as_bytes()).unwrap();
            String::from_utf8_lossy(&buf[..n]).into_owned()
        }),
    )
}
#[test]
fn a_redirect_is_data_and_echoed_secrets_never_reach_the_page() {
    let (url,server)=reply("HTTP/1.1 302 Found\r\nLocation: https://example.invalid/\r\nSet-Cookie: token=private\r\nX-Test: made-up\r\n\r\n<script>made-up</script>");
    let mut req = request(&url);
    req.query.push(ApiField::Plain {
        name: "item".into(),
        value: "Red pen".into(),
    });
    let response = send(req, &["made-up".into()], None).unwrap();
    assert!(server
        .join()
        .unwrap()
        .starts_with("GET /orders?item=Red%20pen HTTP/1.1"));
    assert_eq!(response["status"], 302);
    assert!(!response.to_string().contains("made-up"));
    assert!(!response.to_string().contains("private"));
    assert!(response["body"].as_str().unwrap().starts_with("<script>"));
}
#[test]
fn reads_chunked_json_and_rejects_an_oversized_reply() {
    let (url, server) = reply("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n[]\r\n0\r\n\r\n");
    assert_eq!(send(request(&url), &[], None).unwrap()["body"], "[]");
    server.join().unwrap();
    let (url, server) = reply("HTTP/1.1 200 OK\r\nContent-Length: 1000000000\r\n\r\n");
    assert!(send(request(&url), &[], None).is_err());
    server.join().unwrap();
}
