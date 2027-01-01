//! Classify an explicit submission without looking up a host.
use std::net::{IpAddr, Ipv6Addr};
use tauri::Url;

#[derive(Debug)]
pub enum Intent {
    Open(Url),
    Search(Url),
    External(Url),
    Reject(&'static str),
}

const EDIT: Intent = Intent::Reject("Check the address or enter a few search words. Nothing was sent.");
const PRIVATE: Intent = Intent::Reject("Remove private details, file paths or credentials before trying again.");
const SPACES: [char; 2] = [' ', '\u{3000}'];
const ENGINES: &[(&str, &str)] = &[
    ("duckduckgo", "https://html.duckduckgo.com/html/"),
    ("google", "https://www.google.com/search"),
    ("bing", "https://www.bing.com/search"),
];

/// An address of a public site that may be kept or handed over. Websites themselves follow `site_policy`.
pub fn allowed(url: &Url) -> bool {
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.as_str().len() > 4096
    {
        return false;
    }
    let Some(domain) = url.domain() else {
        return false;
    };
    let Some((_, suffix)) = domain.rsplit_once('.') else {
        return false;
    };
    domain.len() <= 253
        && domain.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        && suffix.len() >= 2
        && !matches!(
            suffix,
            "localhost"
                | "local"
                | "home"
                | "lan"
                | "internal"
                | "corp"
                | "localdomain"
                | "intranet"
                | "private"
                | "onion"
                | "arpa"
                | "alt"
                | "invalid"
                | "test"
                | "example"
        )
        && !url.query_pairs().any(|(key, _)| {
            matches!(
                key.to_ascii_lowercase().as_str(),
                "token"
                    | "access_token"
                    | "id_token"
                    | "refresh_token"
                    | "api_key"
                    | "apikey"
                    | "key"
                    | "password"
                    | "secret"
                    | "authorization"
                    | "code"
                    | "signature"
                    | "session"
            )
        })
}

fn invisible(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
}

pub(super) fn sign_in_credential(word: &str) -> bool {
    matches!(word, "accesstoken" | "idtoken" | "refreshtoken" | "clientsecret")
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
            || sign_in_credential(part)
            || part.starts_with("eyj")
            || part.starts_with("akia")
            || (part.len() >= 24 && part.bytes().any(|b| b.is_ascii_digit()))
            || (part.len() >= 20 && part.bytes().all(|b| b.is_ascii_hexdigit()))
    }) || lower.contains("api_key")
        || lower.contains("api-key")
        || lower.contains("github_pat")
}

/// Check the decoded query of an Intent::Search before offering to send it.
/// These are warning signs, not exceptions to the credential rejection above.
pub fn search_needs_confirmation(url: &Url) -> bool {
    url.query_pairs()
        .any(|(key, query)| key == "q" && looks_private(&query))
}

pub(super) fn safe_heading(text: &str) -> bool {
    let lower = search_comparison(text);
    !lower.contains(['@', '?', '#', '=', '/', '\\'])
        && !text.chars().any(invisible)
        && !sensitive(&lower)
        && !looks_private(text)
}

fn looks_private(query: &str) -> bool {
    let lower = search_comparison(query);
    let mut previous = "";
    for word in lower.split(|c: char| !c.is_alphanumeric()).filter(|s| !s.is_empty()) {
        if matches!(word, "passphrase" | "passcode" | "pin" | "cvv")
            || matches!(
                (previous, word),
                ("api" | "access" | "private" | "recovery", "key" | "keys")
                    | (
                        "verification" | "security" | "login" | "backup" | "recovery" | "reset" | "time" | "onetime",
                        "code" | "codes"
                    )
                    | ("seed" | "recovery", "phrase")
                    | ("card", "number")
            )
            || (word.is_ascii() && (word.len() >= 20 || (word.len() >= 12 && word.bytes().any(|b| b.is_ascii_digit()))))
        {
            return true;
        }
        previous = word;
    }
    query.chars().filter(|c| c.is_numeric()).count() >= 6
        || query.split(SPACES).any(|part| {
            part.len() >= 8
                && part.bytes().any(|b| b.is_ascii_uppercase())
                && part.bytes().any(|b| b.is_ascii_lowercase())
                && part.bytes().any(|b| b.is_ascii_digit())
                && part.bytes().any(|b| b.is_ascii_punctuation())
        })
}

