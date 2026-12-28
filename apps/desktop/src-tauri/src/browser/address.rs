//! Classify an explicit submission without looking up a host. Only Read and
//! Search candidates can go to the reader, which must separately pin public DNS.
use std::net::IpAddr;
use tauri::Url;

#[derive(Debug)]
pub enum Intent {
    Read(Url),
    Search(Url),
    External(Url),
    Reject(&'static str),
}

const EDIT: Intent = Intent::Reject("Check the address or enter a few search words. Nothing was sent.");
const PRIVATE: Intent = Intent::Reject("Remove private details, file paths or credentials before trying again.");

fn invisible(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
}

fn sensitive(text: &str) -> bool {
    const MARKERS: &[&str] = &[
        "token",
        "password",
        "passwd",
        "secret",
        "authorization",
        "bearer",
        "cookie",
        "credential",
        "credentials",
        "accesskey",
        "apikey",
        "sessionid",
        "session",
        "signature",
        "sig",
        "auth",
        "otp",
        "jwt",
        "ghp",
        "gho",
        "ghs",
        "sk",
    ];
    let lower = text.to_ascii_lowercase();
    lower.split(|c: char| !c.is_ascii_alphanumeric()).any(|part| {
        MARKERS.contains(&part)
            || part.starts_with("eyj")
            || part.starts_with("akia")
            || (part.len() >= 24 && part.bytes().any(|b| b.is_ascii_digit()))
            || (part.len() >= 20 && part.bytes().all(|b| b.is_ascii_hexdigit()))
    }) || lower.contains("api_key")
        || lower.contains("api-key")
        || lower.contains("github_pat")
}

fn search(input: &str, engine: &str) -> Intent {
    // False negatives are safer than turning an unknown local identifier into
    // a search. The caller still presents the query and engine before sending.
    if input.is_empty()
        || !input
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '+' | '?'))
        || input.split_whitespace().any(|word| {
            word.chars().count() > 32
                || word.chars().filter(char::is_ascii_digit).count() >= 6
                || !word.chars().any(char::is_alphanumeric)
        })
        || !input.chars().any(char::is_alphabetic)
    {
        return EDIT;
    }
    let Ok(mut url) = Url::parse(match engine {
        "duckduckgo" => "https://html.duckduckgo.com/html/",
        "google" => "https://www.google.com/search",
        "bing" => "https://www.bing.com/search",
        _ => return Intent::Reject("Choose a supported search engine."),
    }) else {
        return EDIT;
    };
    url.query_pairs_mut().append_pair("q", input);
    Intent::Search(url)
}

