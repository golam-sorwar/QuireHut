use crate::tools::run;
use ff_core::{protocol::Input, ApiProject, Secret};
use serde_json::{json, Value};

const PRIVATE: &str = "synthetic-only";
fn read(text: &str) -> Value {
    let result = run("api.import", &[], &json!({"text":text}), None).unwrap();
    assert!(!result.to_string().contains(PRIVATE));
    let project: ApiProject = serde_json::from_value(result["project"].clone()).unwrap();
    project.check_storage().unwrap();
    result
}
fn refused(text: &str) {
    let error = run("api.import", &[], &json!({"text":text}), None).unwrap_err();
    assert!(!error.to_string().contains(PRIVATE));
}

#[test]
fn postman_folders_and_checks_survive_but_script_text_and_tokens_never_reach_the_page() {
    let requests:Vec<_>=(0..200).map(|i|json!({
        "name":format!("Book {i}"),"request":{"method":"POST","url":{"raw":format!("{{{{host}}}}/books/{i}")},
        "header":[{"key":"Authorization","value":"Bearer synthetic-only"}],"body":{"mode":"raw","raw":"{\"id\":1}","options":{"raw":{"language":"json"}}}},
        "event":[{"listen":"test","script":{"exec":["pm.response.to.have.status(201);","pm.expect(pm.response.json().id).to.eql(1);","pm.expect(pm.response.responseTime).to.be.below(500);","write('synthetic-only');"]}}]
    })).collect();
    let input = json!({"info":{"name":"Library"},"variable":[{"key":"host","value":"http://localhost:9000"},{"key":"password","value":PRIVATE}],
        "item":[{"name":"Books","item":[{"name":"New","item":requests}]}]});
    let result = read(&input.to_string());
    let p = &result["project"];
    assert_eq!(p["requests"].as_array().unwrap().len(), 200);
    assert_eq!(p["folders"][199], json!(["Books", "New"]));
    assert_eq!(
        p["requests"][0]["checks"],
        json!([{"kind":"status","field":"","value":"201"},{"kind":"equals","field":"id","value":"1"},{"kind":"time","field":"","value":"499"}])
    );
    assert_eq!(p["requests"][1]["body"], "{\"id\":1}");
    assert_eq!(
        p["requests"][1]["headers"][0],
        json!({"kind":"secret","name":"Authorization"})
    );
    assert_eq!(p["environments"][0]["variables"][0]["value"], "http://localhost:9000");
    assert_eq!(p["environments"][0]["variables"][1]["kind"], "secret");
    assert_eq!(result["skippedScripts"], 200);
    assert!(result["warnings"].as_array().unwrap().len() <= 10);
}

#[test]
fn curl_is_inert_and_sensitive_body_values_become_named_empty_slots() {
    let p = read(
        r#"curl -X POST -H 'Content-Type: application/json' --data-raw '{"id":7,"password":"synthetic-only"}' 'http://localhost/a?color=blue&%74oken=synthetic-only'"#,
    );
    let r = &p["project"]["requests"][0];
    assert_eq!(r["address"], "http://localhost/a");
    assert_eq!(r["method"], "POST");
    assert_eq!(r["query"][0]["value"], "blue");
    assert_eq!(r["query"][1], json!({"kind":"secret","name":"token"}));
    let body: Value = serde_json::from_str(r["body"].as_str().unwrap()).unwrap();
    assert!(body["password"].as_str().unwrap().starts_with("{{"));
    assert_eq!(body["id"], 7);
    assert_eq!(p["project"]["environments"][0]["variables"][0]["kind"], "secret");
    for invalid in [
        "curl -d @/tmp/data http://localhost/",
        "curl http://localhost/; echo hi",
        "curl -H \"$(echo synthetic-only)\" http://localhost/",
        "curl --config /tmp/example",
        "curl http://synthetic-only@localhost/",
    ] {
        refused(invalid)
    }
}

#[test]
fn a_command_copied_from_a_browser_is_read_without_its_cookies() {
    let p = read(
        "curl 'http://localhost/a' \\\n  -H 'Accept: application/json' \\\n  -b 'session=synthetic-only' \\\n  -A 'Test 1' -L --compressed",
    );
    let r = &p["project"]["requests"][0];
    assert_eq!(r["address"], "http://localhost/a");
    assert_eq!(r["headers"][0]["value"], "application/json");
    assert_eq!(r["headers"][1], json!({"kind":"secret","name":"Cookie"}));
    assert_eq!(r["headers"][2]["value"], "Test 1");
}

