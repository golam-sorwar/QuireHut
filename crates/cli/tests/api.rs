use serde_json::json;
use std::{
    io::{Read, Write},
    net::TcpListener,
    process::Command,
};

#[test]
fn api_project_runs_a_local_chain_without_printing_environment_values() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let file = tempfile::NamedTempFile::new().unwrap();
    let request = json!({"name":"One","method":"GET","address":format!("{url}/students"),"query":[],"headers":[{"kind":"plain","name":"Authorization","value":"{{sign}}"}],"format":"text","body":""});
    let mut next = request.clone();
    next["address"] = json!(format!("{url}/students/{{{{student}}}}"));
    let mut project = json!({"format":2,"name":"Students","environments":[{"name":"Local","variables":[{"kind":"secret","name":"token"},{"kind":"plain","name":"sign","value":"Bearer {{token}}"}]}],
 "requests":[request,next],"samples":{"seed":0,"tables":[]},"routes":[],"checks":[
 [{"kind":"capture","field":"id","value":"student"},{"kind":"kind","field":"id","value":"number"}],
 [{"kind":"status","field":"","value":"200"},{"kind":"schema","field":"","value":r#"{"type":"object","required":["id"]}"#},
  {"kind":"equals","field":r#"["a.b"]["c d"]"#,"value":"yes"}]]});
    let run = |project: &serde_json::Value| {
        std::fs::write(file.path(), project.to_string()).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_quirehut-cli"))
            .arg("api")
            .arg(file.path())
            .env("QUIREHUT_SECRET_TOKEN", "synthetic-only")
            .output()
            .unwrap();
        for bytes in [&out.stdout, &out.stderr] {
            assert!(!String::from_utf8_lossy(bytes).contains("synthetic-only"));
        }
        out
    };
    let server = std::thread::spawn(move || {
        for path in ["/students", "/students/51", "/students", "/students/51"] {
            let (mut client, _) = listener.accept().unwrap();
            client
                .set_read_timeout(Some(std::time::Duration::from_secs(3)))
                .unwrap();
            let mut data = [0; 4096];
            let n = client.read(&mut data).unwrap();
            let text = String::from_utf8_lossy(&data[..n]);
            assert!(text.starts_with(&format!("GET {path} ")));
            assert!(text.contains("Authorization: Bearer synthetic-only"));
            let body = r#"{"id":51,"a":{"b":"no"},"a.b":{"c d":"yes"}}"#;
            write!(
                client,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    let passed = run(&project);
    assert!(passed.status.success(), "{}", String::from_utf8_lossy(&passed.stderr));
    project["checks"][1][0]["value"] = json!("404");
    assert_eq!(run(&project).status.code(), Some(1));
    server.join().unwrap();
    project["environments"][0]["variables"][1]["value"] = json!("Bearer {{sign}}");
    assert_eq!(run(&project).status.code(), Some(2));
    project["environments"][0]["variables"][1]["value"] = json!("");
    project["requests"][0]["address"] = json!("https://example.invalid/");
    assert_eq!(run(&project).status.code(), Some(2));
}

#[test]
fn runs_every_table_row_and_writes_only_safe_junit_results() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("project.json");
    let table = dir.path().join("students.csv");
    let report = dir.path().join("results.xml");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/students/{{{{id}}}}", listener.local_addr().unwrap());
    let project = json!({"format":2,"name":"Private trip","environments":[{"name":"Local","variables":[{"kind":"secret","name":"token"}]}],
      "requests":[{"name":"Look up student","method":"GET","address":url,"query":[],"headers":[{"kind":"plain","name":"Authorization","value":"Bearer {{token}}"}],"format":"text","body":""}],
      "samples":{"seed":0,"tables":[]},"routes":[],"checks":[[{"kind":"status","field":"","value":"200"}]]});
    std::fs::write(&file, project.to_string()).unwrap();
    let run = |dest: &std::path::Path| {
        Command::new(env!("CARGO_BIN_EXE_quirehut-cli"))
            .arg("api")
            .arg(&file)
            .arg("--data")
            .arg(&table)
            .arg("--junit")
            .arg(dest)
            .env("QUIREHUT_SECRET_TOKEN", "synthetic-only")
            .output()
            .unwrap()
    };
    for invalid in ["id,token\n1,data\n", "id,id\n1,2\n", "id\n"] {
        std::fs::write(&table, invalid).unwrap();
        assert_eq!(run(&report).status.code(), Some(2));
        assert!(!report.exists());
    }
    let input = "id\n0001\n0002\n0003\n";
    std::fs::write(&table, input).unwrap();
    assert_eq!(run(&table).status.code(), Some(2));
    assert_eq!(std::fs::read_to_string(&table).unwrap(), input);
    let server = std::thread::spawn(move || {
        for (id, status) in [(1, 200), (2, 404), (3, 200), (1, 200), (2, 200), (3, 200)] {
            let (mut client, _) = listener.accept().unwrap();
            client
                .set_read_timeout(Some(std::time::Duration::from_secs(3)))
                .unwrap();
            let mut buf = [0; 4096];
            let n = client.read(&mut buf).unwrap();
            let text = String::from_utf8_lossy(&buf[..n]);
            assert!(text.starts_with(&format!("GET /students/000{id} ")));
            assert!(text.contains("Authorization: Bearer synthetic-only"));
            write!(client, "HTTP/1.1 {status} Result\r\nContent-Length: 7\r\n\r\nprivate").unwrap();
        }
    });
    let bad = run(&report);
    assert_eq!(bad.status.code(), Some(1), "{}", String::from_utf8_lossy(&bad.stderr));
    let xml = std::fs::read_to_string(&report).unwrap();
    assert!(xml.contains("tests=\"3\"") && xml.contains("failures=\"1\"") && xml.matches("<testcase ").count() == 3);
    for text in [
        &xml,
        String::from_utf8_lossy(&bad.stdout).as_ref(),
        String::from_utf8_lossy(&bad.stderr).as_ref(),
    ] {
        for private in [
            "private",
            "Private trip",
            "Look up student",
            "synthetic-only",
            "/students/",
        ] {
            assert!(!text.contains(private));
        }
    }
    assert_eq!(run(&report).status.code(), Some(2));
    assert_eq!(std::fs::read_to_string(&report).unwrap(), xml);
    let pass = dir.path().join("success.xml");
    assert!(run(&pass).status.success());
    assert!(std::fs::read_to_string(&pass).unwrap().contains("failures=\"0\""));
    server.join().unwrap();
}

#[test]
fn a_secret_stays_hidden_in_the_form_it_is_sent_and_a_wide_project_ends_soon() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let asked = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let seen = asked.clone();
    std::thread::spawn(move || {
        for client in listener.incoming() {
            let mut client = client.unwrap();
            let mut data = [0; 4096];
            let n = client.read(&mut data).unwrap();
            seen.lock()
                .unwrap()
                .push(String::from_utf8_lossy(&data[..n]).into_owned());
            let body = r#"{"password":"synthetic-kept","got":"pw-lily-9","id":5}"#;
            write!(
                client,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    let file = tempfile::NamedTempFile::new().unwrap();
    let request = |path: &str, headers: serde_json::Value| json!({"name":"One","method":"GET","address":format!("{url}{path}"),"query":[],"headers":headers,"format":"text","body":""});
    let project = |variables: serde_json::Value, requests: Vec<serde_json::Value>, field: &str| {
        json!({"format":2,"name":"Shop","environments":[{"name":"Local","variables":variables}],"requests":requests,
            "samples":{"seed":0,"tables":[]},"routes":[],"checks":[[{"kind":"capture","field":field,"value":"kept"}]]})
    };
    let run = |project: serde_json::Value| {
        std::fs::write(file.path(), project.to_string()).unwrap();
        asked.lock().unwrap().clear();
        let out = Command::new(env!("CARGO_BIN_EXE_quirehut-cli"))
            .arg("api")
            .arg(file.path())
            .env("QUIREHUT_SECRET_TOKEN", "pw-{{user}}-9")
            .env("QUIREHUT_SECRET_X_A", "v-{{user}}")
            .env("QUIREHUT_SECRET_X_B", "a{{b")
            .output()
            .unwrap();
        (out.status.code(), asked.lock().unwrap().clone())
    };
    let known = json!([{"kind":"secret","name":"token"},{"kind":"plain","name":"user","value":"lily"}]);
    let chain = || vec![request("/a", json!([])), request("/b/{{kept}}", json!([]))];
    let (code, sent) = run(project(known.clone(), chain(), "id"));
    assert_eq!((code, sent.len()), (Some(0), 2));
    assert!(sent[1].starts_with("GET /b/5 "));
    // The first request does not use the secret, and its answer holds it all the same.
    // A path can write a letter in another way.
    for field in ["got", "password", r#"["pass\u0077ord"]"#] {
        let (code, sent) = run(project(known.clone(), chain(), field));
        assert_eq!((code, sent.len()), (Some(1), 1), "{field}");
    }
    // What cannot be a name is sent as it is written, in a secret as well.
    let own = vec![request(
        "/a",
        json!([{"kind":"secret","name":"X-A"},{"kind":"secret","name":"X-B"},{"kind":"plain","name":"X-C","value":"{{{user}}}"}]),
    )];
    let (code, sent) = run(project(known, own, "id"));
    assert_eq!(code, Some(0));
    for line in ["X-A: v-lily\r\n", "X-B: a{{b\r\n", "X-C: {lily}\r\n"] {
        assert!(
            sent[0].to_ascii_lowercase().contains(&line.to_ascii_lowercase()),
            "{}",
            sent[0]
        );
    }

    // Each of these uses the next one three times, which is more than five million steps when taken one by one.
    let wide: Vec<_> = (0..16)
        .map(|i| json!({"kind":"plain","name":format!("v{i}"),"value":if i < 15 { format!("{{{{v{}}}}}", i + 1).repeat(3) } else { String::new() }}))
        .collect();
    let (code, sent) = run(project(json!(wide), vec![request("/a{{v0}}", json!([]))], "id"));
    assert_eq!((code, sent.len()), (Some(0), 1));
    assert!(sent[0].starts_with("GET /a "));
}

#[test]
fn a_capture_is_only_refused_for_what_is_really_a_secret() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = asked.clone();
    std::thread::spawn(move || {
        for client in listener.incoming() {
            let mut client = client.unwrap();
            let mut data = [0; 4096];
            let n = client.read(&mut data).unwrap();
            let line = String::from_utf8_lossy(&data[..n]).lines().next().unwrap().to_owned();
            seen.lock().unwrap().push(line);
            // Basic sign-ins for “lily:abc” and “lily:ab/cdEFgh99”. Only the longer one looks opaque on its own.
            let body = r#"{"id":57,"five":5,"code":"at ab%2FcdEFgh99","detail":"at ab%2FcdEFgh99","short":"bGlseTphYmM=","sign":"bGlseTphYi9jZEVGZ2g5OQ=="}"#;
            write!(
                client,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    let file = tempfile::NamedTempFile::new().unwrap();
    let kept = |field: &str, token: &str, sign: serde_json::Value| {
        let mut first = json!({"name":"One","method":"GET","address":format!("{url}/a"),"query":[],"headers":[],"format":"text","body":""});
        let mut second = first.clone();
        second["address"] = json!(format!("{url}/b/{{{{kept}}}}"));
        second["headers"] = json!([{"kind":"secret","name":"X-Token"}]);
        first["signIn"] = sign;
        let project = json!({"format":2,"name":"Shop","environments":[{"name":"Local","variables":[
                {"kind":"plain","name":"none","value":""},{"kind":"plain","name":"num","value":"5"},{"kind":"plain","name":"inner","value":"{{num}}"}]}],
            "requests":[first,second],"samples":{"seed":0,"tables":[]},"routes":[],
            "checks":[[{"kind":"capture","field":field,"value":"kept"}]]});
        std::fs::write(file.path(), project.to_string()).unwrap();
        asked.lock().unwrap().clear();
        Command::new(env!("CARGO_BIN_EXE_quirehut-cli"))
            .arg("api")
            .arg(file.path())
            .env("QUIREHUT_SECRET_X_TOKEN", token)
            .env("QUIREHUT_SECRET_KEY", "ab/cdEFgh99")
            .env("QUIREHUT_SECRET_SMALL", "abc")
            .output()
            .unwrap();
        asked.lock().unwrap().len() == 2
    };
    let none = || json!({"kind":"none","slot":""});
    // A plain variable shows this one already.
    for token in ["{{num}}", "{{inner}}", " {{num}} "] {
        assert!(kept("id", token, none()), "{token}");
        assert!(kept("five", token, none()), "{token}");
    }
    // A short secret stands by chance in many numbers.
    assert!(kept("id", "5", none()));
    assert!(!kept("five", "5", none()));
    assert!(!kept("code", "ab/cdEFgh99", none()));
    assert!(!kept("detail", "ab/cdEFgh99", none()));
    assert!(kept("short", "x-other", none()));
    assert!(!kept(
        "short",
        "x-other",
        json!({"kind":"basic","slot":"small","username":"lily"})
    ));
    assert!(!kept("sign", "x-other", none()));
    assert!(!kept(
        "sign",
        "x-other",
        json!({"kind":"basic","slot":"key","username":"lily"})
    ));
}

#[test]
fn selected_requests_and_checks_keep_project_numbers_and_never_repeat_a_send() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("project.json");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let request = |method: &str, path: &str| {
        json!({"name":"Private request","method":method,
        "address":format!("{url}/{path}"),"query":[],"headers":[],"format":"text","body":""})
    };
    let project = json!({"format":2,"name":"Private project","environments":[{"name":"Local","protected":true,"variables":[]}],
        "requests":[request("POST","write"),request("GET","amount"),request("GET","unavailable"),request("GET","next"),
            request("GET","duplicate"),request("GET","binary"),request("GET","start"),request("GET","finish/{{kept}}"),
            request("GET","cookie")],
        "samples":{"seed":0,"tables":[]},"routes":[],"checks":[[],
           [{"kind":"status","field":"","value":"201"},{"kind":"equals","field":"amount","value":"1.20"}],
           [{"kind":"capture","field":"amount","value":"kept"}],[],
           [{"kind":"exists","field":"amount","value":""}],[{"kind":"exists","field":"amount","value":""}],
           [{"kind":"capture","field":"amount","value":"kept"}],[],[{"kind":"capture","field":"amount","value":"kept"}]]});
    std::fs::write(&file, project.to_string()).unwrap();
    let run = |args: &[&str], dest: &str, expected: i32| {
        let report = dir.path().join(dest);
        let output = Command::new(env!("CARGO_BIN_EXE_quirehut-cli"))
            .arg("api")
            .arg(&file)
            .args(args)
            .arg("--junit")
            .arg(&report)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(expected), "{args:?}: {output:?}");
        if dest == "invalid.xml" {
            assert!(!report.exists());
            return String::new();
        }
        let xml = std::fs::read_to_string(report).unwrap();
        for text in [
            &xml,
            String::from_utf8_lossy(&output.stdout).as_ref(),
            String::from_utf8_lossy(&output.stderr).as_ref(),
        ] {
            for private in ["Private", "amount", "/finish/", "kept", &url] {
                assert!(!text.contains(private));
            }
        }
        xml
    };
    let server = std::thread::spawn(move || {
        for path in [
            "amount",
            "amount",
            "amount",
            "unavailable",
            "duplicate",
            "binary",
            "cookie",
            "next",
            "start",
            "finish/1.20",
        ] {
            let (mut client, _) = listener.accept().unwrap();
            client
                .set_read_timeout(Some(std::time::Duration::from_secs(3)))
                .unwrap();
            let mut line = String::new();
            std::io::BufRead::read_line(&mut std::io::BufReader::new(&client), &mut line).unwrap();
            assert!(line.starts_with(&format!("GET /{path} ")), "{line}");
            let status = if path == "unavailable" { 503 } else { 200 };
            let mime = if path == "binary" {
                "application/octet-stream"
            } else {
                "application/json"
            };
            let body = if path == "duplicate" {
                r#"{"amount":1,"amount":2}"#
            } else {
                r#"{"amount":1.20}"#
            };
            let cookie = if path == "cookie" {
                "Set-Cookie: sid=1.20; Path=/\r\n"
            } else {
                ""
            };
            write!(
                client,
                "HTTP/1.1 {status} Result\r\n{cookie}Content-Type: {mime}\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    for args in [
        vec!["--request", "1"],
        vec!["--request", "0"],
        vec!["--request", "2,10"],
        vec!["--check", "1"],
        vec!["--request", "2,3", "--check", "1"],
        vec!["--request", "2", "--check", "0"],
        vec!["--request", "2", "--check", "3"],
    ] {
        run(&args, "invalid.xml", 2);
    }
    let passed = run(&["--request", "2,2", "--check", "2"], "passed.xml", 0);
    assert!(passed.contains("Request 2 · Check 2") && passed.contains("tests=\"1\""));
    let failed = run(&["--request", "2", "--check", "1"], "failed.xml", 1);
    assert!(failed.contains("Check 1 failed (HTTP 200)"));
    let skipped = run(&["--request", "4,2,2"], "skipped.xml", 1);
    assert!(skipped.contains("tests=\"2\"") && skipped.contains("skipped=\"1\"") && skipped.contains("Request 4"));
    let status = run(&["--request", "3"], "status.xml", 1);
    assert!(status.contains("Unexpected status (HTTP 503)"));
    for n in ["5", "6", "9"] {
        assert!(run(&["--request", n], n, 1).contains("Check 1 failed"));
    }
    let partial = run(&["--request", "4,8,9"], "not-sent.xml", 2);
    assert!(partial.contains("tests=\"3\"") && partial.contains("errors=\"1\"") && partial.contains("skipped=\"1\""));
    assert!(partial.contains("Request 4") && partial.contains("Request 8") && partial.contains("Not sent"));
    assert!(run(&["--request", "8,7"], "captured.xml", 0).contains("tests=\"2\""));
    server.join().unwrap();
}
