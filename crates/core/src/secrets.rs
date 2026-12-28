//! Finds known secrets in a text, however a program has written them.
//!
//! One and the same text looks different inside JSON, in an address or a form, and in a web page. A secret is found in
//! each of them, also in one inside another. The page does the same in `spelling.ts`, and both are held to
//! `tests/fixtures/secret-spellings.json`.
use std::{borrow::Cow, ops::Range};

/// Shorter secrets only count as a whole text. They would stand by chance in every other one.
const SHORTEST: usize = 4;
/// JSON inside JSON, or an address inside a web page.
const DEEPEST: usize = 2;
/// The longest usual way to write one letter twice over, such as `\\u002F` or `&#x2F;` in percent form.
const WIDEST: usize = 18;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Json,
    Percent,
    Form,
    Page,
}
const KINDS: [(Kind, u8); 4] = [
    (Kind::Json, b'\\'),
    (Kind::Percent, b'%'),
    (Kind::Form, b'+'),
    (Kind::Page, b'&'),
];

/// A text as it is read, and where each stretch of it stands in the text as it is written.
struct Read {
    text: Vec<u8>,
    /// Start in the read text, start in the written one, and whether it is a letter that was read. Inside one, the place stays.
    starts: Vec<(usize, usize, bool)>,
}
impl Read {
    fn place(&self, at: usize) -> usize {
        let i = self.starts.partition_point(|s| s.0 <= at).saturating_sub(1);
        let (read, written, letter) = self.starts[i];
        if letter {
            written
        } else {
            written + at - read
        }
    }
}

fn hex(digits: &[u8]) -> Option<u32> {
    let mut n = 0u32;
    for d in digits {
        n = n.checked_mul(16)? + (*d as char).to_digit(16)?;
    }
    (!digits.is_empty()).then_some(n)
}
fn letter(code: u32, out: &mut Vec<u8>) -> Option<()> {
    let c = char::from_u32(code)?;
    out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
    Some(())
}
fn json(at: &[u8], out: &mut Vec<u8>) -> Option<usize> {
    let c = match at.get(1)? {
        c @ (b'"' | b'\\' | b'/') => *c,
        b'b' => 8,
        b'f' => 12,
        b'n' => b'\n',
        b'r' => b'\r',
        b't' => b'\t',
        b'u' => {
            let first = hex(at.get(2..6)?)?;
            if (0xd800..0xdc00).contains(&first) && at.get(6..8) == Some(b"\\u") {
                let second = hex(at.get(8..12)?)?;
                if (0xdc00..0xe000).contains(&second) {
                    letter(0x10000 + ((first - 0xd800) << 10) + (second - 0xdc00), out)?;
                    return Some(12);
                }
            }
            letter(first, out)?;
            return Some(6);
        }
        _ => return None,
    };
    out.push(c);
    Some(2)
}
fn percent(at: &[u8], out: &mut Vec<u8>) -> Option<usize> {
    out.push(hex(at.get(1..3)?)? as u8);
    Some(3)
}
fn page(at: &[u8], out: &mut Vec<u8>) -> Option<usize> {
    let end = at.iter().take(10).position(|c| *c == b';')?;
    let name = &at[1..end];
    let code = match name.to_ascii_lowercase().as_slice() {
        b"amp" => u32::from(b'&'),
        b"lt" => u32::from(b'<'),
        b"gt" => u32::from(b'>'),
        b"quot" => u32::from(b'"'),
        b"apos" => u32::from(b'\''),
        [b'#', b'x', digits @ ..] => hex(digits)?,
        [b'#', digits @ ..] if digits.iter().all(u8::is_ascii_digit) => {
            std::str::from_utf8(digits).ok()?.parse().ok()?
        }
        _ => return None,
    };
    if code == 0 {
        return None;
    }
    letter(code, out)?;
    Some(end + 1)
}

