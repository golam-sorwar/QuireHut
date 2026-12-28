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
                word.push(next);
                active = true;
            }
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

pub(super) fn request(source: &str) -> Result<Value> {
    let args = words(source)?;
    let mut args = args.iter().map(String::as_str);
    if args.next() != Some("curl") {
        return Err(invalid());
    }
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
            "-s" | "--silent" | "-S" | "--show-error" | "-sS" => {}
            _ if option.starts_with("-X") => method = Some(&option[2..]),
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
    Ok(json!({"method":method,"url":url,"header":headers,"body":{"raw":body,"mimeType":mime}}))
}
