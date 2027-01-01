//! Storage checks also run on worker input and on the broker's recovery path.
use crate::{
    ApiCheck, ApiConversation, ApiField, ApiMockRule, ApiProject, ApiRequest, ApiSignIn, FfError, MockRoute, Result,
};

/// The names and numbers that lead to a value in an answer: `orders.0.id`, or `["a.b"].id` for a name that a dot cannot mark.
/// Text that is not a complete path in this form is only parted at its dots. A path that is longer than any real one leads
/// nowhere and is not taken apart, so that a file made for it cannot keep the program busy.
pub fn field_steps(path: &str) -> Vec<String> {
    if path.len() > LONGEST_PATH {
        return vec![path.to_owned()];
    }
    bracketed(path).unwrap_or_else(|| path.split('.').map(str::to_owned).collect())
}

const LONGEST_PATH: usize = 4096;

fn bracketed(mut rest: &str) -> Option<Vec<String>> {
    let mut steps = vec![];
    loop {
        if rest.starts_with("[\"") {
            let mut names = serde_json::Deserializer::from_str(&rest[1..]).into_iter::<String>();
            steps.push(names.next()?.ok()?);
            rest = rest[1 + names.byte_offset()..].strip_prefix(']')?;
            if rest.is_empty() {
                return Some(steps);
            }
            if rest.starts_with("[\"") {
                continue;
            }
            rest = rest.strip_prefix('.')?;
        } else {
            // Look for both at once. Looking to the end of the path for each step takes too long.
            let bytes = rest.as_bytes();
            let end = (0..bytes.len())
                .find(|&i| bytes[i] == b'.' || bytes[i..].starts_with(b"[\""))
                .unwrap_or(bytes.len());
            steps.push(rest[..end].to_owned());
            rest = &rest[end..];
            if rest.is_empty() {
                return Some(steps);
            }
            rest = rest.strip_prefix('.').unwrap_or(rest);
        }
    }
}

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

