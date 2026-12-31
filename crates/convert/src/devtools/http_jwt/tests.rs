use super::*;

fn synthetic_har() -> String {
    serde_json::json!({
        "log": {
            "version": "1.2",
            "entries": [
                {
                    "startedDateTime": "2026-12-23T12:00:00.000Z",
                    "time": 120.5,
                    "request": {
                        "method": "POST",
                        "url": "https://api.example.invalid/v1/items?page=2&api_key=SECRET_QUERY_999&sort=asc",
                        "headers": [
                            { "name": "Authorization", "value": "Bearer SECRET_BEARER_XYZ" },
                            { "name": "Cookie", "value": "sid=SECRET_COOKIE_123" },
                            { "name": "X-API-Key", "value": "SECRET_HEADER_KEY_555" },
                            { "name": "Accept", "value": "application/json" }
                        ],
                        "queryString": [
                            { "name": "page", "value": "2" },
                            { "name": "api_key", "value": "SECRET_QUERY_999" },
                            { "name": "sort", "value": "asc" }
                        ],
                        "bodySize": 42,
                        "postData": {
                            "mimeType": "application/json",
                            "text": "{\"secret_payload\":\"SECRET_REQ_BODY_777\"}"
                        }
                    },
                    "response": {
                        "status": 200,
                        "statusText": "OK",
                        "headers": [
                            { "name": "Set-Cookie", "value": "session=SECRET_SET_COOKIE_444; HttpOnly" },
                            { "name": "Content-Type", "value": "application/json" }
                        ],
                        "bodySize": 50,
                        "content": {
                            "mimeType": "application/json",
                            "text": "{\"token\":\"SECRET_RESP_BODY_888\"}"
                        }
                    },
                    "timings": {
                        "blocked": 5.0,
                        "dns": 10.0,
                        "connect": 15.0,
                        "ssl": 12.0,
                        "send": 2.5,
                        "wait": 60.0,
                        "receive": 16.0
                    }
                },
                {
                    "startedDateTime": "2026-12-23T12:00:01.000Z",
                    "time": 40.0,
                    "request": {
                        "method": "GET",
                        "url": "https://api.example.invalid/v1/health",
                        "headers": [],
                        "queryString": [],
                        "bodySize": 0
                    },
                    "response": {
                        "status": 503,
                        "statusText": "Service Unavailable",
                        "headers": [],
                        "bodySize": 0,
                        "content": { "mimeType": "text/plain", "text": "" }
                    },
                    "timings": {
                        "blocked": -1,
                        "dns": 4.0,
                        "connect": 6.0,
                        "ssl": -1,
                        "send": 1.0,
                        "wait": 25.0,
                        "receive": 4.0
                    }
                }
            ]
        }
    })
    .to_string()
}

#[test]
fn shared_har_cases_keep_support_data_and_conceal_credentials_even_after_reveal() {
    let cases: Value =
        serde_json::from_str(include_str!("../../../../../tests/fixtures/devtools-masking.json")).unwrap();
    let list = |key: &str| cases[key].as_array().unwrap();
    let headers: Vec<_> = list("secretHeaders")
        .iter()
        .chain(list("plainHeaders"))
        .map(|h| serde_json::json!({"name":h[0],"value":h[1]}))
        .collect();
    let mut entries: Vec<_> = list("secretUrls")
        .iter()
        .chain(list("plainUrls"))
        .map(|url| serde_json::json!({"request":{"method":"GET","url":url},"response":{"status":200}}))
        .collect();
    entries[0]["request"]["headers"] = serde_json::json!(headers);
    entries[0]["response"]["headers"] = serde_json::json!(headers);
    let raw = serde_json::json!({"log":{"version":"1.2","entries":entries}}).to_string();
    let report = inspect_har(raw.as_bytes(), &HarFilter::default()).unwrap();
    let shown = serde_json::to_string(&report).unwrap();
    let revealed = inspect_har(
        raw.as_bytes(),
        &HarFilter {
            reveal_secrets: true,
            ..Default::default()
        },
    )
    .unwrap();
    let exported = export_sanitized_har_json(&revealed).unwrap();
    for output in [shown, exported] {
        for marker in ["MARKER", "abcdefghi"] {
            assert!(!output.contains(marker), "credential visible: {marker}");
        }
        let saved: HarReport = serde_json::from_str(&output).unwrap();
        assert_eq!(saved.entries.len(), entries.len());
        assert!(saved.entries[0].url.starts_with("https://example.test/login/"));
        for (row, url) in saved
            .entries
            .iter()
            .skip(list("secretUrls").len())
            .zip(list("plainUrls"))
        {
            assert_eq!(row.url, url.as_str().unwrap());
        }
        for side in [&saved.entries[0].request_headers, &saved.entries[0].response_headers] {
            assert_eq!(side.len(), headers.len());
            for (item, h) in side.iter().skip(list("secretHeaders").len()).zip(list("plainHeaders")) {
                assert_eq!(item.name, h[0].as_str().unwrap());
                assert_eq!(item.value, h[1].as_str().unwrap(), "{}", item.name);
            }
        }
    }
}

