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
    let request = json!({"name":"One","method":"GET","address":format!("{url}/students"),"query":[],"headers":[{"kind":"plain","name":"Authorization","value":"Bearer {{token}}"}],"format":"text","body":""});
    let mut next = request.clone();
    next["address"] = json!(format!("{url}/students/{{{{student}}}}"));
    let mut project = json!({"format":2,"name":"Students","environments":[{"name":"Local","variables":[{"kind":"secret","name":"token"}]}],
 "requests":[request,next],"samples":{"seed":0,"tables":[]},"routes":[],"checks":[
 [{"kind":"capture","field":"id","value":"student"},{"kind":"kind","field":"id","value":"number"}],
 [{"kind":"status","field":"","value":"200"},{"kind":"schema","field":"","value":r#"{"type":"object","required":["id"]}"#}]]});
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
            let body = r#"{"id":51}"#;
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
    project["requests"][0]["address"] = json!("https://example.invalid/");
    assert_eq!(run(&project).status.code(), Some(2));
}