/// Whether a text holds a value in the form of a sign-in token: a signed one with its parts between dots, or any that
/// follows `bearer` and a comma, as a list of WebSocket protocols has it. Ordinary words and versions are not meant.
fn holds_token(text: &str) -> bool {
    let part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    let signed = |word: &str| {
        let parts: Vec<&str> = word.split('.').collect();
        parts.iter().enumerate().any(|(i, first)| {
            let rest = &parts[i + 1..];
            // An encrypted token can have an empty second part and always has five.
            first.starts_with("eyJ") && first.len() >= 11 && rest.len() >= 2 && (!rest[0].is_empty() || rest.len() >= 4)
        })
    };
    if text.split(|c: char| !part(c) && c != '.').any(signed) {
        return true;
    }
    let opaque = |word: &str| {
        word.len() >= 16
            && word
                .chars()
                .all(|c| part(c) || matches!(c, '.' | '~' | '+' | '/' | '='))
            && word.contains(|c: char| c.is_ascii_digit())
            && word.contains(|c: char| c.is_ascii_alphabetic())
    };
    let lower = text.to_ascii_lowercase();
    lower.match_indices("bearer").any(|(at, word)| {
        let begins = !text[..at].ends_with(part);
        let list = text[at + word.len()..].trim_start().strip_prefix(',');
        let line = |list: &str| {
            list.lines()
                .next()
                .is_some_and(|l| l.split(',').any(|w| opaque(w.trim())))
        };
        begins && list.is_some_and(line)
    })
}
fn token_in(value: &serde_json::Value) -> bool {
    use serde_json::Value::{Array, Object, String};
    match value {
        String(text) => holds_token(text),
        Array(list) => list.iter().any(token_in),
        Object(map) => map.values().any(token_in),
        _ => false,
    }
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

/// The first field of a list that holds a credential, by its number.
fn field(part: &str, list: &[ApiField]) -> Option<String> {
    list.iter().position(unsafe_field).map(|i| format!("{part} {}", i + 1))
}

impl ApiRequest {
    fn credential(&self) -> Option<String> {
        let has = |text: &Option<String>| text.as_deref().is_some_and(contains_credentials);
        if address(&self.address) {
            return Some("address".into());
        }
        field("query", &self.query)
            .or_else(|| field("header", &self.headers))
            .or_else(|| contains_credentials(&self.body).then(|| "body".into()))
            .or_else(|| field("body field", self.fields.as_deref().unwrap_or_default()))
            .or_else(|| has(&self.variables).then(|| "GraphQL variables".into()))
            .or_else(|| self.sign_in.as_ref().is_some_and(sign_in).then(|| "sign-in".into()))
            .or_else(|| has(&self.description).then(|| "notes".into()))
    }
}

/// The first check that holds a credential, by its number.
fn check(list: &[ApiCheck]) -> Option<String> {
    let at = list.iter().position(|c| {
        c.kind != "capture"
            && (contains_credentials(&c.value)
                || matches!(c.kind.as_str(), "equals" | "contains" | "header")
                    && field_steps(&c.field).last().is_some_and(|name| literal(name, &c.value)))
    })?;
    Some(format!("check {}", at + 1))
}

impl ApiConversation {
    fn credential(&self) -> Option<String> {
        if address(&self.address) {
            return Some("address".into());
        }
        let has = |text: &Option<String>| text.as_deref().is_some_and(contains_credentials);
        field("header", &self.headers)
            .or_else(|| has(&self.query).then(|| "GraphQL query".into()))
            .or_else(|| has(&self.variables).then(|| "GraphQL variables".into()))
            .or_else(|| {
                let at = self.messages.iter().position(|m| contains_credentials(&m.text))?;
                Some(format!("message {}", at + 1))
            })
            .or_else(|| check(&self.checks))
    }
}

impl MockRoute {
    fn credential(&self) -> Option<String> {
        if address(&self.path) {
            return Some("path".into());
        }
        field("header", &self.headers)
            .or_else(|| contains_credentials(&self.body).then(|| "body".into()))
            .or_else(|| {
                self.sequence
                    .iter()
                    .flatten()
                    .position(|step| contains_credentials(&step.body))
                    .map(|at| format!("sequence step {}", at + 1))
            })
            .or_else(|| {
                let unsafe_rule = |rule: &ApiMockRule| {
                    field_steps(&rule.field).iter().any(|step| sensitive(step))
                        || contains_credentials(&rule.field)
                        || contains_credentials(&rule.equals)
                        || literal(&rule.field, &rule.equals)
                };
                let at = self.when.iter().flatten().position(unsafe_rule)?;
                Some(format!("rule {}", at + 1))
            })
    }
}

fn remove_from(place: &str) -> FfError {
    FfError::invalid(format!("Remove credentials from {place} and use a secret variable."))
}

impl ApiProject {
    /// The first place that holds a credential. Places are named by number,
    /// because a name that a person chose can hold the credential as well.
    fn credential(&self) -> Option<String> {
        for (i, e) in self.environments.iter().enumerate() {
            if let Some(at) = field("variable", &e.variables) {
                return Some(format!("environment {}, {at}", i + 1));
            }
        }
        for (i, r) in self.requests.iter().enumerate() {
            if let Some(at) = r.credential() {
                return Some(format!("request {}, {at}", i + 1));
            }
        }
        for (i, f) in self.groups.iter().flatten().enumerate() {
            if f.sign_in.as_ref().is_some_and(sign_in) {
                return Some(format!("folder {}, sign-in", i + 1));
            }
        }
        for (i, r) in self.routes.iter().enumerate() {
            if let Some(at) = r.credential() {
                return Some(format!("mock route {}, {at}", i + 1));
            }
        }
        let own = self.requests.iter().map(|r| r.checks.as_deref().unwrap_or_default());
        let listed = self.checks.iter().flatten().map(Vec::as_slice);
        for (i, list) in own.enumerate().chain(listed.enumerate()) {
            if let Some(at) = check(list) {
                return Some(format!("request {}, {at}", i + 1));
            }
        }
        for (i, c) in self.conversations.iter().flatten().enumerate() {
            if let Some(at) = c.credential() {
                return Some(format!("conversation {}, {at}", i + 1));
            }
        }
        None
    }

    /// The first part that holds a sign-in token, whatever its name is.
    fn token(&self) -> Option<String> {
        let whole = serde_json::to_value(self).ok()?;
        for (list, name) in [
            ("environments", "environment"),
            ("requests", "request"),
            ("groups", "folder"),
            ("routes", "mock route"),
            ("checks", "the checks of request"),
            ("conversations", "conversation"),
        ] {
            let at = whole[list].as_array().and_then(|l| l.iter().position(token_in));
            if let Some(at) = at {
                return Some(format!("{name} {}", at + 1));
            }
        }
        token_in(&whole).then(|| "the names and sample data".into())
    }

    /// Gives each request the checks that an older format kept by its number. Lists that no request
    /// belongs to stay in `checks`, so nothing is lost. Answers whether anything changed.
    pub fn upgrade(&mut self) -> bool {
        if self.format == Some(3) {
            return false;
        }
        let mut lists = self.checks.take().unwrap_or_default();
        let rest = lists.split_off(lists.len().min(self.requests.len()));
        for (request, list) in self.requests.iter_mut().zip(lists) {
            if !list.is_empty() {
                request.checks.get_or_insert_default().extend(list);
            }
        }
        if rest.iter().any(|list| !list.is_empty()) {
            self.checks = Some(rest);
        }
        self.format = Some(3);
        true
    }

    /// What a project must be before it is written. An older one can hold a sign-in token that was not known as one, so
    /// opening asks for less and the person can still take the token out.
    pub fn check_storage(&self) -> Result<()> {
        self.check_opening()?;
        self.token().map_or(Ok(()), |place| Err(remove_from(&place)))
    }

    pub fn check_opening(&self) -> Result<()> {
        if !matches!(self.format, None | Some(1..=3)) {
            return Err(FfError::invalid(
                "This project uses a different format. Open it with a compatible version of QuireHut.",
            ));
        }
        if self.requests.is_empty() || self.environments.is_empty() {
            return Err(FfError::invalid("Keep at least one request and one environment."));
        }
        let late = |r: &ApiRequest| r.timeout.is_some_and(|s| !(1..=300).contains(&s));
        if let Some(at) = self.requests.iter().position(late) {
            return Err(FfError::invalid(format!(
                "Choose a wait limit of 1 to 300 seconds in request {}.",
                at + 1
            )));
        }
        match self.credential() {
            Some(place) => Err(remove_from(&place)),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_refused_project_names_the_place_and_never_the_value() {
        let plain = |name: &str, value: &str| json!({"kind":"plain","name":name,"value":value});
        let request = json!({"name":"One","method":"GET","address":"http://localhost/","query":[],"headers":[],
            "body":"","format":"text"});
        let route = json!({"method":"GET","path":"/a","status":200,"headers":[],"body":"","delay":0,"table":null});
        let good = json!({"name":"Shop","environments":[{"name":"Local","variables":[]}],"requests":[request, request],
            "samples":{"seed":1,"tables":[]},"routes":[route],"checks":[]});
        let check = |project: &serde_json::Value| {
            serde_json::from_value::<ApiProject>(project.clone())
                .unwrap()
                .check_storage()
        };
        check(&good).unwrap();
        let bad = [
            (
                "/environments/0/variables",
                json!([plain("a", "b"), plain("token", "synthetic-only")]),
                "environment 1, variable 2",
            ),
            (
                "/requests/1/address",
                json!("http://me:synthetic-only@localhost/"),
                "request 2, address",
            ),
            (
                "/checks",
                json!([[], [{"kind":"equals","field":"user[\"token\"]","value":"synthetic-only"}]]),
                "request 2, check 1",
            ),
            (
                "/requests/1/headers",
                json!([plain("Cookie", "synthetic-only")]),
                "request 2, header 1",
            ),
            (
                "/requests/0/body",
                json!("{\"password\":\"synthetic-only\"}"),
                "request 1, body",
            ),
            (
                "/routes/0/headers",
                json!([plain("Set-Cookie", "synthetic-only")]),
                "mock route 1, header 1",
            ),
        ];
        for (at, value, place) in bad {
            let mut project = good.clone();
            *project.pointer_mut(at).unwrap() = value;
            let text = check(&project).unwrap_err().to_string();
            assert!(text.contains(&format!("from {place} and")), "{text}");
            assert!(!text.contains("synthetic-only"), "{text}");
        }
        let mut project = good;
        project["requests"][1]["timeout"] = json!(900);
        assert!(check(&project).unwrap_err().to_string().contains("request 2"));
    }

    #[test]
    fn a_sign_in_token_is_never_written_and_ordinary_values_are() {
        let token = ["eyJhbGciOiJIUzI1NiJ9", "eyJzdWIiOiIxIn0", "c2lnbmF0dXJl"].join(".");
        let project = |value: &str, at: &str| {
            let plain = json!([{"kind":"plain","name":"Sec-WebSocket-Protocol","value":value}]);
            let mut project = json!({"name":"Shop","environments":[{"name":"Local","variables":[]}],
                "requests":[{"name":"One","method":"GET","address":"http://localhost/","query":[],"headers":[],"body":"","format":"text"}],
                "samples":{"seed":1,"tables":[]},"routes":[],"conversations":[{"name":"Live","kind":"ws",
                "address":"ws://localhost/","headers":[],"messages":[{"sent":true,"text":"hello"}],"checks":[]}]});
            *project.pointer_mut(at).unwrap() = if at.ends_with("headers") { plain } else { json!(value) };
            serde_json::from_value::<ApiProject>(project).unwrap()
        };
        let header = "/conversations/0/headers";
        for value in [
            token.clone(),
            format!("bearer, {token}"),
            format!("Bearer,{token}"),
            format!("graphql-ws, {token}"),
            "bearer, s3cr3tSyntheticOnly99".into(),
            ["eyJhbGciOiJkaXIiLCJlbmMiOiJBMjU2R0NNIn0", "", "aXY", "Y2lwaGVy", "dGFn"].join("."),
        ] {
            let held = project(&value, header);
            let text = held.check_storage().unwrap_err().to_string();
            assert!(
                text.contains("from conversation 1 and") && !text.contains(&value),
                "{text}"
            );
            // The one that an earlier version wrote still opens.
            held.check_opening().unwrap();
        }
        for at in [
            "/requests/0/headers",
            "/requests/0/body",
            "/requests/0/address",
            "/conversations/0/messages/0/text",
            "/name",
        ] {
            assert!(project(&token, at).check_storage().is_err(), "{at}");
        }
        for value in [
            "bearer, graphql-transport-ws",
            "graphql-ws, v12.stomp",
            "bearer, {{token}}",
            "eyJpZCI6MTIzNDU2fQ==",
            "eyJhbGciOiJIUzI1NiJ9",
            "1.24.3",
            "2026-01-05T10:30:00.000Z",
            "3f2504e0-4f89-41d3-9a0c-0305e82c3301",
            "The forbearer, 2026-01-05-first-edition",
            "https://example.com/a.b.c?page=2",
        ] {
            project(value, header).check_storage().unwrap();
        }
    }

    #[test]
    fn an_older_project_gives_each_request_its_own_checks_and_loses_none() {
        let request = |name: &str| json!({"name":name,"method":"GET","address":"","query":[],"headers":[],"body":"","format":"text"});
        let status = |value: &str| json!({"kind":"status","field":"","value":value});
        let mut project: ApiProject = serde_json::from_value(json!({"format":2,"name":"Shop",
            "environments":[{"name":"Local","variables":[]}],"requests":[request("One"),request("Two")],
            "samples":{"seed":1,"tables":[]},"routes":[],
            "checks":[[],[status("200"),status("201")],[status("404")]]}))
        .unwrap();
        assert!(project.upgrade());
        let values = |list: &[ApiCheck]| list.iter().map(|c| c.value.clone()).collect::<Vec<_>>();
        assert_eq!(project.requests[0].checks, None);
        assert_eq!(values(project.requests[1].checks.as_ref().unwrap()), ["200", "201"]);
        assert_eq!(values(&project.checks.as_ref().unwrap()[0]), ["404"]);
        let once = project.clone();
        assert!(!project.upgrade());
        assert_eq!(project, once);
        // The checks of a request are searched for credentials as well.
        project.requests[1].checks.as_mut().unwrap()[1].value = "token=synthetic-only".into();
        let text = project.check_storage().unwrap_err().to_string();
        assert!(
            text.contains("request 2, check 2") && !text.contains("synthetic-only"),
            "{text}"
        );
    }

    #[test]
    fn a_path_can_name_every_key() {
        for (path, steps) in [
            ("orders.0.id", vec!["orders", "0", "id"]),
            (r#"["a.b"]"#, vec!["a.b"]),
            (r#"a["b c"]["d\"]"].0"#, vec!["a", "b c", "d\"]", "0"]),
            (r#"a.[""].x"#, vec!["a", "", "x"]),
            // Anything else keeps the meaning it had before.
            ("a..b", vec!["a", "", "b"]),
            ("items[0].id", vec!["items[0]", "id"]),
            (r#"a["b.c"#, vec![r#"a["b"#, "c"]),
            (r#"["a"]b.c"#, vec![r#"["a"]b"#, "c"]),
            ("", vec![""]),
        ] {
            assert_eq!(field_steps(path), steps, "{path}");
        }
    }

    #[test]
    fn a_very_long_path_is_read_at_once() {
        // Without the limit as well, one look at each step has to be enough.
        let long = "a.".repeat(200_000);
        let begun = std::time::Instant::now();
        assert_eq!(bracketed(&long).unwrap().len(), 200_001);
        assert_eq!(field_steps(&long), [long.as_str()]);
        assert_eq!(field_steps(&"a.".repeat(LONGEST_PATH / 2)).len(), LONGEST_PATH / 2 + 1);
        assert!(begun.elapsed().as_secs() < 2, "{:?}", begun.elapsed());
    }
}
