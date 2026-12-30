//! A single, explicitly approved HTTPS read. The engine receives a new inert
//! document. It never navigates to the source or sees its response headers.
use dom_query::{Document, NodeRef};
use reqwest::{header, Client, StatusCode};
use std::error::Error;
use std::io::{self, ErrorKind};
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;
use tauri::Url;

// Bound the HTML parser's input, nesting, and expansion from relative links.
const MAX_BYTES: usize = 1024 * 1024;
const MAX_TAGS: usize = 8192;
const TABLE_EXPANSION: usize = 8;
const OVER_LIMIT: &str = "This page exceeds the 1 MiB limit for Reader Mode. Try your default browser.";
const TOO_LARGE: &str = "This page is too complex for Reader Mode. Try your default browser.";
const UNSUPPORTED: &str = "Text view supports UTF-8 web pages and plain text.";
const BLOCKED: &str = "Destination blocked. Choose a public HTTPS address without credentials or a custom port.";
const DNS_FAILED: &str = "Could not look up the site name. Check the address and your connection.";
const REFUSED: &str = "The connection was refused. Check the address or try again later.";
const OFFLINE: &str = "You may be offline. Check your network connection and try again.";
const TIMEOUT: &str = "The request timed out. Check your connection or try again later.";
const UNAVAILABLE: &str = "Could not reach this site securely. Check the address and your connection.";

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

// Conservatively exclude special-use ranges, including translation, tunnel
// and documentation space, even if a particular address might be reachable.
fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => !matches!(
            v4.octets(),
            [0 | 10 | 127 | 224..=255, ..]
                | [100, 64..=127, ..]
                | [169, 254, ..]
                | [172, 16..=31, ..]
                | [192, 168, ..]
                | [192, 0, 0 | 2, _]
                | [192, 31, 196, _]
                | [192, 52, 193, _]
                | [192, 88, 99, _]
                | [192, 175, 48, _]
                | [198, 18 | 19, ..]
                | [198, 51, 100, _]
                | [203, 0, 113, _]
        ),
        IpAddr::V6(v6) => {
            let [a, b, c, ..] = v6.segments();
            (0x2000..=0x3fff).contains(&a)
                && !matches!(
                    (a, b, c),
                    (0x2001, 0..=0x1ff | 0xdb8, _) | (0x2002, _, _) | (0x2620, 0x4f, 0x8000) | (0x3fff, 0..=0xfff, _)
                )
        }
    }
}

pub(super) fn destinations(addresses: impl Iterator<Item = SocketAddr>) -> Result<Vec<SocketAddr>, &'static str> {
    let found: Vec<_> = addresses.take(65).collect();
    if found.is_empty() {
        return Err(DNS_FAILED);
    }
    if found.len() > 64 || found.iter().any(|a| a.port() != 443 || !public(a.ip())) {
        return Err(BLOCKED);
    }
    Ok(found)
}

// Even a name mismatch in the HTTP stack must not trigger a second DNS lookup.
struct NoFallback;
impl reqwest::dns::Resolve for NoFallback {
    fn resolve(&self, _: reqwest::dns::Name) -> reqwest::dns::Resolving {
        Box::pin(async { Err(io::Error::from(ErrorKind::PermissionDenied).into()) })
    }
}

fn network_error(kind: ErrorKind) -> Option<&'static str> {
    match kind {
        ErrorKind::TimedOut => Some(TIMEOUT),
        ErrorKind::NetworkDown
        | ErrorKind::NetworkUnreachable
        | ErrorKind::HostUnreachable
        | ErrorKind::NotConnected => Some(OFFLINE),
        ErrorKind::PermissionDenied => Some(BLOCKED),
        _ => None,
    }
}

fn lookup_error(error: io::Error) -> &'static str {
    network_error(error.kind()).unwrap_or(DNS_FAILED)
}

// The HTTP client wraps socket errors. Never display a URL or a server's error text.
fn transport_error(error: reqwest::Error) -> &'static str {
    if error.is_timeout() {
        return TIMEOUT;
    }
    let mut cause = error.source();
    while let Some(err) = cause {
        if let Some(io) = err.downcast_ref::<io::Error>() {
            if io.kind() == ErrorKind::ConnectionRefused {
                return REFUSED;
            }
            if let Some(message) = network_error(io.kind()) {
                return message;
            }
        }
        cause = err.source();
    }
    UNAVAILABLE
}

fn request(url: &Url) -> reqwest::Request {
    use header::HeaderValue;
    let mut request = reqwest::Request::new(reqwest::Method::GET, url.clone());
    let headers = request.headers_mut();
    headers.insert(
        header::USER_AGENT,
        HeaderValue::from_static(concat!(
            "QuireHutReader/",
            env!("CARGO_PKG_VERSION"),
            " (+https://github.com/golam-sorwar/QuireHut)"
        )),
    );
    headers.insert(header::ACCEPT, HeaderValue::from_static("text/html, text/plain"));
    headers.insert(header::ACCEPT_ENCODING, HeaderValue::from_static("identity"));
    request
}

pub async fn read(mut url: Url) -> Result<String, &'static str> {
    if !allowed(&url) {
        return Err(BLOCKED);
    }
    url.set_fragment(None);
    let domain = url.domain().ok_or(BLOCKED)?;
    // The final dot avoids searching local DNS suffixes. Resolve exactly once
    // and pin the approved answers while preserving the original TLS name.
    let name = format!("{domain}.");
    let answers = tokio::time::timeout(Duration::from_secs(5), tokio::net::lookup_host((name.as_str(), 443)))
        .await
        .map_err(|_| TIMEOUT)?
        .map_err(lookup_error)?;
    let addresses = destinations(answers)?;
    let client = Client::builder()
        .https_only(true)
        .no_proxy()
        .no_gzip()
        .no_deflate()
        .no_brotli()
        .no_zstd()
        .referer(false)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .dns_resolver(NoFallback)
        .resolve_to_addrs(domain, &addresses)
        .connect_timeout(Duration::from_secs(7))
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|_| UNAVAILABLE)?;
    let res = client.execute(request(&url)).await.map_err(transport_error)?;
    if !res.remote_addr().is_some_and(|peer| addresses.contains(&peer)) {
        return Err(BLOCKED);
    }
    page(&url, res).await
}

async fn page(url: &Url, mut res: reqwest::Response) -> Result<String, &'static str> {
    if res.status().is_redirection() {
        let target = res
            .headers()
            .get(header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| ticket(url, s))
            .ok_or("This site requested a redirect that text view cannot open.")?;
        return Ok(format!("{START}<h1>Redirect requested</h1><p>This site points to another address. Review it before continuing.</p><a href=\"{target}\">Review destination</a>{END}"));
    }
    match res.status() {
        StatusCode::OK => {}
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
            return Err("The site refused access to Reader Mode. Try your default browser.");
        }
        StatusCode::PROXY_AUTHENTICATION_REQUIRED => {
            return Err("A proxy sign-in was requested. Reader Mode connects directly. Try your default browser.");
        }
        StatusCode::REQUEST_TIMEOUT | StatusCode::GATEWAY_TIMEOUT => return Err(TIMEOUT),
        _ => return Err("The site did not return a readable page."),
    }
    let plain = plain_text(res.headers())?;
    if res.content_length().is_some_and(|n| n > MAX_BYTES as u64) {
        return Err(OVER_LIMIT);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(transport_error)? {
        if chunk.len() > MAX_BYTES - bytes.len() {
            return Err(OVER_LIMIT);
        }
        bytes.extend_from_slice(&chunk);
    }
    render(url, std::str::from_utf8(&bytes).map_err(|_| UNSUPPORTED)?, plain)
}

