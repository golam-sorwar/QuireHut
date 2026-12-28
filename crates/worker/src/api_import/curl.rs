//! Parse a single, literal command. No expansion, pipes, redirects or input files.
use super::{invalid, Result, Value};
use serde_json::json;

fn words(source: &str) -> Result<Vec<String>> {
    let mut chars = source.chars();
    let mut quote = None;
    let mut active = false;
    let mut words = vec![];
    let mut word = String::new();
    while let Some(c) = chars.next() {
        if c == '\\' && quote != Some('\'') {
            let next = chars.next().ok_or_else(invalid)?;
            if next != '\n' {
                // Between double quotes a shell keeps the backslash in front of every other character.
                if quote.is_some() && !matches!(next, '$' | '\u{60}' | '"' | '\\') {
                    word.push(c);
                }
                word.push(next);
                active = true;
            }
        } else if c == '$' && quote.is_none() && chars.as_str().starts_with('\'') {
            chars.next();
            word.push_str(&escaped(&mut chars)?);
            active = true;
        } else if matches!(c, '$' | '\u{60}') && quote != Some('\'') {
            return Err(invalid());
        } else if let Some(q) = quote {
            if c == q {
                quote = None
            } else {
                word.push(c)
            }
        } else if matches!(c, '"' | '\'') {
            quote = Some(c);
            active = true;
        } else if c.is_whitespace() {
            if active {
                words.push(std::mem::take(&mut word));
                active = false;
            }
        } else if matches!(c, ';' | '&' | '|' | '<' | '>') {
            return Err(invalid());
        } else {
            word.push(c);
            active = true;
        }
        if words.len() > 4096 {
            return Err(invalid());
        }
    }
    if quote.is_some() {
        return Err(invalid());
    }
    if active {
        words.push(word)
    }
    Ok(words)
}

/// The rest of `$'…'`, which browsers use for text with quotes, line breaks and letters outside ASCII.
fn escaped(chars: &mut std::str::Chars) -> Result<String> {
    let mut bytes = vec![];
    loop {
        let mut c = chars.next().ok_or_else(invalid)?;
        if c == '\'' {
            return String::from_utf8(bytes).map_err(|_| invalid());
        }
        if c == '\\' {
            let kind = chars.next().ok_or_else(invalid)?;
            c = match kind {
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                'a' => '\u{7}',
                'b' => '\u{8}',
                'f' => '\u{c}',
                'v' => '\u{b}',
                'e' | 'E' => '\u{1b}',
                '\\' | '\'' | '"' | '?' => kind,
                'x' => {
                    bytes.push(number(chars, 16, 2)? as u8);
                    continue;
                }
                'u' => {
                    let mut code = number(chars, 16, 4)?;
                    // Browsers write a letter outside the first 65,536 as two halves.
                    if (0xd800..0xdc00).contains(&code) {
                        if !chars.as_str().starts_with("\\u") {
                            return Err(invalid());
                        }
                        chars.nth(1);
                        let low = number(chars, 16, 4)?
                            .checked_sub(0xdc00)
                            .filter(|v| *v < 0x400)
                            .ok_or_else(invalid)?;
                        code = 0x10000 + ((code - 0xd800) << 10) + low;
                    }
                    char::from_u32(code).ok_or_else(invalid)?
                }
                'U' => char::from_u32(number(chars, 16, 8)?).ok_or_else(invalid)?,
                _ => return Err(invalid()),
            };
        }
        bytes.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
    }
}

/// Up to `most` digits. A command cannot hold the character zero.
fn number(chars: &mut std::str::Chars, base: u32, most: usize) -> Result<u32> {
    let mut value = 0;
    for _ in 0..most {
        let Some(digit) = chars.clone().next().and_then(|c| c.to_digit(base)) else {
            break;
        };
        chars.next();
        value = value * base + digit;
    }
    (value != 0).then_some(value).ok_or_else(invalid)
}

