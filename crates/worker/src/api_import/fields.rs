use super::{array, invalid, text, ApiField, ApiRequest, Import, Result, Value};
use ff_convert::devtools::{
    masking::{key_sensitive, text_has_secret, url_has_secret, value_has_credential_shape},
    structured::detect_duplicate_json_keys,
};

fn variable(value: &str) -> bool {
    let value = value.trim();
    let value = value
        .strip_prefix("Bearer ")
        .or_else(|| value.strip_prefix("Basic "))
        .unwrap_or(value);
    value
        .strip_prefix("{{")
        .and_then(|v| v.strip_suffix("}}"))
        .is_some_and(|v| !v.is_empty() && !v.contains(['{', '}', '\n', '\r']))
}

pub(super) fn clean(name: &str) -> bool {
    name.len() <= 512 && !name.chars().any(char::is_control) && !text_has_secret(name)
}

/// Parts a text at the first `mark` that is not inside the name of a variable.
fn split_outside(text: &str, mark: char) -> (&str, &str) {
    let mut from = 0;
    while let Some(at) = text[from..].find(mark).map(|i| from + i) {
        let name = text[from..at].rfind("{{").map(|i| from + i);
        let end = name
            .filter(|&open| !text[open..at].contains("}}"))
            .and_then(|_| text[at..].find("}}"));
        match end {
            Some(end) => from = at + end + 2,
            None => return (&text[..at], &text[at + mark.len_utf8()..]),
        }
    }
    (text, "")
}

fn decode(s: &str) -> Result<String> {
    let mut bytes = Vec::with_capacity(s.len());
    let mut input = s.bytes();
    while let Some(c) = input.next() {
        match c {
            b'%' => {
                let mut digit = || input.next().and_then(|v| (v as char).to_digit(16)).ok_or_else(invalid);
                bytes.push((digit()? * 16 + digit()?) as u8);
            }
            b'+' => bytes.push(b' '),
            _ => bytes.push(c),
        }
    }
    String::from_utf8(bytes).map_err(|_| invalid())
}

fn scalar(v: &Value) -> String {
    match v {
        Value::Bool(_) | Value::Number(_) => v.to_string(),
        _ => text(v).to_owned(),
    }
}

pub(super) fn request_url(url: &Value) -> Result<String> {
    if let Some(raw) = url.get("raw").unwrap_or(url).as_str().filter(|s| !s.is_empty()) {
        return Ok(raw.to_owned());
    }
    let parts = |value: &Value, separator: &str| {
        value
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| array(value).iter().map(text).collect::<Vec<_>>().join(separator))
    };
    let host = parts(&url["host"], ".");
    if host.is_empty() || host.contains(['/', '@', '?', '#']) {
        return Err(invalid());
    }
    let mut address = if host.starts_with("{{") && url.get("protocol").is_none() {
        host
    } else {
        let protocol = url.get("protocol").and_then(Value::as_str).unwrap_or("https");
        format!("{protocol}://{host}")
    };
    let port = scalar(&url["port"]);
    if !port.is_empty() {
        address.push(':');
        address.push_str(&port);
    }
    let path = parts(&url["path"], "/");
    for segment in path.trim_start_matches('/').split('/') {
        address.push('/');
        if let Some(name) = segment.strip_prefix(':') {
            address.push_str(&format!("{{{{{name}}}}}"));
        } else {
            address.push_str(segment)
        }
    }
    Ok(address)
}

impl Import {
    fn field(&mut self, name: &str, value: String, secret: bool) -> Result<ApiField> {
        let name = name.trim();
        if name.is_empty() || !clean(name) {
            return Err(invalid());
        }
        let secret = secret
            || !variable(&value)
                && (key_sensitive(name) || text_has_secret(&value) || value_has_credential_shape(&value));
        if secret {
            self.omitted += 1;
            return Ok(ApiField::Secret { name: name.to_string() });
        }
        Ok(ApiField::Plain {
            name: name.to_string(),
            value,
        })
    }

    pub(super) fn fields(&mut self, values: &Value) -> Result<Vec<ApiField>> {
        let mut out = vec![];
        for field in array(values) {
            let name = text(field.get("key").unwrap_or(&field["name"]));
            if name.is_empty() || field["disabled"] == true {
                continue;
            }
            if field["type"] == "file" {
                self.warn("File attachments were left out. Choose files again before sending.");
                continue;
            }
            if out.len() >= 1024 {
                return Err(invalid());
            }
            out.push(self.field(name, scalar(&field["value"]), field["type"] == "secret")?);
        }
        Ok(out)
    }

