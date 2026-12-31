//! Persistent API history contains only a fixed method, action and outcome, local/remote flag and numbers.
//! Live request objects, URLs, credentials, response files and cookies stay outside this type.
//! A reply is kept beside it only when a person chooses that, and goes when the history is cleared.
use crate::{settings, Broker};
use ff_core::{FfError, Result};
use ff_mail::local_client::Redactor;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    io::Write,
    num::NonZeroU32,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
    time::{Instant, SystemTime, UNIX_EPOCH},
};
use ts_rs::TS;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |t| t.as_millis() as u64)
}

const LIMIT: usize = 500;
const FILE_LIMIT: u64 = 128 << 10;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "UPPERCASE")]
#[ts(export)]
enum ApiHistoryMethod {
    Get,
    Post,
    Put,
    Patch,
    Delete,
    Head,
    Options,
}

impl ApiHistoryMethod {
    fn write(&self) -> bool {
        matches!(self, Self::Post | Self::Put | Self::Patch | Self::Delete)
    }
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
enum ApiHistoryOutcome {
    NotSent,
    Uncertain,
    NoAnswer,
    // Earlier history only recorded replies after the entire body was received.
    #[default]
    Answered,
    Incomplete,
}

/// The request's one-based position in its project at dispatch, as in run reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ApiHistorySource {
    Send(NonZeroU32),
    Run(NonZeroU32),
    Schema(NonZeroU32),
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
struct ApiHistoryEntry {
    method: ApiHistoryMethod,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    source: Option<ApiHistorySource>,
    local: bool,
    #[ts(type = "number")]
    at: u64,
    #[serde(default)]
    outcome: ApiHistoryOutcome,
    status: Option<u16>,
    #[serde(rename = "redirectStatus", skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    redirect_status: Option<u16>,
    #[ts(type = "number | null")]
    elapsed: Option<u64>,
    #[ts(type = "number | null")]
    bytes: Option<u64>,
}

impl ApiHistoryEntry {
    fn new(method: &str, local: bool) -> Option<Self> {
        Some(Self {
            method: serde_json::from_value(Value::String(method.into())).ok()?,
            source: None,
            local,
            at: now(),
            outcome: ApiHistoryOutcome::NotSent,
            status: None,
            redirect_status: None,
            elapsed: None,
            bytes: None,
        })
    }

    fn valid(&self) -> bool {
        use ApiHistoryOutcome::*;
        if !matches!(self.redirect_status, None | Some(301 | 302 | 303 | 307 | 308)) {
            return false;
        }
        match self.outcome {
            Answered | Incomplete => matches!(self.status, Some(100..=599)),
            NotSent => self.status.is_none() && self.redirect_status.is_none(),
            Uncertain => self.method.write() && self.status.is_none(),
            NoAnswer => !self.method.write() && self.status.is_none(),
        }
    }
}

const ANSWERS: usize = 50;
const ANSWER: usize = 2 << 20;
const ALL_ANSWERS: usize = 16 << 20;

/// A reply that a person chose to keep. The page covers what is private in it before it comes here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct ApiAnswer {
    pub project: String,
    pub request: String,
    pub environment: String,
    pub method: String,
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
    /// Fields that a comparison leaves out.
    pub ignored: Vec<String>,
}

