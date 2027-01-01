//! One GraphQL subscription over a WebSocket, in the words of the graphql-transport-ws protocol.
//! Sign-in belongs into the headers of the connection, where the same rules hold as for every WebSocket.
use super::live::Log;
use ff_core::{FfError, Result};
use serde::Deserialize;
use serde_json::value::RawValue;

pub(super) const PROTOCOL: &str = "graphql-transport-ws";
pub(super) const INIT: &str = r#"{"type":"connection_init"}"#;
pub(super) const COMPLETE: &str = r#"{"id":"1","type":"complete"}"#;
const ID: &str = "1";
const PONG: &str = r#"{"type":"pong"}"#;

pub(super) enum Step {
    Wait,
    Send(String),
    Done,
}

/// What to say once the server has confirmed the connection.
pub(super) struct Subscription {
    start: String,
    query: String,
    confirmed: bool,
}

#[derive(Deserialize)]
struct Message<'a> {
    #[serde(rename = "type")]
    kind: String,
    id: Option<String>,
    #[serde(borrow)]
    payload: Option<&'a RawValue>,
}

fn unexpected() -> FfError {
    FfError::invalid("The server sent a message that does not belong to the protocol.")
}

impl Subscription {
    pub(super) fn new(query: &str, variables: &str) -> Result<Self> {
        if !only_subscribes(query) {
            return Err(FfError::invalid(
                "Write one subscription. Send queries and changes as a request.",
            ));
        }
        let variables = match variables.trim() {
            "" => "{}",
            text => {
                serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(text)
                    .map_err(|_| FfError::invalid("Enter GraphQL variables as a JSON object."))?;
                // The text itself goes out, so that a large number keeps every digit.
                text
            }
        };
        let text = serde_json::to_string(query).map_err(|_| unexpected())?;
        let start =
            format!(r#"{{"id":"{ID}","type":"subscribe","payload":{{"query":{text},"variables":{variables}}}}}"#);
        if start.len() > super::live::MAX {
            return Err(FfError::invalid("Keep the subscription within 1 MiB."));
        }
        Ok(Self {
            start,
            query: query.into(),
            confirmed: false,
        })
    }

    pub(super) fn waiting(&self) -> bool {
        !self.confirmed
    }

    pub(super) fn take(&mut self, text: &str, log: &Log) -> Result<Step> {
        let message: Message = serde_json::from_str(text).map_err(|_| unexpected())?;
        let ours = self.confirmed && message.id.as_deref() == Some(ID);
        let payload = message.payload.map_or("null", RawValue::get);
        match message.kind.as_str() {
            "connection_ack" if !self.confirmed => {
                self.confirmed = true;
                log.push("sent", &self.query, None);
                Ok(Step::Send(self.start.clone()))
            }
            "ping" => Ok(Step::Send(PONG.into())),
            "pong" => Ok(Step::Wait),
            "next" if ours => {
                log.push("received", payload, None);
                Ok(Step::Wait)
            }
            "error" if ours => {
                log.push("received", payload, None);
                log.fail("The server refused this subscription. Its answer is in the list.");
                Err(unexpected())
            }
            "complete" if ours => Ok(Step::Done),
            _ => Err(unexpected()),
        }
    }

    /// Why the server closed the connection, from the numbers of the protocol. Its own words are not shown.
    pub(super) fn closed(&self, frame: &[u8]) -> Option<&'static str> {
        let code = frame.first_chunk::<2>().map_or(1005, |code| u16::from_be_bytes(*code));
        match code {
            4400 | 4409 | 4429 => Some("The server did not accept this subscription. Check the query."),
            4401 | 4403 => Some("The server refused access. Add the sign-in to the headers and connect again."),
            4406 => Some("This server does not offer GraphQL subscriptions with the graphql-transport-ws protocol."),
            1000 | 1001 | 1005 if self.confirmed => None,
            _ => Some("The server closed the connection. Check the server and connect again."),
        }
    }
}

/// A document may hold one subscription and its fragments. A change sent this way would pass the review of changes by.
fn only_subscribes(source: &str) -> bool {
    let bytes = source.as_bytes();
    let (mut at, mut depth, mut subscriptions) = (0, 0usize, 0);
    let mut heading = true;
    while at < bytes.len() {
        match bytes[at] {
            b'#' => {
                while at < bytes.len() && !matches!(bytes[at], b'\n' | b'\r') {
                    at += 1;
                }
                continue;
            }
            b'"' => {
                let block = bytes[at..].starts_with(b"\"\"\"");
                at += if block { 3 } else { 1 };
                loop {
                    match bytes.get(at) {
                        None => return false,
                        Some(b'\\') if !block || bytes[at..].starts_with(b"\\\"\"\"") => {
                            at += if block { 4 } else { 2 }
                        }
                        Some(b'"') if !block => break at += 1,
                        Some(b'"') if bytes[at..].starts_with(b"\"\"\"") => break at += 3,
                        Some(b'\n' | b'\r') if !block => return false,
                        Some(_) => at += 1,
                    }
                }
                continue;
            }
            open @ (b'{' | b'(' | b'[') => {
                // Only a query can leave its name out.
                if heading && open == b'{' {
                    return false;
                }
                depth += 1;
            }
            close @ (b'}' | b')' | b']') => {
                let Some(left) = depth.checked_sub(1) else {
                    return false;
                };
                depth = left;
                heading |= depth == 0 && close == b'}';
            }
            c if c.is_ascii_alphabetic() || c == b'_' => {
                let from = at;
                while at < bytes.len() && (bytes[at].is_ascii_alphanumeric() || bytes[at] == b'_') {
                    at += 1;
                }
                if heading {
                    match &source[from..at] {
                        "subscription" => subscriptions += 1,
                        "fragment" => {}
                        _ => return false,
                    }
                    heading = false;
                }
                continue;
            }
            _ => {}
        }
        at += 1;
    }
    heading && depth == 0 && subscriptions == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_subscription_and_its_fragments_are_sent() {
        for good in [
            "subscription { added { id } }",
            "# mutation\nsubscription Added($at: In = {x: [1]}) @live(if: true) { added(note: \"} mutation {\") { ...F } }\nfragment F on Order { id }",
            "subscription { a(text: \"\"\"} \\\"\"\" mutation \"x\" { \"\"\") }",
        ] {
            assert!(only_subscribes(good), "{good}");
        }
        for bad in [
            "",
            "{ orders { id } }",
            "query { a }",
            "mutation { remove }",
            "subscription { a } mutation { remove }",
            "subscription { a } { b }",
            "subscription { a } subscription B { b }",
            "fragment F on Order { id }",
            "subscription { a",
            "subscription { a } }",
            "subscription { a(b: \"x) }",
            "é",
        ] {
            assert!(!only_subscribes(bad), "{bad}");
        }
        assert!(Subscription::new("subscription { a }", "[1]").is_err());
        let exact = Subscription::new("subscription { a }", r#"{"id":9007199254740993123}"#).unwrap();
        assert!(exact.start.contains("9007199254740993123"));
    }
}
