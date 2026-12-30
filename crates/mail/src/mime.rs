//! Small, bounded MIME reader for captured test emails.
use base64::alphabet;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use base64::Engine as _;
use regex::Regex;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::sync::OnceLock;

pub const MAX_PARTS: usize = 200;
pub const MAX_DEPTH: usize = 12;
pub const MAX_HEADER_BYTES: usize = 1 << 20;
const MAX_HEADERS: usize = 500;
const MAX_LINKS: usize = 500;
const MAX_LINK_TEXT_CHARS: usize = 1000;
const MAX_NAME_BYTES: usize = 200;
const MAX_EXTENSION_BYTES: usize = 20;

#[derive(Debug, Clone, Default)]
pub struct ParsedAttachment {
    pub filename: String,
    pub content_type: String,
    pub content_id: String,
    pub inline: bool,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Default)]
pub struct ExtractedLink {
    pub url: String,
    pub text: String,
    pub kind: String,
    pub context: String,
}

#[derive(Debug, Clone, Default)]
pub struct ParsedMail {
    pub headers: Vec<(String, String)>,
    pub from_name: String,
    pub from_address: String,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub reply_to: Vec<String>,
    pub subject: String,
    pub text: String,
    pub html: String,
    pub attachments: Vec<ParsedAttachment>,
    pub message_id: String,
    pub in_reply_to: String,
    pub references: Vec<String>,
    pub encoding: String,
    pub preview: String,
    pub fingerprint: String,
    pub links: Vec<ExtractedLink>,
    pub has_plain: bool,
    pub has_html: bool,
    pub parse_warnings: Vec<String>,
}

fn lower(s: &str) -> String {
    s.trim().to_ascii_lowercase()
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

fn headers_all<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
    headers
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
        .collect()
}

/// Where the headers stop and where the body starts. An empty first line means that there are no headers.
fn header_end(raw: &[u8]) -> Option<(usize, usize)> {
    let window = &raw[..raw.len().min(MAX_HEADER_BYTES)];
    let mut start = 0;
    while let Some(at) = window[start..].iter().position(|b| *b == b'\n') {
        let next = start + at + 1;
        if matches!(&window[start..next], b"\n" | b"\r\n") {
            return Some((start, next));
        }
        start = next;
    }
    None
}

pub fn split_headers(raw: &[u8]) -> (Vec<(String, String)>, &[u8]) {
    let (head, body) = match header_end(raw) {
        Some((end, body)) => (&raw[..end], &raw[body..]),
        None => (&raw[..raw.len().min(MAX_HEADER_BYTES)], &raw[raw.len()..]),
    };
    let text = String::from_utf8_lossy(head);
    let mut headers: Vec<(String, String)> = vec![];
    // The continuation of a line that was left out must not end up in the header before it.
    let mut kept = false;
    for line in text.replace("\r\n", "\n").split('\n') {
        if line.is_empty() {
            continue;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            if let Some(last) = headers.last_mut().filter(|_| kept) {
                last.1.push(' ');
                last.1.push_str(line.trim());
            }
            continue;
        }
        kept = false;
        if let Some((name, value)) = line.split_once(':') {
            if headers.len() < MAX_HEADERS {
                headers.push((name.trim().to_string(), value.trim().to_string()));
                kept = true;
            }
        }
    }
    (headers, body)
}

/// Control characters have no place in a value of one line. Encoded words can hide line breaks.
fn one_line(value: &str) -> String {
    value.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

/// Makes the name of an attachment one safe file name on every system, without a folder in it.
/// The raw source keeps the name as it was sent.
pub fn safe_filename(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            // Marks that turn the direction of text can make a program look like a document.
            let turns =
                matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
            if c.is_control() || turns || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim_start().trim_end_matches(['.', ' ']);
    let (stem, extension) = match clean.rfind('.') {
        Some(at) if at > 0 && clean.len() - at <= MAX_EXTENSION_BYTES => clean.split_at(at),
        _ => (clean, ""),
    };
    let mut stem = stem.to_string();
    // Windows opens a device for these names, whatever follows the first dot.
    let device = clean.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let numbered = |port: &str| {
        device
            .strip_prefix(port)
            .is_some_and(|n| n.len() == 1 && n.bytes().all(|b| b.is_ascii_digit()))
    };
    if ["CON", "PRN", "AUX", "NUL"].contains(&device.as_str()) || numbered("COM") || numbered("LPT") {
        stem.insert(0, '_');
    }
    while stem.len() > MAX_NAME_BYTES {
        stem.pop();
    }
    if stem.is_empty() {
        return "attachment".into();
    }
    format!("{stem}{extension}")
}

/// A type that is safe to repeat in a header. Anything else becomes plain bytes.
pub fn safe_content_type(kind: &str) -> String {
    let token = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"!#$&-^_.+".contains(&b))
    };
    match kind.split_once('/') {
        Some((a, b)) if kind.len() <= 255 && token(a) && token(b) => kind.to_string(),
        _ => "application/octet-stream".into(),
    }
}

fn push_warning(state: &mut ParsedMail, msg: &str) {
    if state.parse_warnings.len() < 20 && !state.parse_warnings.iter().any(|w| w == msg) {
        state.parse_warnings.push(msg.to_string());
    }
}

fn percent_decode_bytes(input: &str) -> Vec<u8> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = ((bytes[i + 1] as char).to_digit(16), (bytes[i + 2] as char).to_digit(16)) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

fn decode_rfc2231_value(v: &str) -> String {
    if let Some((cs, rest)) = v.split_once('\'') {
        if let Some((_lang, encoded)) = rest.split_once('\'') {
            let bytes = percent_decode_bytes(encoded);
            return decode_bytes(&bytes, Some(cs));
        }
    }
    String::from_utf8_lossy(&percent_decode_bytes(v)).into_owned()
}

