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
