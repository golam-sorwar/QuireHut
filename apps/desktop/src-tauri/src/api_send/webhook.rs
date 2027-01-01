//! What the webhook inbox answers, and how it checks who signed a delivery. The secret stays in memory only.
use super::{HeaderName, Result};
use ff_core::FfError;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicUsize, Ordering};

/// How far the time in a signature may be from now, in seconds.
const TOLERANCE: u64 = 300;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Scheme {
    /// The code of the body in hexadecimal digits.
    Hex,
    /// The same after `sha256=`.
    Prefixed,
    /// `t=time,v1=code` over the time, a dot and the body.
    Timed,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Signature {
    scheme: Scheme,
    header: String,
    secret: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Reply {
    pub(super) status: u16,
    pub(super) body: String,
    /// Milliseconds to wait before the answer.
    #[serde(default)]
    pub(super) delay: u16,
}

fn code(secret: &[u8], parts: &[&[u8]]) -> String {
    let mut key = [0; 64];
    if secret.len() > key.len() {
        key[..32].copy_from_slice(&Sha256::digest(secret));
    } else {
        key[..secret.len()].copy_from_slice(secret);
    }
    let mut inner = Sha256::new();
    inner.update(key.map(|b| b ^ 0x36));
    for part in parts {
        inner.update(part);
    }
    let mut outer = Sha256::new();
    outer.update(key.map(|b| b ^ 0x5c));
    outer.update(inner.finalize());
    outer.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Looks at every character, so that the time taken does not tell how much was right.
fn same(given: &str, wanted: &str) -> bool {
    given.len() == wanted.len()
        && given
            .bytes()
            .zip(wanted.bytes())
            .fold(0, |all, (a, b)| all | (a.to_ascii_lowercase() ^ b))
            == 0
}

impl Signature {
    /// Refuses a header that the inbox reads for something else.
    fn checked(mut self) -> Result<Self> {
        let name = HeaderName::from_bytes(self.header.trim().as_bytes())
            .ok()
            .filter(|name| {
                !name.as_str().starts_with("sec-")
                    && !matches!(
                        name.as_str(),
                        "host"
                            | "content-length"
                            | "transfer-encoding"
                            | "expect"
                            | "origin"
                            | "referer"
                            | "cookie"
                            | "authorization"
                            | "x-quirehut-token"
                    )
            });
        let (Some(name), 1..=1024) = (name, self.secret.len()) else {
            return Err(FfError::invalid(
                "Enter the signing secret and the name of the signature header.",
            ));
        };
        self.header = name.as_str().into();
        Ok(self)
    }

    /// The value of the header for a delivery that a person sends again. `at` is in seconds.
    pub(super) fn sign(self, body: &str, at: u64) -> Result<String> {
        let sign = self.checked()?;
        let (secret, body) = (sign.secret.as_bytes(), body.as_bytes());
        Ok(match sign.scheme {
            Scheme::Hex => code(secret, &[body]),
            Scheme::Prefixed => format!("sha256={}", code(secret, &[body])),
            Scheme::Timed => {
                let time = at.to_string();
                format!("t={time},v1={}", code(secret, &[time.as_bytes(), b".", body]))
            }
        })
    }

    fn verify(&self, given: Option<&str>, body: &[u8], now: u64) -> &'static str {
        let Some(given) = given.map(str::trim).filter(|s| !s.is_empty()) else {
            return "missing";
        };
        let secret = self.secret.as_bytes();
        let valid = |ok: bool| if ok { "valid" } else { "wrong" };
        match self.scheme {
            Scheme::Hex => valid(same(given, &code(secret, &[body]))),
            Scheme::Prefixed => valid(
                given
                    .strip_prefix("sha256=")
                    .is_some_and(|given| same(given, &code(secret, &[body]))),
            ),
            Scheme::Timed => {
                let parts = || given.split(',').filter_map(|part| part.trim().split_once('='));
                let Some((_, time)) = parts().find(|(name, _)| *name == "t") else {
                    return "wrong";
                };
                let wanted = code(secret, &[time.as_bytes(), b".", body]);
                if !parts().any(|(name, given)| name == "v1" && same(given, &wanted)) {
                    return "wrong";
                }
                match time.parse::<u64>() {
                    Ok(at) if at.abs_diff(now) <= TOLERANCE => "valid",
                    Ok(_) => "old",
                    Err(_) => "wrong",
                }
            }
        }
    }
}

/// The answers of an inbox in their order. The last one repeats.
pub(super) struct Rules {
    signature: Option<Signature>,
    replies: Vec<Reply>,
    next: AtomicUsize,
}

impl Rules {
    pub(super) fn new(
        signature: Option<Signature>,
        first: Reply,
        more: Vec<Reply>,
        private: impl Fn(&str) -> bool,
    ) -> Result<Self> {
        let mut replies = vec![first];
        replies.extend(more);
        if replies.len() > 20
            || replies.iter().any(|reply| {
                !(200..=599).contains(&reply.status)
                    || reply.body.len() > super::live::MAX
                    || reply.delay > 3000
                    || private(&reply.body)
            })
        {
            return Err(FfError::invalid(
                "Use up to 20 answers with a status from 200 to 599, a wait of up to 3 seconds and no private values.",
            ));
        }
        let signature = signature.map(Signature::checked).transpose()?;
        Ok(Self {
            signature,
            replies,
            next: AtomicUsize::new(0),
        })
    }

    pub(super) fn header(&self) -> Option<&str> {
        self.signature.as_ref().map(|s| s.header.as_str())
    }
    pub(super) fn secret(&self) -> Option<&str> {
        self.signature.as_ref().map(|s| s.secret.as_str())
    }

    /// What the signature is worth, and the answer. A delivery that is refused takes no answer from the list.
    pub(super) fn judge(&self, given: Option<&str>, body: &[u8], now: u64) -> (Option<&'static str>, Option<&Reply>) {
        let verdict = self.signature.as_ref().map(|s| s.verify(given, body, now));
        if verdict.is_some_and(|verdict| verdict != "valid") {
            return (verdict, None);
        }
        let last = self.replies.len() - 1;
        let at = self.next.fetch_add(1, Ordering::Relaxed).min(last);
        (verdict, self.replies.get(at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_agrees_with_the_published_examples() {
        // Examples 2 and 6 of RFC 4231.
        assert_eq!(
            code(b"Jefe", &[b"what do ya want ", b"for nothing?"]),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        assert_eq!(
            code(
                &[0xaa; 131],
                &[b"Test Using Larger Than Block-Size Key - Hash Key First"]
            ),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
    }

    #[test]
    fn a_signature_made_for_a_replay_is_the_one_that_the_inbox_accepts() {
        for scheme in ["hex", "prefixed", "timed"] {
            let make = |secret: &str| -> Signature {
                serde_json::from_value(serde_json::json!({"scheme":scheme,"header":"X-Signature","secret":secret}))
                    .unwrap()
            };
            let value = make("synthetic").sign("{\"id\":7}", 5000).unwrap();
            let verify = |secret: &str, body: &[u8], now| make(secret).verify(Some(&value), body, now);
            assert_eq!(verify("synthetic", b"{\"id\":7}", 5000), "valid", "{scheme}");
            assert_eq!(verify("synthetic", b"{\"id\":8}", 5000), "wrong", "{scheme}");
            assert_eq!(verify("another", b"{\"id\":7}", 5000), "wrong", "{scheme}");
            let later = if scheme == "timed" { "old" } else { "valid" };
            assert_eq!(verify("synthetic", b"{\"id\":7}", 6000), later, "{scheme}");
            assert!(make("").sign("", 0).is_err());
        }
    }

    #[test]
    fn a_timed_signature_expires_and_covers_its_time() {
        let sign = Signature {
            scheme: Scheme::Timed,
            header: "x-signature".into(),
            secret: "synthetic".into(),
        };
        let right = code(b"synthetic", &[b"1000.", b"{}"]);
        let verify = |text: &str, now| sign.verify(Some(text), b"{}", now);
        assert_eq!(verify(&format!("t=1000, v1=00,v1={right}"), 1300), "valid");
        assert_eq!(verify(&format!("t=1000,v1={right}"), 1301), "old");
        assert_eq!(verify(&format!("t=1001,v1={right}"), 1001), "wrong");
        assert_eq!(verify(&right, 1000), "wrong");
        assert_eq!(sign.verify(None, b"{}", 1000), "missing");
        assert_eq!(sign.verify(Some(&format!("t=1000,v1={right}")), b"{ }", 1000), "wrong");
    }
}