impl ApiAnswer {
    /// Leaves out the headers that can sign someone in, and covers every known secret once more.
    fn covered(mut self, secrets: &[String]) -> Result<Self> {
        let names = [&self.project, &self.request, &self.environment];
        if names.iter().any(|name| name.len() > 1024)
            || serde_json::from_value::<ApiHistoryMethod>(Value::String(self.method.clone())).is_err()
            || !(100..=599).contains(&self.status)
            || self.headers.len() > 256
            || self.headers.iter().map(|(k, v)| k.len() + v.len()).sum::<usize>() > 65536
            || self.ignored.len() > 100
            || self.ignored.iter().any(|path| path.len() > 4096)
        {
            return Err(FfError::invalid("Check this answer before keeping it."));
        }
        if self.body.len() > ANSWER {
            return Err(FfError::invalid("Keep an answer of 2 MiB or less."));
        }
        let hide = Redactor::new(secrets)?;
        self.headers.retain(|(name, _)| {
            let name = name.to_ascii_lowercase();
            ![
                "auth",
                "cookie",
                "token",
                "key",
                "secret",
                "password",
                "session",
                "signature",
            ]
            .iter()
            .any(|word| name.contains(word))
        });
        let texts = [
            &mut self.project,
            &mut self.request,
            &mut self.environment,
            &mut self.body,
        ];
        let pairs = self.headers.iter_mut().flat_map(|(name, value)| [name, value]);
        for text in texts.into_iter().chain(pairs).chain(&mut self.ignored) {
            *text = hide.text(text);
        }
        Ok(self)
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeptAnswer {
    id: String,
    at: u64,
    answer: ApiAnswer,
}

/// A kept reply in the list, without its text.
#[derive(Clone, Serialize, TS)]
#[ts(export)]
pub(crate) struct ApiAnswerRow {
    id: String,
    #[ts(type = "number")]
    at: u64,
    project: String,
    request: String,
    environment: String,
    method: String,
    status: u16,
    #[ts(type = "number")]
    bytes: usize,
}

#[derive(Clone, Serialize, TS)]
#[ts(export)]
pub(crate) struct ApiHistoryList {
    enabled: bool,
    saved: bool,
    /// Whether replies are kept, which clearing the history deletes as well.
    answers: bool,
    entries: Vec<ApiHistoryEntry>,
    // New rows only enter at the front. A running attempt can locate its row without a saved identifier.
    #[serde(skip)]
    #[ts(skip)]
    sequence: u64,
}

pub(crate) struct ApiHistory {
    path: PathBuf,
    previous: PathBuf,
    legacy: PathBuf,
    answers: PathBuf,
    state: Mutex<ApiHistoryList>,
}
impl ApiHistory {
    pub fn new(config: &Path, enabled: bool) -> Self {
        // Older readers reject extra fields. Keep their original until history is cleared.
        let legacy = config.join("api-history.json");
        let previous = config.join("api-history-v2.json");
        let path = config.join("api-history-v3.json");
        let mut state = ApiHistoryList {
            enabled,
            saved: true,
            answers: false,
            entries: vec![],
            sequence: 0,
        };
        let source = [&path, &previous, &legacy]
            .into_iter()
            .find(|p| enabled && p.try_exists().unwrap_or(true));
        if let Some(source) = source {
            let valid = |row: &ApiHistoryEntry| {
                let old_reply =
                    row.outcome == ApiHistoryOutcome::Answered && row.elapsed.is_some() && row.bytes.is_some();
                row.valid() && (source == &path || row.source.is_none()) && (source != &legacy || old_reply)
            };
            match settings::read_up_to::<Vec<ApiHistoryEntry>>(source, FILE_LIMIT) {
                Some(mut rows) if rows.iter().all(valid) => {
                    rows.truncate(LIMIT);
                    state.entries = rows;
                }
                _ => state.saved = false,
            }
        }
        let history = Self {
            path,
            previous,
            legacy,
            answers: config.join("api-answers.json"),
            state: Mutex::new(state),
        };
        if !enabled {
            let _ = history.clear();
        }
        history
    }
    fn lock(&self) -> MutexGuard<'_, ApiHistoryList> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn list(&self) -> ApiHistoryList {
        let state = self.lock();
        ApiHistoryList {
            answers: self.answers.try_exists().unwrap_or(true),
            ..state.clone()
        }
    }

    fn read_answers(&self) -> Result<Vec<KeptAnswer>> {
        if !self.answers.try_exists()? {
            return Ok(vec![]);
        }
        settings::read_up_to(&self.answers, ALL_ANSWERS as u64)
            .ok_or_else(|| FfError::invalid("Could not read the kept answers. Clear history to start again."))
    }
    fn write_answers(&self, kept: &[KeptAnswer]) -> Result<()> {
        if kept.is_empty() {
            return crate::sheet::kept::remove(&self.answers);
        }
        let bytes = serde_json::to_vec(kept).map_err(|_| FfError::invalid("Check this answer before keeping it."))?;
        if kept.len() > ANSWERS || bytes.len() > ALL_ANSWERS {
            return Err(FfError::invalid(
                "There is no room for another answer. Delete a kept one first.",
            ));
        }
        settings::write_with(&self.answers, |file| Ok(file.write_all(&bytes)?))
    }
    /// The lock is held throughout, so that a reply can't come back after the history was cleared.
    pub fn keep_answer(&self, answer: ApiAnswer, secrets: &[String]) -> Result<String> {
        let answer = answer.covered(secrets)?;
        let state = self.lock();
        if !state.enabled {
            return Err(FfError::invalid("Turn on history in Settings to keep answers."));
        }
        let mut kept = self.read_answers()?;
        let id = ff_jobs::id();
        kept.insert(
            0,
            KeptAnswer {
                id: id.clone(),
                at: now(),
                answer,
            },
        );
        self.write_answers(&kept)?;
        Ok(id)
    }
    pub fn answers(&self) -> Result<Vec<ApiAnswerRow>> {
        let _state = self.lock();
        let row = |KeptAnswer { id, at, answer }| ApiAnswerRow {
            id,
            at,
            bytes: answer.body.len(),
            project: answer.project,
            request: answer.request,
            environment: answer.environment,
            method: answer.method,
            status: answer.status,
        };
        Ok(self.read_answers()?.into_iter().map(row).collect())
    }
    pub fn answer(&self, id: &str) -> Result<ApiAnswer> {
        let _state = self.lock();
        let found = self.read_answers()?.into_iter().find(|kept| kept.id == id);
        found
            .map(|kept| kept.answer)
            .ok_or_else(|| FfError::invalid("This answer is no longer kept."))
    }
    pub fn drop_answer(&self, id: &str) -> Result<()> {
        let _state = self.lock();
        let mut kept = self.read_answers()?;
        kept.retain(|kept| kept.id != id);
        self.write_answers(&kept)
    }

    fn remove(&self, state: &mut ApiHistoryList) -> Result<()> {
        state.entries.clear();
        state.saved = false;
        for path in [&self.answers, &self.legacy, &self.previous, &self.path] {
            match fs::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        state.saved = true;
        Ok(())
    }
    pub fn clear(&self) -> Result<()> {
        self.remove(&mut self.lock())
    }
    pub fn keep(&self, enabled: bool) -> Result<()> {
        let mut state = self.lock();
        if !enabled {
            state.enabled = false;
            self.remove(&mut state)?;
        } else if !state.enabled {
            // If an earlier clear failed, never restore its entries after an opt-in.
            self.remove(&mut state)?;
            state.enabled = true;
        }
        Ok(())
    }
    fn attempt(&self, method: &str, local: bool) -> ApiAttempt<'_> {
        ApiAttempt {
            history: self,
            entry: ApiHistoryEntry::new(method, local),
            persist: self.lock().enabled,
            sequence: None,
            start: Instant::now(),
        }
    }

    fn record(&self, method: &str, local: bool, answer: &Value) {
        let Ok(status) = Option::<u16>::deserialize(&answer["status"]) else {
            return;
        };
        let Ok(outcome) = answer.get("outcome").map(ApiHistoryOutcome::deserialize).transpose() else {
            return;
        };
        let Some(mut entry) = ApiHistoryEntry::new(method, local) else {
            return;
        };
        entry.outcome = outcome.unwrap_or_default();
        entry.status = status;
        entry.elapsed = answer["elapsed"].as_u64();
        entry.bytes = answer["bytes"].as_u64();
        self.update(&entry, None);
    }

    fn update(&self, entry: &ApiHistoryEntry, sequence: Option<u64>) -> Option<u64> {
        let mut state = self.lock();
        if !state.enabled || !entry.valid() {
            return None;
        }
        let sequence = if let Some(sequence) = sequence {
            let index = usize::try_from(state.sequence.checked_sub(sequence)?).ok()?;
            // Never bring back an attempt after Clear, disabling history or eviction.
            *state.entries.get_mut(index)? = entry.clone();
            sequence
        } else {
            state.entries.insert(0, entry.clone());
            state.entries.truncate(LIMIT);
            state.sequence += 1;
            state.sequence
        };
        // Keep a failed or unreadable history intact until clear or restart. Never repeat a request.
        if state.saved {
            let staged = self.path.with_file_name(format!(".{}.tmp", ff_jobs::id()));
            // Compact rows keep all 500 attempts within the read limit, even with redirects.
            state.saved = settings::write_with(&staged, |file| {
                let bytes = serde_json::to_vec(&state.entries).map_err(|_| ff_core::FfError::invalid("API history"))?;
                Ok(file.write_all(&bytes)?)
            })
            .is_ok()
                && settings::read_up_to::<Vec<ApiHistoryEntry>>(&staged, FILE_LIMIT).as_ref() == Some(&state.entries)
                && fs::rename(&staged, &self.path).is_ok();
            if !state.saved {
                let _ = fs::remove_file(staged);
            }
        }
        Some(sequence)
    }
}

/// A cancelled future and every early return leave the same single history row.
pub struct ApiAttempt<'a> {
    history: &'a ApiHistory,
    entry: Option<ApiHistoryEntry>,
    persist: bool,
    sequence: Option<u64>,
    start: Instant,
}

