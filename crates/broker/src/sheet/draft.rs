//! Recovery for small, explicitly opened spreadsheets. Store changes rather
//! than a copy of the workbook. A different file revision has a different key.
use super::pictures;
use crate::{notebook::read_bytes, settings, store::revision, Broker, Reply};
use ff_core::{FfError, Result};
use serde_json::{json, Value};
use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    time::Duration,
};

pub(super) const MAX_BYTES: usize = 8 << 20;

pub(super) fn blank_key(scratch: &Path, file: &Path) -> Option<String> {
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
    let kept = prune_drafts(config, clear)?;
    pictures::prune(config, &files(config)?)?;
    Ok(kept)
}
fn prune_drafts(config: &Path, clear: bool) -> Result<usize> {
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
/// Older copies had only cell edits. A later layout may name pictures in a way we do not understand.
pub(super) fn known(data: &Value) -> bool {
    let changes = |v: &Value| v.as_array().is_some_and(|a| a.len() <= 10_000);
    changes(&data["edits"])
        && data.get("steps").is_none_or(changes)
        && data.as_object().is_some_and(|record| {
            record
                .keys()
                .all(|k| matches!(k.as_str(), "revision" | "sheet" | "edits" | "steps"))
        })
}
fn request(config: &Path, rev: &str, params: &Value, keep: bool) -> Result<Value> {
    let sheet = params["sheet"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 1024)
        .ok_or(FfError::PermissionDenied)?;
    let limit = if rev.starts_with("word:") { MAX_BYTES } else { 1 << 20 };
    let count = prune_drafts(config, !keep)?;
    let path = config.join("sheet-drafts").join(key(rev, sheet));
    // A failed read must not let the next autosave replace a different or newer draft at the same key.
    let exists = match path.symlink_metadata() {
        Ok(m) if m.is_file() => true,
        Ok(_) => return Err(FfError::PermissionDenied),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(e.into()),
    };
    if exists && keep {
        let (_, bytes) = read_bytes(&path, limit)?;
        let data: Value =
            serde_json::from_slice(&bytes).map_err(|_| FfError::damaged("Check the saved spreadsheet changes."))?;
        if data["sheet"] != sheet || data["revision"] != rev {
            return Err(FfError::InputChanged);
        }
        if !known(&data) {
            return Err(FfError::invalid("This recovery copy could not be opened safely."));
        }
        if params["act"] == "read" {
            return Ok(json!({"edits":data["edits"],"steps":data.get("steps").cloned().unwrap_or(json!([]))}));
        }
    }
    match params["act"].as_str() {
        Some("clear") => {
            if exists {
                fs::remove_file(path)?;
            }
            Ok(json!(true))
        }
        Some("read") => Ok(Value::Null),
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
            if bytes.len() > limit {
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
/// The same, and then removes the pictures that no recovery copy names any more.
fn answer(config: &Path, rev: &str, params: &Value, keep: bool) -> Result<Value> {
    let reply = request(config, rev, params, keep);
    // Reading leaves everything as it is.
    if params["act"] != "read" {
        let tidied = files(config).and_then(|drafts| pictures::prune(config, &drafts));
        // The changes are safe by now. A picture that stays too long is no reason to say that they are not.
        if reply.is_ok() && (!keep || params["act"] != "save") {
            tidied?;
        }
    }
    reply
}
impl Broker {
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
        let keep = self.keeps_unsaved();
        let new = if keep && params["act"] == "save" {
            self.pictures_to_keep(handle, &params["steps"])?
        } else {
            vec![]
        };
        let _draft = self.api_draft.lock().unwrap_or_else(|e| e.into_inner());
        // Recovery may have been disabled while the worker prepared pictures.
        let keep = keep && self.keeps_unsaved();
        if keep {
            pictures::keep(self.config(), &new)?;
        }
        let rev = blank.unwrap_or_else(|| revision(&file.identity));
        answer(self.config(), &rev, params, keep).map(Reply::Json)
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
    fn a_profile_with_edits_only_can_upgrade_and_roll_back_without_touching_the_original() {
        let legacy = tempfile::tempdir().unwrap();
        let candidate = tempfile::tempdir().unwrap();
        let relative = Path::new("sheet-drafts").join(key("rev", "Orders"));
        let original = legacy.path().join(&relative);
        let copy = candidate.path().join(&relative);
        let edits = json!([{"row":2,"column":3,"kind":"text","value":"000123"}]);
        let old = json!({"revision":"rev","sheet":"Orders","edits":edits}).to_string();
        fs::create_dir(legacy.path().join("sheet-drafts")).unwrap();
        fs::create_dir(candidate.path().join("sheet-drafts")).unwrap();
        fs::write(&original, &old).unwrap();
        fs::copy(&original, &copy).unwrap();
        let read = json!({"act":"read","sheet":"Orders"});
        let opened = answer(candidate.path(), "rev", &read, true).unwrap();
        assert_eq!(opened, json!({"edits":edits,"steps":[]}));
        assert_eq!(fs::read_to_string(&copy).unwrap(), old);
        let save = json!({"act":"save","sheet":"Orders","edits":edits,"steps":[{"op":"fill"}]});
        assert_eq!(answer(candidate.path(), "rev", &save, true).unwrap(), true);
        let newer: Value = serde_json::from_slice(&fs::read(&copy).unwrap()).unwrap();
        assert_eq!(newer["edits"], edits);
        assert_eq!(newer["steps"], save["steps"]);
        fs::copy(&original, &copy).unwrap();
        assert_eq!(answer(candidate.path(), "rev", &read, true).unwrap(), opened);
        assert_eq!(fs::read_to_string(original).unwrap(), old);
    }
    #[test]
    fn a_foreign_or_unknown_draft_is_not_overwritten_or_cleared_by_the_open_sheet() {
        let t = tempfile::tempdir().unwrap();
        let folder = t.path().join("sheet-drafts");
        fs::create_dir(&folder).unwrap();
        let file = folder.join(key("rev", "Orders"));
        for draft in [
            json!({"revision":"other","sheet":"Orders","edits":[]}),
            json!({"revision":"rev","sheet":"Orders","edits":[],"version":2}),
            json!({"revision":"rev","sheet":"Orders","edits":[],"steps":{}}),
        ] {
            let bytes = draft.to_string();
            fs::write(&file, &bytes).unwrap();
            for act in ["read", "save", "clear"] {
                let ask = json!({"act":act,"sheet":"Orders","edits":[]});
                assert!(answer(t.path(), "rev", &ask, true).is_err());
                assert_eq!(fs::read_to_string(&file).unwrap(), bytes);
            }
        }
        prune(t.path(), true).unwrap();
        assert!(!file.exists());
    }
    #[test]
    fn an_unreadable_recovery_copy_does_not_stop_the_others() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path();
        let picture = "a".repeat(32);
        pictures::keep(p, &[(picture.clone(), vec![1])]).unwrap();
        let damaged = p.join("sheet-drafts/sheet-0000000000000000.json");
        fs::write(&damaged, [0xff, 0xfe, 0]).unwrap();
        let save = json!({"act":"save","sheet":"Orders","edits":[{"row":2,"column":3,"kind":"text","value":"7"}]});
        assert_eq!(answer(p, "a", &save, true).unwrap(), true);
        let read = json!({"act":"read","sheet":"Orders"});
        assert_eq!(answer(p, "a", &read, true).unwrap()["edits"], save["edits"]);
        // The damaged copy may name the picture, so both stay.
        let there = p.join(format!("sheet-drafts/picture-{picture}"));
        assert!(damaged.exists() && there.exists());
        assert_eq!(
            answer(p, "a", &json!({"act":"clear","sheet":"Orders"}), true).unwrap(),
            true
        );
        assert_eq!(answer(p, "a", &read, true).unwrap(), Value::Null);
        assert!(damaged.exists() && there.exists());
        // Turning recovery off removes all of them.
        assert_eq!(answer(p, "a", &save, false).unwrap(), false);
        assert!(!damaged.exists() && !there.exists());
    }
    #[test]
    fn a_refused_recovery_copy_leaves_no_picture_behind() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path();
        let picture = "b".repeat(32);
        pictures::keep(p, &[(picture.clone(), vec![1])]).unwrap();
        let there = p.join(format!("sheet-drafts/picture-{picture}"));
        assert!(there.exists());
        let much = json!({"act":"save","sheet":"Orders","edits":[],"steps":vec![0; 10_001]});
        assert!(answer(p, "a", &much, true).is_err());
        assert!(!there.exists());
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