/// Whether a text is a command for this program, by its name or by its file name on Windows.
pub(super) fn named(source: &str) -> bool {
    let first = source.split_whitespace().next().unwrap_or_default();
    first.eq_ignore_ascii_case("curl") || first.eq_ignore_ascii_case("curl.exe")
}

/// Takes joined short options such as `-sSL` or `-XPOST` apart.
fn separate(words: Vec<String>) -> Vec<String> {
    let mut out = vec![];
    let mut value = false;
    for word in words {
        let mut rest = word.strip_prefix('-').unwrap_or_default();
        if value || rest.len() < 2 || rest.starts_with('-') {
            value = !value && TAKES_VALUE.contains(&word.as_str());
            out.push(word);
            continue;
        }
        while let Some(c) = rest.chars().next() {
            let option = format!("-{c}");
            rest = &rest[c.len_utf8()..];
            value = TAKES_VALUE.contains(&option.as_str());
            out.push(option);
            if value && !rest.is_empty() {
                out.push(rest.to_owned());
                value = false;
                break;
            }
        }
    }
    out
}
const TAKES_VALUE: [&str; 16] = [
    "-X",
    "--request",
    "-H",
    "--header",
    "-u",
    "--user",
    "-d",
    "--data",
    "--data-raw",
    "--data-binary",
    "--json",
    "--url",
    "-b",
    "--cookie",
    "-A",
    "--user-agent",
];

pub(super) fn request(source: &str) -> Result<Value> {
    if !named(source) {
        return Err(invalid());
    }
    let args = separate(words(source)?);
    let mut args = args.iter().map(String::as_str).skip(1);
    let mut insecure = false;
    let mut method = None;
    let mut url = None;
    let mut headers = vec![];
    let mut data = None;
    while let Some(option) = args.next() {
        let mut next = || args.next().ok_or_else(invalid);
        match option {
            "-X" | "--request" => method = Some(next()?),
            "-H" | "--header" => {
                let (name, value) = next()?.split_once(':').ok_or_else(invalid)?;
                headers.push(json!({"key":name.trim(),"value":value.trim()}));
            }
            "-u" | "--user" => {
                let _ = next()?;
                headers.push(json!({"key":"Authorization","type":"secret"}));
            }
            "-d" | "--data" | "--data-raw" | "--data-binary" | "--json" => {
                let body = next()?;
                if body.starts_with('@') || data.is_some() {
                    return Err(invalid());
                }
                data = Some(body);
                if option == "--json" {
                    headers.push(json!({"key":"Content-Type","value":"application/json"}))
                }
            }
            "--url" if url.is_none() => url = Some(next()?),
            "-b" | "--cookie" => {
                let _ = next()?;
                headers.push(json!({"key":"Cookie","type":"secret"}));
            }
            "-A" | "--user-agent" => headers.push(json!({"key":"User-Agent","value":next()?})),
            // Browsers add these to a copied command. They change what curl shows, not what it sends.
            "--compressed" | "-L" | "--location" | "-i" | "--include" | "-v" | "--verbose" => {}
            "-s" | "--silent" | "-S" | "--show-error" | "-f" | "--fail" => {}
            // Certificates are checked all the same. The person has to know, because the answer can differ.
            "-k" | "--insecure" => insecure = true,
            _ if url.is_none() && (option.starts_with("http://") || option.starts_with("https://")) => {
                url = Some(option)
            }
            _ => return Err(invalid()),
        }
    }
    let url = url.ok_or_else(invalid)?;
    let method = method.unwrap_or(if data.is_some() { "POST" } else { "GET" });
    let body = data.unwrap_or_default();
    let mime = headers
        .iter()
        .find(|field| {
            field["key"]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case("content-type"))
        })
        .and_then(|f| f["value"].as_str())
        .unwrap_or(if body.contains('=') {
            "application/x-www-form-urlencoded"
        } else {
            ""
        });
    Ok(json!({"method":method,"url":url,"header":headers,"body":{"raw":body,"mimeType":mime},"insecure":insecure}))
}