impl ApiAttempt<'_> {
    pub fn with_source(mut self, source: Option<ApiHistorySource>) -> Self {
        if let Some(entry) = &mut self.entry {
            entry.source = source;
        }
        self
    }

    /// Save a conservative result before dispatch, then preserve a status even if the body fails.
    pub fn observe(&mut self, status: Option<u16>) {
        let Some(entry) = &mut self.entry else { return };
        // A redirect is not the next server's answer.
        if status.is_none() && entry.status.is_some() {
            entry.redirect_status = entry.status;
        }
        entry.status = status.filter(|n| (100..=599).contains(n));
        entry.outcome = if entry.status.is_some() {
            ApiHistoryOutcome::Incomplete
        } else if entry.method.write() {
            ApiHistoryOutcome::Uncertain
        } else {
            ApiHistoryOutcome::NoAnswer
        };
        if self.persist {
            self.sequence = self.history.update(entry, self.sequence);
            self.persist = self.sequence.is_some();
        }
    }

    /// The caller needs the transport receipt even when storing history is disabled.
    pub fn finish(mut self, result: Result<Value>) -> Result<Value> {
        match (result, &self.entry) {
            (Err(error), Some(entry)) => Ok(serde_json::json!({
                "failure": error, "outcome": entry.outcome, "status": entry.status
            })),
            (Ok(answer), _) => {
                self.answered(&answer);
                Ok(answer)
            }
            (result, None) => result,
        }
    }

    fn answered(&mut self, answer: &Value) {
        if let Some(entry) = &mut self.entry {
            if entry.status.is_some() && entry.status.map(u64::from) == answer["status"].as_u64() {
                entry.outcome = ApiHistoryOutcome::Answered;
                entry.bytes = answer["bytes"].as_u64();
                entry.elapsed = answer["elapsed"].as_u64();
            }
        }
    }

    /// The local transport takes ownership of recording the attempt.
    pub fn delegate(&mut self) {
        self.entry = None;
    }
}

