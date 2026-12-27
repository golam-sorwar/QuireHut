//! Persistent API history contains only a fixed method, local/remote flag and numbers.
//! Live request objects, URLs, credentials, response files and cookies stay outside this type.
use crate::{settings, Broker};
use ff_core::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
    time::{SystemTime, UNIX_EPOCH},
};
use ts_rs::TS;

const LIMIT: usize = 500;

#[derive(Clone, Serialize, Deserialize, TS)]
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

#[derive(Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
struct ApiHistoryEntry {
    method: ApiHistoryMethod,
    local: bool,
    #[ts(type = "number")]
    at: u64,
    status: u16,
    #[ts(type = "number")]
    elapsed: u64,
    #[ts(type = "number")]
    bytes: u64,
}

#[derive(Clone, Serialize, TS)]
#[ts(export)]
pub(crate) struct ApiHistoryList {
    enabled: bool,
    saved: bool,
    entries: Vec<ApiHistoryEntry>,
}

pub(crate) struct ApiHistory {
    path: PathBuf,
    state: Mutex<ApiHistoryList>,
}
impl ApiHistory {
    pub fn new(config: &Path, enabled: bool) -> Self {
        let path = config.join("api-history.json");
        let mut state = ApiHistoryList {
            enabled,
            saved: true,
            entries: vec![],
        };
        if enabled && path.exists() {
            if let Some(mut rows) = settings::read_up_to::<Vec<ApiHistoryEntry>>(&path, 128 << 10) {
                rows.truncate(LIMIT);
                state.entries = rows;
            } else {
                state.saved = false;
            }
        }
        let history = Self {
            path,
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
        self.lock().clone()
    }

    fn remove(&self, state: &mut ApiHistoryList) -> Result<()> {
        state.entries.clear();
        match fs::remove_file(&self.path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                state.saved = false;
                Err(e.into())
            }
            _ => {
                state.saved = true;
                Ok(())
            }
        }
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
    fn record(&self, method: &str, local: bool, answer: &Value) {
        let Some(status) = answer["status"].as_u64().filter(|n| (100..=599).contains(n)) else {
            return;
        };
        let Ok(method) = serde_json::from_value::<ApiHistoryMethod>(Value::String(method.into())) else {
            return;
        };
        let mut state = self.lock();
        if !state.enabled {
            return;
        }
        let entry = ApiHistoryEntry {
            method,
            local,
            at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |t| t.as_millis() as u64),
            status: status as u16,
            elapsed: answer["elapsed"].as_u64().unwrap_or_default(),
            bytes: answer["bytes"].as_u64().unwrap_or_default(),
        };
        state.entries.insert(0, entry);
        state.entries.truncate(LIMIT);
        // A history write failure must never prompt a second POST.
        state.saved = settings::write(&self.path, &state.entries).is_ok();
    }
}

impl Broker {
    pub fn api_record(&self, method: &str, local: bool, answer: &Value) {
        self.api_history.record(method, local, answer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
        assert_eq!(result.entries[0].status, 200);
        assert!(!result.entries[0].local);
        assert_eq!(result.entries[1].status, 201);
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
        assert!(!store.path.exists());
        assert!(store.list().entries.is_empty());
        store.keep(true).unwrap();
        assert!(store.list().entries.is_empty());
        store.record("GET", true, &reply);
        let reopened = ApiHistory::new(directory.path(), false);
        assert!(!reopened.path.exists());
        assert!(!reopened.list().enabled);
    }
}
