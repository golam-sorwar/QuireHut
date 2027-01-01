//! The address of a link that a person opens in another tab.
use tauri::Url;
use web_engine::site_policy::{decide, Verdict, Visit};

pub(super) fn destination(input: &str) -> Option<Url> {
    let url = Url::parse(input).ok()?;
    let visit = Visit {
        main: true,
        ..Visit::default()
    };
    match decide(&url, visit) {
        Verdict::Open => Some(url),
        Verdict::Secure(url) => Some(url),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_keeps_its_complete_address() {
        for input in [
            "https://sample.example.org/class",
            "https://www.example.org/search?q=C%2B%2B+guide&page=2",
            "https://example.org/docs/?lang=en&topic=rust&topic=vue",
            "https://example.org/wiki/Rust#History",
            "https://example.org/login?state=4c7bf192ac58",
            "https://example.org:8443/",
        ] {
            assert_eq!(destination(input).unwrap().as_str(), input);
        }
        assert_eq!(
            destination("http://example.org/").unwrap().as_str(),
            "https://example.org/"
        );
    }

    #[test]
    fn a_link_cannot_reach_this_computer_the_network_or_another_program() {
        for input in [
            "example.org",
            "//example.org/",
            "javascript:alert(1)",
            "file:///tmp/note",
            "data:text/html,x",
            "tauri://localhost/",
            "https://localhost/",
            "http://localhost:3000/",
            "https://server.private/",
            "https://127.1/",
            "https://2130706433/",
            "https://[::1]/",
            "https://[::ffff:127.0.0.1]/",
        ] {
            assert!(destination(input).is_none(), "{input}");
        }
    }
}