fn decode(text: &[u8], kind: Kind) -> Option<Read> {
    let sign = |c: u8| match kind {
        Kind::Json => c == b'\\',
        Kind::Percent => c == b'%',
        Kind::Form => c == b'%' || c == b'+',
        Kind::Page => c == b'&',
    };
    let mut read = Read {
        text: Vec::new(),
        starts: Vec::new(),
    };
    let (mut from, mut at) = (0, 0);
    let mut one = Vec::new();
    while let Some(next) = text[at..].iter().position(|c| sign(*c)) {
        at += next;
        one.clear();
        let length = match text[at] {
            b'\\' => json(&text[at..], &mut one),
            b'%' => percent(&text[at..], &mut one),
            b'+' => {
                one.push(b' ');
                Some(1)
            }
            _ => page(&text[at..], &mut one),
        };
        let Some(length) = length else {
            at += 1;
            continue;
        };
        if at > from {
            read.starts.push((read.text.len(), from, false));
            read.text.extend_from_slice(&text[from..at]);
        }
        read.starts.push((read.text.len(), at, true));
        read.text.extend_from_slice(&one);
        at += length;
        from = at;
    }
    if read.starts.is_empty() {
        return None;
    }
    read.starts.push((read.text.len(), from, false));
    read.text.extend_from_slice(&text[from..]);
    Some(read)
}