fn plain_text(headers: &header::HeaderMap) -> Result<bool, &'static str> {
    if headers.contains_key(header::CONTENT_DISPOSITION)
        || headers.contains_key(header::CONTENT_ENCODING)
        || headers.get_all(header::CONTENT_TYPE).iter().count() != 1
    {
        return Err(UNSUPPORTED);
    }
    let value = headers[header::CONTENT_TYPE].to_str().map_err(|_| UNSUPPORTED)?;
    let mut parts = value.split(';').map(str::trim);
    let mime = parts.next().ok_or(UNSUPPORTED)?;
    for part in parts {
        let (key, value) = part.split_once('=').ok_or(UNSUPPORTED)?;
        if !key.trim().eq_ignore_ascii_case("charset")
            || !matches!(
                value.trim().trim_matches('"').to_ascii_lowercase().as_str(),
                "utf-8" | "us-ascii"
            )
        {
            return Err(UNSUPPORTED);
        }
    }
    match mime.to_ascii_lowercase().as_str() {
        "text/plain" => Ok(true),
        "text/html" => Ok(false),
        _ => Err(UNSUPPORTED),
    }
}

const START: &str = r#"<!doctype html><html><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; object-src 'none'">
<meta name="referrer" content="no-referrer"><meta http-equiv="x-dns-prefetch-control" content="off">
<meta name="viewport" content="width=device-width, initial-scale=1">
<style>
:root{color-scheme:light dark;--ink:#1b263b;--link:#0d5c36;--paper:#fcfdfc;--soft:#ecf4ef}
@media(prefers-color-scheme:dark){:root:not([data-theme=light]){--ink:#e0eae5;--link:#65e8a4;--paper:#151e22;--soft:#233334}}
:root[data-theme=dark]{color-scheme:dark;--ink:#e0eae5;--link:#65e8a4;--paper:#151e22;--soft:#233334}
:root[data-theme=light]{color-scheme:light}
:root[data-theme=contrast]{color-scheme:light;--ink:#000;--link:#00452f;--paper:#fff;--soft:#eee}
body{margin:0 auto;padding:clamp(16px,5vw,56px);max-width:70ch;font:17px/1.65 system-ui,sans-serif;overflow-wrap:anywhere;color:var(--ink);background:var(--paper)}
h1,h2,h3,h4,h5,h6{line-height:1.24;letter-spacing:-.02em;margin:1.4em 0 .45em}
main>:first-child{margin-top:0}
a{color:var(--link);text-underline-offset:.2em}a:focus-visible{outline:2px solid;outline-offset:3px}
pre,code,blockquote{background:var(--soft);border-radius:6px;white-space:pre-wrap}
pre,blockquote{padding:1em;margin:1em 0}code{font-size:.9em}table{display:block;overflow:auto;border-collapse:collapse}
th,td{text-align:start;padding:.4em;border:1px solid var(--soft)}
</style></head><body><main dir="auto">"#;
const END: &str = "</main></body></html>";

// Remove controls from decoded text before Markdown escaping and fence selection.
// Otherwise the Studio handoff can join signs that were safe apart.
fn escape(text: &str, out: &mut String) -> bool {
    let start = out.len();
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ if !ch.is_control() || matches!(ch, '\r' | '\n' | '\t') => out.push(ch),
            _ if ch.is_whitespace() => out.push(' '),
            _ => {}
        }
    }
    // Direction and joining marks belong in words but do not make a page readable.
    out[start..].chars().any(|c| {
        !c.is_whitespace()
            && !matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    })
}

// Use an inert scheme so even a speculative connection cannot contact a
// linked site. The native handler blocks navigation and asks for approval.
fn ticket(base: &Url, href: &str) -> Option<String> {
    if href.len() > 4096 || href.trim().is_empty() || href.chars().any(char::is_control) {
        return None;
    }
    let mut dest = base.join(href).ok()?;
    // A place within a page may carry private details, so it is never sent on.
    // Without it, a link to this same page would lead nowhere.
    if dest.fragment().is_some() {
        // A sign-in return address must not become an ordinary link in the draft.
        if super::project::sign_in(&dest) {
            return None;
        }
        dest.set_fragment(None);
        let mut here = base.clone();
        here.set_fragment(None);
        if dest == here {
            return None;
        }
    }
    let dest = Some(dest).filter(allowed)?;
    let mut link = Url::parse("qh-reader://open/").ok()?;
    link.query_pairs_mut().append_pair("url", dest.as_str());
    Some(link.into())
}

fn excluded(node: &NodeRef<'_>) -> bool {
    node.has_attr("hidden")
        || matches!(
            node.node_name().as_deref(),
            Some(
                "script"
                    | "style"
                    | "noscript"
                    | "iframe"
                    | "template"
                    | "svg"
                    | "math"
                    | "object"
                    | "embed"
                    | "audio"
                    | "video"
                    | "canvas"
                    | "form"
                    | "textarea"
                    | "select"
                    | "button"
            )
        )
}

// HTML spans stop at the end of their row group. Leave gaps only where a
// later value would otherwise move under a different heading in either view.
fn append_rows(
    group: &NodeRef<'_>,
    base: &Url,
    out: &mut String,
    depth: usize,
    visible: &mut bool,
) -> Result<(), &'static str> {
    let rows = group
        .children_it(false)
        .filter(|r| r.has_name("tr") && !excluded(r))
        .map(|r| {
            r.children_it(false)
                .filter(|c| (c.has_name("td") || c.has_name("th")) && !excluded(c))
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let mut gaps = (TABLE_EXPANSION - 1) * rows.iter().map(Vec::len).sum::<usize>();
    let mut covered = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        // Keep a nested table's caption separate from its first cell when flattened.
        out.push_str("\n<tr>");
        let mut col = 0;
        for cell in row {
            while covered.get(col).is_some_and(|&end| end > index) {
                gaps = gaps.checked_sub(1).ok_or(TOO_LARGE)?;
                out.push_str("<td data-covered></td>");
                col += 1;
            }
            let span = |key| {
                cell.attr(key).map_or(Ok(1), |s| {
                    let value = s.trim();
                    if value.is_empty() {
                        return Ok(1);
                    }
                    value.parse::<u16>().map(usize::from).map_err(|_| TOO_LARGE)
                })
            };
            let across = span("colspan")?.clamp(1, 1000);
            let down = span("rowspan")?;
            let end = if down == 0 { rows.len() } else { index + down };
            covered.resize(covered.len().max(col + across), 0);
            if covered[col..col + across].iter().any(|&last| last > index) {
                return Err("Reader Mode cannot show overlapping table cells. Try your default browser.");
            }
            covered[col..col + across].fill(end);
            append(cell, base, out, depth + 2, visible)?;
            col += 1;
        }
        out.push_str("</tr>");
    }
    Ok(())
}

fn append(
    node: &NodeRef<'_>,
    base: &Url,
    out: &mut String,
    depth: usize,
    visible: &mut bool,
) -> Result<(), &'static str> {
    if depth > 80 || out.len() > MAX_BYTES * 2 {
        return Err(TOO_LARGE);
    }
    if node.is_text() {
        *visible |= escape(&node.text(), out);
        return Ok(());
    }
    if excluded(node) {
        return Ok(());
    }
    let Some(name) = node.node_name() else { return Ok(()) };
    let tag = match name.as_ref() {
        "a" => {
            if let Some(link) = node.attr("href").and_then(|href| ticket(base, &href)) {
                out.push_str("<a href=\"");
                out.push_str(&link);
                out.push_str("\">");
                "a"
            } else {
                ""
            }
        }
        // Formatted cell text reads preformatted content as text without its tags.
        "br" if node.ancestors_it(Some(80)).any(|n| n.has_name("pre")) => {
            out.push('\n');
            return Ok(());
        }
        "br" | "hr" => {
            out.push_str(if name.as_ref() == "br" { "<br>" } else { "<hr>" });
            return Ok(());
        }
        "thead" | "tbody" | "tfoot" => return append_rows(node, base, out, depth, visible),
        "article" | "section" | "header" | "footer" | "dt" | "dd" | "figcaption" | "figure" | "details" | "summary"
        | "aside" | "address" | "nav" => {
            out.push_str("<div>");
            "div"
        }
        "pre" => {
            // HTML consumes the first newline after <pre> when it reads the rebuilt page.
            out.push_str("<pre>\n");
            "pre"
        }
        tag @ ("h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p" | "ul" | "ol" | "li" | "strong" | "em" | "b" | "i"
        | "sub" | "sup" | "code" | "blockquote" | "table" | "caption" | "tr" | "th" | "td" | "div") => {
            out.push('<');
            out.push_str(tag);
            out.push('>');
            tag
        }
        _ => "",
    };
    // Keep navigation with the text, but don't mistake a menu or footer for
    // an article when the main part of the page is empty.
    let mut surrounding = false;
    let visible = if matches!(name.as_ref(), "nav" | "footer") {
        &mut surrounding
    } else {
        visible
    };
    for child in node.children_it(false) {
        append(&child, base, out, depth + 1, visible)?;
    }
    if !tag.is_empty() {
        out.push_str("</");
        out.push_str(tag);
        out.push('>');
    }
    Ok(())
}

fn render(base: &Url, text: &str, plain: bool) -> Result<String, &'static str> {
    if text.len() > MAX_BYTES {
        return Err(OVER_LIMIT);
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut out = String::from(START);
    if plain {
        out.push_str("<pre>\n");
        if !escape(text, &mut out) {
            return Err("This page has no readable text.");
        }
        out.push_str("</pre>");
    } else {
        if text.matches('<').count() > MAX_TAGS {
            return Err(TOO_LARGE);
        }
        let doc = Document::from(text);
        let body = doc.select_single("body");
        let mut story = body.select("main, [role=main]");
        if story.length() == 0 {
            story = body.select("article");
        }
        let mut visible = false;
        // Do not choose between stories or expose text inside an excluded parent.
        if let [root] = story.nodes() {
            if !root.ancestors_it(Some(81)).any(|parent| excluded(&parent)) {
                // MediaWiki puts language menus and page controls inside the main landmark.
                if root.has_class("mw-body") {
                    let content = story.select("#mw-content-text");
                    let sections = story.children();
                    let menus = sections
                        .filter("header")
                        .children()
                        .filter("nav, .vector-dropdown")
                        .add_selection(&sections.filter(".vector-page-toolbar, .vector-column-end"));
                    if content.length() == 1
                        && !menus.is_selection(&content)
                        && !menus.is_selection(&content.ancestors(None))
                    {
                        menus.remove();
                    }
                }
                let depth = root.ancestors_it(Some(81)).take_while(|p| !p.is("body")).count() + 1;
                append(root, base, &mut out, depth, &mut visible)?;
            }
        }
        if !visible {
            out.truncate(START.len());
            append(
                body.nodes().first().ok_or(UNSUPPORTED)?,
                base,
                &mut out,
                0,
                &mut visible,
            )?;
        }
        if !visible {
            return Err("Reader Mode found no readable text for this article. Try your default browser.");
        }
    }
    if out.len() > MAX_BYTES * 2 {
        return Err(TOO_LARGE);
    }
    out.push_str(END);
    Ok(out)
}

/// The same limits as in the document itself, sent as a header as well.
pub(super) const POLICY: &str = "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; object-src 'none'; frame-ancestors 'none'";

/// An article heading can contain private details that do not belong in a filename.
pub(super) fn studio_title(markdown: &str, fallback: &str) -> String {
    let heading = |line: &str| {
        let mut title = String::new();
        let mut signs = line.strip_prefix("# ")?.chars();
        while let Some(ch) = signs.next() {
            match ch {
                '\\' => title.extend(signs.next()),
                '`' => {}
                _ => title.push(ch),
            }
        }
        Some(title.trim().to_owned()).filter(|title| !title.is_empty())
    };
    let mut lines = markdown.lines();
    while let Some(line) = lines.next() {
        // The two fences we write are identical and longer than any run in the example.
        if line.starts_with("```") && line.bytes().all(|b| b == b'`') {
            lines.find(|end| *end == line);
        } else if let Some(title) = heading(line) {
            if super::address::safe_heading(&title) {
                return title;
            }
            break;
        }
    }
    fallback.to_owned()
}

/// Turns the rebuilt text of a page into Markdown for Markdown Studio. Nothing
/// is left out, and no word of the page becomes markup.
pub(super) fn html_to_markdown(url: &Url, html: &str) -> String {
    let doc = Document::from(html);
    let main = doc.select_single("main");
    // Use plain notation even in link labels and cells: 10 squared must not become 102.
    for node in main.select("sup, sub").nodes() {
        if !node.text().trim().is_empty() {
            let sign = if node.has_name("sup") { "^(" } else { "_(" };
            node.prepend_child(&doc.tree.new_text(sign));
            node.append_child(&doc.tree.new_text(")"));
        }
    }
    let mut out = String::new();
    // Recovery can keep both the source and the heading.
    let source = super::library::clean(url);
    // The article body already carries its heading, including any inline formatting.
    if main.select("h1").length() == 0 {
        out.push_str("# ");
        append_text(
            source.as_ref().and_then(Url::host_str).unwrap_or("Reader article"),
            &mut out,
            false,
        );
        out.push_str("\n\n");
    }
    if let Some(source) = source {
        out.push_str("Source: ");
        out.push_str(source.as_str());
        out.push_str("\n\n");
    }
    if let Some(root) = main.nodes().first() {
        append_children(root, &mut out);
    }
    out.trim().to_owned()
}

/// Starts a new block, unless one has just begun.
fn block(out: &mut String) {
    out.truncate(out.trim_end_matches(' ').len());
    if !out.is_empty() && !out.ends_with("\n\n") {
        out.push_str(if out.ends_with('\n') { "\n" } else { "\n\n" });
    }
}

/// Adds the space between two words, unless a line or a space came before.
fn space(out: &mut String) {
    if !out.is_empty() && !out.ends_with(char::is_whitespace) {
        out.push(' ');
    }
}

/// Adds words that must read as they do on the page, with a space only where
/// the page has one. Signs that Markdown or HTML would act on get a backslash.
fn append_text(text: &str, out: &mut String, block_text: bool) {
    if text.starts_with(char::is_whitespace) {
        space(out);
    }
    for (n, word) in text.split_whitespace().enumerate() {
        if n > 0 {
            out.push(' ');
        }
        let first = block_text && (out.is_empty() || out.ends_with('\n'));
        for (at, ch) in word.char_indices() {
            let starts = first && at == 0 && matches!(ch, '#' | '+' | '-' | '>' | '{' | ':');
            // A list marker can span text nodes, but has at most nine digits.
            let number = block_text && matches!(ch, '.' | ')') && {
                let digits = out.bytes().rev().take(10).take_while(u8::is_ascii_digit).count();
                (1..=9).contains(&digits) && (digits == out.len() || out[..out.len() - digits].ends_with('\n'))
            };
            // Studio infers captions and bare links from text, even a URL prefix
            // cut short by the next escaped sign. The prefix may span nodes.
            let inferred = (ch == ':' && (out.ends_with("Table") || out.ends_with("https") || out.ends_with("http")))
                || (ch == '.' && out.ends_with("www"));
            if starts
                || number
                || inferred
                || matches!(
                    ch,
                    '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '&' | '~' | '|' | '$' | '^' | '@' | '='
                )
            {
                out.push('\\');
            }
            out.push(ch);
        }
    }
    if text.ends_with(char::is_whitespace) {
        space(out);
    }
}

/// A run of backticks that the text itself does not contain.
fn fence(text: &str, least: usize) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    "`".repeat(least.max(longest + 1))
}

// Text alone omits explicit line breaks inside highlighted code.
fn example_text(node: &NodeRef<'_>) -> String {
    let mut text = String::new();
    for child in node.descendants_it() {
        if child.is_text() {
            text.push_str(&child.text());
        } else if child.node_name().as_deref() == Some("br") {
            text.push('\n');
        }
    }
    text
}

/// The content of an element as blocks of its own, each line after the first
/// behind `indent`.
fn nested(node: &NodeRef<'_>, indent: &str) -> String {
    let mut inner = String::new();
    append_children(node, &mut inner);
    let mut out = String::new();
    for (n, line) in inner.trim().lines().enumerate() {
        if n > 0 {
            out.push('\n');
            out.push_str(if line.is_empty() { indent.trim_end() } else { indent });
        }
        out.push_str(line);
    }
    out
}

fn append_children(node: &NodeRef<'_>, out: &mut String) {
    for child in node.children_it(false) {
        append_markdown(&child, out);
    }
}

// `append` has already refused pages that nest too deeply.
fn append_markdown(node: &NodeRef<'_>, out: &mut String) {
    if node.is_text() {
        append_text(&node.text(), out, true);
        return;
    }
    let Some(name) = node.node_name() else { return };
    match name.as_ref() {
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
            let level = name.as_ref()[1..].parse::<usize>().unwrap_or(2).min(6);
            let mut title = nested(node, "").replace('\n', " ");
            // Studio otherwise consumes trailing attributes and closing heading signs.
            if title.ends_with('}') || title.trim_end_matches('#').ends_with(' ') {
                title.insert(title.len() - 1, '\\');
            }
            if !title.is_empty() {
                block(out);
                out.push_str(&"#".repeat(level));
                out.push(' ');
                out.push_str(&title);
                out.push_str("\n\n");
            }
        }
        "p" | "div" | "li" | "caption" => {
            block(out);
            append_children(node, out);
            block(out);
        }
        "a" => {
            // A Markdown link label cannot contain article blocks.
            if node.descendants_it().any(|n| {
                !matches!(
                    n.node_name().as_deref(),
                    None | Some("strong" | "em" | "b" | "i" | "sub" | "sup" | "code" | "br")
                )
            }) {
                append_children(node, out);
                return;
            }
            let text = node.text();
            let mut label = String::new();
            append_text(node.formatted_text().trim(), &mut label, false);
            let raw_href = node.attr("href").map(|v| v.trim().to_owned()).unwrap_or_default();
            let href = Url::parse(&raw_href)
                .ok()
                .filter(|u| u.scheme() == "qh-reader")
                .and_then(|u| u.query_pairs().find(|(k, _)| k == "url").map(|(_, v)| v.into_owned()))
                .unwrap_or(raw_href);
            // Keep the label, but never silently redirect a link by dropping its query.
            let keep = Url::parse(&href)
                .ok()
                .is_some_and(|url| super::library::clean(&url).as_ref() == Some(&url));
            if !label.is_empty() && keep {
                if text.starts_with(char::is_whitespace) {
                    space(out);
                }
                if out.ends_with('!') {
                    out.insert(out.len() - 1, '\\');
                }
                // A bracket in the address would end the link early.
                let href = href.replace('(', "%28").replace(')', "%29");
                out.push_str(&format!("[{label}]({href})"));
                if text.ends_with(char::is_whitespace) {
                    space(out);
                }
            } else {
                append_children(node, out);
            }
        }
        "ol" | "ul" => {
            block(out);
            let mut n = 0;
            for item in node.children_it(false) {
                if !item.has_name("li") {
                    if !item.is_text() || !item.text().trim().is_empty() {
                        block(out);
                        append_markdown(&item, out);
                        block(out);
                    }
                    continue;
                }
                n += 1;
                let mark = if name.as_ref() == "ol" {
                    format!("{n}. ")
                } else {
                    "- ".to_owned()
                };
                out.push_str(&mark);
                out.push_str(&nested(&item, &" ".repeat(mark.len())));
                out.push('\n');
            }
            block(out);
        }
        "table" => {
            for caption in node.children_it(false).filter(|n| n.has_name("caption")) {
                append_markdown(&caption, out);
            }
            let mut rows: Vec<Vec<String>> = Vec::new();
            let source_cells = collect_table_rows(node, &mut rows);
            if let Some(cols) = rows.iter().map(Vec::len).max() {
                block(out);
                // Studio fills every missing cell. Keep the total proportional to the
                // source across all tables, even when just one row is very wide.
                if cols * rows.len() > TABLE_EXPANSION * source_cells {
                    for row in rows {
                        // Delimit even a single cell so it cannot become a Studio directive.
                        out.push_str("- \\| ");
                        out.push_str(&row.join(" \\| "));
                        out.push_str(" \\|\n");
                    }
                    out.push('\n');
                    return;
                }
                // Markdown drops cells beyond the header width. Only pad the header.
                rows[0].resize(cols, String::new());
                out.push_str("| ");
                out.push_str(&rows[0].join(" | "));
                out.push_str(" |\n| ");
                out.push_str(&vec!["---"; cols].join(" | "));
                out.push_str(" |\n");
                for row in rows.iter().skip(1) {
                    out.push_str("| ");
                    out.push_str(&row.join(" | "));
                    out.push_str(" |\n");
                }
                out.push('\n');
            }
        }
        "blockquote" => {
            let quote = nested(node, "> ");
            if !quote.is_empty() {
                block(out);
                out.push_str("> ");
                out.push_str(&quote);
                out.push_str("\n\n");
            }
        }
        "pre" => {
            let mut text = example_text(node);
            if !text.ends_with('\n') {
                text.push('\n');
            }
            let fence = fence(&text, 3);
            block(out);
            out.push_str(&format!("{fence}\n{text}{fence}\n\n"));
        }
        "code" => {
            // A closing delimiter touching the next one becomes literal backticks.
            let code = |n: &NodeRef<'_>| n.node_name().as_deref() == Some("code");
            if node.prev_sibling().as_ref().is_some_and(code) {
                return;
            }
            let mut raw = example_text(node);
            let mut next = node.next_sibling();
            while let Some(sibling) = next.filter(code) {
                raw.push_str(&example_text(&sibling));
                next = sibling.next_sibling();
            }
            if raw.starts_with(char::is_whitespace) {
                space(out);
            }
            let text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
            if !text.is_empty() {
                let fence = fence(&text, 1);
                let gap = if text.starts_with('`') || text.ends_with('`') {
                    " "
                } else {
                    ""
                };
                out.push_str(&format!("{fence}{gap}{text}{gap}{fence}"));
            }
            if raw.ends_with(char::is_whitespace) {
                space(out);
            }
        }
        "br" => out.push_str("  \n"),
        "hr" => {
            block(out);
            out.push_str("---\n\n");
        }
        _ => append_children(node, out),
    }
}

