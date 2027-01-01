use std::io::{BufRead, Read};

pub(super) struct Request {
    pub path: String,
    pub length: usize,
    pub range: Option<String>,
    pub take: Option<String>,
}

// A test driver supplies a fresh token over a private pipe, never the command line.
pub(super) fn read_token(input: impl Read) -> Option<String> {
    let mut token = String::new();
    input.take(65).read_to_string(&mut token).ok()?;
    (token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit())).then_some(token)
}

/// Check the whole header before reading a body, serving a file or calling the broker.
pub(super) fn read(input: &mut impl BufRead, port: u16, token: Option<&str>) -> Option<Request> {
    let mut headers = input.take(32 * 1024);
    let mut line = String::new();
    headers.read_line(&mut line).ok()?;
    let (method, target) = line.strip_suffix(" HTTP/1.1\r\n")?.split_once(' ')?;
    let path = target.split('?').next()?;
    if !path.starts_with('/') || path.contains(['\\', ':', ' ']) || path.contains("..") {
        return None;
    }
    let mut host = None;
    let mut origin = None;
    let mut site = None;
    let mut authorization = None;
    let mut length = None;
    let mut range = None;
    let mut take = None;
    let mut header = String::new();
    loop {
        header.clear();
        headers.read_line(&mut header).ok()?;
        let field = header.strip_suffix("\r\n")?;
        if field.is_empty() {
            break;
        }
        let (key, value) = field.split_once(':')?;
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') || value.contains('\r') {
            return None;
        }
        let slot = match key.to_ascii_lowercase().as_str() {
            "host" => &mut host,
            "origin" => &mut origin,
            "sec-fetch-site" => &mut site,
            "authorization" => &mut authorization,
            "content-length" => &mut length,
            "range" => &mut range,
            "x-take" => &mut take,
            "transfer-encoding" => return None,
            _ => continue,
        };
        if slot.replace(value.trim_matches([' ', '\t']).to_owned()).is_some() {
            return None;
        }
    }

    let host = host?;
    if host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}") {
        return None;
    }
    let length = length.as_deref().unwrap_or("0").parse().ok()?;
    if length > 64 << 20 || (method == "GET" && length != 0) {
        return None;
    }
    let site = site.as_deref();
    let origin = origin.as_deref();
    if origin.is_some_and(|o| o != format!("http://{host}")) || !matches!(site, None | Some("same-origin" | "none")) {
        return None;
    }
    let driver = if let Some(auth) = authorization {
        if origin.is_some() || site.is_some() || auth.strip_prefix("Bearer ")? != token? {
            return None;
        }
        true
    } else {
        false
    };
    let page = origin.is_some() && site != Some("none");
    let allowed = match path {
        "/call" | "/events" | "/take" => method == "POST" && (page || driver),
        // The page must never choose a native path, inject an event or read the shell log.
        "/shell" | "/drop" | "/open" | "/quick-note" | "/clip" | "/log" | "/copied-picture" => {
            method == "POST" && driver
        }
        // Media elements can omit Origin on same-origin range requests.
        p if p.starts_with("/ffmedia/") => method == "GET" && (site == Some("same-origin") || driver),
        _ => method == "GET",
    };
    (allowed && (path == "/take") == take.is_some()).then(|| Request {
        path: path.to_owned(),
        length,
        range,
        take,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "Origin: http://127.0.0.1:4890\r\nSec-Fetch-Site: same-origin\r\n";
    const DRIVER: &str = "Authorization: Bearer sample\r\n";

    fn check(line: &str, fields: &str) -> Option<Request> {
        let message = format!("{line} HTTP/1.1\r\nHost: 127.0.0.1:4890\r\n{fields}\r\n");
        read(&mut message.as_bytes(), 4890, Some("sample"))
    }

    #[test]
    fn the_page_can_call_poll_record_and_play_media() {
        assert!(check("GET /", "Sec-Fetch-Site: none\r\n").is_some());
        assert!(check("GET /assets/app.js", PAGE).is_some());
        assert!(check("POST /call", PAGE).is_some());
        assert!(check("POST /events", PAGE).is_some());
        let capture = check("POST /take", &format!("{PAGE}X-Take: {{}}\r\nContent-Length: 20\r\n")).unwrap();
        assert_eq!(capture.path, "/take");
        assert_eq!(capture.take.as_deref(), Some("{}"));
        assert_eq!(capture.length, 20);
        let media = check(
            "GET /ffmedia/item",
            "Range: bytes=5-\r\nSec-Fetch-Site: same-origin\r\n",
        )
        .unwrap();
        assert_eq!(media.range.as_deref(), Some("bytes=5-"));
        assert!(check("GET /ffmedia/item", "").is_none());
        assert!(check("GET /ffmedia/item", "Sec-Fetch-Site: same-site\r\n").is_none());
    }

    #[test]
    fn only_the_driver_can_control_the_shell_even_from_the_local_page() {
        for path in ["/shell", "/drop", "/open", "/quick-note", "/clip", "/log"] {
            let line = format!("POST {path}");
            assert!(check(&line, DRIVER).is_some());
            assert!(check(&line, "").is_none());
            assert!(check(&line, PAGE).is_none());
            assert!(check(&line, &format!("{PAGE}{DRIVER}")).is_none());
            assert!(check(&format!("GET {path}"), DRIVER).is_none());
        }
        assert!(check("POST /call", DRIVER).is_some());
        assert!(check("POST /call", "Authorization: Bearer wrong\r\n").is_none());
        assert!(check("POST /call", &format!("Origin: null\r\n{DRIVER}")).is_none());
        assert!(check("POST /call", &format!("{DRIVER}{DRIVER}")).is_none());
        let no_token = format!("POST /call HTTP/1.1\r\nHost: 127.0.0.1:4890\r\n{DRIVER}\r\n");
        assert!(read(&mut no_token.as_bytes(), 4890, None).is_none());
    }

    #[test]
    fn the_browser_origin_must_match_the_loopback_host_and_listening_port() {
        for fields in [
            "",
            "Origin: null\r\n",
            "Origin: https://example.test\r\n",
            "Origin: http://localhost:4890\r\n",
            "Origin: http://127.0.0.1:4891\r\n",
            "Origin: http://127.0.0.1:4890/\r\n",
            "Origin: http://127.0.0.1:4890\r\nSec-Fetch-Site: cross-site\r\n",
            "Origin: http://127.0.0.1:4890\r\noRiGiN: null\r\n",
            "Origin: http://127.0.0.1:4890\r\nhost: 127.0.0.1:4890\r\n",
        ] {
            assert!(check("POST /call", fields).is_none());
            assert!(check("POST /events", fields).is_none());
            assert!(check("POST /take", &format!("{fields}X-Take: {{}}\r\n")).is_none());
        }
        for host in [
            "localhost:4890",
            "example.test:4890",
            "127.0.0.1:4891",
            "localhost.example.test:4890",
        ] {
            let message = format!("POST /call HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}\r\n\r\n");
            assert_eq!(
                read(&mut message.as_bytes(), 4890, None).is_some(),
                host == "localhost:4890"
            );
        }
    }

    #[test]
    fn invalid_methods_and_ambiguous_or_oversized_headers_are_refused() {
        for line in [
            "GET /call",
            "OPTIONS /call",
            "POST /take",
            "GET /../file",
            "GET /C:\\file",
        ] {
            assert!(check(line, PAGE).is_none());
        }
        for field in [
            "Content-Length: 70000000",
            "Content-Length: 2\r\nContent-Length: 1",
            "Transfer-Encoding: chunked",
            " Origin: null",
        ] {
            assert!(check("POST /call", &format!("{PAGE}{field}\r\n")).is_none());
        }
        assert!(check("POST /call", &format!("{PAGE}X-Test: {}\r\n", "a".repeat(32768))).is_none());
    }

    #[test]
    fn the_pipe_requires_one_complete_token() {
        assert!(read_token("a".repeat(64).as_bytes()).is_some());
        for invalid in [String::new(), "a".repeat(63), "a".repeat(65), "z".repeat(64)] {
            assert!(read_token(invalid.as_bytes()).is_none());
        }
    }
}