    pub(super) fn address(&mut self, raw: &str, request: &mut ApiRequest) -> Result<()> {
        // The part after # stays in a browser. It is never sent.
        let (raw, _) = split_outside(raw, '#');
        let (raw, query) = split_outside(raw, '?');
        let base = raw.trim();
        if base.is_empty()
            || base.len() > 16384
            || base.contains('\\')
            || url_has_secret(base)
            || !(base.starts_with("https://") || base.starts_with("http://") || base.starts_with("{{"))
        {
            return Err(invalid());
        }
        request.address = base.to_owned();
        for entry in query.split('&').filter(|v| !v.is_empty()) {
            if request.query.len() >= 1024 {
                return Err(invalid());
            }
            let (key, value) = entry.split_once('=').unwrap_or((entry, ""));
            request.query.push(self.field(&decode(key)?, decode(value)?, false)?);
        }
        Ok(())
    }

    fn keep_empty_slot(&mut self) -> String {
        self.omitted += 1;
        let name = format!("Imported secret {}", self.omitted);
        self.variables.push(ApiField::Secret { name: name.clone() });
        format!("{{{{{name}}}}}")
    }

    fn scrub(&mut self, node: &mut Value, depth: usize) -> Result<()> {
        if depth > 64 || self.variables.len() > 4096 {
            return Err(invalid());
        }
        match node {
            Value::Object(object) => {
                for (key, v) in object {
                    if !clean(key) {
                        return Err(invalid());
                    }
                    if key_sensitive(key) && !variable(text(v)) {
                        *v = Value::String(self.keep_empty_slot());
                    } else {
                        self.scrub(v, depth + 1)?
                    }
                }
            }
            Value::Array(values) => {
                for v in values {
                    self.scrub(v, depth + 1)?
                }
            }
            Value::String(s) if !variable(s) && text_has_secret(s) => *s = self.keep_empty_slot(),
            _ => {}
        }
        Ok(())
    }

    fn json_body(&mut self, body: &str) -> Result<String> {
        if !detect_duplicate_json_keys(body).map_err(|_| invalid())?.is_empty() {
            return Err(invalid());
        }
        let mut value: Value = serde_json::from_str(body).map_err(|_| invalid())?;
        let before = self.omitted;
        self.scrub(&mut value, 0)?;
        Ok(if self.omitted == before {
            body.to_owned()
        } else {
            value.to_string()
        })
    }

    pub(super) fn body(&mut self, raw: &Value, request: &mut ApiRequest) -> Result<()> {
        let data = raw.get("body").unwrap_or(&raw["postData"]);
        let content = text(data.get("raw").unwrap_or(&data["text"]));
        if content.len() > 1 << 20 {
            return Err(invalid());
        }
        let media = text(&data["mimeType"]);
        match text(&data["mode"]) {
            "urlencoded" | "formdata" => {
                let multipart = data["mode"] == "formdata";
                request.format = if multipart { "multipart" } else { "form" }.into();
                request.fields = Some(self.fields(&data[if multipart { "formdata" } else { "urlencoded" }])?);
            }
            "graphql" => {
                request.format = "graphql".into();
                let query = text(&data["graphql"]["query"]);
                if text_has_secret(query) {
                    return Err(invalid());
                }
                request.body = query.into();
                let vars = text(&data["graphql"]["variables"]);
                if !vars.is_empty() {
                    request.variables = Some(self.json_body(vars)?);
                }
            }
            "raw" | "" => {
                if content.is_empty() {
                    return Ok(());
                }
                if media.contains("json")
                    || content.trim_start().starts_with(['{', '['])
                    || data["options"]["raw"]["language"] == "json"
                {
                    request.format = "json".into();
                    request.body = self.json_body(content)?;
                } else if media.contains("x-www-form-urlencoded") {
                    request.format = "form".into();
                    let mut fields = vec![];
                    for item in content.split('&') {
                        let (k, v) = item.split_once('=').ok_or_else(invalid)?;
                        fields.push(self.field(&decode(k)?, decode(v)?, false)?);
                    }
                    request.fields = Some(fields);
                } else if text_has_secret(content) {
                    request.body = self.keep_empty_slot();
                    self.warn("A sensitive body was replaced. Enter it in a secret variable.");
                } else {
                    if media.contains("xml") || content.trim_start().starts_with('<') {
                        request.format = "xml".into()
                    }
                    request.body = content.to_string();
                }
            }
            _ => self.warn("Some body formats were left out. Check the body before sending."),
        }
        Ok(())
    }
}