#[test]
fn a_command_keeps_what_a_shell_would_keep() {
    let request = |text: &str| read(text)["project"]["requests"][0].clone();
    // A backslash between double quotes only escapes a few characters.
    let r = request(r#"curl "http://localhost/a?x=2#part" -H "X-Path: C:\data\n" -d "{\"re\":\"\\\\d \$1\"}""#);
    assert_eq!(r["headers"][0]["value"], r"C:\data\n");
    assert_eq!(r["body"], r#"{"re":"\\d $1"}"#);
    assert_eq!(r["address"], "http://localhost/a");
    assert_eq!(r["query"], json!([{"kind":"plain","name":"x","value":"2"}]));
    assert_eq!(
        request("curl 'http://localhost/a#top'")["address"],
        "http://localhost/a"
    );
    let r = request(r"curl.exe -sSLXPUT http://localhost/a -HX-Name:x --data-raw $'it\'s \u0021 caf\xc3\xa9\n'");
    assert_eq!(r["method"], "PUT");
    assert_eq!(r["headers"][0]["value"], "x");
    assert_eq!(r["body"], "it's ! café\n");
    assert_eq!(
        request(r"curl http://localhost/a --data-raw $'\ud83d\ude00 \u2713'")["body"],
        "😀 ✓"
    );
    // The name of a variable is not a part of the address.
    let r = request("curl 'http://localhost/{{a#b?c}}/d?x={{e#f}}&y=1#top'");
    assert_eq!(r["address"], "http://localhost/{{a#b?c}}/d");
    assert_eq!(
        r["query"],
        json!([{"kind":"plain","name":"x","value":"{{e#f}}"},{"kind":"plain","name":"y","value":"1"}])
    );
    assert_eq!(
        request("curl 'http://localhost/{{a#b'")["address"],
        "http://localhost/{{a"
    );
    // A value that looks like joined options stays a value.
    assert_eq!(request("curl -X POST -d -sSL http://localhost/a")["body"], "-sSL");
    for text in [
        "curl -sZ http://localhost/",
        r"curl $'http://localhost/\x00'",
        r"curl http://localhost/ -d $'\ud83d'",
        r"curl http://localhost/ -d $'\ud83d\u0041'",
        r"curl http://localhost/ -d $'\xe9'",
        "curl $'http://localhost/",
        "curling http://localhost/",
    ] {
        refused(text)
    }
}

#[test]
fn a_command_that_skips_certificate_checks_says_that_they_stay() {
    for option in ["-k", "--insecure", "-skL"] {
        let result = read(&format!("curl {option} https://localhost/a"));
        assert_eq!(
            result["warnings"],
            json!(["The option -k was left out. Certificates are still checked."])
        );
        assert!(!result["project"].to_string().contains("insecure"));
    }
    assert_eq!(read("curl https://localhost/a")["warnings"], json!([]));
}

#[test]
fn openapi_json_and_bounded_yaml_are_read_without_resolving_references() {
    let p = read(
        r#"{"openapi":"3.1.0","paths":{"/books/{id}":{"get":{"summary":"Get book","tags":["Books"],"parameters":[{"in":"query","name":"limit","example":20}]}}}}"#,
    );
    let r = &p["project"]["requests"][0];
    assert_eq!(r["name"], "Get book");
    assert!(r["address"].as_str().unwrap().ends_with("/books/{{id}}"));
    assert_eq!(r["query"][0]["value"], "20");
    let yaml="openapi: 3.0.3\ninfo:\n  title: Library\nservers:\n  - url: http://localhost:9000\npaths:\n  /books/{id}:\n    get:\n      summary: Get book\n      responses:\n        '200':\n          $ref: 'file:///synthetic-only'\n";
    let p = read(yaml);
    assert_eq!(
        p["project"]["requests"][0]["address"],
        "http://localhost:9000/books/{{id}}"
    );
    assert!(!p["warnings"].as_array().unwrap().is_empty());
    refused("openapi: 3.1.0\npaths: &alias\n  /books: *alias");
    refused("openapi: 3.0.0\nopenapi: 3.1.0\npaths: {}");
}

#[test]
fn insomnia_and_har_file_inputs_keep_request_data_only() {
    let p = read(
        r#"{"resources":[{"_type":"request_group","_id":"a","name":"Users"},{"_type":"request","parentId":"a","name":"List","url":"http://localhost/users","authentication":{"token":"synthetic-only"}}]}"#,
    );
    assert_eq!(p["project"]["folders"][0], json!(["Users"]));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("input.har");
    let source = json!({"log":{"entries":[{"request":{"method":"GET","url":"http://localhost/a","headers":[{"name":"Cookie","value":PRIVATE}]},"response":{"content":{"text":PRIVATE}}}]}});
    let bytes = source.to_string();
    std::fs::write(&path, &bytes).unwrap();
    let input = Input {
        path: path.clone(),
        name: "request.har".into(),
        password: Secret::default(),
    };
    let p = run("api.import", std::slice::from_ref(&input), &json!({}), None).unwrap();
    assert!(!p.to_string().contains(PRIVATE));
    assert_eq!(p["project"]["requests"][0]["headers"][0]["kind"], "secret");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), bytes);
    assert!(run(
        "api.import",
        std::slice::from_ref(&input),
        &json!({"text":"curl http://localhost"}),
        None
    )
    .is_err());
    std::fs::File::create(path).unwrap().set_len((2 << 20) + 1).unwrap();
    assert!(run("api.import", &[input], &json!({}), None).is_err());
}

