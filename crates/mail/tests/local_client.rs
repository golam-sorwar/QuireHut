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
        checks: None,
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

#[test]
fn streamed_uploads_read_the_promised_size_and_binary_chunked_replies_stop_at_the_trailer() {
    use ff_mail::local_client::send_stream;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut r = request(&format!("http://{}/upload", listener.local_addr().unwrap()));
    r.method = "POST".into();
    r.timeout = Some(1);
    let len = 5 * 1024 * 1024 + 1;
    let server = thread::spawn(move || {
        use std::io::BufRead;
        let (mut socket, _) = listener.accept().unwrap();
        let mut reader = std::io::BufReader::new(&mut socket);
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") {
            assert!(reader.read_line(&mut head).unwrap() > 0)
        }
        assert!(head.contains(&format!("Content-Length: {len}\r\n")));
        assert_eq!(std::io::copy(&mut reader.take(len), &mut std::io::sink()).unwrap(), len);
        socket.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n\xff\0\r\n3;name=foo\r\nabc\r\n0\r\nDone: yes\r\n\r\n").unwrap();
    });
    let (body, status, _) = send_stream(&r, std::io::repeat(7).take(len), len, || false, |_| Ok(Vec::new())).unwrap();
    assert_eq!(status, 200);
    assert_eq!(body, b"\xff\0abc");
    server.join().unwrap();
}

#[test]
fn cancellation_interrupts_a_wait_for_headers_and_conflicting_framing_is_rejected() {
    use ff_mail::local_client::send_stream;
    use std::time::{Duration, Instant};
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let r = request(&format!("http://{}/wait", listener.local_addr().unwrap()));
    let server = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut data = Vec::new();
        socket.read_to_end(&mut data).unwrap();
    });
    let start = Instant::now();
    let result = send_stream(
        &r,
        std::io::empty(),
        0,
        || start.elapsed() > Duration::from_millis(100),
        |_| Ok(Vec::new()),
    );
    assert!(matches!(result, Err(ff_core::FfError::Cancelled)));
    assert!(start.elapsed() < Duration::from_secs(1));
    server.join().unwrap();
    for raw in [
        "HTTP/1.1 200 OK\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\nhi",
        "HTTP/1.1 200 OK\r\nContent-Length: 1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
        "HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nhi",
    ] {
        let (url, server) = reply(raw);
        assert!(send_stream(&request(&url), std::io::empty(), 0, || false, |_| Ok(Vec::new())).is_err());
        server.join().unwrap();
    }
}

#[test]
fn streaming_redaction_protects_escaped_values_across_every_split() {
    use ff_mail::local_client::Redactor;
    let hide = Redactor::new(&["AB cd".into(), "xy\"z".into()]).unwrap();
    let body = br#"one AB cd two AB%20cd three xy\"z four"#;
    for split in 0..body.len() {
        let mut pending = Vec::new();
        let mut out = Vec::new();
        for chunk in [&body[..split], &body[split..]] {
            pending.extend_from_slice(chunk);
            hide.write_ready(&mut pending, false, &mut out).unwrap();
        }
        hide.write_ready(&mut pending, true, &mut out).unwrap();
        assert_eq!(out, b"one * two * three * four");
    }
}

#[test]
fn an_answer_that_comes_in_parts_shows_no_spelling_of_a_secret() {
    use ff_mail::local_client::Redactor;
    let hide = Redactor::new(&["ab/cdEFgh99".into(), "Zoë&co".into(), "one two".into()]).unwrap();
    let body = r#"{"a":"\\ab\/cdEFgh99","b":"\u0061b\u002fcdEFgh99"} ab%2FcdEFgh99 Zo%C3%AB%26co Zo&#235;&amp;co one+two \\n end"#;
    let clean = r#"{"a":"\\*","b":"*"} * * * * \\n end"#;
    assert_eq!(hide.text(body), clean);
    let body = body.repeat(40);
    for size in [1, 7, 64, 500, 5000] {
        let (mut pending, mut out) = (Vec::new(), Vec::new());
        for part in body.as_bytes().chunks(size) {
            pending.extend_from_slice(part);
            hide.write_ready(&mut pending, false, &mut out).unwrap();
            assert!(pending.len() < 1000 + size);
        }
        hide.write_ready(&mut pending, true, &mut out).unwrap();
        assert_eq!(String::from_utf8(out).unwrap(), clean.repeat(40), "{size}");
    }
}

#[test]
fn a_secret_stays_out_of_mock_data_in_every_spelling_and_a_short_one_only_when_equal() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let mut r = request(&format!("http://127.0.0.1:{port}/"));
    r.method = "POST".into();
    let mut refused = |body: &str, secret: &str| {
        r.body = body.into();
        let error = send(r.clone(), &[secret.into()], Some(port)).unwrap_err().to_string();
        error.contains("Keep secrets out of mock data")
    };
    assert!(refused(r#"{"a":"ab\/cdEFgh99"}"#, "ab/cdEFgh99"));
    assert!(refused("5", "5"));
    // Nothing listens there, so this one is only refused because it was sent.
    assert!(!refused(r#"{"id":57}"#, "5"));
}

#[test]
fn the_configured_wait_limit_applies_before_response_headers() {
    use ff_mail::local_client::send_stream;
    use std::time::{Duration, Instant};
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut r = request(&format!("http://{}/wait", listener.local_addr().unwrap()));
    for limit in [0, 301] {
        r.timeout = Some(limit);
        assert!(send_stream(&r, std::io::empty(), 0, || false, |_| Ok(Vec::new())).is_err());
    }
    let server = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let mut data = Vec::new();
        socket.read_to_end(&mut data).unwrap();
    });
    let start = Instant::now();
    r.timeout = Some(1);
    let result = send_stream(&r, std::io::empty(), 0, || false, |_| Ok(Vec::new()));
    assert!(result.unwrap_err().to_string().contains("timed out"));
    assert!(start.elapsed() >= Duration::from_secs(1));
    server.join().unwrap();
}