impl Drop for ApiAttempt<'_> {
    fn drop(&mut self) {
        if !self.persist {
            return;
        }
        if let Some(entry) = &mut self.entry {
            entry
                .elapsed
                .get_or_insert_with(|| self.start.elapsed().as_millis() as u64);
            self.history.update(entry, self.sequence);
        }
    }
}

impl Broker {
    pub fn api_attempt(&self, method: &str, local: bool) -> ApiAttempt<'_> {
        self.api_history.attempt(method, local)
    }

    pub fn api_record(&self, method: &str, local: bool, answer: &Value) {
        self.api_history.record(method, local, answer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn history_keeps_the_action_and_position_but_never_takes_them_from_a_reply() {
        let directory = tempfile::tempdir().unwrap();
        let previous = directory.path().join("api-history-v2.json");
        let old = r#"[{"method":"POST","local":true,"at":15,"outcome":"uncertain","status":null}]"#;
        fs::write(&previous, old).unwrap();
        let store = ApiHistory::new(directory.path(), true);
        let send = ApiHistorySource::Send(NonZeroU32::MIN);
        let run = ApiHistorySource::Run(NonZeroU32::new(2).unwrap());
        let mut first = store.attempt("POST", true).with_source(Some(send));
        first.observe(None);
        let mut second = store.attempt("POST", true).with_source(Some(run));
        second.observe(None);
        first.observe(Some(200));
        first
            .finish(Ok(
                json!({"status":200, "source":{"schema":4}, "name":"private-name", "address":"private-url"}),
            ))
            .unwrap();
        drop(second);
        let reopened = ApiHistory::new(directory.path(), true);
        let rows = serde_json::to_value(reopened.list().entries).unwrap();
        assert_eq!(rows[0]["source"], json!({"run":2}));
        assert_eq!(rows[0]["outcome"], "uncertain");
        assert_eq!(rows[1]["source"], json!({"send":1}));
        assert_eq!(rows[1]["outcome"], "answered");
        assert_eq!(rows[2]["at"], 15);
        assert!(rows[2].get("source").is_none());
        assert!(!fs::read_to_string(&store.path).unwrap().contains("private-"));
        assert_eq!(fs::read_to_string(&previous).unwrap(), old);
        reopened.clear().unwrap();
        assert!(!previous.exists());
        assert!(!store.path.exists());
    }

    #[test]
    fn even_the_largest_numbered_attempts_fit_the_history_file() {
        let directory = tempfile::tempdir().unwrap();
        let store = ApiHistory::new(directory.path(), true);
        let mut entry = ApiHistoryEntry::new("OPTIONS", false).unwrap();
        entry.source = Some(ApiHistorySource::Schema(NonZeroU32::MAX));
        entry.at = u64::MAX;
        entry.status = Some(200);
        entry.outcome = ApiHistoryOutcome::Incomplete;
        entry.redirect_status = Some(307);
        entry.elapsed = Some(u64::MAX);
        entry.bytes = Some(u64::MAX);
        store.lock().entries = vec![entry.clone(); LIMIT - 1];
        store.update(&entry, None);
        assert!(store.list().saved);
        let rows = ApiHistory::new(directory.path(), true).list().entries;
        assert_eq!(rows.len(), LIMIT);
        assert!(rows.iter().all(|row| row == &entry));
    }

    #[test]
    fn a_failed_write_reports_the_last_observation_with_history_off() {
        let directory = tempfile::tempdir().unwrap();
        let store = ApiHistory::new(directory.path(), false);
        for (observations, outcome, status) in [
            (vec![], "notSent", None),
            (vec![None], "uncertain", None),
            (vec![None, Some(201)], "incomplete", Some(201)),
        ] {
            let mut attempt = store.attempt("POST", true);
            for observation in observations {
                attempt.observe(observation);
            }
            let receipt = attempt.finish(Err(ff_core::FfError::Cancelled)).unwrap();
            assert_eq!(
                receipt,
                json!({"failure":{"code":"cancelled"},"outcome":outcome,"status":status})
            );
        }
        assert!(store.list().entries.is_empty());
        assert!(!store.path.exists());
    }

    #[test]
    fn unfinished_writes_survive_restart_and_late_replies_cannot_restore_cleared_history() {
        let directory = tempfile::tempdir().unwrap();
        let store = ApiHistory::new(directory.path(), true);
        let mut first = store.attempt("POST", false);
        first.observe(None);
        let mut second = store.attempt("POST", false);
        second.observe(None);
        let rows = ApiHistory::new(directory.path(), true).list().entries;
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| row.outcome == ApiHistoryOutcome::Uncertain));
        first.observe(Some(201));
        let rows = ApiHistory::new(directory.path(), true).list().entries;
        assert!(rows[1].outcome == ApiHistoryOutcome::Incomplete);
        assert_eq!(rows[1].status, Some(201));
        first.answered(&json!({"status":201,"bytes":0,"elapsed":23,"body":"private-body"}));
        drop(first);
        let rows = store.list().entries;
        assert!(rows[0].outcome == ApiHistoryOutcome::Uncertain);
        assert!(rows[1].outcome == ApiHistoryOutcome::Answered);
        assert_eq!(rows[1].bytes, Some(0));
        assert_eq!(rows[1].elapsed, Some(23));
        assert!(!fs::read_to_string(&store.path).unwrap().contains("private-"));
        store.clear().unwrap();
        drop(store.attempt("GET", true));
        second.observe(Some(200));
        drop(second);
        let rows = ApiHistory::new(directory.path(), true).list().entries;
        assert_eq!(rows.len(), 1);
        assert!(rows[0].outcome == ApiHistoryOutcome::NotSent);
        assert!(rows[0].status.is_none());
    }

    #[test]
    fn redirects_and_local_handoffs_do_not_create_extra_attempts() {
        let directory = tempfile::tempdir().unwrap();
        let store = ApiHistory::new(directory.path(), true);
        store.attempt("POST", true).delegate();
        let mut blocked = store.attempt("POST", false);
        blocked.observe(None);
        blocked.observe(Some(307));
        drop(blocked);
        let mut followed = store.attempt("PUT", false);
        followed.observe(None);
        followed.observe(Some(308));
        followed.observe(None);
        drop(followed);
        let rows = ApiHistory::new(directory.path(), true).list().entries;
        assert_eq!(rows.len(), 2);
        assert!(rows[0].outcome == ApiHistoryOutcome::Uncertain);
        assert!(rows[0].status.is_none());
        assert_eq!(rows[0].redirect_status, Some(308));
        assert!(rows[1].outcome == ApiHistoryOutcome::Incomplete);
        assert_eq!(rows[1].status, Some(307));
    }

    #[test]
    fn loopback_receipts_without_replies_and_partial_replies_remain_distinct() {
        use ff_mail::local_client::send_stream_observed;
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
            time::Duration,
        };

        let directory = tempfile::tempdir().unwrap();
        let store = ApiHistory::new(directory.path(), true);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/private-path", listener.local_addr().unwrap());
        let request = serde_json::from_value(json!({
            "method":"POST", "name":"private-request", "address":address, "timeout":2,
            "body":"", "format":"text", "query":[], "headers":[]
        }))
        .unwrap();
        let server = std::thread::spawn(move || {
            for reply in [
                "",
                "HTTP/1.1 100 Continue\r\n\r\n",
                "HTTP/1.1 503 Busy\r\nContent-Length: 100\r\n\r\nprivate-body",
                "HTTP/1.1 202 Accepted\r\nMalformed\r\n\r\n",
                "HTTP/1.1 0200 Invalid\r\n\r\n",
            ] {
                let (mut client, _) = listener.accept().unwrap();
                client.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                let mut input = BufReader::new(&mut client);
                let mut head = String::new();
                while !head.ends_with("\r\n\r\n") {
                    assert!(input.read_line(&mut head).unwrap() > 0);
                }
                assert!(head.starts_with("POST /private-path HTTP/1.1"));
                client.write_all(reply.as_bytes()).unwrap();
            }
            listener.set_nonblocking(true).unwrap();
            assert_eq!(listener.accept().unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
        });
        for _ in 0..5 {
            let mut attempt = store.attempt("POST", true);
            let result = send_stream_observed(
                &request,
                std::io::empty(),
                0,
                || false,
                |_| Ok(Vec::new()),
                |status| attempt.observe(status),
            );
            assert!(result.is_err());
        }
        server.join().unwrap();
        let rows = ApiHistory::new(directory.path(), true).list().entries;
        assert_eq!(rows.len(), 5);
        for (entry, expected) in rows.iter().rev().zip([None, None, Some(503), Some(202), None]) {
            assert_eq!(entry.status, expected);
            assert!(entry.elapsed.is_some());
            if expected.is_some() {
                assert!(entry.outcome == ApiHistoryOutcome::Incomplete);
            } else {
                assert!(entry.outcome == ApiHistoryOutcome::Uncertain);
            }
        }
        assert!(!fs::read_to_string(&store.path).unwrap().contains("private-"));
    }

    #[test]
    fn a_timeout_and_a_cancellation_after_headers_leave_one_row_each() {
        use ff_mail::local_client::send_stream_observed;
        use std::{
            cell::Cell,
            io::{Read, Write},
            net::TcpListener,
            time::Duration,
        };

        let directory = tempfile::tempdir().unwrap();
        let store = ApiHistory::new(directory.path(), true);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/", listener.local_addr().unwrap());
        let request = serde_json::from_value(json!({
            "method":"POST", "name":"Example", "address":address, "timeout":1,
            "body":"", "format":"text", "query":[], "headers":[]
        }))
        .unwrap();
        let server = std::thread::spawn(move || {
            for reply in [b"".as_slice(), b"HTTP/1.1 201 Created\r\nContent-Length: 8\r\n\r\n"] {
                let (mut client, _) = listener.accept().unwrap();
                client.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut head = [0; 5];
                client.read_exact(&mut head).unwrap();
                assert_eq!(&head, b"POST ");
                client.write_all(reply).unwrap();
                let _ = client.read_to_end(&mut vec![]);
            }
        });
        for cancel in [false, true] {
            let cancelled = Cell::new(false);
            let mut attempt = store.attempt("POST", true);
            let result = send_stream_observed(
                &request,
                std::io::empty(),
                0,
                || cancelled.get(),
                |_| Ok(Vec::new()),
                |status| {
                    attempt.observe(status);
                    cancelled.set(cancel && status.is_some());
                },
            );
            if cancel {
                assert!(matches!(result, Err(ff_core::FfError::Cancelled)));
            } else {
                assert!(result.unwrap_err().to_string().contains("timed out"));
            }
        }
        server.join().unwrap();
        let rows = ApiHistory::new(directory.path(), true).list().entries;
        assert_eq!(rows.len(), 2);
        assert!(rows[1].outcome == ApiHistoryOutcome::Uncertain);
        assert!(rows[1].status.is_none());
        assert!(rows[0].outcome == ApiHistoryOutcome::Incomplete);
        assert_eq!(rows[0].status, Some(201));
    }

    #[test]
    fn interrupted_attempts_keep_only_their_outcomes_and_observed_numbers() {
        let directory = tempfile::tempdir().unwrap();
        let store = ApiHistory::new(directory.path(), true);
        store.record("POST", false, &json!({"outcome":"notSent", "reason":"private-reason"}));
        store.record("GET", true, &json!({"outcome":"noAnswer", "elapsed":71}));
        let timeout = json!({
            "outcome":"uncertain", "status":null, "elapsed":42,
            "operation":"private-id", "error":"private-error", "address":"private-url",
            "headers":[["Authorization","private-token"]], "body":"private-body"
        });
        store.record("PATCH", true, &timeout);
        store.record("PATCH", true, &timeout);
        store.record("PUT", false, &json!({"outcome":"incomplete", "status":503, "bytes":17}));
        store.record("GET", true, &json!({"status":404, "more":true, "bytes":300000}));
        assert!(!fs::read_to_string(&store.path).unwrap().contains("private-"));

        let list = ApiHistory::new(directory.path(), true).list();
        assert!(list.saved);
        let entries = serde_json::to_value(list.entries).unwrap();
        assert_eq!(entries.as_array().unwrap().len(), 6);
        assert_eq!(entries[0]["outcome"], "answered");
        assert_eq!(entries[0]["status"], 404);
        assert_eq!(entries[1]["outcome"], "incomplete");
        assert_eq!(entries[1]["status"], 503);
        assert_eq!(entries[1]["bytes"], 17);
        for (index, outcome) in ["uncertain", "uncertain", "noAnswer", "notSent"]
            .into_iter()
            .enumerate()
        {
            let row = &entries[index + 2];
            assert_eq!(row["outcome"], outcome);
            assert_eq!(row.get("status"), Some(&Value::Null));
            assert_eq!(row.get("bytes"), Some(&Value::Null));
        }
        assert_eq!(entries[2]["elapsed"], 42);
        assert!(entries[5]["elapsed"].is_null());
    }

    #[test]
    fn outcome_and_status_must_agree_with_each_other_and_the_method() {
        let directory = tempfile::tempdir().unwrap();
        let store = ApiHistory::new(directory.path(), true);
        for invalid in [
            json!({"status":99}),
            json!({"status":600}),
            json!({"status":null}),
            json!({"outcome":"answered"}),
            json!({"outcome":"incomplete"}),
            json!({"outcome":"notSent", "status":201}),
            json!({"outcome":"uncertain", "status":0}),
            json!({"outcome":"uncertain", "status":"private"}),
            json!({"outcome":"noAnswer"}),
            json!({"outcome":"private", "status":200}),
        ] {
            store.record("POST", true, &invalid);
        }
        store.record("HEAD", false, &json!({"outcome":"uncertain"}));
        assert!(store.list().entries.is_empty());
        assert!(!store.path.exists());
    }

    #[test]
    fn earlier_replies_remain_readable_and_clear_removes_both_files() {
        let directory = tempfile::tempdir().unwrap();
        let legacy = directory.path().join("api-history.json");
        let old = r#"[{"method":"DELETE","local":false,"at":15,"status":204,"elapsed":4,"bytes":0}]"#;
        fs::write(&legacy, old).unwrap();
        let store = ApiHistory::new(directory.path(), true);
        assert!(!store.path.exists());
        store.record("POST", false, &json!({"outcome":"uncertain"}));
        assert_eq!(fs::read_to_string(&legacy).unwrap(), old);
        let store = ApiHistory::new(directory.path(), true);
        let list = store.list();
        assert_eq!(list.entries.len(), 2);
        assert!(list.entries[1].outcome == ApiHistoryOutcome::Answered);
        assert_eq!(list.entries[1].status, Some(204));
        assert_eq!(list.entries[1].bytes, Some(0));
        store.clear().unwrap();
        assert!(!legacy.exists());
        assert!(!store.path.exists());
        assert!(ApiHistory::new(directory.path(), true).list().entries.is_empty());
    }

    #[test]
    fn failed_publication_keeps_the_attempt_in_memory_and_removes_the_staged_copy() {
        let directory = tempfile::tempdir().unwrap();
        let store = ApiHistory::new(directory.path(), true);
        fs::create_dir(&store.path).unwrap();
        store.record("POST", false, &json!({"outcome":"uncertain"}));
        let list = store.list();
        assert!(!list.saved);
        assert_eq!(list.entries.len(), 1);
        assert!(list.entries[0].status.is_none());
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
        fs::remove_dir(&store.path).unwrap();
        store.clear().unwrap();
        assert!(store.list().saved);
        assert!(store.list().entries.is_empty());
    }

    #[test]
    fn invalid_history_is_not_replaced_by_the_next_request() {
        let directory = tempfile::tempdir().unwrap();
        for (file, invalid) in [
            ("api-history.json", json!({"status":0})),
            ("api-history-v2.json", json!({"outcome":"incomplete", "status":null})),
            ("api-history-v2.json", json!({"status":200, "body":"private-body"})),
            ("api-history-v3.json", json!({"status":200, "source":{"send":0}})),
            (
                "api-history-v3.json",
                json!({"status":200, "source":{"run":4_294_967_296_u64}}),
            ),
            (
                "api-history-v3.json",
                json!({"status":200, "source":{"schema":"private-name"}}),
            ),
            ("api-history-v3.json", json!({"status":200, "source":{"private-url":1}})),
        ] {
            let path = directory.path().join(file);
            let mut row = json!({"method":"GET", "local":true, "at":42, "bytes":0, "elapsed":1});
            row.as_object_mut()
                .unwrap()
                .extend(invalid.as_object().unwrap().clone());
            let original = json!([row]).to_string();
            fs::write(&path, &original).unwrap();
            let store = ApiHistory::new(directory.path(), true);
            assert!(store.list().entries.is_empty());
            store.record("GET", true, &json!({"status":200}));
            assert_eq!(store.list().entries.len(), 1);
            assert!(!store.list().saved);
            assert_eq!(fs::read_to_string(path).unwrap(), original);
            store.clear().unwrap();
        }
    }

    #[test]
    fn only_metadata_survives_restart_and_the_501st_request_replaces_the_oldest() {
        let directory = tempfile::tempdir().unwrap();
        let reply = json!({
            "status":201,"elapsed":53,"bytes":42,"id":"private-id",
            "headers":[["X-Credential","private-header"]],"body":"private-body",
            "host":"private-address","project":"private-name"
        });
        let store = ApiHistory::new(directory.path(), true);
        store.record("private-method", true, &reply);
        assert!(store.list().entries.is_empty());
        store.record("POST", true, &reply);
        let text = std::fs::read_to_string(&store.path).unwrap();
        assert!(!text.contains("private-"));
        assert_ne!(text, "[]");
        let entry = store.list().entries[0].clone();
        assert!(entry.at > 0);
        let items = vec![entry; 500];
        crate::settings::write(&store.path, &items).unwrap();
        let store = ApiHistory::new(directory.path(), true);
        store.record("GET", false, &json!({"status":200,"elapsed":12,"bytes":0}));
        let store = ApiHistory::new(directory.path(), true);
        let result = store.list();
        assert_eq!(result.entries.len(), 500);
        assert_eq!(result.entries[0].status, Some(200));
        assert!(!result.entries[0].local);
        assert_eq!(result.entries[1].status, Some(201));
        store.clear().unwrap();
        assert!(!store.path.exists());
        assert!(ApiHistory::new(directory.path(), true).list().entries.is_empty());
    }
    #[test]
    fn turning_off_recents_discards_metadata_and_later_answers_are_ignored() {
        let directory = tempfile::tempdir().unwrap();
        let store = ApiHistory::new(directory.path(), true);
        let reply = json!({"status":200,"elapsed":123,"bytes":153});
        store.record("GET", true, &reply);
        assert!(store.path.exists());
        store.keep(false).unwrap();
        store.record("GET", true, &reply);
        store.record("DELETE", true, &json!({"outcome":"uncertain"}));
        assert!(!store.path.exists());
        assert!(store.list().entries.is_empty());
        store.keep(true).unwrap();
        assert!(store.list().entries.is_empty());
        store.record("GET", true, &reply);
        let reopened = ApiHistory::new(directory.path(), false);
        assert!(!reopened.path.exists());
        assert!(!reopened.list().enabled);
    }

    fn reply(body: &str) -> ApiAnswer {
        serde_json::from_value(json!({
            "project":"Shop", "request":"Orders", "environment":"Local", "method":"GET", "status":200,
            "headers":[["Content-Type","application/json"],["Set-Cookie","private-cookie"],["X-Api-Key","private-key"]],
            "body":body, "ignored":["time"]
        }))
        .unwrap()
    }

    #[test]
    fn a_chosen_reply_survives_a_restart_without_secrets_and_goes_with_the_history() {
        let directory = tempfile::tempdir().unwrap();
        let store = ApiHistory::new(directory.path(), true);
        store.record("GET", true, &json!({"status":200,"body":"private-body"}));
        assert!(store.answers().unwrap().is_empty() && !store.list().answers);
        assert!(!store.answers.exists());
        let secrets = ["private-value".to_owned()];
        let id = store
            .keep_answer(
                reply("{ \"a\": 9007199254740993,\r\n \"b\": \"private-value\" }"),
                &secrets,
            )
            .unwrap();
        let text = fs::read_to_string(&store.answers).unwrap();
        assert!(!text.contains("private-"), "{text}");
        let store = ApiHistory::new(directory.path(), true);
        assert!(store.list().answers);
        let kept = store.answer(&id).unwrap();
        // The rest stays as the server wrote it.
        assert_eq!(kept.body, "{ \"a\": 9007199254740993,\r\n \"b\": \"*\" }");
        assert_eq!(
            kept.headers,
            [("Content-Type".to_owned(), "application/json".to_owned())]
        );
        assert_eq!(store.answers().unwrap()[0].bytes, kept.body.len());
        store.clear().unwrap();
        assert!(!store.answers.exists());
        assert!(store.answer(&id).is_err());
        store.keep_answer(reply("1"), &[]).unwrap();
        store.keep(false).unwrap();
        assert!(!store.answers.exists());
        assert!(store.keep_answer(reply("1"), &[]).is_err());
        assert!(!store.answers.exists());
    }

    #[test]
    fn kept_replies_are_bounded_and_a_damaged_file_is_not_replaced() {
        let directory = tempfile::tempdir().unwrap();
        let store = ApiHistory::new(directory.path(), true);
        assert!(store.keep_answer(reply(&"a".repeat(ANSWER + 1)), &[]).is_err());
        let mut wrong = reply("1");
        wrong.method = "private-method".into();
        assert!(store.keep_answer(wrong, &[]).is_err());
        assert!(!store.answers.exists());
        let ids = (0..ANSWERS)
            .map(|i| store.keep_answer(reply(&i.to_string()), &[]).unwrap())
            .collect::<Vec<_>>();
        assert!(store.keep_answer(reply("more"), &[]).is_err());
        assert_eq!(store.answers().unwrap().len(), ANSWERS);
        store.drop_answer(&ids[0]).unwrap();
        assert!(store.answer(&ids[0]).is_err());
        assert_eq!(store.answer(&ids[1]).unwrap().body, "1");
        fs::write(&store.answers, "[{").unwrap();
        assert!(store.answers().is_err());
        assert!(store.keep_answer(reply("1"), &[]).is_err());
        assert_eq!(fs::read_to_string(&store.answers).unwrap(), "[{");
        store.clear().unwrap();
        assert!(store.answers().unwrap().is_empty());
    }
}
