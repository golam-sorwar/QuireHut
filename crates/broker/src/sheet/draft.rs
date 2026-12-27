//! Recovery for small, explicitly opened spreadsheets. Store changes rather
//! than a copy of the workbook. A different file revision has a different key.
use crate::{settings, store::revision, Broker, Reply};
use ff_core::{FfError, Result};
use serde_json::{json, Value};
use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    time::Duration,
};

fn key(rev: &str, sheet: &str) -> String {
    let mut h = DefaultHasher::new();
    (rev, sheet).hash(&mut h);
    format!("sheet-{:016x}.json", h.finish())
}
fn files(config: &Path) -> Result<Vec<PathBuf>> {
    let folder = config.join("sheet-drafts");
    if !folder.try_exists()? {
        return Ok(vec![]);
    }
    if !folder.symlink_metadata()?.is_dir() {
        return Err(FfError::PermissionDenied);
    }
    let mut paths = Vec::new();
    for entry in fs::read_dir(folder)? {
        let item = entry?;
        let name = item.file_name();
        let Some(id) = name
            .to_str()
            .and_then(|s| s.strip_prefix("sheet-"))
            .and_then(|s| s.strip_suffix(".json"))
        else {
            continue;
        };
        if id.len() == 16 && id.bytes().all(|c| c.is_ascii_hexdigit()) && item.file_type()?.is_file() {
            paths.push(item.path())
        }
    }
    Ok(paths)
}
pub(crate) fn prune(config: &Path, clear: bool) -> Result<usize> {
    let mut kept = 0;
    for file in files(config)? {
        if clear
            || file
                .metadata()?
                .modified()?
                .elapsed()
                .is_ok_and(|d| d >= Duration::from_secs(7 * 86400))
        {
            fs::remove_file(file)?;
        } else {
            kept += 1
        }
    }
    Ok(kept)
}
fn request(config: &Path, rev: &str, params: &Value, keep: bool) -> Result<Value> {
    let sheet = params["sheet"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 1024)
        .ok_or(FfError::PermissionDenied)?;
    let count = prune(config, !keep)?;
    let path = config.join("sheet-drafts").join(key(rev, sheet));
    let exists = path.try_exists()?;
    if exists && !path.symlink_metadata()?.is_file() {
        return Err(FfError::PermissionDenied);
    }
    match params["act"].as_str() {
        Some("clear") => {
            if exists {
                fs::remove_file(path)?;
            }
            Ok(json!(true))
        }
        Some("read") => {
            if !keep || !exists {
                return Ok(Value::Null);
            }
            let data = settings::read_up_to::<Value>(&path, 1 << 20)
                .ok_or_else(|| FfError::damaged("Check the saved spreadsheet changes."))?;
            if data["sheet"] != sheet || data["revision"] != rev || !data["edits"].is_array() {
                return Err(FfError::InputChanged);
            }
            Ok(json!({"edits":data["edits"]}))
        }
        Some("save") => {
            if !keep {
                return Ok(json!(false));
            }
            if count >= 64 && !exists {
                return Err(FfError::invalid("Save or discard changes in another sheet first."));
            }
            let edits = params["edits"]
                .as_array()
                .filter(|e| e.len() <= 10000)
                .ok_or(FfError::PermissionDenied)?;
            let data = json!({"revision":rev,"sheet":sheet,"edits":edits});
            let bytes = serde_json::to_vec(&data).map_err(|_| FfError::PermissionDenied)?;
            if bytes.len() > 1 << 20 {
                return Err(FfError::invalid(
                    "Save a copy. These changes are too large for recovery.",
                ));
            }
            settings::write_with(&path, |f| {
                use std::io::Write;
                f.write_all(&bytes)?;
                Ok(())
            })?;
            Ok(json!(true))
        }
        _ => Err(FfError::PermissionDenied),
    }
}
impl Broker {
    pub(crate) fn sheet_draft(&self, handles: &[String], params: &Value) -> Result<Reply> {
        let [handle] = handles else {
            return Err(FfError::PermissionDenied);
        };
        let file = self.file(handle)?;
        // Private response tables have no stable recovery key and should
        // never cause API data to be copied into a spreadsheet draft.
        if file.path.starts_with(&self.scratch) {
            return match params["act"].as_str() {
                Some("read") => Ok(Reply::Json(Value::Null)),
                Some("clear") => Ok(Reply::Json(json!(true))),
                Some("save") => Ok(Reply::Json(json!(false))),
                _ => Err(FfError::PermissionDenied),
            };
        }
        if file.copy
            || file.identity.len >= 512 * 1024
            || !file
                .path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|s| matches!(s.to_ascii_lowercase().as_str(), "xlsx" | "xlsm" | "csv" | "tsv"))
        {
            return Err(FfError::PermissionDenied);
        }
        // Replace has already changed the file. Discard only the draft keyed
        // to the old handle. Reading and writing still require that exact file.
        if params["act"] != "clear" {
            file.identity.check(&file.path)?;
        }
        let _draft = self.api_draft.lock().unwrap_or_else(|e| e.into_inner());
        Ok(Reply::Json(request(
            self.config(),
            &revision(&file.identity),
            params,
            self.keeps_unsaved(),
        )?))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recovery_is_specific_to_a_revision_and_clears_on_opt_out() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path();
        let read = json!({"act":"read","sheet":"Orders"});
        let save = json!({"act":"save","sheet":"Orders","edits":[{"row":2,"column":3,"kind":"text","value":"000123"}]});
        assert_eq!(request(p, "a", &save, true).unwrap(), true);
        assert_eq!(request(p, "a", &read, true).unwrap()["edits"], save["edits"]);
        assert_eq!(request(p, "b", &read, true).unwrap(), Value::Null);
        assert_eq!(
            request(p, "a", &json!({"act":"read","sheet":"Rates"}), true).unwrap(),
            Value::Null
        );
        assert_eq!(request(p, "a", &save, false).unwrap(), false);
        assert!(files(p).unwrap().is_empty());
    }
}