#[test]
fn rejects_duplicate_keys_excessive_depth_and_untrusted_script_values() {
    refused(r#"{"item":[],"item":[{"request":{"method":"GET","url":"http://localhost"}}]}"#);
    refused(&format!("{}0{}", "[".repeat(150), "]".repeat(150)));
    let p = read(
        r#"{"item":[{"request":"http://localhost","event":[{"listen":"test","script":{"exec":["pm.test('Created', function () { pm.response.to.have.status(201); });","pm.expect(pm.response.json().token).to.eql('synthetic-only');"]}}]}]}"#,
    );
    assert_eq!(
        p["project"]["requests"][0]["checks"],
        json!([{"kind":"status","field":"","value":"201"}])
    );
    assert_eq!(p["skippedScripts"], 1);
}

#[test]
fn pdf_guide_is_a_local_readable_document() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("guide.pdf");
    run(
        "api.guide",
        &[],
        &json!({"text":"# Library\n\n## Books\n\n    GET http://localhost/books"}),
        Some(&out),
    )
    .unwrap();
    let bytes = std::fs::read(&out).unwrap();
    assert_eq!(ff_pdf::Doc::open(&bytes, None).unwrap().page_ids().len(), 1);
    assert!(run("api.guide", &[], &json!({"text":"# Missing output"}), None).is_err());
}

#[test]
fn postman_url_objects_and_unsupported_steps_have_safe_line_locations() {
    let p = read(
        r#"{"item":[{"name":"Lookup","request":{"url":{"protocol":"http","host":["127","0","0","1"],"port":"9101","path":["students",":id"],"query":[{"key":"limit","value":"1"},{"key":"password","value":"synthetic-only"}]}},"event":[{"listen":"test","script":{"exec":["pm.response.to.have.status(202);","pm.expect(privateText).to.eql('synthetic-only');"]}},{"listen":"prerequest","script":{"exec":"write('synthetic-only')"}}]}]}"#,
    );
    let r = &p["project"]["requests"][0];
    assert_eq!(r["address"], "http://127.0.0.1:9101/students/{{id}}");
    assert_eq!(r["query"][0]["value"], "1");
    assert_eq!(r["query"][1]["kind"], "secret");
    assert_eq!(p["skippedScripts"], 2);
    assert_eq!(p["skipped"][0], "Request 1 · Test 1 · line 2");
    assert_eq!(p["skipped"][1], "Request 1 · Before request 2 · line 1");
}

#[test]
fn operation_level_server_wins_and_variable_hosts_remain_templates() {
    let p = read(
        r#"{"openapi":"3.1.0","servers":[{"url":"http://localhost:9000"}],"paths":{"/tasks":{"servers":[{"url":"http://localhost:9001"}],"get":{"servers":[{"url":"http://{tenant}.example.test:9002"}]},"post":{}}}}"#,
    );
    let requests = p["project"]["requests"].as_array().unwrap();
    assert!(requests
        .iter()
        .any(|r| r["address"] == "http://{{tenant}}.example.test:9002/tasks"));
    assert!(requests.iter().any(|r| r["address"] == "http://localhost:9001/tasks"));
}

#[test]
fn nonstandard_nested_secrets_are_redacted_before_any_preview() {
    let p = read(
        r#"{"item":[{"name":"Example","request":{"url":"http://localhost/","method":"POST","body":{"mode":"raw","raw":"{\"user\":{\"access_token\":\"synthetic-only\",\"email\":\"example@example.test\"},\"items\":[{\"password\":\"synthetic-only\"}]}"}}}]}"#,
    );
    let body = p["project"]["requests"][0]["body"].as_str().unwrap();
    assert!(body.contains("example@example.test"));
    assert_eq!(
        p["project"]["environments"][0]["variables"].as_array().unwrap().len(),
        2
    );
    let p = read(r#"curl -d 'id=15&%70assword=synthetic-only' 'http://localhost/login'"#);
    assert_eq!(p["project"]["requests"][0]["fields"][1]["kind"], "secret");
}