fn collect_table_rows(node: &NodeRef<'_>, rows: &mut Vec<Vec<String>>) -> usize {
    let mut source_cells = 0;
    for child in node.children_it(false) {
        match child.node_name().as_deref() {
            Some("tr") => {
                let mut cells = Vec::new();
                for cell in child.children_it(false) {
                    if matches!(cell.node_name().as_deref(), Some("th" | "td")) {
                        source_cells += usize::from(!cell.has_attr("data-covered"));
                        let mut text = String::new();
                        append_text(cell.formatted_text().trim(), &mut text, false);
                        cells.push(text);
                    }
                }
                if !cells.is_empty() {
                    rows.push(cells);
                }
            }
            Some("thead" | "tbody" | "tfoot") => source_cells += collect_table_rows(&child, rows),
            _ => {}
        }
    }
    source_cells
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Url {
        Url::parse("https://example.org/docs/start").unwrap()
    }

    fn response(status: StatusCode, body: impl Into<reqwest::Body>) -> reqwest::Response {
        tauri::http::Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
            .body(body)
            .unwrap()
            .into()
    }

    #[test]
    fn the_reader_identifies_itself_without_sending_session_headers() {
        let req = request(&base());
        let headers = req.headers();
        assert_eq!(req.method(), reqwest::Method::GET);
        assert_eq!(
            headers[header::USER_AGENT].to_str().unwrap(),
            format!(
                "QuireHutReader/{} (+https://github.com/golam-sorwar/QuireHut)",
                env!("CARGO_PKG_VERSION")
            )
        );
        assert_eq!(headers[header::ACCEPT_ENCODING], "identity");
        for key in [
            header::COOKIE,
            header::AUTHORIZATION,
            header::PROXY_AUTHORIZATION,
            header::REFERER,
        ] {
            assert!(!headers.contains_key(key));
        }
    }

    #[tokio::test]
    async fn the_one_mib_limit_counts_bytes_even_when_the_size_is_unknown() {
        let exact = "é".repeat(512 * 1024);
        let fixed = response(StatusCode::OK, exact.clone());
        assert_eq!(fixed.content_length(), Some(1_048_576));
        assert!(page(&base(), fixed).await.unwrap().contains(&exact));
        let over = response(StatusCode::OK, format!("{exact}x"));
        assert_eq!(page(&base(), over).await, Err(OVER_LIMIT));

        let (first, rest) = exact.as_bytes().split_at(1);
        for extra in [false, true] {
            let mut chunks = vec![Ok::<_, io::Error>(first.to_vec()), Ok(rest.to_vec())];
            if extra {
                chunks.push(Ok(vec![b'x']));
            }
            let body = reqwest::Body::wrap_stream(futures_util::stream::iter(chunks));
            let streamed = response(StatusCode::OK, body);
            assert_eq!(streamed.content_length(), None);
            let result = page(&base(), streamed).await;
            if extra {
                assert_eq!(result, Err(OVER_LIMIT));
            } else {
                assert!(result.unwrap().contains(&exact));
            }
        }
    }

    #[tokio::test]
    async fn lookup_and_transport_failures_never_expose_the_underlying_error() {
        assert_eq!(lookup_error(ErrorKind::NotFound.into()), DNS_FAILED);
        assert_eq!(lookup_error(ErrorKind::ConnectionRefused.into()), DNS_FAILED);
        assert_eq!(lookup_error(ErrorKind::NetworkDown.into()), OFFLINE);
        assert_eq!(lookup_error(ErrorKind::TimedOut.into()), TIMEOUT);
        for (kind, expected) in [
            (ErrorKind::ConnectionRefused, REFUSED),
            (ErrorKind::NetworkUnreachable, OFFLINE),
            (ErrorKind::HostUnreachable, OFFLINE),
            (ErrorKind::TimedOut, TIMEOUT),
            (ErrorKind::PermissionDenied, BLOCKED),
            (ErrorKind::InvalidData, UNAVAILABLE),
        ] {
            let chunks = [Ok("partial"), Err(io::Error::new(kind, "private details"))];
            let body = reqwest::Body::wrap_stream(futures_util::stream::iter(chunks));
            assert_eq!(page(&base(), response(StatusCode::OK, body)).await, Err(expected));
        }
    }

    #[tokio::test]
    async fn site_refusals_and_timeouts_do_not_render_the_error_page() {
        for status in [StatusCode::UNAUTHORIZED, StatusCode::FORBIDDEN] {
            let reason = page(&base(), response(status, "private details")).await.unwrap_err();
            assert!(reason.contains("site refused access"));
        }
        let proxy = response(StatusCode::PROXY_AUTHENTICATION_REQUIRED, "private details");
        let reason = page(&base(), proxy).await.unwrap_err();
        assert!(reason.contains("proxy") && reason.contains("direct"), "{reason}");
        assert!(!reason.contains("private details"));
        for status in [StatusCode::REQUEST_TIMEOUT, StatusCode::GATEWAY_TIMEOUT] {
            assert_eq!(page(&base(), response(status, "private details")).await, Err(TIMEOUT));
        }
    }

    #[test]
    fn only_public_https_names_can_reach_resolution() {
        assert!(allowed(&base()));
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

    #[test]
    fn even_one_private_dns_answer_blocks_the_entire_request() {
        let good = "1.1.1.1:443".parse::<SocketAddr>().unwrap();
        assert_eq!(destinations([good].into_iter()).unwrap(), [good]);
        assert!(public("2606:4700:4700::1111".parse().unwrap()));
        assert_eq!(destinations(std::iter::empty()), Err(DNS_FAILED));
        assert_eq!(destinations([good; 65].into_iter()), Err(BLOCKED));
        for address in [
            "0.0.0.0",
            "127.0.0.1",
            "10.0.0.1",
            "169.254.169.254",
            "172.20.1.1",
            "192.168.1.1",
            "100.64.1.1",
            "198.18.0.1",
            "203.0.113.1",
            "224.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "fe80::1",
            "fd00::1",
            "::ffff:7f00:1",
            "64:ff9b::a00:1",
            "2001:db8::1",
            "2002::1",
        ] {
            let other = SocketAddr::new(address.parse().unwrap(), 443);
            assert_eq!(destinations([good, other].into_iter()), Err(BLOCKED), "{address}");
        }
    }

    #[test]
    fn output_contains_only_inert_links_and_safe_text() {
        let html = render(
            &base(),
            r#"<base href="https://other.example.net"><meta http-equiv="refresh" content="0">
            <h1 onclick="x()">সবার জন্য</h1><p>&lt;script&gt; text &amp; symbols</p>
            <script>secret</script><img src="local"><form>secret</form><iframe src="x"></iframe>
            <a href="javascript:void(0)">Script</a><a href="file:///tmp">File</a><a href="https://127.1/">Local</a>
            <a href="ref?x=1&amp;y=2" ping="hidden">Next</a>"#,
            false,
        )
        .unwrap();
        assert!(html.contains("default-src 'none'"));
        assert!(html.contains("<h1>সবার জন্য</h1>"));
        assert!(html.contains("&lt;script&gt; text &amp; symbols"));
        for bad in [
            "<script",
            "<img",
            "<iframe",
            "onclick",
            "secret",
            "refresh",
            "javascript:",
            "ping=",
            "https://",
        ] {
            assert!(!html.contains(bad), "{bad}");
        }
        let doc = Document::from(html.as_str());
        let links = doc.select("a");
        assert_eq!(links.nodes().len(), 1);
        let link = Url::parse(&links.attr("href").unwrap()).unwrap();
        assert_eq!(link.scheme(), "qh-reader");
        assert_eq!(
            link.query_pairs().next().unwrap().1,
            "https://example.org/docs/ref?x=1&y=2"
        );
        assert!(!render(&base(), "<style>x</style>", true).unwrap().contains("<style>x"));
    }

    #[test]
    fn a_link_loses_its_place_in_a_page_and_one_to_the_same_page_stays_text() {
        let text = "<a href=\"#top\">up</a> <a href=\"start#two\">two</a> <a href=\"other#token=abc\">other</a>";
        let html = render(&base(), text, false).unwrap();
        let doc = Document::from(html.as_str());
        let links = doc.select("a");
        assert_eq!(links.nodes().len(), 1);
        assert_eq!(&*links.text(), "other");
        let link = Url::parse(&links.attr("href").unwrap()).unwrap();
        assert_eq!(link.query_pairs().next().unwrap().1, "https://example.org/docs/other");
        assert!(html.contains("up") && html.contains("two"));
    }

    #[test]
    fn reader_prefers_one_article_landmark_without_losing_unmarked_or_multiple_stories() {
        let page = "<nav>Languages</nav><main><h1>বাংলা</h1><p>Article</p></main><footer>Contact</footer>";
        let html = render(&base(), page, false).unwrap();
        assert!(html.contains("<h1>বাংলা</h1><p>Article</p>"));
        assert!(!html.contains("Languages") && !html.contains("Contact"));
        let wiki = r#"<main class="mw-body"><header><nav>Contents</nav><h1 id="firstHeading">قراءة</h1>
            <div class="vector-dropdown mw-portlet-lang">Languages</div></header>
            <div class="vector-page-toolbar">Tools</div><div class="vector-column-end">Appearance</div>
            <div id="mw-content-text"><p>كتاب</p><a href="/more">More</a></div></main>"#;
        let html = render(&base(), wiki, false).unwrap();
        let doc = Document::from(html.as_str());
        assert_eq!(
            doc.select("main").text().split_whitespace().collect::<String>(),
            "قراءةكتابMore"
        );
        assert_eq!(doc.select("a").length(), 1);
        for body in [
            r#"<main class="mw-body"><h1>One</h1><div class="vector-column-end">
                <div id="mw-content-text"><a href="/more">Two</a></div></div></main>"#,
            "<article>One</article><article>Two</article>",
            "<p>One</p><main><script>hidden()</script></main><p>Two</p>",
            "<form><main><h1>hidden</h1></main></form><p>One</p><p>Two</p>",
        ] {
            let html = render(&base(), body, false).unwrap();
            assert!(html.contains("One") && html.contains("Two") && !html.contains("hidden"));
        }
    }

    #[test]
    fn attachments_encodings_and_pathological_documents_fail_closed() {
        assert!(render(&base(), "<script>text()</script><div> </div>", false).is_err());
        for page in [
            "<main hidden><p>Lost</p></main><nav>Sign in</nav>",
            "<nav>About</nav><main><script>draw()</script></main><footer>Contact</footer>",
        ] {
            assert!(render(&base(), page, false).is_err_and(|reason| reason.contains("no readable text")));
        }
        for plain in [true, false] {
            for text in [
                "",
                "\n \t",
                "\u{feff}\u{3000}",
                "\u{7f}\t\u{1f}",
                "\u{200b}\u{200f}\u{2060}",
            ] {
                assert!(render(&base(), text, plain).is_err_and(|reason| reason.contains("no readable text")));
            }
        }
        let mut h = header::HeaderMap::new();
        assert!(plain_text(&h).is_err());
        h.insert(header::CONTENT_TYPE, "text/html; charset=UTF-8".parse().unwrap());
        assert_eq!(plain_text(&h), Ok(false));
        h.insert(header::CONTENT_ENCODING, "gzip".parse().unwrap());
        assert!(plain_text(&h).is_err());
        h.remove(header::CONTENT_ENCODING);
        h.insert(header::CONTENT_TYPE, "application/pdf".parse().unwrap());
        assert!(plain_text(&h).is_err());
        h.insert(header::CONTENT_TYPE, "text/plain".parse().unwrap());
        assert_eq!(plain_text(&h), Ok(true));
        h.insert(header::CONTENT_DISPOSITION, "attachment".parse().unwrap());
        assert!(plain_text(&h).is_err());
        assert_eq!(render(&base(), &"<div>".repeat(90), false).unwrap_err(), TOO_LARGE);
        assert_eq!(
            render(&base(), &"<br>".repeat(MAX_TAGS + 1), false).unwrap_err(),
            TOO_LARGE
        );
    }

    #[test]
    fn html_to_markdown_extracts_clean_markdown_without_scripts() {
        let url = Url::parse("https://example.org/guide").unwrap();
        let html = render(
            &url,
            "<html><body><h1>Real Guide Title</h1><p>Read <a href=\"https://example.org/docs\">the docs</a>.</p><ol><li>First</li><li>Second</li></ol><table><tr><th>Name</th><th>Value</th></tr><tr><td>A</td><td>1</td></tr></table><script>alert(1)</script></body></html>",
            false,
        )
        .unwrap();
        let md = html_to_markdown(&url, &html);
        assert_eq!(md.matches("# Real Guide Title").count(), 1);
        assert!(md.contains("Source: https://example.org/guide"));
        assert!(md.contains("[the docs](https://example.org/docs)"));
        assert!(md.contains("1. First"));
        assert!(md.contains("2. Second"));
        assert!(md.contains("| Name | Value |"));
        assert!(md.contains("| A | 1 |"));
        assert!(!md.contains("alert(1)"));
        assert!(!md.contains("<script"));
    }

    fn studio(body: &str) -> String {
        let html = render(&base(), body, false).unwrap();
        html_to_markdown(&base(), &html)
    }

    #[test]
    fn preformatted_examples_keep_their_lines_and_spacing_in_studio() {
        let text = "\n  এক\n\n```\n# Sample output\n\tآخر  \n\n";
        let example = "<pre>\n\n  <b>এক</b><br><code><br>```<br># Sample output<br>\tآخر  </code>\n\n</pre>";
        for (body, plain) in [(example, false), (text, true)] {
            let html = render(&base(), body, plain).unwrap();
            let md = html_to_markdown(&base(), &html);
            assert!(md.ends_with(&format!("````\n{text}````")), "{md:?}");
        }
        let md = studio(&format!("{example}<h1>Real guide</h1><p>After</p>"));
        assert_eq!(studio_title(&md, "example.org"), "Real guide");
        assert!(md.ends_with("````\n\n# Real guide\n\nAfter"));
    }

    #[test]
    fn a_sign_in_fragment_never_turns_into_an_ordinary_studio_link() {
        let md = studio(
            r#"<a href="https://other.example.org/account#id_token=sample">Account</a> <a href="/guide#%73tate=sample">Return</a> <a href="/docs#section">Docs</a>"#,
        );
        assert!(md.ends_with("Account Return [Docs](https://example.org/docs)"), "{md}");
    }

    #[test]
    fn studio_keeps_columns_that_start_below_a_short_heading() {
        let md = studio(
            "<table><tr><th colspan='2'>দোয়েল</th></tr><tr><td>পাখি</td></tr>\
             <tr><td>শ্রেণী</td><td>পক্ষী</td></tr></table>",
        );
        assert!(md.contains("| দোয়েল |  |\n| --- | --- |"));
        assert!(md.contains("| শ্রেণী | পক্ষী |"));
    }

    #[test]
    fn merged_cells_do_not_move_values_under_the_wrong_heading() {
        let body = "<table><tr><th>Day<th>Low<th>High<tbody>\
            <tr><td rowspan=0>月<td>১<td>২<tr><td>৩<td>৪\
            <tbody><tr><td colspan=2>Week<td>৫</table>";
        let html = render(&base(), body, false).unwrap();
        let doc = Document::from(html.as_str());
        for row in doc.select("tr").nodes() {
            assert_eq!(row.element_children().len(), 3);
        }
        let md = html_to_markdown(&base(), &html);
        assert!(md.ends_with("| 月 | ১ | ২ |\n|  | ৩ | ৪ |\n| Week |  | ৫ |"), "{md}");
        for span in ["colspan=999999999999999999999", "colspan=1000 rowspan=0"] {
            let body = format!("<table><tr><td {span}>One<td>Two</table>");
            assert_eq!(render(&base(), &body, false), Err(TOO_LARGE));
        }
        let crossed = "<table><tr><td>A<td rowspan=2>B<tr><td colspan=2>C</table>";
        assert!(render(&base(), crossed, false).is_err_and(|reason| reason.contains("overlapping")));
    }

    #[test]
    fn studio_keeps_captions_and_separates_numbers_inside_cells() {
        let md = studio(
            "Before<table><caption>Table: 価格</caption><tr><th>A<th>B\
             <tr><td><pre>১২<br>৩৪</pre><td><details><summary>١</summary>٢</details></table>After",
        );
        assert!(
            md.ends_with("Before\n\nTable\\: 価格\n\n| A | B |\n| --- | --- |\n| ১২ ৩৪ | ١ ٢ |\n\nAfter"),
            "{md}"
        );
        let md = studio("<table><tr><td>First<table><caption>৩</caption><tr><td>৪<td>৫</table>Last</table>");
        assert!(md.contains("| First ৩ ৪ ৫ Last |"), "{md}");
        let md = studio("<table><tr><td>১০<sup>২</sup><td>T<sub>1</sub></table>");
        assert!(md.contains(r"| ১০\^(২) | T\_(1) |"), "{md}");
    }

    #[test]
    fn links_and_lists_do_not_swallow_article_blocks() {
        let md = studio(
            "<a href='/guide'><h1>Guide</h1><p>One</p><p>Two</p><table><tr><th>A<th>B<tr><td>১<td>২</table></a>\
             <ul>Start<li>Item</li><div>Other</div><li>Next</li>End</ul><aside>三</aside><aside>四</aside>",
        );
        assert!(
            md.contains("# Guide\n\nOne\n\nTwo\n\n| A | B |\n| --- | --- |\n| ১ | ২ |"),
            "{md}"
        );
        assert!(
            md.ends_with("Start\n\n- Item\n\nOther\n\n- Next\n\nEnd\n\n三\n\n四"),
            "{md}"
        );
    }

    #[test]
    fn separate_blocks_and_multiline_cells_do_not_join_words_or_numbers() {
        let md = studio(
            "<article>বাংলা</article><article>عربي</article>\
             <table><tr><th>数</th><th>শব্দ</th></tr><tr><td>১<br>২</td>\
             <td><p>এ<b>ক</b></p><p>দুই | তিন</p></td></tr></table>\
             <section>一</section><section>二</section>",
        );
        assert!(md.contains("বাংলা\n\nعربي\n\n"), "{md}");
        assert!(md.contains("| ১ ২ | এক দুই \\| তিন |"), "{md}");
        assert!(md.ends_with("\n\n一\n\n二"), "{md}");
    }

    #[test]
    fn punctuation_before_a_link_cannot_turn_it_into_an_image() {
        let md = studio("<p>Read!<a href='/docs'>Next<br>page</a>.</p>");
        assert!(md.ends_with(r"Read\![Next page](https://example.org/docs)."), "{md}");
    }

    #[test]
    fn literal_addresses_and_table_labels_cannot_be_inferred_as_links_or_captions() {
        let md = studio(
            "<p>https://example.org/search?q=birds</p><p><b>http</b>://www.example.org/a_b</p>\
             <table><tr><th>Bird</th></tr><tr><td>Crane</td></tr></table>\
             <section>Table: Notes {#hidden}</section><section>Next</section>",
        );
        assert!(md.contains(r"https\://example.org/search?q\=birds"), "{md}");
        assert!(md.contains(r"http\://www\.example.org/a\_b"), "{md}");
        assert!(md.ends_with("\n\nTable\\: Notes {#hidden}\n\nNext"), "{md}");
    }

    #[test]
    fn removing_controls_during_transfer_cannot_turn_words_into_markup() {
        let md = studio(
            "<p>https&#x7f;://example.org/search?q=birds</p>\
             <table><tr><th>Bird</th></tr><tr><td>Crane</td></tr></table>\
             <p>Table&#x1f;: Notes {#hidden}</p><p>Read!&#x7f;<a href='/docs'>Next</a></p>\
             <p>\u{7f}# literal</p><p>1\u{9f}. First</p><pre>one\r\n``&#x7f;`\n# two\tthree\u{c}four</pre>",
        );
        let frame = crate::browser_process::encode_studio_handoff("Birds", &md, &"a".repeat(32), 1).unwrap();
        let sent = crate::browser_process::parse_studio_handoff(&frame).unwrap().markdown;
        assert!(sent.contains(r"https\://example.org/search?q\=birds"), "{sent}");
        assert!(sent.contains(r"Table\: Notes {#hidden}"), "{sent}");
        assert!(sent.contains(r"Read\![Next](https://example.org/docs)"), "{sent}");
        assert!(sent.contains("\\# literal\n\n1\\. First"), "{sent}");
        assert!(sent.ends_with("````\none\n```\n# two\tthree four\n````"), "{sent}");
        assert_eq!(sent, md);
    }

    #[test]
    fn literal_paragraphs_do_not_create_studio_directives_or_inline_formatting() {
        let md = studio(
            "<h1>Title {#hidden}</h1><h2>Number #</h2><p>{:toc}</p><blockquote>::: {#refs} :::</blockquote>\
             <p>to @alice ==test== and x^y^.</p><p><b>1</b>. not a list</p>",
        );
        assert!(md.contains("# Title {#hidden\\}\n\n## Number \\#"), "{md}");
        assert!(md.contains("\n\n\\{:toc}\n\n"), "{md}");
        assert!(md.contains(r"> \::: {#refs} :::"), "{md}");
        assert!(md.contains(r"to \@alice \=\=test\=\= and x\^y\^."), "{md}");
        assert!(md.ends_with(r"1\. not a list"), "{md}");
    }

    #[test]
    fn sparse_tables_keep_their_values_without_expanding_the_preview() {
        let table = format!(
            "<table><tr><th>Title<tr><td>{{:toc}}<tr><td>:::{{#refs}}:::{}<tr>{}<td>Last</table>",
            "<tr><td>Short".repeat(498),
            "<td>Wide".repeat(500)
        );
        let md = studio(&format!("{}<p>After the tables</p>", table.repeat(4)));
        assert_eq!(md.matches(r"- \| {:toc} \|").count(), 4);
        assert_eq!(md.matches(r"- \| :::{#refs}::: \|").count(), 4);
        assert_eq!(md.matches("Short").count(), 4 * 498);
        assert_eq!(md.matches("Wide").count(), 2000);
        assert_eq!(md.matches("Last").count(), 4);
        assert!(md.ends_with("\n\nAfter the tables"));
    }

    #[test]
    fn studio_drafts_do_not_keep_query_strings_or_sensitive_link_destinations() {
        let url = Url::parse("https://example.org/guide?ref=hidden#private").unwrap();
        let html = render(
            &url,
            r#"<a href="/invite/hidden">Join</a> <a href="/book?ref=hidden">Book</a> <a href="/guide">Guide</a>"#,
            false,
        )
        .unwrap();
        let md = html_to_markdown(&url, &html);
        assert!(md.contains("Source: https://example.org/guide\n"));
        assert!(md.contains("Join Book [Guide](https://example.org/guide)"));
        assert!(!md.contains("hidden") && !md.contains("private"));
        let invite = Url::parse("https://example.org/invite/hidden").unwrap();
        assert!(!html_to_markdown(&invite, &html).contains("Source: "));
    }

    #[test]
    fn a_long_article_reaches_the_studio_whole() {
        let body = format!(
            "{}<p>the very end</p>",
            "<p>One more line of text.</p>".repeat(8000 / 2)
        );
        let md = studio(&format!("<pre>{}</pre>{body}", "x\n".repeat(150_000)));
        assert!(md.len() > 300 * 1024);
        assert!(md.ends_with("the very end"));
    }

    #[test]
    fn words_of_a_page_never_become_markup_in_the_studio() {
        let md = studio(
            "<p>&lt;b&gt;bold&lt;/b&gt; *star* _under_ [x](y) `tick` &amp;copy; a\\b $x$</p>\
             <p># no heading</p><p>- no list</p><p>1. no number</p><p>2024 is a year</p>\
             <p><code>a`b</code></p><pre>  first\n```\nlast</pre>\
             <table><tr><th>a|b</th></tr><tr><td>&lt;i&gt;</td></tr></table>",
        );
        for expected in [
            r"\<b>bold\</b> \*star\* \_under\_ \[x\](y) \`tick\` \&copy; a\\b \$x\$",
            r"\# no heading",
            r"\- no list",
            r"1\. no number",
            "\n2024 is a year",
            "``a`b``",
            "````\n  first\n```\nlast\n````",
            r"| a\|b |",
            r"| \<i> |",
        ] {
            assert!(md.contains(expected), "{expected} in\n{md}");
        }
    }

    #[test]
    fn lists_and_quotes_keep_every_paragraph_inside() {
        let md = studio(
            "<blockquote><p>One</p><p>Two</p></blockquote>\
             <ul><li><p>First</p><p>More</p><ul><li>Inner</li></ul></li><li>Second</li></ul><p>After</p>",
        );
        assert!(md.contains("> One\n>\n> Two\n\n"), "{md}");
        assert!(md.contains("- First\n\n  More\n\n  - Inner\n- Second\n\nAfter"), "{md}");
    }

    #[test]
    fn spaces_stand_where_the_page_has_them() {
        let md = studio(
            "<h1><code>zip_file</code> — Work with archives</h1>\n\
             <p>Use<b>ful</b> <code>a</code> and <a href=\"/x\">this </a>link, <i>then</i>.</p>\n<p> Next </p>",
        );
        assert!(md.contains("# `zip_file` — Work with archives\n\n"), "{md}");
        assert!(
            md.contains("Useful `a` and [this](https://example.org/x) link, then.\n\nNext"),
            "{md}"
        );
        assert_eq!(studio_title(&md, ""), "zip_file — Work with archives");

        let md = studio(
            "<p>Use<code> 12<br><b>34</b> </code>now.</p>\
             <p>One<code> </code>word: <code>ab<i>cd</i>ef</code>.</p>\
             <p>Run<code><br>東京<br>বাংলা<br></code>here.</p>",
        );
        assert!(
            md.ends_with("Use `12 34` now.\n\nOne word: `abcdef`.\n\nRun `東京 বাংলা` here."),
            "{md}"
        );
        assert!(studio("<p><code>one</code><code>_two_</code></p>").ends_with("`one_two_`"));
    }

    #[test]
    fn studio_title_prefers_the_extracted_article_heading() {
        let url = Url::parse("https://example.org/guide").unwrap();
        let html = render(
            &url,
            "<html><head><title>Guide | Example</title></head><body><h1>Real Guide Title</h1><p>Body</p></body></html>",
            false,
        )
        .unwrap();
        let md = html_to_markdown(&url, &html);
        assert_eq!(studio_title(&md, "example.org"), "Real Guide Title");
        let untitled = html_to_markdown(
            &url,
            &render(&url, "<html><body><h2>Section</h2><p>Body</p></body></html>", false).unwrap(),
        );
        assert_eq!(studio_title(&untitled, "example.org"), "example.org");
        assert_eq!(studio_title("", "example.org"), "example.org");
    }
}