/// Splits at a mark that is not inside a quoted string.
fn split_unquoted(value: &str, mark: char) -> Vec<&str> {
    let (mut out, mut start, mut quoted, mut escaped) = (vec![], 0, false, false);
    for (at, c) in value.char_indices() {
        if escaped {
            escaped = false;
        } else if quoted && c == '\\' {
            escaped = true;
        } else if c == '"' {
            quoted = !quoted;
        } else if c == mark && !quoted {
            out.push(&value[start..at]);
            start = at + c.len_utf8();
        }
    }
    out.push(&value[start..]);
    out
}

/// Takes the quotes off. A backslash only escapes a quote or itself, because some programs send Windows paths.
fn strip_quotes(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.trim().chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {}
            '\\' => out.push(chars.next_if(|n| matches!(n, '"' | '\\')).unwrap_or(c)),
            _ => out.push(c),
        }
    }
    out
}

/// Joins a value that was sent in numbered pieces (RFC 2231).
fn join_pieces(pieces: &BTreeMap<usize, (bool, String)>) -> Option<String> {
    let (first_encoded, first) = pieces.get(&0)?;
    let mut charset = None;
    let mut bytes = vec![];
    for (at, (number, (encoded, value))) in pieces.iter().enumerate() {
        if at != *number {
            break;
        }
        let mut value = value.as_str();
        if at == 0 && *first_encoded {
            let mut parts = first.splitn(3, '\'');
            if let (Some(cs), Some(_language), Some(rest)) = (parts.next(), parts.next(), parts.next()) {
                charset = Some(cs);
                value = rest;
            }
        }
        if *encoded {
            bytes.extend(percent_decode_bytes(value));
        } else {
            bytes.extend_from_slice(value.as_bytes());
        }
    }
    Some(decode_bytes(&bytes, charset))
}

fn param(header: &str, key: &str) -> Option<String> {
    let (mut plain, mut encoded, mut pieces) = (None, None, BTreeMap::new());
    for p in split_unquoted(header, ';').into_iter().skip(1) {
        let Some((k, v)) = p.split_once('=') else {
            continue;
        };
        let k = lower(k);
        let Some(form) = k.strip_prefix(key) else {
            continue;
        };
        let v = v.trim();
        if form.is_empty() {
            let bare = v.strip_prefix('<').and_then(|v| v.strip_suffix('>'));
            plain = Some(bare.map_or_else(|| strip_quotes(v), str::to_string));
        } else if form == "*" {
            encoded = Some(decode_rfc2231_value(&strip_quotes(v)));
        } else if let Some(number) = form.strip_prefix('*') {
            let (number, percent) = number.strip_suffix('*').map_or((number, false), |n| (n, true));
            if let Ok(number) = number.parse::<usize>() {
                pieces.entry(number).or_insert_with(|| (percent, strip_quotes(v)));
            }
        }
    }
    encoded.or_else(|| join_pieces(&pieces)).or(plain)
}

fn content_type(headers: &[(String, String)]) -> String {
    let kind = header(headers, "Content-Type")
        .and_then(|v| v.split(|c: char| c == ';' || c.is_whitespace()).next())
        .unwrap_or("")
        .to_ascii_lowercase();
    // A type without a subtype is not valid and means plain text (RFC 2045, 5.2).
    if kind.contains('/') {
        safe_content_type(&kind)
    } else {
        "text/plain".into()
    }
}

fn charset(headers: &[(String, String)]) -> Option<String> {
    header(headers, "Content-Type").and_then(|v| param(v, "charset"))
}

/// Windows-1252 mapping for bytes `0x80..=0x9F`; undefined slots map to U+FFFD.
const CP1252_HIGH: [char; 32] = [
    '\u{20AC}', '\u{FFFD}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}', '\u{02C6}',
    '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{FFFD}', '\u{017D}', '\u{FFFD}', '\u{FFFD}', '\u{2018}',
    '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}', '\u{02DC}', '\u{2122}', '\u{0161}',
    '\u{203A}', '\u{0153}', '\u{FFFD}', '\u{017E}', '\u{0178}',
];

#[derive(Clone, Copy, PartialEq)]
enum Charset {
    Utf8,
    Windows1252,
    Latin1,
    Latin9,
    Other,
}

fn known_charset(charset: Option<&str>) -> Charset {
    // An encoded word can name a language after a star.
    let name = charset.unwrap_or("").split('*').next().unwrap_or("").trim();
    let name = name.to_ascii_lowercase().replace('_', "-");
    match name.as_str() {
        "" | "utf-8" | "utf8" | "us-ascii" | "ascii" | "ansi-x3.4-1968" => Charset::Utf8,
        "1252" | "win-1252" => Charset::Windows1252,
        n if n.contains("windows-1252") || n.contains("cp1252") => Charset::Windows1252,
        "iso-8859-1" | "iso8859-1" | "iso-8859-1:1987" | "latin1" | "latin-1" | "l1" | "cp819" => Charset::Latin1,
        "iso-8859-15" | "iso8859-15" | "latin9" | "latin-9" => Charset::Latin9,
        _ => Charset::Other,
    }
}

/// Whether text would come out wrong, because its character set is not one that can be read here.
fn unreadable(bytes: &[u8], charset: Option<&str>) -> bool {
    known_charset(charset) == Charset::Other && bytes.iter().any(|b| !b.is_ascii() || matches!(b, 0 | 0x1B))
}

