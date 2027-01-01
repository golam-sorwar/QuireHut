use ff_core::MockRoute;
use ff_mail::mock::{Mock, Table};
use serde_json::json;
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    time::{Duration, Instant},
};

fn route(method: &str, path: &str) -> MockRoute {
    MockRoute {
        when: None,
        method: method.into(),
        path: path.into(),
        headers: vec![],
        status: 200,
        body: String::new(),
        delay: 0,
        table: Some("items".into()),
        sequence: None,
    }
}
fn start() -> Mock {
    Mock::start(
        0,
        vec![
            route("GET", "/items"),
            route("GET", "/items/:id"),
            route("POST", "/items"),
            route("PATCH", "/items/:id"),
            route("DELETE", "/items/:id"),
        ],
        vec![Table {
            name: "items".into(),
            rows: vec![json!({"id":1,"name":"a"}), json!({"id":2,"name":"b"})],
        }],
    )
    .unwrap()
}
fn raw(port: u16, request: &str) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
    s.write_all(request.as_bytes()).unwrap();
    let _ = s.shutdown(std::net::Shutdown::Write);
    let mut result = String::new();
    let _ = s.read_to_string(&mut result);
    result
}
fn ask(port: u16, method: &str, path: &str, body: &str) -> String {
    let result=raw(port,&format!("{method} {path} HTTP/1.1\r\nHost: localhost:{port}\r\nContent-Length: {}\r\nAuthorization: Bearer synthetic-secret\r\n\r\n{body}",body.len()));
    result.split_once("\r\n\r\n").expect("a response").1.into()
}
#[test]
fn routes_page_edit_and_reset_records_without_logging_values() {
    let server = start();
    let p = server.port();
    assert_eq!(ask(p, "GET", "/items?page=2&limit=1", ""), r#"[{"id":2,"name":"b"}]"#);
    ask(p, "POST", "/items", r#"{"name":"new"}"#);
    assert!(ask(p, "GET", "/items/3", "").contains("new"));
    ask(p, "PATCH", "/items/3", r#"{"name":"changed"}"#);
    assert!(ask(p, "GET", "/items/3", "").contains("changed"));
    ask(p, "DELETE", "/items/2", "");
    assert!(!ask(p, "GET", "/items", "").contains("\"b\""));
    server.reset();
    assert!(ask(p, "GET", "/items", "").contains("\"b\""));
    assert!(!ask(p, "GET", "/items", "").contains("changed"));
    ask(p, "GET", "/items/synthetic-secret?token=synthetic-secret", "");
    let missing_row = &server.status()["activity"][0];
    assert_eq!(missing_row["status"], 404);
    assert_eq!(missing_row["decision"]["matched"], 2);
    assert!(!server.status().to_string().contains("synthetic-secret"));
}
#[test]
fn browser_origins_repeated_lengths_large_bodies_and_bad_hosts_are_rejected() {
    let m = start();
    for (headers, status) in [
        ("Origin: https://example.invalid", 403),
        ("Host: elsewhere.invalid", 403),
        ("Sec-Fetch-Site: same-origin", 403),
        ("Content-Length: 1048577", 413),
        ("Content-Length: 0\r\nContent-Length: 9", 400),
        ("not a header", 400),
    ] {
        let r = raw(
            m.port(),
            &format!("POST /items HTTP/1.1\r\nHost: localhost\r\n{headers}\r\n\r\n"),
        );
        assert!(r.starts_with(&format!("HTTP/1.1 {status} ")), "{r}");
    }
    let r = raw(m.port(), "X\r\n\r\n");
    assert!(r.starts_with("HTTP/1.1 400 "));
}

#[test]
fn browser_requests_do_not_change_mock_records_or_activity() {
    let m = start();
    let r = raw(
        m.port(),
        "DELETE /items/1 HTTP/1.1\r\nHost: localhost\r\nSec-Fetch-Dest: empty\r\n\r\n",
    );
    assert!(r.starts_with("HTTP/1.1 403 "));
    assert!(r.contains("Cross-Origin-Resource-Policy: same-origin\r\n"));
    assert_eq!(m.status()["activity"], json!([]));
    assert!(ask(m.port(), "GET", "/items/1", "").contains("\"id\":1"));
}

#[test]
fn mock_headers_cannot_opt_in_to_web_access_or_override_response_protections() {
    for name in [
        "QuireHut-Project",
        "cross-ORIGIN-Resource-Policy",
        "Cache-Control",
        "Referrer-Policy",
        "X-Frame-Options",
        "X-Content-Type-Options",
        "Access-Control-Allow-Origin",
        "Content-Security-Policy",
        "Link",
    ] {
        let mut r = fixed("/check", "answer", vec![]);
        r.headers.push(ff_core::ApiField::Plain {
            name: name.into(),
            value: "allow".into(),
        });
        assert!(Mock::start(0, vec![r], vec![]).is_err(), "{name}");
    }
    let mut r = fixed("/check", "answer", vec![]);
    r.headers.push(ff_core::ApiField::Plain {
        name: "X-Example".into(),
        value: "test".into(),
    });
    let m = Mock::start(0, vec![r], vec![]).unwrap();
    let reply = raw(m.port(), "POST /check HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(reply.contains("X-Example: test\r\n"));
    assert!(reply.contains("Cross-Origin-Resource-Policy: same-origin\r\n"));
    assert!(reply.ends_with("answer"));
}

#[test]
fn busy_port_is_refused_and_stop_interrupts_delay() {
    let mut r = route("GET", "/wait");
    r.table = None;
    r.delay = 7000;
    let m = Mock::start(0, vec![r.clone()], vec![]).unwrap();
    let p = m.port();
    assert!(Mock::start(p, vec![r], vec![]).is_err());
    let mut s = TcpStream::connect(("127.0.0.1", p)).unwrap();
    s.write_all(b"GET /wait HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
    std::thread::sleep(Duration::from_millis(100));
    let t = Instant::now();
    drop(m);
    let _next = TcpListener::bind(("127.0.0.1", p)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    assert!(out.is_empty() && t.elapsed() < Duration::from_secs(2));
}
#[test]
fn requests_are_bounded_and_can_arrive_together() {
    let server = start();
    let p = server.port();
    let all: Vec<_> = (0..100)
        .map(|_| std::thread::spawn(move || ask(p, "GET", "/items", "")))
        .collect();
    for j in all {
        assert!(j.join().unwrap().starts_with('['));
    }
    for _ in 0..102 {
        ask(p, "GET", "/items", "");
    }
    assert_eq!(server.status()["activity"].as_array().unwrap().len(), 200);
}
#[test]
fn fixed_text_substitutes_path_values_and_errors_work_without_a_table() {
    for status in [200, 400, 401, 404, 422, 429, 500] {
        let mut r = route("GET", "/hello/{name}");
        r.table = None;
        r.status = status;
        r.body = "Hello {name}".into();
        let server = Mock::start(0, vec![r], vec![]).unwrap();
        let response = raw(server.port(), "GET /hello/reader HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(response.starts_with(&format!("HTTP/1.1 {status} ")));
        assert!(response.ends_with("Hello reader"));
    }
}

#[test]
fn a_later_read_cannot_recover_a_secret_from_an_edited_mock_record() {
    let mock = start();
    let port = mock.port();
    let secret = "sample-secret";
    let request = ff_core::ApiRequest {
        description: None,
        sign_in: None,
        fields: None,
        variables: None,
        timeout: None,
        checks: None,
        name: "Add".into(),
        address: format!("http://localhost:{port}/items"),
        method: "POST".into(),
        body: format!(r#"{{"name":"{secret}"}}"#),
        query: vec![],
        headers: vec![],
        format: "json".into(),
    };
    assert!(ff_mail::local_client::send(request, &[secret.to_owned()], Some(port)).is_err());
    assert!(!ask(port, "GET", "/items", "").contains(secret));
    assert!(!mock.status().to_string().contains(secret));
}

fn conditional(source: &str, field: &str, equals: &str) -> ff_core::ApiMockRule {
    ff_core::ApiMockRule {
        source: source.into(),
        field: field.into(),
        equals: equals.into(),
    }
}

fn fixed(path: &str, answer: &str, rules: Vec<ff_core::ApiMockRule>) -> MockRoute {
    let mut r = route("POST", path);
    r.table = None;
    r.body = answer.into();
    r.when = Some(rules);
    r
}

#[test]
fn the_first_route_matching_all_fields_wins_without_retaining_request_values() {
    let specific = fixed(
        "/orders/:id",
        "first",
        vec![
            conditional("path", "id", "A B"),
            conditional("query", "region", "West Coast"),
            conditional("header", "X-Mode", "delivery"),
            conditional("body", "items.0.sku", "000127"),
        ],
    );
    let second = fixed(
        "/orders/:id",
        "second",
        vec![conditional("query", "region", "West Coast")],
    );
    let fallback = fixed("/orders/:id", "default", vec![]);
    let m = Mock::start(0, vec![specific, second, fallback], vec![]).unwrap();
    let send = |id: &str, mode: &str, region: &str, body: &str| {
        raw(m.port(),&format!("POST /orders/{id}?region={region} HTTP/1.1\r\nHost: localhost\r\nx-MODE: {mode}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",body.len()))
    };
    let body = r#"{"items":[{"sku":"000127"}]}"#;
    assert!(send("A%20B", "delivery", "West+Coast", body).ends_with("first"));
    assert!(send("A%20B", "pickup", "West+Coast", body).ends_with("second"));
    assert!(send("B", "delivery", "West+Coast", body).ends_with("second"));
    assert!(send("A%20B", "delivery", "West+Coast", "{}").ends_with("second"));
    assert!(send("A%20B", "delivery", "East", body).ends_with("default"));
    let activity = m.status();
    let entries = activity["activity"].as_array().unwrap();
    assert_eq!(entries.len(), 5);
    assert_eq!(
        entries[4]["decision"],
        json!({"matched": 1, "conditions": 4, "firstMiss": null})
    );
    for (entry, (matched, count, condition, source)) in entries.iter().zip([
        (3, 0, 2, "query"),
        (2, 1, 4, "body"),
        (2, 1, 1, "path"),
        (2, 1, 3, "header"),
    ]) {
        assert_eq!(
            entry["decision"],
            json!({
                "matched": matched, "conditions": count,
                "firstMiss": {"route": 1, "condition": condition, "source": source}
            })
        );
    }
    for value in [
        "000127", "pickup", "West", "A%20B", "East", "delivery", "region", "X-Mode", "sku",
    ] {
        assert!(!activity.to_string().contains(value));
    }
}

#[test]
fn unmatched_requests_explain_the_path_method_or_first_failed_condition_without_echoing_input() {
    let route = fixed("/orders/:id", "answer", vec![conditional("query", "region", "demo")]);
    let server = Mock::start(0, vec![route], vec![]).unwrap();
    for (method, target, reason) in [
        ("POST", "/private", "path"),
        ("GET", "/orders/private", "method"),
        ("POST", "/orders/private?region=private", "condition"),
    ] {
        assert!(ask(server.port(), method, target, "private").contains("No matching route"));
        let status = server.status();
        let entry = &status["activity"][0];
        assert_eq!(entry["decision"]["reason"], reason);
        assert_eq!(entry["status"], 404);
        for value in ["private", "region", "demo", "synthetic-secret"] {
            assert!(!status.to_string().contains(value));
        }
    }
    assert_eq!(
        server.status()["activity"][0]["decision"]["firstMiss"],
        json!({"route":1, "condition":1, "source":"query"})
    );
}

#[test]
fn match_exact_text_json_numbers_and_form_fields_and_reject_unsafe_rules() {
    for rule in [
        conditional("script", "id", "x"),
        conditional("header", "Authorization", "abc"),
        conditional("body", "user.password", "abc"),
        conditional("body", r#"["a.b"]["password"]"#, "abc"),
        conditional("query", "", "abc"),
        conditional("query", "id", "Bearer sample-only"),
    ] {
        assert!(Mock::start(0, vec![fixed("/check", "unsafe", vec![rule])], vec![]).is_err());
    }
    let rules = vec![
        fixed("/check", "text matched", vec![conditional("body", "", "Hi there")]),
        fixed("/check", "number matched", vec![conditional("body", "id", "42")]),
        fixed(
            "/check",
            "name matched",
            vec![conditional("body", r#"["a.b"].0"#, "yes")],
        ),
        fixed(
            "/check",
            "form matched",
            vec![conditional("body", "student", "Lily Rose")],
        ),
    ];
    let server = Mock::start(0, rules, vec![]).unwrap();
    assert_eq!(ask(server.port(), "POST", "/check", "Hi there"), "text matched");
    assert_eq!(ask(server.port(), "POST", "/check", r#"{"id":42}"#), "number matched");
    assert_eq!(
        ask(server.port(), "POST", "/check", r#"{"a.b":["yes"]}"#),
        "name matched"
    );
    let form = "student=Lily+Rose";
    let r=raw(server.port(),&format!("POST /check HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{form}",form.len()));
    assert!(r.ends_with("form matched"));
    assert!(ask(server.port(), "POST", "/check", "bad").contains("No matching route"));
}

fn scripted(path: &str, steps: Vec<(u16, &str)>) -> MockRoute {
    let mut r = route("GET", path);
    r.table = None;
    r.sequence = Some(
        steps
            .into_iter()
            .map(|(status, body)| ff_core::MockStep {
                status,
                body: body.into(),
            })
            .collect(),
    );
    r
}

#[test]
fn a_sequence_answers_each_call_in_order_and_the_last_step_repeats() {
    let server = Mock::start(
        0,
        vec![scripted("/orders", vec![(201, "created"), (409, "conflict")]), {
            let mut plain = route("GET", "/other");
            plain.table = None;
            plain
        }],
        vec![],
    )
    .unwrap();
    let p = server.port();
    assert_eq!(ask(p, "GET", "/orders", ""), "created");
    assert_eq!(ask(p, "GET", "/orders", ""), "conflict");
    assert_eq!(ask(p, "GET", "/orders", ""), "conflict");
    assert_eq!(ask(p, "GET", "/other", ""), "");
    // The newest entry is first: the plain route answered last and reports no step.
    assert!(server.status()["activity"][0]["decision"].get("step").is_none());
    assert_eq!(server.status()["activity"][2]["decision"]["step"], json!(2));
    assert_eq!(server.status()["activity"][3]["decision"]["step"], json!(1));
    // The scenario reset returns to the first answer.
    server.reset();
    assert_eq!(ask(p, "GET", "/orders", ""), "created");
}

#[test]
fn a_sequence_refuses_a_table_bad_statuses_and_wrong_sizes() {
    let mut with_table = scripted("/orders", vec![(200, "ok")]);
    with_table.table = Some("items".into());
    assert!(Mock::start(
        0,
        vec![with_table],
        vec![Table {
            name: "items".into(),
            rows: vec![]
        }]
    )
    .is_err());
    assert!(Mock::start(0, vec![scripted("/orders", vec![(200, "ok"), (99, "bad")])], vec![]).is_err());
    let long = scripted("/orders", vec![(200, &"x".repeat(1 << 20)), (200, "y")]);
    assert!(Mock::start(0, vec![long], vec![]).is_err());
    let mut many = scripted("/orders", vec![(200, "ok")]);
    many.sequence = Some(vec![
        ff_core::MockStep {
            status: 200,
            body: String::new()
        };
        21
    ]);
    assert!(Mock::start(0, vec![many], vec![]).is_err());
}
