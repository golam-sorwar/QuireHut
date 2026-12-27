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

fn blank_key(scratch: &Path, file: &Path) -> Option<String> {
    let relative = file.strip_prefix(scratch).ok()?;
    let slot = relative.parent()?.to_str()?;
    slot.strip_prefix("new-sheet-")?.parse::<u32>().ok()?;
    (relative.file_name()? == "Untitled.xlsx").then(|| slot.to_owned())
}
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
    let limit = if rev.starts_with("word:") { 8 << 20 } else { 1 << 20 };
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
            let data = settings::read_up_to::<Value>(&path, limit)
                .ok_or_else(|| FfError::damaged("Check the saved spreadsheet changes."))?;
            if data["sheet"] != sheet || data["revision"] != rev || !data["edits"].is_array() {
                return Err(FfError::InputChanged);
            }
            Ok(json!({"edits":data["edits"],"steps":data.get("steps").cloned().unwrap_or(json!([]))}))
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
            let steps = params.get("steps").cloned().unwrap_or(json!([]));
            if steps.as_array().is_none_or(|steps| steps.len() > 10000) {
                return Err(FfError::PermissionDenied);
            }
            let data = json!({"revision":rev,"sheet":sheet,"edits":edits,"steps":steps});
            let bytes = serde_json::to_vec(&data).map_err(|_| FfError::PermissionDenied)?;
            if bytes.len() as u64 > limit {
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
    pub(crate) fn word_draft(&self, handles: &[String], params: &Value) -> Result<Reply> {
        let rev = match handles {
            [] => match params["slot"].as_u64().unwrap_or(0) {
                0 => "word:blank".to_owned(),
                slot @ 1..=63 => format!("word:blank:{slot}"),
                _ => return Err(FfError::invalid("Save or close a draft before opening more documents.")),
            },
            [handle] => {
                let file = self.file(handle)?;
                if file.copy
                    || !file
                        .path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("docx"))
                {
                    return Err(FfError::PermissionDenied);
                }
                if params["act"] != "clear" {
                    file.identity.check(&file.path)?;
                }
                format!("word:{}", revision(&file.identity))
            }
            _ => return Err(FfError::PermissionDenied),
        };
        let mut data = json!({"act":params["act"],"sheet":"document"});
        if params["act"] == "save" {
            if !params["snapshot"]["blocks"].is_array() {
                return Err(FfError::PermissionDenied);
            }
            data["edits"] = json!([params["snapshot"]]);
        }
        let _draft = self.api_draft.lock().unwrap_or_else(|e| e.into_inner());
        let reply = request(self.config(), &rev, &data, self.keeps_unsaved())?;
        Ok(Reply::Json(if params["act"] == "read" {
            reply["edits"][0].clone()
        } else {
            reply
        }))
    }
    pub(crate) fn sheet_draft(&self, handles: &[String], params: &Value) -> Result<Reply> {
        let [handle] = handles else {
            return Err(FfError::PermissionDenied);
        };
        let file = self.file(handle)?;
        // Private response tables have no stable recovery key and should
        // never cause API data to be copied into a spreadsheet draft.
        let blank = blank_key(&self.scratch, &file.path);
        if file.path.starts_with(&self.scratch) && blank.is_none() {
            return match params["act"].as_str() {
                Some("read") => Ok(Reply::Json(Value::Null)),
                Some("clear") => Ok(Reply::Json(json!(true))),
                Some("save") => Ok(Reply::Json(json!(false))),
                _ => Err(FfError::PermissionDenied),
            };
        }
        if file.copy
            || !file
                .path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|s| matches!(s.to_ascii_lowercase().as_str(), "xlsx" | "xlsm" | "csv" | "tsv" | "ods"))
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
            &blank.unwrap_or_else(|| revision(&file.identity)),
            params,
            self.keeps_unsaved(),
        )?))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_broker_created_blank_sheet_gets_a_reusable_scratch_key() {
        let scratch = Path::new("tmp");
        assert_eq!(
            blank_key(scratch, Path::new("tmp/new-sheet-1/Untitled.xlsx")).as_deref(),
            Some("new-sheet-1")
        );
        for path in [
            "tmp/Untitled.xlsx",
            "tmp/session/Untitled.xlsx",
            "tmp/new-sheet-1/answer.csv",
            "tmp/new-sheet-1/other/Untitled.xlsx",
            "tmp/new-sheet-x/Untitled.xlsx",
        ] {
            assert_eq!(blank_key(scratch, Path::new(path)), None);
        }
    }
    #[test]
    fn a_million_row_fill_is_recovered_as_one_step() {
        let t = tempfile::tempdir().unwrap();
        let data = json!({"act":"save","sheet":"Sheet","edits":[],"steps":[{"act":"fill","start":1,"end":1000000,"text":"=A1"}]});
        request(t.path(), "rev", &data, true).unwrap();
        let got = request(t.path(), "rev", &json!({"sheet":"Sheet","act":"read"}), true).unwrap();
        assert_eq!(got["steps"], data["steps"]);
    }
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