#[test]
fn headers_and_queries_stay_private_when_exported_after_reveal() {
    let headers = serde_json::json!([
        {"name": "Location", "value": "//host?accessKeyId=MARKER"},
        {"name": "Referer", "value": "/?user_pwd=MARKER"},
        {"name": "Location", "value": "/?csrf=MARKER"},
        {"name": "Location", "value": "/?SAMLResponse=MARKER"},
        {"name": "X-Api.Key", "value": "MARKER"},
        {"name": "Location", "value": "/?password:MARKER"},
        {"name": "X-Retry", "value": "Bearer MARKER"},
        {"name": "X-Access-Key", "value": "MARKER"},
        {"name": "Location", "value": "/oauth?state=MARKER"},
        {"name": "Location", "value": "/?nonce=MARKER"},
        {"name": "Referer", "value": "/?password=MARKER"},
        {"name": "Location", "value": "/?code_verifier=MARKER"},
        {"name": "Location", "value": "/?client_assertion=MARKER"},
        {"name": "Location", "value": "/?access_key_id=MARKER"},
        {"name": "Authorization: Bearer MARKER", "value": ""},
        {"name": "Location", "value": "/?pass=MARKER"},
        {"name": "Location", "value": "/reset/token/MARKER"},
        {"name": "X-Client-Cert", "value": "MARKER"},
        {"name": "X-CSRF", "value": "MARKER"},
        {"name": "Location", "value": "http://[MARKER"},
        {"name": "Accept", "value": "text/plain"},
        {"name": "Location", "value": "https://[::1]:443/items?page=7"},
        {"name":"X-Retry","value":"token=MARKER"},
        {"name":"X-Location","value":"%3Ftoken%3DMARKER"},
        {"name":"Location","value":"/?safe=abc:token:MARKER"},
        {"name":"Referer","value":"https://example.test/?page=2&code=MARKER"},
        {"name":"Location","value":"//user:MARKER@example.test/"},
        {"name":"Content-Location","value":"/?%74oken=MARKER"},
        {"name":"Refresh","value":"0; URL=/a?sid=MARKER"},
        {"name":"Link","value":"</a?token=MARKER>; rel=next"},
        {"name":"Location","value":"token=MARKER"},
        {"name":"X-Redirect","value":"/?x=1;token=MARKER"},
        {"name":"X-Callback","value":"/?next=%2Fredirect%3Fcode%3DMARKER"},
    ]);
    let data = serde_json::json!({"log":{"entries":[{
        "request":{"url":"/?%74oken=MARKER&access_key_id=MARKER&user_pwd=MARKER&ok=1#MARKER","headers":headers},
        "response":{"headers":headers}
    }]}})
    .to_string();
    for reveal_secrets in [false, true] {
        let report = inspect_har(
            data.as_bytes(),
            &HarFilter {
                reveal_secrets,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            serde_json::to_string(&report).unwrap().contains("MARKER"),
            reveal_secrets
        );
        let exported = export_sanitized_har_json(&report).unwrap();
        assert!(!exported.contains("MARKER"));
        assert!(exported.contains("text/plain"), "{exported}");
        assert!(exported.contains("https://[::1]:443/items?page=7"), "{exported}");
        assert!(exported.contains("page=2"), "{exported}");
    }
}

#[test]
fn har_inspector_redacts_all_secrets_and_bodies_by_default() {
    let har = synthetic_har();
    let report = inspect_har(har.as_bytes(), &HarFilter::default()).unwrap();

    assert_eq!(report.total_entries, 2);
    assert_eq!(report.matched_entries, 2);
    assert_eq!(report.status_breakdown.get("2xx"), Some(&1));
    assert_eq!(report.status_breakdown.get("5xx"), Some(&1));
    assert_eq!(report.bodies_omitted, 2);
    assert!(report.secrets_redacted >= 5);
    assert!((report.timings_summary.total.min_ms - 40.0).abs() < 1e-6);
    assert!((report.timings_summary.total.max_ms - 120.5).abs() < 1e-6);
    assert_eq!(report.timings_summary.blocked.count, 1);

    let exported = export_sanitized_har_json(&report).unwrap();
    for secret in [
        "SECRET_BEARER_XYZ",
        "SECRET_COOKIE_123",
        "SECRET_HEADER_KEY_555",
        "SECRET_QUERY_999",
        "SECRET_SET_COOKIE_444",
        "SECRET_REQ_BODY_777",
        "SECRET_RESP_BODY_888",
    ] {
        assert!(
            !exported.contains(secret),
            "secret leaked in sanitized HAR export: {secret}"
        );
    }
    assert!(exported.contains("[REDACTED]"));
    assert!(exported.contains("page=2"));
    assert!(exported.contains("sort=asc"));
}

#[test]
fn sanitized_export_strips_secrets_even_if_report_was_revealed() {
    let har = synthetic_har();
    let revealed = inspect_har(
        har.as_bytes(),
        &HarFilter {
            include_bodies: true,
            reveal_secrets: true,
            ..HarFilter::default()
        },
    )
    .unwrap();
    assert!(revealed.entries[0].request_body.is_some());

    let exported = export_sanitized_har_json(&revealed).unwrap();
    for secret in [
        "SECRET_BEARER_XYZ",
        "SECRET_COOKIE_123",
        "SECRET_QUERY_999",
        "SECRET_REQ_BODY_777",
        "SECRET_RESP_BODY_888",
    ] {
        assert!(
            !exported.contains(secret),
            "secret leaked from revealed report: {secret}"
        );
    }
}

#[test]
fn jwt_decoder_always_marks_unverified_and_handles_alg_none_and_errors() {
    let header = general_purpose::URL_SAFE_NO_PAD.encode(r#"{"alg":"HS256","typ":"JWT"}"#);
    let payload = general_purpose::URL_SAFE_NO_PAD
        .encode(r#"{"sub":"user-42","role":"viewer","iat":1700000000,"nbf":1700000010,"exp":1700003600}"#);
    let token = format!("Bearer {header}.{payload}.c2lnbmF0dXJl");

    let decoded = decode_jwt_unverified(&token).unwrap();
    assert!(!decoded.verified);
    assert!(decoded.warning.contains("Unverified: signature was not checked"));
    assert!(decoded.signature_present);
    assert_eq!(decoded.algorithm.as_deref(), Some("HS256"));
    assert_eq!(decoded.claims["sub"], "user-42");
    assert_eq!(decoded.issued_at, Some(1_700_000_000));
    assert_eq!(decoded.not_before, Some(1_700_000_010));
    assert_eq!(decoded.expires_at, Some(1_700_003_600));

    // alg: none warning
    let none_header = general_purpose::URL_SAFE_NO_PAD.encode(r#"{"alg":"none","typ":"JWT"}"#);
    let none_token = format!("{none_header}.{payload}.");
    let decoded_none = decode_jwt_unverified(&none_token).unwrap();
    assert!(!decoded_none.verified);
    assert!(!decoded_none.signature_present);
    assert!(decoded_none.warning.contains("none"));

    // Invalid segment count, invalid Base64, invalid JSON, multi-byte UTF-8 input
    assert!(decode_jwt_unverified("only.two").is_err());
    assert!(decode_jwt_unverified("!!!.@@@.sig").is_err());
    assert!(decode_jwt_unverified("ééééééééé.payload.sig").is_err());
    let not_json = general_purpose::URL_SAFE_NO_PAD.encode("not json");
    assert!(decode_jwt_unverified(&format!("{not_json}.{payload}.sig")).is_err());
}

#[test]
fn har_inspector_filters_by_method_status_and_redacts_url_credentials() {
    let har = serde_json::json!({
            "log": {
                "version": "1.2",
                "entries": [{
                    "time": 12.0,
                    "request": {
                        "method": "GET",
                        "url": "https://admin:SECRET_USERINFO@api.example.invalid/data?token=SECRET_TOK#access_token=SECRET_FRAG",
                        "headers": []
                    },
                    "response": { "status": 401, "statusText": "Unauthorized", "headers": [] },
                    "timings": { "wait": 10.0, "receive": 2.0 }
                }]
            }
        })
        .to_string();

    let report = inspect_har(
        har.as_bytes(),
        &HarFilter {
            method: Some("get".to_owned()),
            status_min: Some(400),
            status_max: Some(499),
            ..HarFilter::default()
        },
    )
    .unwrap();
    assert_eq!(report.matched_entries, 1);
    let url = &report.entries[0].url;
    for secret in ["SECRET_USERINFO", "SECRET_TOK", "SECRET_FRAG"] {
        assert!(!url.contains(secret), "leaked {secret} in {url}");
    }
}

#[test]
fn fourteen_synthetic_secrets_stay_out_of_masked_har_and_exported_records() {
    const SECRETS: [&str; 14] = [
        "S3cr3tReqHdr01_9fK2mQ7xV4pL8nR6",
        "S3cr3tResHdr02_8gJ3nP6wU5oT7mQ9",
        "S3cr3tQuery03_7hH4oQ5vT6nU8lP2",
        "S3cr3tReset04_6iG5pR4uS7mT9kO3",
        "S3cr3tInvite05_5jF6qS3tR8lV2nP4",
        "S3cr3tUsers06_4kE7rT2sQ9kU1mO5",
        "S3cr3tCreds07_3lD8sU1rP2jT3nR7",
        "S3cr3tCookie08_2mC9tV0qO1iS4mQ8",
        "S3cr3tJson09_1nB0uW9pN2hR5lS3",
        "S3cr3tForm10_0oA1vX8oM3gQ6kP4",
        "S3cr3tText11_9pZ2wY7nL4fP7jO5",
        "S3cr3tCustom12_8qY3xZ6mK5eO8iN2",
        "S3cr3tRedirect13_7rX4aW5jJ6dN9hM1",
        "S3cr3tStatus14_6sW5bV4iI7cM0gL2",
    ];
    let [req_hdr, res_hdr, query, path_reset, path_invite, path_user, url_cred, cookie, json_body, form_body, text_body, custom_field, response_redirect, custom_status] =
        SECRETS;
    let har = serde_json::json!({
            "log": {
                "version": "1.2",
                "entries": [
                    {
                        "startedDateTime": format!("2026-12-24T00:00:00.000Z-{custom_status}"),
                        "time": 12.0,
                        "request": {
                            "method": "POST",
                            "url": format!(
                                "https://api.example.invalid/users/{path_user}/profile?page=2&api_key={query}&next=https://example.test/reset/{path_reset}"
                            ),
                            "headers": [
                                {"name": "Accept", "value": "application/json"},
                                {"name": "Authorization", "value": format!("Bearer {req_hdr}")},
                                {"name": "Cookie", "value": format!("sid={cookie}")},
                                {"name": "X-Custom", "value": format!("https://example.test/invite/{path_invite}")},
                                {"name": format!("X-Custom-{custom_field}"), "value": "plain"}
                            ],
                            "queryString": [
                                {"name": "page", "value": "2"},
                                {"name": "api_key", "value": query},
                                {"name": "view", "value": format!("https://example.test/reset/{path_reset}")}
                            ],
                            "postData": {
                                "mimeType": "application/json",
                                "text": serde_json::json!({
                                    "order": 42,
                                    "status": "ok",
                                    "custom_unexpected": json_body,
                                    "nested": {"note": format!("https://example.test/users/{path_user}/items")}
                                }).to_string()
                            },
                            "customRequestField": {"secret": custom_status}
                        },
                        "response": {
                            "status": 302,
                            "statusText": format!("OK {custom_status}"),
                            "headers": [
                                {"name": "Content-Type", "value": "text/html; charset=utf-8"},
                                {"name": "Set-Cookie", "value": format!("sid={res_hdr}; HttpOnly")},
                                {"name": "Location", "value": format!("https://example.test/callback?code={response_redirect}")}
                            ],
                            "content": {
                                "mimeType": format!("text/html; marker={custom_status}"),
                                "text": format!(
                                    "<p>Keep me</p><a href=\"https://example.test/reset/{path_reset}\">x</a><p>token={text_body}</p>"
                                )
                            },
                            "redirectURL": format!("https://example.test/callback?secret={response_redirect}")
                        },
                        "customEntryField": custom_status,
                        "timings": {"wait": 4.0, "receive": 1.0}
                    },
                    {
                        "startedDateTime": "2026-12-24T00:00:01.000Z",
                        "time": 5.0,
                        "request": {
                            "method": "POST",
                            "url": format!("https://svc:{url_cred}@api.example.invalid/plain/items?page=3"),
                            "headers": [{"name": "Accept", "value": "text/plain"}],
                            "postData": {
                                "mimeType": "application/x-www-form-urlencoded",
                                "text": format!("note=hello&custom_field={form_body}&count=7")
                            }
                        },
                        "response": {
                            "status": 200,
                            "statusText": "OK",
                            "headers": [{"name": "Content-Type", "value": "application/json; charset=utf-8"}],
                            "content": {
                                "mimeType": "application/json",
                                "text": serde_json::json!({
                                    "status": "accepted",
                                    "note": "keep me",
                                    "unexpected": json_body
                                }).to_string()
                            }
                        },
                        "timings": {"wait": 4.0, "receive": 1.0}
                    },
                    {
                        "startedDateTime": "2026-12-24T00:00:02.000Z",
                        "time": 3.0,
                        "request": {
                            "method": "GET",
                            "url": "https://example.test/docs/start?page=2&sort=asc",
                            "headers": [{"name": "Accept", "value": "application/json"}]
                        },
                        "response": {
                            "status": 200,
                            "statusText": "OK",
                            "headers": [{"name": "Content-Type", "value": "text/plain"}],
                            "content": {"mimeType": "text/plain", "text": "keep me"}
                        },
                        "timings": {"wait": 2.0, "receive": 1.0}
                    }
                ]
            }
        })
        .to_string();

    for include_bodies in [false, true] {
        let report = inspect_har(
            har.as_bytes(),
            &HarFilter {
                include_bodies,
                ..HarFilter::default()
            },
        )
        .unwrap();
        let shown = serde_json::to_string(&report).unwrap();
        for secret in SECRETS {
            assert!(!shown.contains(secret), "secret leaked in masked report: {secret}");
        }
        let exported = export_sanitized_har_json(&report).unwrap();
        let reopened: Value = serde_json::from_str(&exported).unwrap();
        let reopened = serde_json::to_string(&reopened).unwrap();
        for secret in SECRETS {
            assert!(!exported.contains(secret), "secret leaked in exported report: {secret}");
            assert!(
                !reopened.contains(secret),
                "secret leaked when reopening export: {secret}"
            );
        }
        assert!(shown.contains("application/json"));
        assert!(shown.contains("docs/start"));
        assert!(shown.contains("page=2"));
        assert!(shown.contains("sort=asc"));
        assert!(shown.contains("OK"));
        if include_bodies {
            assert!(shown.contains("keep me"));
            assert!(shown.contains("status"));
            assert!(shown.contains("order"));
        }
    }

    let revealed = inspect_har(
        har.as_bytes(),
        &HarFilter {
            include_bodies: true,
            reveal_secrets: true,
            ..HarFilter::default()
        },
    )
    .unwrap();
    let shown = serde_json::to_string(&revealed).unwrap();
    for secret in SECRETS {
        assert!(shown.contains(secret), "revealed report missed {secret}");
    }
    let exported = export_sanitized_har_json(&revealed).unwrap();
    for secret in SECRETS {
        assert!(!exported.contains(secret), "revealed export leaked {secret}");
    }
    assert!(exported.contains("application/json"));
    assert!(exported.contains("docs/start"));
}

#[test]
fn sensitive_paths_webhooks_and_unexpected_credential_fields_are_masked() {
    let har = serde_json::json!({
            "log": {
                "version": "1.2",
                "entries": [{
                    "request": {
                        "method": "POST",
                        "url": "https://example.test/reset/MARKER_URL?next=/reset/MARKER_QUERY&page=2",
                        "headers": [
                            {"name": "Accept", "value": "application/json; charset=utf-8"},
                            {"name": "X-Custom", "value": "https://hooks.slack.com/services/T000/B000/MARKER_HEADER_WEBHOOK"},
                            {"name": "X-Custom", "value": "/reset/MARKER_HEADER_PATH"},
                            {"name": "X-Custom", "value": "sk_live_MARKER_HEADER_TOKEN"},
                            {"name": "X-Custom", "value": "postgres://user:MARKER_HEADER_DB@db.example/app"},
                            {"name": "X-Custom", "value": "token=MARKER_HEADER_PAIR"}
                        ],
                        "queryString": [
                            {"name": "page", "value": "2"},
                            {"name": "next", "value": "/reset/MARKER_QUERY_PARAM"}
                        ],
                        "postData": {
                            "mimeType": "application/json",
                            "text": r#"{"status":"ok","note":"https://example.test/reset/MARKER_BODY_JSON","endpoint":"https://discord.com/api/webhooks/123/MARKER_BODY_WEBHOOK","value":"ghp_MARKER_BODY_TOKEN","nested":{"password":"MARKER_BODY_KEY"}}"#
                        }
                    },
                    "response": {
                        "status": 200,
                        "statusText": "OK",
                        "headers": [{"name": "Content-Type", "value": "application/json"}],
                        "content": {
                            "mimeType": "text/html",
                            "text": "<p>X-Custom-Token: MARKER_BODY_HTML</p><p>token=MARKER_BODY_ASSIGN</p><p>keep me</p>"
                        }
                    },
                    "timings": {"wait": 1.0}
                }]
            }
        })
        .to_string();
    let report = inspect_har(
        har.as_bytes(),
        &HarFilter {
            include_bodies: true,
            reveal_secrets: false,
            ..HarFilter::default()
        },
    )
    .unwrap();
    let shown = serde_json::to_string(&report).unwrap();
    assert!(!shown.contains("MARKER"), "leaked in report: {shown}");
    assert!(shown.contains("status") && shown.contains("keep me"));
    assert!(shown.contains("application/json"));
    let exported = export_sanitized_har_json(&report).unwrap();
    assert!(!exported.contains("MARKER"), "leaked in export: {exported}");
    let revealed = inspect_har(
        har.as_bytes(),
        &HarFilter {
            include_bodies: true,
            reveal_secrets: true,
            ..HarFilter::default()
        },
    )
    .unwrap();
    assert!(serde_json::to_string(&revealed).unwrap().contains("MARKER"));
}

#[test]
fn custom_header_queries_encoded_links_and_prose_secrets_are_masked() {
    // Joined here, so that scanners of the source don't take them for real secrets.
    let made = |place: &str, kind: &str, number: &str| [place, kind, number].join("-");
    let password = made("QH8HDR", "PASSWORD", "111");
    let token = made("QH8HDR", "TOKEN", "222");
    let prose = made("QH8HDR", "PROSE", "444");
    let link = made("QH8BODY", "ENCODED", "333");
    let body_prose = made("QH8BODY", "PROSE", "222");
    let har = serde_json::json!({
            "log": {
                "version": "1.2",
                "entries": [{
                    "request": {
                        "method": "POST",
                        "url": "https://example.test/items?page=2&sort=asc",
                        "headers": [
                            {"name": "Accept", "value": "application/json"},
                            {"name": "Cache-Control", "value": "no-cache"},
                            {"name": "X-Custom", "value": format!("user=foo&password={password}")},
                            {"name": "X-Custom", "value": format!("user=foo&token={token}")},
                            {"name": "X-Custom", "value": format!("The password is {prose}")}
                        ],
                        "postData": {
                            "mimeType": "text/html",
                            "text": format!("<p>widget</p><a href=\"/%72eset/{link}\">reset</a><p>The password is {body_prose}</p>")
                        }
                    },
                    "response": {
                        "status": 200,
                        "statusText": "OK",
                        "headers": [{"name": "Content-Type", "value": "text/html"}],
                        "content": {
                            "mimeType": "text/html",
                            "text": format!("<p>keep me</p><a href=\"/%72eset/short\">x</a><p>The password is {body_prose}</p>")
                        }
                    },
                    "timings": {"wait": 1.0}
                }]
            }
        })
        .to_string();

    let report = inspect_har(
        har.as_bytes(),
        &HarFilter {
            include_bodies: true,
            reveal_secrets: false,
            ..HarFilter::default()
        },
    )
    .unwrap();
    let shown = serde_json::to_string(&report).unwrap();
    for secret in [
        password.as_str(),
        token.as_str(),
        prose.as_str(),
        link.as_str(),
        body_prose.as_str(),
        "/%72eset/short",
    ] {
        assert!(!shown.contains(secret), "secret leaked in report: {secret} in {shown}");
    }
    for plain in ["page=2", "sort=asc", "Accept", "no-cache", "widget", "keep me"] {
        assert!(shown.contains(plain), "harmless value lost: {plain} in {shown}");
    }
    let exported = export_sanitized_har_json(&report).unwrap();
    for secret in [&password, &token, &prose] {
        assert!(!exported.contains(secret.as_str()), "secret leaked in export: {secret}");
    }
}

#[test]
fn custom_and_standard_ip_headers_are_redacted() {
    let har = serde_json::json!({
        "log": {
            "version": "1.2",
            "entries": [{
                "startedDateTime": "2026-01-01T00:00:00Z",
                "request": {
                    "method": "GET",
                    "url": "https://example.test/api/items",
                    "headers": [
                        {"name": "X-Forwarded-For", "value": "192.0.2.1"},
                        {"name": "X-Real-IP", "value": "198.51.100.4"},
                        {"name": "CF-Connecting-IP", "value": "2001:db8::1"},
                        {"name": "Forwarded", "value": "for=192.0.2.43"}
                    ],
                    "queryString": []
                },
                "response": {
                    "status": 200,
                    "headers": [
                        {"name": "Content-Type", "value": "application/json"},
                        {"name": "X-Upstream-IP", "value": "203.0.113.7"}
                    ],
                    "content": {"size": 2, "mimeType": "application/json"}
                },
                "timings": {"wait": 1.0}
            }]
        }
    })
    .to_string();

    let report = inspect_har(har.as_bytes(), &HarFilter::default()).unwrap();
    let entry = &report.entries[0];
    for h in &entry.request_headers {
        assert!(h.redacted, "expected request header {} to be redacted", h.name);
        assert_eq!(h.value, REDACTED_VALUE);
    }
    let upstream = entry
        .response_headers
        .iter()
        .find(|h| h.name == "X-Upstream-IP")
        .unwrap();
    assert!(upstream.redacted);
    assert_eq!(upstream.value, REDACTED_VALUE);
    let ct = entry
        .response_headers
        .iter()
        .find(|h| h.name == "Content-Type")
        .unwrap();
    assert!(!ct.redacted);
}