fn public_name(host: &str) -> bool {
    const PRIVATE_SUFFIXES: &[&str] = &[
        "local",
        "localhost",
        "localdomain",
        "internal",
        "lan",
        "home",
        "arpa",
        "test",
        "invalid",
        "example",
        "onion",
        "corp",
    ];
    host.rsplit_once('.')
        .is_some_and(|(_, suffix)| !PRIVATE_SUFFIXES.contains(&suffix))
        && host.len() <= 253
        && host.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

fn looks_like_file(host: &str) -> bool {
    const EXTENSIONS: &[&str] = &[
        "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "json", "csv", "log", "md", "jpeg", "jpg", "png",
        "webp", "heic", "zip", "env", "pem", "key", "js", "html", "php",
    ];
    host.rsplit_once('.').is_some_and(|(_, ext)| EXTENSIONS.contains(&ext))
}

fn service_url(url: &Url) -> bool {
    let path = url.path().to_ascii_lowercase();
    matches!(url.port(), Some(1025 | 1026 | 1420 | 4801 | 8025 | 8026 | 9222 | 11434))
        || path.contains('%')
        || matches!(
            path.trim_start_matches('/').split('/').next(),
            Some("api" | "v1" | "json" | "devtools")
        )
}

/// Only a deliberate address-bar submission may propose a plain word as a
/// query. The same text from a link, saved address or redirect stays invalid.
/// Nothing resolves or connects until the separate destination review.
pub fn submitted(input: &str, engine: &str) -> Intent {
    let word = input.trim_matches(' ');
    if word.is_empty() || !word.chars().all(char::is_alphabetic) {
        return classify(input, engine);
    }
    if sensitive(word) || word.chars().any(invisible) {
        return PRIVATE;
    }
    if matches!(
        word.to_ascii_lowercase().as_str(),
        "localhost" | "local" | "localdomain" | "internal" | "intranet" | "corp" | "lan" | "vpn" | "router" | "gateway"
    ) {
        return Intent::Reject("For a local site, enter its full address. Nothing was sent.");
    }
    search(word, engine)
}

pub fn classify(input: &str, engine: &str) -> Intent {
    if input.chars().any(invisible) || input.contains(['\\', '@']) || sensitive(input) {
        return PRIVATE;
    }
    let input = input.trim();
    if let Some(words) = input.strip_prefix("? ") {
        return search(words.trim(), engine);
    }
    if input.contains(char::is_whitespace) {
        return search(input, engine);
    }
    let explicit = input
        .split_once("://")
        .is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"));
    let text = if explicit {
        input.to_owned()
    } else {
        format!("https://{input}")
    };
    let authority = text
        .split_once("://")
        .map_or("", |(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or(""));
    if authority.is_empty() || authority.contains('%') || authority.ends_with(':') || !explicit && input.contains("://")
    {
        return EDIT;
    }
    let Ok(mut url) = Url::parse(&text) else { return EDIT };
    let Some(host) = url.host_str() else { return EDIT };
    if (!explicit && looks_like_file(host))
        || url.port() == Some(0)
        || host.ends_with('.')
        || host.ends_with(".localhost")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url.query_pairs().any(|(key, value)| {
            matches!(
                key.to_ascii_lowercase().as_str(),
                "code" | "key" | "state" | "ticket" | "access" | "sid"
            ) || sensitive(&key)
                || sensitive(&value)
                || key.contains(['%', '@'])
                || value.contains(['%', '@'])
                || key.chars().chain(value.chars()).any(invisible)
        })
    {
        return PRIVATE;
    }
    let ip = host.trim_matches(['[', ']']).parse::<IpAddr>().ok();
    // Require canonical numeric spelling. The URL parser otherwise treats
    // decimal integers, abbreviated addresses and octal as equivalent IPs.
    if ip.is_some()
        && !authority.eq_ignore_ascii_case(host)
        && !authority
            .to_ascii_lowercase()
            .strip_prefix(host)
            .is_some_and(|s| s.starts_with(':'))
    {
        return EDIT;
    }
    let loopback = host == "localhost" || ip.is_some_and(|a| a.is_loopback());
    if loopback {
        if service_url(&url) || (!explicit && url.port().is_none()) {
            return EDIT;
        }
        if !explicit && url.set_scheme("http").is_err() {
            return EDIT;
        }
        return Intent::External(url);
    }
    if ip.is_some() || !public_name(host) {
        return if explicit && !service_url(&url) {
            Intent::External(url)
        } else {
            EDIT
        };
    }
    if url.scheme() == "https" && url.port().is_none() {
        Intent::Read(url)
    } else if explicit {
        Intent::External(url)
    } else {
        EDIT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_public_https_name_is_read_internally() {
        for input in [
            "example.org/docs",
            "HTTPS://example.org/docs",
            "https://EXAMPLE.ORG:443/docs",
        ] {
            let Intent::Read(url) = classify(input, "") else {
                panic!("{input}")
            };
            assert_eq!(url.as_str(), "https://example.org/docs");
        }
        for input in [
            "http://example.org",
            "https://example.org:8080",
            "http://intranet",
            "https://erp.local",
            "https://127.0.0.1:8000",
            "https://[::1]:8000",
            "https://1.1.1.1",
        ] {
            let Intent::External(url) = classify(input, "") else {
                panic!("{input}")
            };
            assert!(url.as_str().starts_with(input));
        }
        for input in ["localhost:8000/roles", "[::1]:8000/roles", "127.0.0.1:8000/roles"] {
            let Intent::External(url) = classify(input, "") else {
                panic!("{input}")
            };
            assert_eq!(url.as_str(), format!("http://{input}"));
        }
    }

    #[test]
    fn single_word_search_requires_an_explicit_choice() {
        assert!(matches!(classify("Laravel", "google"), Intent::Reject(_)));
        let Intent::Search(url) = classify("? Laravel", "google") else {
            panic!()
        };
        assert_eq!(url.as_str(), "https://www.google.com/search?q=Laravel");
        for bad in [
            "? password",
            "? /tmp/log",
            "? 123456",
            "? site.local",
            "? name@site.org",
        ] {
            assert!(matches!(classify(bad, "google"), Intent::Reject(_)));
        }
    }

    #[test]
    fn only_a_typed_word_can_propose_a_search_for_review() {
        for word in ["Laravel", "rust", "東京", "café"] {
            let Intent::Search(url) = submitted(word, "google") else {
                panic!("{word}");
            };
            assert_eq!(url.origin().ascii_serialization(), "https://www.google.com");
            assert_eq!(url.query_pairs().next().unwrap().1, word);
            assert!(matches!(classify(word, "google"), Intent::Reject(_)));
        }
        for word in [
            "localhost",
            "Internal",
            "intranet",
            "vpn",
            "corp",
            "router",
            "password",
            "token",
            "bearer",
            "auth",
            "hello\n",
            "release-abc",
            "0x7f000001",
        ] {
            assert!(matches!(submitted(word, "google"), Intent::Reject(_)), "{word}");
        }
        assert!(matches!(
            submitted("Laravel", "https://other.invalid"),
            Intent::Reject(_)
        ));
        assert!(matches!(submitted("localhost:8000", "google"), Intent::External(_)));
    }

    #[test]
    fn ordinary_multiword_search_has_one_encoded_query_and_a_fixed_destination() {
        for (engine, endpoint) in [
            ("duckduckgo", "https://html.duckduckgo.com/html/"),
            ("google", "https://www.google.com/search"),
            ("bing", "https://www.bing.com/search"),
        ] {
            let Intent::Search(url) = classify("C++ Laravel error", engine) else {
                panic!("{engine}")
            };
            assert_eq!(url.as_str(), format!("{endpoint}?q=C%2B%2B+Laravel+error"));
        }
        assert!(matches!(
            classify("Laravel error", "https://other.invalid"),
            Intent::Reject(_)
        ));
    }

    #[test]
    fn never_guess_a_destination_for_private_ambiguous_or_malformed_input() {
        for input in [
            "",
            "internal",
            "company.lan",
            "127.1:3000",
            "0x7f000001:3000",
            "2130706433",
            "https://127.1:3000",
            "http://localhost:8025/",
            "localhost:1420",
            "localhost:3099/api/messages",
            "[::1]:11434",
            "localhost:8000/%61pi",
            "file:///tmp/test",
            "ipc://localhost/call",
            "tauri://localhost",
            "http://tauri.localhost",
            "http://qhfixture.localhost/app",
            "data:text/html,test",
            "javascript:alert(1)",
            "https:///site.org",
            "https://@site.org",
            "https://user:pass@site.org",
            "https://site.org/?%74oken=a",
            "https://site.org/?code=x",
            "https://site.org/#credential",
            "https://site.org/?return=%0A",
            "send user@example.org",
            "personal.pdf",
            "tax.xlsx",
            "logs.json",
            "/tmp/personal.txt",
            "C:\\work\\log.txt",
            "first error\nsecond error",
            "first error\n",
            "Bearer abc",
            "github_pat_1234abcd",
            "my otp 123456",
            "auth session",
            "example.org\u{202e}test",
        ] {
            let Intent::Reject(message) = classify(input, "duckduckgo") else {
                panic!("{input}")
            };
            assert!(!message.is_empty());
            assert!(matches!(submitted(input, "duckduckgo"), Intent::Reject(_)), "{input}");
        }
    }
}
