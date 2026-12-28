//! A native link menu can propose a public address for review. Never interpret
//! a page's text as a search, a local project or an external browser command.
use super::{address, library};
use tauri::Url;

pub(super) fn destination(input: &str) -> Option<Url> {
    // Enforce the reader limit before allocating or parsing page-controlled text.
    if input.len() > 4096 {
        return None;
    }
    let (scheme, rest) = input.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https") || input.trim() != input {
        return None;
    }
    // Check before the URL parser resolves dot segments or encoded equivalents.
    let route = rest.split(['?', '#']).next()?;
    if route
        .split('/')
        .skip(1)
        .any(|part| part.contains('%') || matches!(part, "." | ".."))
    {
        return None;
    }
    let address::Intent::Read(url) = address::classify(input, "") else {
        return None;
    };
    // Require the library's public host and non-secret path checks. Use the
    // original URL for review, since stripping a query could change the page.
    library::clean(&url)?;
    if url
        .query_pairs()
        .any(|(name, value)| library::opaque(&name) || value.split([' ', '+']).any(library::opaque))
    {
        return None;
    }
    Some(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_the_reviewed_route_and_query() {
        for input in [
            "https://sample.example.org/class",
            "https://www.example.org/search?q=C%2B%2B+guide&page=2",
            "https://example.org/docs/?lang=en&topic=rust&topic=vue",
        ] {
            assert_eq!(destination(input).unwrap().as_str(), input);
        }
    }

    #[test]
    fn a_website_cannot_propose_local_or_ambiguous_destinations() {
        for input in [
            "example.org",
            "//example.org/",
            "http://example.org/",
            "javascript:alert(1)",
            "file:///tmp/note",
            "tauri://localhost/",
            "https://localhost/",
            "https://server.private/",
            "https://127.1/",
            "https://[::1]/",
            "https://example.org:11434/",
            "https://@example.org/",
            "https://example.org@other.org/",
            "https://example.org\\@other.org/",
            "https://exam\nple.org/",
            "https://example.org/\u{202e}docs",
            "https://example.org/guide ",
        ] {
            assert!(destination(input).is_none(), "{input}");
        }
    }

    #[test]
    fn refuses_private_links_instead_of_silently_opening_a_different_page() {
        for input in [
            "https://example.org/invite/test",
            "https://example.org/%72eset/abc",
            "https://example.org/login/../docs",
            "https://example.org/login/%2E./docs",
            "https://example.org/4c7bf192ac58",
            "https://example.org/#private",
            "https://example.org/?%63ode=abc",
            "https://example.org/?q=first&ticket=abc",
            "https://example.org/?q=%74oken",
            "https://example.org/?q=4c7bf192ac58",
            "https://example.org/?nonce=abc",
            "https://example.org/?q=%00",
        ] {
            assert!(destination(input).is_none(), "{input}");
        }
    }
}
