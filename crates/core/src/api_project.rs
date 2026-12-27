//! Storage checks also run on worker input and on the broker's recovery path.
use crate::{ApiField, ApiProject, ApiSignIn, FfError, Result};

fn sensitive(name: &str) -> bool {
    let key = name.trim().to_ascii_lowercase().replace(['-', '_', ' '], "");
    [
        "password",
        "passwd",
        "token",
        "apikey",
        "authorization",
        "cookie",
        "secret",
        "sessionid",
        "privatekey",
    ]
    .iter()
    .any(|suffix| key.ends_with(suffix))
}

fn literal(name: &str, value: &str) -> bool {
    let value = value.trim();
    if value.is_empty() {
        return false;
    }
    let (kind, rest) = value.split_once(char::is_whitespace).unwrap_or(("", value));
    let auth = matches!(
        kind.to_ascii_lowercase().as_str(),
        "bearer" | "basic" | "token" | "apikey" | "api-key" | "digest" | "oauth"
    );
    let token = if auth { rest.trim() } else { value };
    if token
        .strip_prefix("{{")
        .and_then(|v| v.strip_suffix("}}"))
        .is_some_and(|v| !v.is_empty() && !v.contains(['{', '}', '\r', '\n']))
    {
        return false;
    }
    sensitive(name) || auth
}

fn contains_credentials(text: &str) -> bool {
    if literal("", text) {
        return true;
    }
    for entry in text.split(['?', '&', ';', '\n', ',']) {
        if let Some((name, value)) = entry.trim_start_matches(['{', '[', ' ']).split_once(['=', ':']) {
            let unquote = |ch: char| ch.is_whitespace() || matches!(ch, '"' | '\'');
            let value = value.trim_start_matches(unquote);
            let value = value.split(['"', '\'']).next().unwrap_or_default();
            if value != "null" && literal(name.trim_matches(unquote), value) {
                return true;
            }
        }
    }
    false
}

fn unsafe_field(field: &ApiField) -> bool {
    match field {
        ApiField::Secret { name } => contains_credentials(name),
        ApiField::Plain { name, value } => {
            literal(name, value) || contains_credentials(name) || contains_credentials(value)
        }
    }
}

fn address(text: &str) -> bool {
    text.split_once("://").is_some_and(|(_, tail)| {
        tail.split(['/', '?', '#'])
            .next()
            .is_some_and(|host| host.contains('@'))
    }) || contains_credentials(text)
}

fn sign_in(s: &ApiSignIn) -> bool {
    s.authorize_url.as_deref().is_some_and(address)
        || s.token_url.as_deref().is_some_and(address)
        || contains_credentials(&s.slot)
}

impl ApiProject {
    pub fn check_storage(&self) -> Result<()> {
        if !matches!(self.format, None | Some(1 | 2)) {
            return Err(FfError::invalid(
                "This project uses a different format. Open it with a compatible version of QuireHut.",
            ));
        }
        if self.requests.is_empty() || self.environments.is_empty() {
            return Err(FfError::invalid("Keep at least one request and one environment."));
        }
        if self
            .requests
            .iter()
            .any(|r| r.timeout.is_some_and(|s| !(1..=300).contains(&s)))
        {
            return Err(FfError::invalid("Choose a wait limit of 1 to 300 seconds."));
        }
        if self.environments.iter().any(|e| e.variables.iter().any(unsafe_field))
            || self.requests.iter().any(|r| {
                address(&r.address)
                    || contains_credentials(&r.body)
                    || r.variables.as_deref().is_some_and(contains_credentials)
                    || r.description.as_deref().is_some_and(contains_credentials)
                    || r.query
                        .iter()
                        .chain(&r.headers)
                        .chain(r.fields.iter().flatten())
                        .any(unsafe_field)
                    || r.sign_in.as_ref().is_some_and(sign_in)
            })
            || self
                .groups
                .iter()
                .flatten()
                .filter_map(|f| f.sign_in.as_ref())
                .any(sign_in)
            || self.routes.iter().any(|r| {
                address(&r.path)
                    || contains_credentials(&r.body)
                    || r.headers.iter().any(unsafe_field)
                    || r.when.iter().flatten().any(|rule| {
                        rule.field.split('.').any(sensitive)
                            || contains_credentials(&rule.field)
                            || contains_credentials(&rule.equals)
                            || literal(&rule.field, &rule.equals)
                    })
            })
            || self.checks.iter().flatten().flatten().any(|c| {
                c.kind != "capture"
                    && (contains_credentials(&c.value)
                        || literal(&c.field, &c.value) && matches!(c.kind.as_str(), "equals" | "contains" | "header"))
            })
        {
            return Err(FfError::invalid(
                "Remove credentials from the project and use a secret variable.",
            ));
        }
        Ok(())
    }
}
