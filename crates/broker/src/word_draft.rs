//! Recovery of a Word copy that was not saved yet. A draft belongs to one state of its file, so it is never offered
//! for a file that changed since.
use crate::{settings, store::revision, Broker, Reply};
use ff_core::{FfError, Result};
use serde_json::{json, Value};
use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    time::Duration,
};

const LARGEST: u64 = 8 << 20;
const MOST: usize = 64;
const AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

fn folder(config: &Path) -> PathBuf {
    config.join("word-drafts")
}
fn place(config: &Path, key: &str) -> PathBuf {
    let mut hash = DefaultHasher::new();
    key.hash(&mut hash);
    folder(config).join(format!("word-{:016x}.json", hash.finish()))
}

/// Removes drafts that are too old, or all of them. Gives the number that is left.
pub(crate) fn prune(config: &Path, all: bool) -> Result<usize> {
    let folder = folder(config);
    if !folder.try_exists()? {
        return Ok(0);
    }
    if !folder.symlink_metadata()?.is_dir() {
        return Err(FfError::PermissionDenied);
    }
    let mut left = 0;
    for item in fs::read_dir(folder)? {
        let item = item?;
        let name = item.file_name();
        let own = name
            .to_str()
            .is_some_and(|n| n.starts_with("word-") && n.ends_with(".json"));
        if !own || !item.file_type()?.is_file() {
            continue;
        }
        if all || item.metadata()?.modified()?.elapsed().is_ok_and(|age| age >= AGE) {
            fs::remove_file(item.path())?;
        } else {
            left += 1;
        }
    }
    Ok(left)
}

fn request(config: &Path, key: &str, params: &Value, keep: bool) -> Result<Value> {
    let path = place(config, key);
    let left = prune(config, !keep)?;
    let exists = match path.symlink_metadata() {
        Ok(meta) if meta.is_file() => true,
        Ok(_) => return Err(FfError::PermissionDenied),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(e.into()),
    };
    match params["act"].as_str() {
        Some("clear") => {
            if exists {
                fs::remove_file(path)?;
            }
            Ok(json!(true))
        }
        Some("read") if !exists => Ok(Value::Null),
        Some("read") => {
            let mut data = settings::read_up_to::<Value>(&path, LARGEST)
                .ok_or_else(|| FfError::damaged("Check the saved document changes."))?;
            if data["key"] != key {
                return Err(FfError::InputChanged);
            }
            Ok(data["snapshot"].take())
        }
        Some("save") if !keep => Ok(json!(false)),
        Some("save") => {
            if !params["snapshot"]["blocks"].is_array() {
                return Err(FfError::PermissionDenied);
            }
            if left >= MOST && !exists {
                return Err(FfError::invalid("Save or discard changes in another document first."));
            }
            let bytes = serde_json::to_vec(&json!({"key": key, "snapshot": params["snapshot"]}))
                .map_err(|_| FfError::PermissionDenied)?;
            if bytes.len() as u64 > LARGEST {
                return Err(FfError::invalid(
                    "Save a copy. These changes are too large for recovery.",
                ));
            }
            settings::write_with(&path, |f| {
                use std::io::Write;
                Ok(f.write_all(&bytes)?)
            })?;
            Ok(json!(true))
        }
        _ => Err(FfError::PermissionDenied),
    }
}

impl Broker {
    pub(crate) fn word_draft(&self, handles: &[String], params: &Value) -> Result<Reply> {
        let key = match handles {
            [] => match params["slot"].as_u64().unwrap_or(0) {
                slot if slot < MOST as u64 => format!("blank:{slot}"),
                _ => return Err(FfError::invalid("Save or close a draft before opening more documents.")),
            },
            [handle] => {
                let file = self.file(handle)?;
                let docx = file.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("docx"));
                if file.copy || !docx {
                    return Err(FfError::PermissionDenied);
                }
                if params["act"] != "clear" {
                    file.identity.check(&file.path)?;
                }
                revision(&file.identity)
            }
            _ => return Err(FfError::PermissionDenied),
        };
        let _turn = self.word_drafts.lock().unwrap_or_else(|e| e.into_inner());
        request(self.config(), &key, params, self.keeps_unsaved()).map(Reply::Json)
    }

    pub(crate) fn drop_word_drafts(&self) -> Result<()> {
        let _turn = self.word_drafts.lock().unwrap_or_else(|e| e.into_inner());
        prune(self.config(), true).map(|_| ())
    }
}