fn decode_bytes(bytes: &[u8], charset: Option<&str>) -> String {
    let single = |change: fn(u8) -> char| bytes.iter().map(|&b| change(b)).collect();
    match known_charset(charset) {
        Charset::Windows1252 => single(|b| match b {
            0x80..=0x9F => CP1252_HIGH[(b - 0x80) as usize],
            _ => b as char,
        }),
        Charset::Latin1 => single(|b| b as char),
        Charset::Latin9 => single(|b| match b {
            0xA4 => '€',
            0xA6 => 'Š',
            0xA8 => 'š',
            0xB4 => 'Ž',
            0xB8 => 'ž',
            0xBC => 'Œ',
            0xBD => 'œ',
            0xBE => 'Ÿ',
            _ => b as char,
        }),
        Charset::Utf8 | Charset::Other => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// Senders leave out padding, or leave loose bits at the end.
const BASE64: GeneralPurpose = GeneralPurpose::new(
    &alphabet::STANDARD,
    GeneralPurposeConfig::new()
        .with_decode_allow_trailing_bits(true)
        .with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

/// Reads as much as possible and returns whether something was wrong. Other characters are skipped (RFC 2045, 6.8).
fn decode_base64_checked(input: &[u8]) -> (Vec<u8>, bool) {
    let mut damaged = false;
    let mut clean = Vec::with_capacity(input.len());
    for &b in input {
        if b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=') {
            clean.push(b);
        } else if !b.is_ascii_whitespace() {
            damaged = true;
        }
    }
    let mut out = Vec::with_capacity(clean.len() / 4 * 3);
    // Padding ends a block, and some programs send several blocks after each other.
    for block in clean.split(|b| *b == b'=') {
        let mut whole = block;
        if block.len() % 4 == 1 {
            damaged = true;
            whole = &block[..block.len() - 1];
        }
        damaged |= BASE64.decode_vec(whole, &mut out).is_err();
    }
    (out, damaged)
}

fn decode_quoted_printable(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'=' {
            let rest = &bytes[i + 1..];
            // Blanks after a soft line break were added on the way and do not count.
            let blanks = rest.iter().take_while(|b| matches!(b, b' ' | b'\t')).count();
            let end = match &rest[blanks..] {
                [] => Some(0),
                [b'\n', ..] => Some(1),
                [b'\r', b'\n', ..] => Some(2),
                _ => None,
            };
            if let Some(end) = end {
                i += 1 + blanks + end;
                continue;
            }
            if let [h, l, ..] = rest {
                if let (Some(h), Some(l)) = ((*h as char).to_digit(16), (*l as char).to_digit(16)) {
                    out.push(((h << 4) | l) as u8);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

fn decode_transfer_checked(headers: &[(String, String)], body: &[u8]) -> (Vec<u8>, bool) {
    let enc = lower(header(headers, "Content-Transfer-Encoding").unwrap_or(""));
    if enc.contains("base64") {
        decode_base64_checked(body)
    } else if enc.contains("quoted-printable") {
        (decode_quoted_printable(body), false)
    } else {
        (body.to_vec(), false)
    }
}

fn decode_transfer(headers: &[(String, String)], body: &[u8]) -> Vec<u8> {
    decode_transfer_checked(headers, body).0
}

fn split_multipart<'a>(body: &'a [u8], boundary: &str) -> Vec<&'a [u8]> {
    let marker = format!("--{boundary}");
    let mb = marker.as_bytes();
    let mut parts = vec![];
    let mut current_start: Option<usize> = None;
    let mut line_start = 0usize;
    let mut i = 0usize;
    while i <= body.len() {
        let line_end = if i == body.len() || body[i] == b'\n' {
            i
        } else {
            i += 1;
            continue;
        };
        let mut end = line_end;
        if end > line_start && body[end - 1] == b'\r' {
            end -= 1;
        }
        let line = &body[line_start..end];
        // Only blanks may follow the marker, and two hyphens when it is the last one.
        let last = line.strip_prefix(mb).and_then(|rest| {
            let (last, rest) = rest.strip_prefix(b"--").map_or((false, rest), |rest| (true, rest));
            rest.iter().all(|b| matches!(b, b' ' | b'\t')).then_some(last)
        });
        if let Some(last) = last {
            if let Some(start) = current_start.take() {
                let mut part_end = line_start;
                if part_end > start && body[part_end - 1] == b'\n' {
                    part_end -= 1;
                }
                if part_end > start && body[part_end - 1] == b'\r' {
                    part_end -= 1;
                }
                if part_end >= start {
                    parts.push(&body[start..part_end]);
                }
            }
            // One part more than the limit is enough to report that parts were left out.
            if parts.len() > MAX_PARTS {
                return parts;
            }
            if !last {
                current_start = Some((line_end + 1).min(body.len()));
            }
        }
        if i == body.len() {
            break;
        }
        i += 1;
        line_start = i;
    }
    if let Some(start) = current_start {
        if start < body.len() {
            parts.push(&body[start..]);
        }
    }
    parts
}

const LONG_HEADERS: &str = "Message headers exceeded the 1 MiB parser limit; inspect the raw source.";

fn parse_part(headers: &[(String, String)], body: &[u8], depth: usize, state: &mut ParsedMail, parts_seen: &mut usize) {
    if depth > MAX_DEPTH {
        push_warning(
            state,
            "Message nesting exceeded the maximum MIME depth (12); deeper parts were left in the raw source.",
        );
        return;
    }
    *parts_seen += 1;
    let ctype = content_type(headers);
    if ctype.starts_with("multipart/") {
        let boundary = header(headers, "Content-Type")
            .and_then(|v| param(v, "boundary"))
            .filter(|b| !b.trim().is_empty());
        if let Some(boundary) = boundary {
            let parts = split_multipart(body, boundary.trim_end());
            if parts.is_empty() && !body.trim_ascii().is_empty() {
                push_warning(
                    state,
                    "A multipart section had no matching boundary markers; inspect the raw source.",
                );
            }
            for part in parts {
                if *parts_seen >= MAX_PARTS {
                    push_warning(
                        state,
                        "Message exceeded the maximum MIME part count (200); remaining parts were left in the raw source.",
                    );
                    break;
                }
                let (h, b) = split_headers(part);
                if part.len() > MAX_HEADER_BYTES && b.is_empty() {
                    push_warning(state, LONG_HEADERS);
                }
                parse_part(&h, b, depth + 1, state, parts_seen);
            }
        } else {
            push_warning(
                state,
                "A multipart section is missing its boundary parameter; inspect the raw source.",
            );
        }
        return;
    }
    let (raw_decoded, bad_b64) = decode_transfer_checked(headers, body);
    if bad_b64 {
        push_warning(
            state,
            "A base64-encoded part could not be decoded cleanly; inspect the raw source.",
        );
    }
    let encoding = lower(header(headers, "Content-Transfer-Encoding").unwrap_or(""));
    if !["", "7bit", "8bit", "binary"].contains(&encoding.as_str())
        && !encoding.contains("base64")
        && !encoding.contains("quoted-printable")
    {
        push_warning(
            state,
            "A part uses a transfer encoding that is not supported and is shown as it was sent.",
        );
    }
    let disposition = lower(header(headers, "Content-Disposition").unwrap_or(""));
    let filename = header(headers, "Content-Disposition")
        .and_then(|v| param(v, "filename"))
        .or_else(|| header(headers, "Content-Type").and_then(|v| param(v, "name")))
        .map(|v| decode_mime_words(&v))
        .filter(|v| !v.is_empty())
        .map(|v| safe_filename(&v))
        .unwrap_or_default();
    let content_id = header(headers, "Content-ID")
        .map(|v| v.trim().trim_matches(|c| c == '<' || c == '>').trim().to_string())
        .unwrap_or_default();
    let is_rfc822 = ctype == "message/rfc822";
    // Every other type is listed as a file, so that nothing in the message goes missing without a word.
    let is_text = ctype.starts_with("text/plain") || ctype.starts_with("text/html");
    let is_attachment = disposition.starts_with("attachment") || !is_text;
    let is_inline_image = ctype.starts_with("image/") && (disposition.starts_with("inline") || !content_id.is_empty());
    if is_attachment || is_inline_image {
        if !raw_decoded.is_empty() || !filename.is_empty() || !content_id.is_empty() {
            state.attachments.push(ParsedAttachment {
                filename: if filename.is_empty() {
                    if is_rfc822 {
                        "message.eml".into()
                    } else if content_id.is_empty() {
                        "attachment".into()
                    } else {
                        safe_filename(&format!("{content_id}.{}", ctype.split('/').nth(1).unwrap_or("bin")))
                    }
                } else {
                    filename
                },
                content_type: ctype.clone(),
                content_id: content_id.clone(),
                inline: is_inline_image || disposition.starts_with("inline"),
                data: raw_decoded,
            });
        }
        return;
    }
    if unreadable(&raw_decoded, charset(headers).as_deref()) {
        push_warning(
            state,
            "A part uses a character set that is not supported, so some letters may be wrong; inspect the raw source.",
        );
    }
    if ctype.starts_with("text/plain") {
        let text = decode_bytes(&raw_decoded, charset(headers).as_deref());
        if !state.has_plain || state.text.is_empty() {
            state.has_plain = true;
            state.text = text;
        } else if !text.trim().is_empty() {
            state.text.push_str("\n\n");
            state.text.push_str(&text);
        }
        if state.encoding.is_empty() {
            state.encoding = charset(headers).unwrap_or_else(|| "utf-8".into());
        }
    } else if ctype.starts_with("text/html") {
        let html = decode_bytes(&raw_decoded, charset(headers).as_deref());
        if state.html.is_empty() {
            state.html = html;
        } else if !html.trim().is_empty() {
            push_warning(
                state,
                "Only the first HTML part is shown; inspect the raw source for the others.",
            );
        }
        state.has_html = true;
        if state.encoding.is_empty() {
            state.encoding = charset(headers).unwrap_or_else(|| "utf-8".into());
        }
    }
}

fn regex(cell: &'static OnceLock<Option<Regex>>, pattern: &str) -> Option<&'static Regex> {
    cell.get_or_init(|| Regex::new(pattern).ok()).as_ref()
}

/// Encoded words that follow each other. Their bytes are read together, because a character can be cut in two.
struct Words<'a> {
    source: &'a str,
    charset: &'a str,
    bytes: Vec<u8>,
}

impl Words<'_> {
    fn finish(self, out: &mut String) {
        if unreadable(&self.bytes, Some(self.charset)) {
            out.push_str(self.source);
        } else {
            out.push_str(&decode_bytes(&self.bytes, Some(self.charset)));
        }
    }
}

fn decode_mime_words(value: &str) -> String {
    static WORD: OnceLock<Option<Regex>> = OnceLock::new();
    let Some(re) = regex(&WORD, r"=\?([^?\s]+)\?([bBqQ])\?([^?]*)\?=").filter(|_| value.contains("=?")) else {
        return value.to_string();
    };
    let mut out = String::with_capacity(value.len());
    let mut words: Option<Words> = None;
    let (mut start, mut end) = (0, 0);
    for caps in re.captures_iter(value) {
        let (Some(whole), Some(cs), Some(kind), Some(text)) = (caps.get(0), caps.get(1), caps.get(2), caps.get(3))
        else {
            continue;
        };
        let gap = &value[end..whole.start()];
        let (bytes, damaged) = if kind.as_str().eq_ignore_ascii_case("b") {
            decode_base64_checked(text.as_str().as_bytes())
        } else {
            (
                decode_quoted_printable(text.as_str().replace('_', " ").as_bytes()),
                false,
            )
        };
        // A blank between two encoded words is only there to separate them (RFC 2047, 6.2).
        let follows = words.is_some() && !damaged && gap.trim().is_empty();
        match &mut words {
            Some(w) if follows && w.charset.eq_ignore_ascii_case(cs.as_str()) => {
                w.bytes.extend(bytes);
                w.source = &value[start..whole.end()];
            }
            _ => {
                if let Some(w) = words.take() {
                    w.finish(&mut out);
                }
                if !follows {
                    out.push_str(gap);
                }
                if damaged {
                    out.push_str(whole.as_str());
                } else {
                    start = whole.start();
                    words = Some(Words {
                        source: whole.as_str(),
                        charset: cs.as_str(),
                        bytes,
                    });
                }
            }
        }
        end = whole.end();
    }
    if let Some(w) = words {
        w.finish(&mut out);
    }
    out.push_str(&value[end..]);
    out
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Splits a list of addresses at the commas that are not in a name, a comment or an address.
/// Returns nothing when a quote or bracket stays open, because then the marks cannot be trusted.
fn split_addresses(value: &str) -> Option<Vec<&str>> {
    let grouped = value.contains(';');
    let (mut out, mut start) = (vec![], 0);
    let (mut quoted, mut angle, mut square, mut comments, mut escaped) = (false, false, false, 0usize, false);
    for (at, c) in value.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' if quoted || comments > 0 => escaped = true,
            '"' if comments == 0 => quoted = !quoted,
            _ if quoted => {}
            '(' if !angle => comments += 1,
            ')' if comments > 0 => comments -= 1,
            _ if comments > 0 => {}
            '<' => angle = true,
            '>' => angle = false,
            '[' => square = true,
            ']' => square = false,
            _ if angle || square => {}
            ',' | ';' => {
                out.push(&value[start..at]);
                start = at + 1;
            }
            // The name of a group is not an address.
            ':' if grouped => start = at + 1,
            _ => {}
        }
    }
    out.push(&value[start..]);
    (!quoted && !angle && !square && comments == 0).then_some(out)
}

fn without_comments(value: &str) -> String {
    let (mut out, mut depth, mut quoted) = (String::new(), 0usize, false);
    for c in value.chars() {
        match c {
            '"' if depth == 0 => {
                quoted = !quoted;
                out.push(c);
            }
            '(' if !quoted => depth += 1,
            ')' if !quoted && depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// The names and addresses in a header. Encoded words are read after the split, because they can hold a comma.
fn mailboxes(value: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    for raw in split_addresses(value).unwrap_or_else(|| value.split(',').collect()) {
        let raw = raw.trim();
        let (name, address) = match (raw.rfind('<'), raw.rfind('>')) {
            (Some(a), Some(b)) if b > a + 1 => (&raw[..a], raw[a + 1..b].to_string()),
            _ => ("", without_comments(raw)),
        };
        let address = one_line(&decode_mime_words(address.trim()));
        let address = address.trim();
        let address = address
            .strip_prefix('"')
            .and_then(|a| a.strip_suffix('"'))
            .unwrap_or(address);
        if !address.is_empty() {
            let name = one_line(&decode_mime_words(&strip_quotes(name)));
            out.push((name.trim().to_string(), address.to_string()));
        }
    }
    out
}

fn parse_addresses(value: &str) -> Vec<String> {
    mailboxes(value).into_iter().map(|(_, address)| address).collect()
}

/// Reads one HTML character reference at the start of the text, and says how long it is.
fn entity(text: &str) -> Option<(char, usize)> {
    let end = text.bytes().take(12).position(|b| b == b';')?;
    let name = text[1..end].to_ascii_lowercase();
    let c = match name.as_str() {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix('x') {
                Some(hex) => u32::from_str_radix(hex, 16),
                None => number.parse(),
            };
            match char::from_u32(code.ok()?)? {
                '\u{A0}' => ' ',
                c if c.is_control() && !matches!(c, '\n' | '\t') => return None,
                c => c,
            }
        }
    };
    Some((c, end + 1))
}

/// Text as a person reads it. HTML writes `&` and other characters in another way.
pub(crate) fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let (c, length) = entity(rest).unwrap_or(('&', 1));
        out.push(c);
        rest = &rest[length..];
    }
    out.push_str(rest);
    out
}

/// Where something is first found at or after a point. The points asked for never go back, so an answer holds
/// until they pass it, and the text is searched once however many openings ask.
#[derive(Default)]
struct Ahead {
    asked: bool,
    found: Option<(usize, usize)>,
}

impl Ahead {
    fn at_or_after(&mut self, at: usize, search: impl FnOnce() -> Option<(usize, usize)>) -> Option<(usize, usize)> {
        if !self.asked || self.found.is_some_and(|(start, _)| start < at) {
            self.found = search();
            self.asked = true;
        }
        self.found
    }
}

/// The elements whose content a reader never sees, each with its closing tag.
const HIDDEN_ELEMENTS: [(&str, &str); 4] = [
    ("script", r"(?i)</script\s*>"),
    ("style", r"(?i)</style\s*>"),
    ("head", r"(?i)</head\s*>"),
    ("title", r"(?i)</title\s*>"),
];

/// Whether a character belongs to a word, as a pattern counts it: letters, marks, digits and joining characters
/// of every script.
fn in_a_word(c: char) -> bool {
    static WORD: OnceLock<Option<Regex>> = OnceLock::new();
    if c.is_ascii() {
        return c.is_ascii_alphanumeric() || c == '_';
    }
    regex(&WORD, r"\w").is_some_and(|word| word.is_match(c.encode_utf8(&mut [0; 4])))
}

/// What opens with the `<` before this text, and how long its name is: a comment, or the place of a hidden element
/// in the list. Capitals count as small letters and `ſ` as `s`, as in a pattern that ignores case. A longer name,
/// such as `header`, is another element.
fn hidden_opening(after: &str) -> Option<(Option<usize>, usize)> {
    let first = after.chars().next()?;
    let rest = &after.as_bytes()[first.len_utf8()..];
    let first = match first {
        '!' => return rest.starts_with(b"--").then_some((None, 3)),
        'ſ' => b's',
        letter if letter.is_ascii() => (letter as u8).to_ascii_lowercase(),
        _ => return None,
    };
    let element = HIDDEN_ELEMENTS.iter().position(|(name, _)| {
        let name = name.as_bytes();
        name[0] == first
            && rest
                .get(..name.len() - 1)
                .is_some_and(|rest| rest.eq_ignore_ascii_case(&name[1..]))
    })?;
    let length = after.len() - rest.len() + HIDDEN_ELEMENTS[element].0.len() - 1;
    (!after[length..].chars().next().is_some_and(in_a_word)).then_some((Some(element), length))
}

/// Puts one blank where a comment, style, script, head or title was. An opening without its closing stays, with
/// the text after it. The time grows with the size, because every search goes on where the last one of its kind
/// ended. No search stops at a letter outside ASCII, which a pattern with a word boundary does.
fn without_hidden(html: &str) -> String {
    static CLOSINGS: [OnceLock<Option<Regex>>; 4] =
        [OnceLock::new(), OnceLock::new(), OnceLock::new(), OnceLock::new()];
    let mut comment_end = Ahead::default();
    let mut tag_end = Ahead::default();
    let mut closings: [Ahead; 4] = Default::default();
    let mut out = String::with_capacity(html.len());
    let (mut kept, mut at) = (0, 0);
    // Every hidden part ends with `>`, so nothing after the last one can be hidden.
    let last = html.rfind('>').unwrap_or(0);
    while let Some(opening) = html.get(at..last).and_then(|rest| rest.find('<')).map(|i| at + i) {
        at = opening + 1;
        let Some((element, length)) = hidden_opening(&html[at..]) else {
            continue;
        };
        at += length;
        let hidden = match element {
            None => comment_end.at_or_after(at, || html[at..].find("-->").map(|i| (at + i, at + i + 3))),
            Some(n) => tag_end
                .at_or_after(at, || html[at..].find('>').map(|i| (at + i, at + i + 1)))
                .and_then(|(_, inside)| {
                    closings[n].at_or_after(inside, || {
                        let closing = regex(&CLOSINGS[n], HIDDEN_ELEMENTS[n].1)?.find_at(html, inside)?;
                        Some((closing.start(), closing.end()))
                    })
                }),
        };
        if let Some((_, end)) = hidden {
            out.push_str(&html[kept..opening]);
            out.push(' ');
            (kept, at) = (end, end);
        }
    }
    out.push_str(&html[kept..]);
    out
}

fn plain_from_html(html: &str) -> String {
    static BREAK: OnceLock<Option<Regex>> = OnceLock::new();
    static BLOCK: OnceLock<Option<Regex>> = OnceLock::new();
    static TAG: OnceLock<Option<Regex>> = OnceLock::new();
    static BLANKS: OnceLock<Option<Regex>> = OnceLock::new();
    static EMPTY: OnceLock<Option<Regex>> = OnceLock::new();
    let replace = |text: &str, re: Option<&Regex>, by: &str| match re {
        Some(re) => re.replace_all(text, by).into_owned(),
        None => text.to_string(),
    };
    let s = without_hidden(html);
    let s = replace(&s, regex(&BREAK, r"(?i)<br\s*/?>"), "\n");
    let s = replace(&s, regex(&BLOCK, r"(?i)</(p|div|tr|li|h[1-6])>"), "\n");
    let s = decode_entities(&replace(&s, regex(&TAG, r"(?s)<[^>]+>"), " "));
    let s = replace(&s, regex(&BLANKS, r"[ \t\f\v]+"), " ");
    replace(&s, regex(&EMPTY, r"\n\s*\n+"), "\n").trim().to_string()
}

/// The links of a message, each once and up to a limit.
#[derive(Default)]
struct Links {
    found: Vec<ExtractedLink>,
    seen: HashSet<String>,
    more: bool,
}

impl Links {
    /// Returns false when there is no room for another link.
    fn add(&mut self, url: &str, text: impl FnOnce() -> String, kind: &str, context: &str) -> bool {
        if url.is_empty() || self.seen.contains(url) {
            return true;
        }
        if self.found.len() >= MAX_LINKS {
            self.more = true;
            return false;
        }
        self.seen.insert(url.to_string());
        self.found.push(ExtractedLink {
            url: url.to_string(),
            text: text(),
            kind: kind.into(),
            context: context.into(),
        });
        true
    }
}

/// Addresses stay exactly as the HTML writes them, because the page finds each link again by its address.
fn extract_links(html: &str, text: &str) -> Links {
    static HREF: OnceLock<Option<Regex>> = OnceLock::new();
    static IMAGE: OnceLock<Option<Regex>> = OnceLock::new();
    static ADDRESS: OnceLock<Option<Regex>> = OnceLock::new();
    let href = regex(
        &HREF,
        r#"(?is)<a\b[^>]*\bhref\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))[^>]*>(.*?)</a\s*>"#,
    );
    let image = regex(
        &IMAGE,
        r#"(?is)<img\b[^>]*\bsrc\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))[^>]*>"#,
    );
    let address = regex(
        &ADDRESS,
        r#"(?i)\b(?:https?://\[[0-9a-f:.]+\][^\s<>"')\]]*|(?:https?://|mailto:)[^\s<>"')\]]+)"#,
    );
    let mut links = Links::default();
    for (re, kind) in [(href, "link"), (image, "image")] {
        for cap in re.into_iter().flat_map(|re| re.captures_iter(html)) {
            let url = cap.get(1).or_else(|| cap.get(2)).or_else(|| cap.get(3));
            let label = || {
                let inner = cap.get(4).map_or("", |m| m.as_str());
                plain_from_html(inner).chars().take(MAX_LINK_TEXT_CHARS).collect()
            };
            if !links.add(url.map_or("", |m| m.as_str().trim()), label, kind, "html") {
                return links;
            }
        }
    }
    for (hay, context) in [(text, "text"), (html, "html-text")] {
        for m in address.into_iter().flat_map(|re| re.find_iter(hay)) {
            let url = m.as_str().trim_end_matches(['.', ',', ';']);
            if !links.add(url, String::new, "text", context) {
                return links;
            }
        }
    }
    links
}

pub fn parse_mail(raw: &[u8]) -> ParsedMail {
    let (headers, body) = split_headers(raw);
    let mut mail = ParsedMail {
        headers: headers.clone(),
        ..Default::default()
    };
    if headers.len() >= MAX_HEADERS {
        push_warning(
            &mut mail,
            "Message exceeded the 500-header display limit; extra headers stay in the raw source.",
        );
    }
    if raw.len() > MAX_HEADER_BYTES && body.is_empty() {
        push_warning(&mut mail, LONG_HEADERS);
    }
    if let Some(v) = header(&headers, "From") {
        (mail.from_name, mail.from_address) = mailboxes(v).into_iter().next().unwrap_or_default();
    }
    mail.to = headers_all(&headers, "To")
        .into_iter()
        .flat_map(parse_addresses)
        .collect();
    mail.cc = headers_all(&headers, "Cc")
        .into_iter()
        .flat_map(parse_addresses)
        .collect();
    mail.bcc = headers_all(&headers, "Bcc")
        .into_iter()
        .flat_map(parse_addresses)
        .collect();
    mail.reply_to = headers_all(&headers, "Reply-To")
        .into_iter()
        .flat_map(parse_addresses)
        .collect();
    mail.subject = one_line(&decode_mime_words(header(&headers, "Subject").unwrap_or("")));
    mail.message_id = header(&headers, "Message-ID")
        .or_else(|| header(&headers, "Message-Id"))
        .unwrap_or("")
        .trim()
        .trim_matches(|c| c == '<' || c == '>')
        .to_string();
    mail.in_reply_to = header(&headers, "In-Reply-To")
        .unwrap_or("")
        .trim()
        .trim_matches(|c| c == '<' || c == '>')
        .to_string();
    mail.references = header(&headers, "References")
        .unwrap_or("")
        .split_whitespace()
        .map(|v| v.trim_matches(|c| c == '<' || c == '>').to_string())
        .filter(|v| !v.is_empty())
        .collect();
    let mut parts_seen = 0;
    parse_part(&headers, body, 0, &mut mail, &mut parts_seen);
    if mail.text.trim().is_empty() && !mail.html.trim().is_empty() {
        mail.text = plain_from_html(&mail.html);
    }
    if mail.encoding.is_empty() {
        mail.encoding = "utf-8".into();
    }
    if !mail.has_plain && !mail.has_html && !mail.text.is_empty() {
        let mut all = String::new();
        if let Some(v) = header(&headers, "Content-Type") {
            if v.to_ascii_lowercase().contains("text/plain") {
                all = decode_bytes(&decode_transfer(&headers, body), charset(&headers).as_deref());
            }
        }
        if all.is_empty() && !mail.text.is_empty() {
            all = mail.text.clone();
        }
        if !all.is_empty() && mail.text.is_empty() {
            mail.text = all;
        }
    }
    let without_headers: String = if mail.text.trim().is_empty() {
        plain_from_html(&mail.html)
    } else {
        mail.text.clone()
    };
    mail.preview = without_headers
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(220)
        .collect();
    let links = extract_links(&mail.html, &mail.text);
    if links.more {
        push_warning(
            &mut mail,
            "Only the first 500 links are listed; inspect the raw source for the others.",
        );
    }
    mail.links = links.found;
    let mut h = Sha256::new();
    h.update(mail.subject.as_bytes());
    h.update(b"\n");
    h.update(mail.from_address.as_bytes());
    h.update(b"\n");
    for to in &mail.to {
        h.update(to.as_bytes());
        h.update(b",");
    }
    h.update(b"\n");
    h.update(mail.text.as_bytes());
    h.update(b"\n");
    h.update(mail.html.as_bytes());
    for a in &mail.attachments {
        h.update(a.filename.as_bytes());
        h.update(&a.data);
    }
    mail.fingerprint = hex(&h.finalize());
    mail
}

pub fn split_header_value(value: &str) -> Vec<String> {
    value
        .split([',', ';'])
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_1252_decodes_c1_range_in_headers_and_bodies() {
        let mut raw = Vec::new();
        raw.extend_from_slice(
            b"From: =?cp1252?Q?Caf=E9_=97_Team?= <cafe@example.test>\r\n\
To: reader@example.test\r\n\
Subject: =?windows-1252?Q?=8099_=97_=93Smart=94_=99_=85_=8A_=9F?=\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/alternative; boundary=\"cp-bound\"\r\n\
\r\n\
--cp-bound\r\n\
Content-Type: text/plain; charset=windows-1252\r\n\
Content-Transfer-Encoding: 8bit\r\n\
\r\n",
        );
        raw.extend_from_slice(&[
            0x80, b' ', 0x97, b' ', 0x93, b's', b'm', b'a', b'r', b't', b' ', b'q', b'u', b'o', b't', b'e', b's', 0x94,
            b' ', 0x99, b' ', 0x85, b' ', 0x8A, b' ', 0x9F, b' ', 0xE9,
        ]);
        raw.extend_from_slice(
            b"\r\n\
--cp-bound\r\n\
Content-Type: text/html; charset=cp1252\r\n\
Content-Transfer-Encoding: quoted-printable\r\n\
\r\n\
<p>=80=82=83=84=85=86=87=88=89=8A=8B=8C=8E=91=92=93=94=95=96=97=98=99=9A=9B=9C=9E=9F</p>\r\n\
--cp-bound--\r\n",
        );

        let parsed = parse_mail(&raw);
        assert_eq!(parsed.from_name, "Café — Team");
        assert_eq!(parsed.subject, "€99 — “Smart” ™ … Š Ÿ");
        assert_eq!(parsed.text, "€ — “smart quotes” ™ … Š Ÿ é");
        assert_eq!(parsed.html, "<p>€‚ƒ„…†‡ˆ‰Š‹ŒŽ‘’“”•–—˜™š›œžŸ</p>");

        // Undefined slots in 0x80..=0x9F map to U+FFFD; ISO-8859-1 stays Latin-1.
        assert_eq!(
            decode_bytes(&[0x81, 0x8D, 0x8F, 0x90, 0x9D], Some("windows-1252")),
            "\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}"
        );
        assert_eq!(decode_bytes(&[0x80, 0xE9], Some("iso-8859-1")), "\u{0080}é");
    }

    /// One pattern over the whole text says plainly what is hidden. It takes too long for a long hostile message,
    /// but it is a second reader for short ones.
    fn hidden_by_one_pattern(html: &str) -> String {
        static WHOLE: OnceLock<Option<Regex>> = OnceLock::new();
        let pattern = r"(?is)<!--.*?-->|<script\b[^>]*>.*?</script\s*>|<style\b[^>]*>.*?</style\s*>|<head\b[^>]*>.*?</head\s*>|<title\b[^>]*>.*?</title\s*>";
        regex(&WHOLE, pattern).unwrap().replace_all(html, " ").into_owned()
    }

    #[test]
    fn hidden_parts_are_the_ones_that_one_pattern_over_the_whole_text_finds() {
        let pieces = [
            "<!--",
            "-->",
            "<!-->",
            "<!-",
            "--",
            "-",
            "!",
            "<",
            ">",
            "<script",
            "<script>",
            "<SCRIPT type=x>",
            "<script/>",
            "</script>",
            "</SCRIPT \n>",
            "</script",
            "</script x>",
            "<style>",
            "<Style a='>'>",
            "</style>",
            "</STYLE\t>",
            "<head>",
            "<HEAD lang=en",
            "</head>",
            "</Head >",
            "<header>",
            "</header>",
            "<title>",
            "</title>",
            "</TITLE  >",
            "<titles>",
            "<\u{17f}tyle>",
            "<\u{17f}cript x",
            "</\u{17f}cript>",
            "<script\u{e9}>",
            "<head\u{301}>",
            "<scriptx>",
            "<script_>",
            "<script1>",
            "<script-x>",
            "<style\u{663}>",
            "<title\u{203f}>",
            "<head\u{200d}>",
            "<title\u{20ac}>",
            "<head\u{2003}>",
            "<style\u{a0}x>",
            "<script\u{200b}>",
            "<\u{17f}tyle\u{df}>",
            "<title",
            "\u{e9}>",
            "<\u{17f}cript>",
            "<\u{17f}tyle x>",
            "<scr\u{131}pt>",
            "<t\u{130}tle>",
            "<\u{212a}head>",
            "<\u{17f}cript",
            "</script\u{a0}>",
            "</style\u{2003}>",
            "</head\u{3000}\u{85}>",
            "</title\u{2028}\n>",
            "</script\u{200b}>",
            "</style\u{e9}>",
            "<p>",
            "</p>",
            " ",
            "\r\n",
            "text",
            "\u{e9}",
            "\u{20ac}",
        ];
        let mut state = 0x2545_F491_4F6C_DD1Du64;
        let mut next = |below: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % below as u64) as usize
        };
        for _ in 0..50_000 {
            let mut html = String::new();
            for _ in 0..next(16) {
                html.push_str(pieces[next(pieces.len())]);
            }
            assert_eq!(without_hidden(&html), hidden_by_one_pattern(&html), "{html:?}");
        }
    }

    /// Letters, digits, marks, blanks and signs of many scripts, each in every place of a name, after the name and
    /// inside a closing. Capitals, word ends and blanks are counted for all of them, not only for ASCII.
    #[test]
    fn a_name_is_read_with_any_character_as_one_pattern_reads_it() {
        for (name, _) in HIDDEN_ELEMENTS {
            for place in 0..=name.len() {
                let mut html = String::new();
                for c in (0..0x3100).filter_map(char::from_u32) {
                    let after = name.get(place + 1..).unwrap_or("");
                    html.push_str(&format!("<{}{c}{after}>x</{name}> ", &name[..place]));
                }
                assert!(
                    without_hidden(&html) == hidden_by_one_pattern(&html),
                    "{name}, place {place}"
                );
            }
            let closings: String = (0..0x3100)
                .filter_map(char::from_u32)
                .map(|c| format!("<{name}>x</{name}{c}>y</{name}> "))
                .collect();
            assert!(
                without_hidden(&closings) == hidden_by_one_pattern(&closings),
                "{name}, closing"
            );
        }
    }
}
