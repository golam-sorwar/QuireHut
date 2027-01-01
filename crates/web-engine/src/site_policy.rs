//! Which addresses a website may open. Only the kind of address and the name of the site count. Words in an
//! address never do, because "token" or "session" are normal there. The guard checks where a name really leads.
use crate::Failure;
use url::{Host, Url};

/// Who wants to go to an address.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Visit {
    /// The page itself, not a frame inside it.
    pub main: bool,
    /// The first address of a window that a page opened.
    pub popup: bool,
    pub click: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Open,
    /// Load this address instead. If it fails, the reason is `NoSecureConnection`.
    Secure(Url),
    /// For another program, after the person agrees.
    Outside,
    Refuse(Failure),
}

pub(crate) const LOCAL: [&str; 10] = [
    "localhost",
    "local",
    "localdomain",
    "internal",
    "intranet",
    "private",
    "corp",
    "lan",
    "home",
    "arpa",
];

/// The address that a page in view may carry. One that a site made itself, such as `blob:`, counts as the start page of
/// that site. Any other page has no address, and nothing may lend it one.
pub fn shown(url: &Url) -> Option<Url> {
    match url.scheme() {
        "https" => Some(url.clone()),
        "blob" => Url::parse(&url.origin().ascii_serialization())
            .ok()
            .filter(|site| site.scheme() == "https"),
        _ => None,
    }
}

/// WebKit can group several hosts under one name. Compare DNS names, but return the original spelling for
/// confirmation and exact removal. A tie at the closest ancestor is not permission to choose a broader record.
pub fn site_record(host: &str, names: impl Iterator<Item = String>) -> Option<String> {
    fn dns(name: &str) -> Option<String> {
        if name.contains('%') {
            return None;
        }
        let Host::Domain(mut domain) = Host::parse(name).ok()? else {
            return None;
        };
        if domain.ends_with('.') {
            domain.pop();
        }
        if domain.len() > 253
            || !domain.contains('.')
            || domain.split('.').any(|label| {
                label.is_empty()
                    || label.len() > 63
                    || label.starts_with('-')
                    || label.ends_with('-')
                    || !label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        {
            return None;
        }
        Some(domain)
    }

    let host = dns(host)?;
    let mut longest = 0;
    let mut best = None;
    for name in names {
        let Some(domain) = dns(&name) else { continue };
        let Some(prefix) = host.strip_suffix(&domain) else {
            continue;
        };
        if !prefix.is_empty() && !prefix.ends_with('.') {
            continue;
        }
        match domain.len().cmp(&longest) {
            std::cmp::Ordering::Greater => {
                longest = domain.len();
                best = Some(name);
            }
            std::cmp::Ordering::Equal => best = None,
            std::cmp::Ordering::Less => {}
        }
    }
    best
}

/// Why the host of a web address may not be contacted at all.
pub fn host_problem(url: &Url) -> Option<Failure> {
    match url.host() {
        Some(Host::Domain(name)) => {
            let name = name.strip_suffix('.').unwrap_or(name);
            match name.rsplit_once('.') {
                Some((_, last)) if !last.is_empty() && !LOCAL.contains(&last) => None,
                _ => Some(Failure::OwnNetwork),
            }
        }
        Some(Host::Ipv4(_) | Host::Ipv6(_)) => Some(Failure::Numbers),
        None => Some(Failure::Unsupported),
    }
}

pub fn decide(url: &Url, visit: Visit) -> Verdict {
    match url.scheme() {
        scheme @ ("https" | "http") => match host_problem(url) {
            Some(reason) => Verdict::Refuse(reason),
            None if scheme == "http" && visit.main => {
                let mut secure = url.clone();
                match secure.set_scheme("https") {
                    Ok(()) => Verdict::Secure(secure),
                    Err(()) => Verdict::Refuse(Failure::Unsupported),
                }
            }
            None => Verdict::Open,
        },
        "about" if !visit.main && matches!(url.path(), "blank" | "srcdoc") => Verdict::Open,
        "about" if visit.popup && url.path() == "blank" => Verdict::Open,
        "blob" | "data" if !visit.main || visit.popup => Verdict::Open,
        "mailto" | "tel" if visit.main || visit.click => Verdict::Outside,
        _ => Verdict::Refuse(Failure::Unsupported),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_website_or_a_page_it_made_itself_has_an_address() {
        let named = |text: &str| shown(&Url::parse(text).unwrap()).map(String::from);
        assert_eq!(named("https://a.example/b?c").as_deref(), Some("https://a.example/b?c"));
        assert_eq!(
            named("blob:https://a.example:8443/id").as_deref(),
            Some("https://a.example:8443/")
        );
        for none in [
            "about:blank",
            "blob:null/id",
            "blob:http://a.example/id",
            "data:text/html,a",
            "http://a.example/",
        ] {
            assert_eq!(named(none), None, "{none}");
        }
    }
}