// Alphabetic includes some dependent vowels but misses other marks, such as
// viramas, Thai tones and Japanese dakuten. Require a base for both kinds.
fn mark(c: char) -> bool {
    matches!(c as u32,
        0x0300..=0x034e | 0x0350..=0x036f | 0x0610..=0x061a | 0x064b..=0x065f | 0x0670 |
        0x0900..=0x0903 | 0x093a..=0x093c | 0x093e..=0x094f | 0x0951..=0x0957 | 0x0962..=0x0963 |
        0x0981..=0x0983 | 0x09bc | 0x09be..=0x09c4 | 0x09c7..=0x09c8 | 0x09cb..=0x09cd | 0x09d7 |
        0x09e2..=0x09e3 | 0x09fe | 0x0e31 | 0x0e34..=0x0e3a | 0x0e47..=0x0e4e | 0x3099..=0x309a)
}

// Check full-width ASCII and marked letters without changing the query sent.
fn search_comparison(text: &str) -> String {
    text.chars()
        .filter(|&c| !mark(c))
        .map(|c| match c {
            '\u{ff01}'..='\u{ff5e}' => char::from((c as u32 - 0xfee0) as u8).to_ascii_lowercase(),
            _ => c.to_ascii_lowercase(),
        })
        .collect()
}

// Two short decimal parts can also be an abbreviated IPv4 address. Accept
// them only in a phrase or after the person has chosen a search explicitly.
fn short_number(word: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if word.len() > 1 && word.starts_with('0') && !word.starts_with("0.") {
        return false;
    }
    match word.split_once('.') {
        Some((whole, fraction)) => whole.len() <= 2 && word.len() <= 6 && digits(whole) && digits(fraction),
        None => word.len() <= 5 && digits(word),
    }
}

fn punctuation(c: char) -> bool {
    "'’‘\"“”!?+&,;()–—…،؛؟、！？।".contains(c)
}

fn search_word(word: &str) -> bool {
    if word.chars().count() > 32
        || word.chars().filter(|c| c.is_numeric()).count() >= 6
        || word.trim_end_matches('?').contains('?')
    {
        return false;
    }
    if short_number(word) || matches!(word, "&" | "–" | "—" | "-") {
        return true;
    }
    let arabic_letter = |c: char| matches!(c as u32, 0x0620..=0x063f | 0x0641..=0x064a | 0x0671..=0x06d3);
    let mut base = None;
    let mut chars = word.chars().peekable();
    while let Some(c) = chars.next() {
        if mark(c) {
            if base.is_none() {
                return false;
            }
            continue;
        }
        // A Persian half-space belongs between letters, never in an address.
        if c == '\u{200c}' {
            if !base.is_some_and(arabic_letter) || !chars.peek().copied().is_some_and(arabic_letter) {
                return false;
            }
        } else if !c.is_alphanumeric() && c != '-' && !punctuation(c) {
            return false;
        }
        base = c.is_alphabetic().then_some(c);
    }
    word.chars().any(char::is_alphanumeric)
}