/// A set of secrets to look for.
pub struct Secrets {
    forms: Vec<Vec<u8>>,
    /// The forms that start with each byte.
    first: Vec<Vec<usize>>,
    longest: usize,
    spaced: bool,
}
impl Secrets {
    pub fn new<S: AsRef<str>>(secrets: impl IntoIterator<Item = S>) -> Self {
        let mut forms = Vec::new();
        for secret in secrets {
            let secret = secret.as_ref();
            if secret.is_empty() {
                continue;
            }
            forms.push(secret.as_bytes().to_vec());
            // A secret over several lines is written with either line end.
            if secret.contains(['\r', '\n']) {
                let plain = secret.replace("\r\n", "\n").replace('\r', "\n");
                forms.push(plain.replace('\n', "\r\n").into_bytes());
                forms.push(plain.into_bytes());
            }
        }
        forms.sort_unstable();
        forms.dedup();
        let mut first = vec![Vec::new(); 256];
        for (i, form) in forms.iter().enumerate() {
            first[usize::from(form[0])].push(i);
        }
        Self {
            longest: forms.iter().map(Vec::len).max().unwrap_or(0),
            spaced: forms.iter().any(|f| f.contains(&b' ')),
            forms,
            first,
        }
    }
    pub fn is_empty(&self) -> bool {
        self.forms.is_empty()
    }
    /// No usual way to write one of the secrets takes more bytes than this.
    pub fn widest(&self) -> usize {
        self.longest.saturating_mul(WIDEST)
    }
    /// Calls `see` with the text and with everything it can be read as, until it answers true.
    fn readings(&self, text: &[u8], way: &mut Vec<Read>, see: &mut impl FnMut(&[u8], &[Read]) -> bool) -> bool {
        if see(text, way) {
            return true;
        }
        if way.len() == DEEPEST {
            return false;
        }
        for (kind, sign) in KINDS {
            // Only a space is ever written as “+”.
            if (kind == Kind::Form && !self.spaced) || !text.contains(&sign) {
                continue;
            }
            if let Some(mut read) = decode(text, kind) {
                let next = std::mem::take(&mut read.text);
                way.push(read);
                let done = self.readings(&next, way, see);
                way.pop();
                if done {
                    return true;
                }
            }
        }
        false
    }
    fn each(&self, text: &[u8], shortest: usize, mut found: impl FnMut(Range<usize>) -> bool) -> bool {
        for (at, c) in text.iter().enumerate() {
            for &i in &self.first[usize::from(*c)] {
                let form = &self.forms[i];
                if text[at..].starts_with(form)
                    && (form.len() >= shortest || units(form) >= shortest)
                    && found(at..at + form.len())
                {
                    return true;
                }
            }
        }
        false
    }
    fn spans(&self, text: &[u8], shortest: usize) -> Vec<Range<usize>> {
        let mut list = Vec::new();
        self.readings(text, &mut Vec::new(), &mut |read, way| {
            self.each(read, shortest, |span| {
                let place = |at| way.iter().rev().fold(at, |at, read| read.place(at));
                list.push(place(span.start)..place(span.end));
                false
            })
        });
        list.sort_unstable_by_key(|s| (s.start, std::cmp::Reverse(s.end)));
        let mut spans: Vec<Range<usize>> = Vec::new();
        for span in list {
            match spans.last_mut() {
                Some(last) if span.start < last.end => last.end = last.end.max(span.end),
                _ => spans.push(span),
            }
        }
        spans
    }
    /// Where the secrets stand, from the first to the last. Those that overlap are one place.
    pub fn find(&self, text: &[u8]) -> Vec<Range<usize>> {
        if self.is_empty() {
            return Vec::new();
        }
        self.spans(text, 0)
    }
    fn is_one(&self, text: &str) -> bool {
        self.readings(text.as_bytes(), &mut Vec::new(), &mut |read, _| {
            read.first()
                .is_some_and(|c| self.first[usize::from(*c)].iter().any(|i| self.forms[*i] == read))
        })
    }
    /// Whether a text is one of the secrets, or holds one that is long enough to tell.
    pub fn held_by(&self, text: &str) -> bool {
        !self.is_empty()
            && (self.is_one(text)
                || self.readings(text.as_bytes(), &mut Vec::new(), &mut |read, _| {
                    self.each(read, SHORTEST, |_| true)
                }))
    }
    /// The text with a mask in the place of each secret in it. A short secret is only covered where it is the whole text.
    pub fn cover<'a>(&self, text: &'a str, mask: &str) -> Cow<'a, str> {
        if self.is_empty() {
            return text.into();
        }
        if self.is_one(text) {
            return mask.to_owned().into();
        }
        let spans = self.spans(text.as_bytes(), SHORTEST);
        if spans.is_empty() {
            return text.into();
        }
        let (mut out, mut at) = (Vec::with_capacity(text.len()), 0);
        for span in spans {
            out.extend_from_slice(&text.as_bytes()[at..span.start]);
            out.extend_from_slice(mask.as_bytes());
            at = span.end;
        }
        out.extend_from_slice(&text.as_bytes()[at..]);
        String::from_utf8_lossy(&out).into_owned().into()
    }
}
/// How long the page takes a text to be.
fn units(form: &[u8]) -> usize {
    String::from_utf8_lossy(form).encode_utf16().count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn every_usual_spelling_is_found_as_on_the_page() {
        let cases: Vec<Value> =
            serde_json::from_str(include_str!("../../../tests/fixtures/secret-spellings.json")).unwrap();
        assert!(cases.len() > 20);
        for case in cases {
            let secrets: Vec<&str> = case["secrets"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s.as_str().unwrap())
                .collect();
            let text = case["text"].as_str().unwrap();
            let covered = case["covered"].as_str().unwrap();
            let known = Secrets::new(&secrets);
            assert_eq!(known.cover(text, "*"), covered, "{case}");
            assert_eq!(known.held_by(text), text != covered, "{case}");
        }
    }
    #[test]
    fn a_text_full_of_signs_is_read_quickly() {
        let known = Secrets::new(["ab/cdEFgh99", "a b"]);
        for bit in ["\\\\", "%25", "&amp;", "+", "\\u005c", "%5C%26"] {
            let text = bit.repeat(20_000);
            let start = std::time::Instant::now();
            assert!(!known.held_by(&text));
            assert!(start.elapsed().as_secs() < 5, "{bit}");
        }
    }
}