fn local_label(part: &str) -> bool {
    const LOCAL: &[&str] = &[
        "localhost",
        "broadcasthost",
        "local",
        "localdomain",
        "internal",
        "intranet",
        "corp",
        "lan",
        "vpn",
        "router",
        "gateway",
        "loopback",
        "nas",
        "printer",
        "fileserver",
    ];
    let label = part.trim_end_matches(char::is_numeric);
    let suffix = &part[label.len()..];
    LOCAL.contains(&label)
        || (!label.is_empty() && suffix.len() > 1 && suffix.starts_with('0'))
        || part
            .strip_prefix("0x")
            .is_some_and(|hex| hex.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn search(input: &str, engine: &str) -> Intent {
    // False negatives are safer than turning an unknown local identifier into
    // a search. The caller still presents the query and engine before sending.
    const PASSWORD_TOPICS: &[&str] = &[
        "manager",
        "managers",
        "management",
        "generator",
        "generators",
        "policy",
        "policies",
        "security",
        "recovery",
        "reset",
        "strength",
        "storage",
        "requirements",
    ];
    if !input.chars().any(char::is_alphabetic) && !short_number(input) {
        return EDIT;
    }
    let single = !input.contains(SPACES);
    let mut words = input.split(SPACES).filter(|w| !w.is_empty()).peekable();
    while let Some(word) = words.next() {
        // A sentence may end with a stop, but a stop between labels is an
        // address or file name. Never discard punctuation from the query.
        let bare = if single {
            word.strip_suffix('。')
        } else {
            word.strip_suffix(['.', '。', ':'])
        }
        .unwrap_or(word);
        if !search_word(bare) {
            return EDIT;
        }
        let lower = search_comparison(word);
        // Distinguish a security topic from an assignment or an unknown
        // value. Check every other word, including the topic noun, as usual.
        let topic = word.eq_ignore_ascii_case("password")
            && words.peek().is_some_and(|next| {
                let noun = next.trim_end_matches(|c| punctuation(c) || c == '.');
                PASSWORD_TOPICS.iter().any(|topic| noun.eq_ignore_ascii_case(topic))
            });
        if !topic && (sensitive(word) || (lower != word && sensitive(&lower))) {
            return PRIVATE;
        }
        // A Unicode spelling can hide a local name, so also check the
        // canonical host label the address bar would navigate to.
        let mut forms = vec![lower.clone()];
        if !lower.is_ascii() {
            if let Some(domain) = Url::parse(&format!("https://{bare}"))
                .ok()
                .and_then(|url| url.domain().map(str::to_owned))
            {
                forms.push(search_comparison(&domain));
            }
        }
        if (single
            && (word.contains('-')
                || (word.contains(char::is_numeric) && !short_number(word))
                || forms.iter().any(|form| {
                    matches!(
                        form.trim_matches(|c: char| !c.is_alphanumeric()),
                        "home" | "private" | "admin" | "server" | "proxy" | "workstation"
                    )
                })))
            // A zero-padded machine number can follow a hyphen as in db-01.
            || forms.iter().any(|form| {
                form.match_indices("-0").any(|(i, _)| {
                    form[..i].ends_with(char::is_alphabetic) && form[i + 2..].starts_with(char::is_numeric)
                })
            })
            || forms.iter().any(|form| {
                form.split(|c: char| !c.is_alphanumeric()).any(|part| {
                    // Use the same host spelling as navigation, without resolving it.
                    local_label(part)
                        || (!part.is_ascii() && Url::parse(&format!("https://{part}"))
                            .is_ok_and(|url| url.domain().is_some_and(local_label)))
                })
            })
        {
            return Intent::Reject(LOCAL_WORD);
        }
    }
    let Some((_, endpoint)) = ENGINES.iter().find(|(name, _)| *name == engine) else {
        return Intent::Reject("Choose a supported search engine.");
    };
    let Ok(mut url) = Url::parse(endpoint) else {
        return EDIT;
    };
    url.query_pairs_mut().append_pair("q", input);
    Intent::Search(url)
}

// Live checks the encoded URL a second time. Keep the query rules (including
// Persian half-spaces) confined to the exact destinations we can produce.
fn encoded_search(url: &Url) -> Option<Intent> {
    let input = url.as_str();
    let (endpoint, _) = input.split_once('?')?;
    let (name, _) = ENGINES.iter().find(|(_, url)| *url == endpoint)?;
    // Decode keys before checking the words. Different engines can disagree
    // on which value wins if the same parameter appears more than once.
    let mut queries = url.query_pairs().filter(|(key, _)| key == "q");
    let (_, query) = queries.next()?;
    if queries.next().is_some() {
        return Some(PRIVATE);
    }
    match search(query.trim_matches(SPACES), name) {
        Intent::Search(candidate) if candidate.as_str() != input && !search_needs_confirmation(url) => None,
        Intent::Search(candidate) if candidate.as_str() != input => Some(PRIVATE),
        Intent::Search(candidate) if search_needs_confirmation(&candidate) => Some(Intent::Search(candidate)),
        Intent::Search(candidate) => Some(Intent::Open(candidate)),
        _ => Some(PRIVATE),
    }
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
    let word = input.trim_matches(SPACES);
    if short_number(word) {
        return Intent::Reject("To search for this number, type “? ” before it. Nothing was sent.");
    }
    if word.is_empty()
        || !word
            .trim_end_matches('。')
            .chars()
            .all(|c| c.is_alphabetic() || mark(c) || c == '\u{200c}' || punctuation(c))
    {
        return classify(input, engine);
    }
    search(word, engine)
}

const LOCAL_WORD: &str = "This can be the name of a device. To search for it, type “? ” before it. Nothing was sent.";

const LOCAL_ADDRESS: &str =
    "Addresses of devices and addresses made of numbers don’t open here. To search for this, type “? ” before it.";

/// Typed text that can only be meant as an address of a device or as one made of numbers. Never a search.
fn device(text: &str) -> bool {
    use web_engine::{site_policy, Failure};
    if matches!(text.as_bytes(), [drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic()) {
        return true;
    }
    let rest = text.split_once("://").map_or(text, |(_, rest)| rest);
    let place = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if place.contains(char::is_whitespace) {
        return false;
    }
    let port = |port: &str| (1..=5).contains(&port.len()) && port.bytes().all(|b| b.is_ascii_digit());
    let service = place
        .split_once(':')
        .is_some_and(|(name, end)| !name.contains('.') && name.contains(char::is_alphabetic) && port(end));
    let host = match place.strip_prefix('[').and_then(|host| host.split_once(']')) {
        Some((host, _)) => host,
        None if place.parse::<Ipv6Addr>().is_ok() => place,
        None => place.split(':').next().unwrap_or_default(),
    };
    let local = || {
        let url = Url::parse(&format!("https://{host}")).ok();
        let visit = site_policy::Visit {
            main: true,
            ..Default::default()
        };
        url.is_some_and(|url| {
            matches!(
                site_policy::decide(&url, visit),
                site_policy::Verdict::Refuse(Failure::OwnNetwork)
            )
        })
    };
    service
        || host.parse::<IpAddr>().is_ok()
        // Short forms such as 127.1 lead to this computer too.
        || host.starts_with("127.") && host.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        || host.eq_ignore_ascii_case("localhost")
        || rest.len() > place.len() && local_label(&host.to_lowercase())
        || host.contains('.') && local()
}

/// The web address in typed text, whatever words it contains.
fn website(text: &str) -> Option<Url> {
    use web_engine::site_policy::{decide, Verdict, Visit};
    if text.contains(['\\']) || text.chars().any(|c| c.is_whitespace() || invisible(c)) {
        return None;
    }
    let explicit = text.contains("://");
    let url = if explicit {
        Url::parse(text).ok()?
    } else {
        Url::parse(&format!("https://{text}")).ok()?
    };
    // A file name or an e-mail address is not a site, unless the person wrote https:// before it.
    if !url.username().is_empty() || url.password().is_some() || !explicit && looks_like_file(url.host_str()?) {
        return None;
    }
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

/// What typed text means while websites can open. `Read` opens at once. `Search` holds words that look private,
/// so the person is asked before they go to the search engine.
pub fn browse(input: &str, engine: &str) -> Intent {
    let text = input.trim();
    if let Some(url) = website(text) {
        return Intent::Open(url);
    }
    let words = text.strip_prefix("? ").map_or(text, str::trim);
    let ordinary = match submitted(input, engine) {
        Intent::External(url) => return Intent::External(url),
        Intent::Reject(LOCAL_WORD) if !text.contains(char::is_whitespace) => return Intent::Reject(LOCAL_WORD),
        _ if device(text) => return Intent::Reject(LOCAL_ADDRESS),
        Intent::Search(url) => !search_needs_confirmation(&url),
        _ => {
            !words.starts_with(['/', '~'])
                && !words.contains(['@', '\\'])
                && !sensitive(&search_comparison(words))
                && !looks_private(words)
        }
    };
    let scheme = text.split_once(':').map_or("", |(scheme, _)| scheme);
    if words.is_empty()
        || words.len() > 2048
        || words.chars().any(invisible)
        || text.contains("://")
        || ["about", "blob", "data", "file", "javascript", "view-source"]
            .iter()
            .any(|refused| scheme.eq_ignore_ascii_case(refused))
    {
        return EDIT;
    }
    let Some(endpoint) = endpoint(engine) else {
        return Intent::Reject("Choose a supported search engine.");
    };
    let Ok(mut url) = Url::parse(endpoint) else { return EDIT };
    url.query_pairs_mut().append_pair("q", words);
    if ordinary {
        Intent::Open(url)
    } else {
        Intent::Search(url)
    }
}

fn endpoint(engine: &str) -> Option<&'static str> {
    // The address in ENGINES is the version without scripts.
    if engine == "duckduckgo" {
        return Some("https://duckduckgo.com/");
    }
    ENGINES.iter().find(|(name, _)| *name == engine).map(|(_, url)| *url)
}

/// The words of a search that `browse` made.
pub fn searched(url: &Url) -> Option<String> {
    let page = url.as_str().split('?').next();
    let known = ["duckduckgo", "google", "bing"]
        .into_iter()
        .any(|engine| endpoint(engine) == page);
    url.query_pairs()
        .find(|(key, _)| known && key == "q")
        .map(|(_, words)| words.into_owned())
}

/// The shape a saved v1 address always had. Name rules tighten over time,
/// so a saved list is validated without them and never becomes unreadable
/// because a newer rule would refuse one of its entries today.
pub(super) fn saved(input: &str) -> bool {
    matches!(address_intent(input, "", false), Intent::Open(_))
}

pub fn classify(input: &str, engine: &str) -> Intent {
    address_intent(input, engine, true)
}

fn address_intent(input: &str, engine: &str, filter_names: bool) -> Intent {
    if input.contains(['\\', '@']) {
        return PRIVATE;
    }
    let input = input.trim_matches(SPACES);
    if let Some(words) = input.strip_prefix("? ") {
        return search(words.trim_matches(SPACES), engine);
    }
    if input.contains(char::is_whitespace) {
        return search(input, engine);
    }
    if input.chars().any(invisible) {
        return PRIVATE;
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
    if let Some(intent) = encoded_search(&url) {
        return intent;
    }
    if filter_names && sensitive(input)
        || (!explicit && looks_like_file(host))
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
        Intent::Open(url)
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
            let Intent::Open(url) = classify(input, "") else {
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
    fn punctuation_and_mixed_scripts_survive_a_search_and_live_destination_review() {
        for query in [
            "don't",
            "O’Connor",
            "What’s new, Tokyo?",
            "“Bread & butter” (easy!)",
            "বাংলা: কী খবর?",
            "東京、京都。",
            "كتاب Rust، كيف أبدأ؟",
            "ภาษาไทย – English",
            "می\u{200c}روم، Tokyo!",
            "password manager",
            "best Password generators?",
            "password recovery tips",
        ] {
            for input in [query.to_owned(), format!("? {query}")] {
                let Intent::Search(url) = submitted(&input, "bing") else {
                    panic!("{input}");
                };
                assert_eq!(url.query_pairs().count(), 1);
                assert_eq!(url.query_pairs().next().unwrap().1, query);
                assert!(!search_needs_confirmation(&url), "{query}");
                assert!(
                    matches!(classify(url.as_str(), ""), Intent::Open(_) | Intent::Search(_)),
                    "{query}"
                );
            }
        }
    }

    #[test]
    fn short_numbers_need_a_deliberate_search_choice() {
        for number in ["10.5", "3.14", "0.25", "42", "2025"] {
            let Intent::Reject(message) = submitted(number, "google") else {
                panic!("{number}");
            };
            assert!(message.contains("? "));
            let Intent::Search(url) = submitted(&format!("? {number}"), "google") else {
                panic!("{number}");
            };
            assert_eq!(url.query_pairs().next().unwrap().1, number);
            assert!(!search_needs_confirmation(&url));
        }
        assert!(matches!(submitted("version 10.5", "bing"), Intent::Search(_)));
    }

    #[test]
    fn punctuation_does_not_hide_hosts_paths_or_credentials() {
        for input in [
            "‘localhost’",
            "server!",
            "(db01)",
            "check (db01)",
            "check (db-01)",
            "look up ℓocalhost",
            "localhoſt",
            "ſerver",
            "ℎome",
            "check db-⓪①",
            "broadcasthost",
            "payroll?users",
            "find printer, please",
            "check 0x7f000001",
            "check (office.local)",
            "read notes.pdf.",
            "read /tmp/report",
            "192.168.0.10",
            "10.0.1",
            "127.1",
            "0177.1",
            "10.5:8000",
            "[::1]",
            "password hunter2",
            "password: manager",
            "password manager Bearer test",
            "password manager token=example",
            "password manager passwo\u{301}rd",
            "https://www.google.com/search?q=password+test",
            "https://www.google.com/search?q=password+manager&token=example",
            "https://www.google.com/search?q=192.168.0.1",
            "https://example.org/search?q=password+manager",
        ] {
            for candidate in [input.to_owned(), format!("? {input}")] {
                assert!(
                    matches!(submitted(&candidate, "bing"), Intent::Reject(_)),
                    "{candidate}"
                );
            }
        }
    }

    #[test]
    fn encoded_searches_cannot_hide_local_names_in_reordered_or_repeated_parameters() {
        for (_, endpoint) in ENGINES {
            for query in [
                "lang=en&q=localhost",
                "q=loca%E2%84%93host",
                "q=check+db-01",
                "%71=office.local",
                "q=birds&q=router",
                "q=birds&%71=192.168.0.1",
            ] {
                let input = format!("{endpoint}?{query}");
                assert!(matches!(submitted(&input, "google"), Intent::Reject(_)), "{input}");
                assert!(matches!(classify(&input, ""), Intent::Reject(_)), "{input}");
            }
            let ordinary = format!("{endpoint}?lang=en&q=class+notes");
            assert!(matches!(classify(&ordinary, ""), Intent::Open(url) if url.as_str() == ordinary));
        }
    }

    #[test]
    fn joined_credential_names_cannot_carry_values_into_searches_or_saved_sites() {
        for marker in ["accessToken", "idToken", "refreshToken", "clientSecret"] {
            let site = Url::parse(&format!("https://{marker}-sample.example.org/guide")).unwrap();
            assert!(super::super::library::clean(&site).is_none(), "{marker}");
            let query = format!("{marker} sample");
            assert!(matches!(submitted(&query, "google"), Intent::Reject(_)), "{marker}");
            assert!(!safe_heading(&query), "{marker}");
        }
    }

    #[test]
    fn studio_titles_exclude_paths_and_full_width_address_details() {
        for title in [
            "member＠example.org",
            r"C:\docs\private",
            "form？user＝someone",
            "page＃short",
            "room／sample",
        ] {
            assert!(!safe_heading(title), "{title}");
        }
        assert!(safe_heading("東京のガイド"));
    }

    #[test]
    fn punctuation_does_not_hide_likely_secrets() {
        for query in ["sample Rain!Bird7", "backup codes", "my PIN: 1234", "recovery—phrase"] {
            let Intent::Search(url) = submitted(query, "google") else {
                panic!("{query}");
            };
            assert!(search_needs_confirmation(&url), "{query}");
            assert!(matches!(classify(url.as_str(), ""), Intent::Search(_)));
        }
    }

    #[test]
    fn searches_preserve_attached_marks_and_word_boundaries() {
        for word in [
            "বাংলাদেশ",
            "প্রশ্ন",
            "か\u{3099}っこう",
            "น้ำ",
            "می\u{200c}روم",
            "हिन्दी",
            "عَرَبِيّ",
            "cafe\u{301}",
        ] {
            assert!(matches!(classify(word, "google"), Intent::Reject(_)));
            for query in [word.to_owned(), format!("{word} 東京"), format!("東京　{word}")] {
                for input in [query.clone(), format!("? {query}")] {
                    let Intent::Search(url) = submitted(&input, "google") else {
                        panic!("{input}");
                    };
                    assert_eq!(url.origin().ascii_serialization(), "https://www.google.com");
                    assert_eq!(url.query_pairs().count(), 1);
                    assert_eq!(url.query_pairs().next().unwrap().1, query);
                }
            }
        }
    }

    #[test]
    fn even_explicit_searches_refuse_local_identifiers_and_private_details() {
        for input in [
            "LocalHost",
            "intranet",
            "router",
            "NAS",
            "printer",
            "release-abc",
            "db01",
            "ip6-localhost",
            "home",
            "server",
            "ＬｏｃａｌＨＯＳＴ",
            "loca\u{301}lhost",
            "passwo\u{301}rd",
            "Ｔｏｋｅｎ",
            "localhost help",
            "find nas-01",
            "0x7f000001",
            "192.168.1.1",
            "[fd00::1]",
            "office.local",
            "বাংলা user@example.org",
            "password বাংলা",
            "code ১২৩৪৫৬",
            "\u{301}rust",
            "東京 \u{94d}",
            "local\u{200c}host",
            "a\u{200d}b",
            "a\u{034f}b",
            "a\nword",
            "word\u{202e}",
        ] {
            for candidate in [input.to_owned(), format!("? {input}")] {
                assert!(
                    matches!(submitted(&candidate, "bing"), Intent::Reject(_)),
                    "{candidate}"
                );
                assert!(matches!(classify(&candidate, "bing"), Intent::Reject(_)), "{candidate}");
            }
        }
        assert!(matches!(
            submitted("https://می\u{200c}روم.org", "bing"),
            Intent::Reject(_)
        ));
    }

    #[test]
    fn plausible_secrets_need_an_extra_choice_but_credentials_are_never_offered() {
        for query in [
            "API  key",
            "recovery phrase",
            "private key",
            "my PIN 1234",
            "ＰＩＮ",
            "verification code",
            "sample AbcDefghijk2",
            "card ১২৩ ৪৫৬",
        ] {
            let Intent::Search(url) = submitted(query, "duckduckgo") else {
                panic!("{query}");
            };
            assert!(search_needs_confirmation(&url), "{query}");
        }
        for query in [
            "C++ Laravel error",
            "Tokyo 2025",
            "বাংলা প্রশ্ন",
            "か\u{3099}っこう",
            "हिन्दी",
            "می\u{200c}روم",
        ] {
            let Intent::Search(url) = submitted(query, "bing") else {
                panic!("{query}");
            };
            assert!(!search_needs_confirmation(&url), "{query}");
        }
        for query in [
            "Bearer example",
            "API-key 123",
            "my password",
            "? otp 123456",
            "https://user:pass@example.org",
        ] {
            assert!(matches!(submitted(query, "google"), Intent::Reject(_)), "{query}");
        }
    }

    #[test]
    fn a_typed_address_of_a_device_is_never_sent_to_a_search_engine() {
        for input in [
            "192.168.1.1",
            "192.168.1.1/admin?user=me",
            "10.0.0.1:8080",
            "[fd00::1]",
            "8.8.8.8",
            "office.local",
            "nas.lan/files",
            "localhost/class",
            "nas:5000",
            "myserver:8080/reset?user=anna",
            "router/admin",
            "intranet/wiki",
            "fd00::1",
            "::1",
            "127.1",
            "c:/Users/anna/tax.pdf",
        ] {
            assert!(
                matches!(browse(input, "google"), Intent::Reject(LOCAL_ADDRESS)),
                "{input}"
            );
        }
        for input in [
            "node.js 20",
            "rust 1.90",
            "local restaurants",
            "best vpn",
            "canon printer driver",
            "? nas:5000",
            "? vpn",
            "tcp/ip",
        ] {
            assert!(matches!(browse(input, "google"), Intent::Open(_)), "{input}");
        }
        for input in ["3.14", "what is 192.168.1.1"] {
            assert!(!matches!(browse(input, "google"), Intent::Reject(_)), "{input}");
        }
        assert!(matches!(browse("bbc.co.uk/news", "google"), Intent::Open(_)));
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

    #[test]
    fn only_public_https_names_may_be_kept() {
        assert!(allowed(&Url::parse("https://example.org/docs/start").unwrap()));
        for value in [
            "https://127.1",
            "https://[::1]",
            "https://example.org:8443",
            "https://example.org./",
            "https://localhost",
            "https://mail.local",
            "https://dev.internal",
            "https://a.home.arpa",
            "https://user:pass@example.org",
            "https://example.org/a?access%5ftoken=secret",
            "http://example.org",
            "tauri://localhost",
            "file:///tmp",
            "javascript:void(0)",
            "https://8.8.8.8",
        ] {
            assert!(!allowed(&Url::parse(value).unwrap()), "{value}");
        }
    }
}
