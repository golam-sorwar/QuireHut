//! What a person set for one spreadsheet on this computer: filter views that the file can't hold, and how numbers are
//! typed and shown. It belongs to the place of the file and never goes into it.
use crate::{notebook::read_bytes, settings, Broker, Reply};
use ff_core::{FfError, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
};

// Clearing history must wait for any earlier view save, including a save that follows a file copy.
static VIEWS: Mutex<()> = Mutex::new(());
const FILES: usize = 200;
/// Bytes for one file, and for all of them together.
const ONE: usize = 256 << 10;
const ALL: usize = 8 << 20;

#[derive(Serialize, Deserialize, Clone)]
struct Kept {
    path: PathBuf,
    data: Value,
    // Keep additions from other versions in the profile, never in the reply to the page.
    #[serde(flatten)]
    extra: Map<String, Value>,
}
fn at(config: &Path) -> PathBuf {
    config.join("spreadsheets.json")
}
fn damaged(config: &Path) -> PathBuf {
    config.join("spreadsheets-damaged.json")
}
fn list(config: &Path, changing: bool) -> Result<Vec<Kept>> {
    let path = at(config);
    match path.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e.into()),
        Ok(_) => {}
    }
    let (_, bytes) = read_bytes(&path, 2 * ALL)?;
    let invalid = || FfError::damaged("Check the saved spreadsheet views.");
    match serde_json::from_slice::<Vec<Kept>>(&bytes) {
        Ok(kept) if kept.len() <= FILES && kept.iter().all(|k| k.data.is_object()) => {
            let mut seen = std::collections::HashSet::new();
            if kept.iter().any(|k| !seen.insert(&k.path)) {
                return Err(invalid());
            }
            Ok(kept)
        }
        // Continue to allow fresh settings after a truncated write, but keep the original bytes first.
        Err(e) if changing && e.is_eof() => {
            let backup = damaged(config);
            if !backup.try_exists()? {
                settings::write_with(&backup, |f| Ok(f.write_all(&bytes)?))?;
            }
            if read_bytes(&backup, 2 * ALL)?.1 != bytes {
                return Err(invalid());
            }
            Ok(vec![])
        }
        _ => Err(invalid()),
    }
}
fn write(config: &Path, kept: &[Kept]) -> Result<()> {
    if kept.is_empty() {
        return remove(&at(config));
    }
    let bytes = serde_json::to_vec(kept).map_err(|_| FfError::invalid("settings"))?;
    if bytes.len() > 2 * ALL {
        return Err(FfError::invalid("Delete a saved spreadsheet view first."));
    }
    settings::write_with(&at(config), |f| Ok(f.write_all(&bytes)?))
}
pub(crate) fn remove(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}
pub(crate) fn clear(config: &Path) -> Result<()> {
    let _turn = VIEWS.lock().unwrap_or_else(|e| e.into_inner());
    let others = remove(&damaged(config));
    remove(&at(config)).and(others)
}
fn read(config: &Path, path: &Path) -> Value {
    let found = list(config, false)
        .unwrap_or_default()
        .into_iter()
        .find(|k| k.path == path);
    found.map_or(Value::Null, |k| k.data)
}
/// The file that was changed last comes last. The oldest ones go when there are too many.
fn save(config: &Path, path: &Path, data: &Value) -> Result<()> {
    let object = data.as_object().ok_or(FfError::PermissionDenied)?;
    let size = |v: &Value| v.to_string().len();
    if size(data) > ONE {
        return Err(FfError::invalid(
            "This file has as many views as this computer keeps. Delete one first.",
        ));
    }
    let mut kept = list(config, true)?;
    let mut extra = Map::new();
    if let Some(i) = kept.iter().position(|k| k.path == path) {
        extra = kept.remove(i).extra;
    }
    // A real Untitled.xlsx can be on a disconnected drive. Only forget temporary blank workbooks.
    kept.retain(|k| {
        !k.path.parent().and_then(Path::parent).is_some_and(|root| {
            super::draft::blank_key(root, &k.path).is_some() && matches!(k.path.try_exists(), Ok(false))
        })
    });
    if !object.is_empty() {
        kept.push(Kept {
            path: path.to_owned(),
            data: data.clone(),
            extra,
        });
    }
    let mut all: usize = kept.iter().map(|k| size(&k.data)).sum();
    let mut old = 0;
    for k in &kept[..kept.len().saturating_sub(1)] {
        if kept.len() - old <= FILES && all <= ALL {
            break;
        }
        all -= size(&k.data);
        old += 1;
    }
    kept.drain(..old);
    write(config, &kept)
}
impl Broker {
    pub(crate) fn sheet_kept(&self, handles: &[String], params: &Value) -> Result<Reply> {
        let [handle] = handles else {
            return Err(FfError::PermissionDenied);
        };
        let file = self.file(handle)?;
        if super::workbook_factor(&file.path).is_none() || file.copy {
            return Err(FfError::PermissionDenied);
        }
        let own = !file.path.starts_with(&self.scratch) || super::draft::blank_key(&self.scratch, &file.path).is_some();
        let _turn = VIEWS.lock().unwrap_or_else(|e| e.into_inner());
        let on = own && self.keep_note_recents();
        Ok(Reply::Json(match params["act"].as_str() {
            Some("read") if on => json!({"kept":true,"data":read(self.config(), &file.path)}),
            Some("read") => json!({"kept":false,"data":null}),
            Some("save") => {
                if on {
                    save(self.config(), &file.path, &params["data"])?;
                }
                json!(on)
            }
            _ => return Err(FfError::PermissionDenied),
        }))
    }
    /// A saved copy starts with what was set for its original. This never fails the copy itself.
    pub(super) fn sheet_kept_follow(&self, from: &Path, to: &Path) {
        let _turn = VIEWS.lock().unwrap_or_else(|e| e.into_inner());
        if from == to || !self.keep_note_recents() {
            return;
        }
        let data = read(self.config(), from);
        if data.is_object() {
            let _ = save(self.config(), to, &data);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_file_keeps_its_own_settings_and_an_empty_one_leaves_nothing() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (Path::new("/a.csv"), Path::new("/b.csv"));
        save(t.path(), a, &json!({"numbers":{"decimal":","}})).unwrap();
        save(t.path(), b, &json!({"views":{}})).unwrap();
        assert_eq!(read(t.path(), a)["numbers"]["decimal"], ",");
        assert_eq!(read(t.path(), Path::new("/c.csv")), Value::Null);
        save(t.path(), a, &json!({})).unwrap();
        assert_eq!(read(t.path(), a), Value::Null);
        save(t.path(), b, &json!({})).unwrap();
        assert!(!at(t.path()).exists());
        clear(t.path()).unwrap();
    }
    #[test]
    fn the_oldest_files_make_room_and_a_very_large_one_is_refused() {
        let t = tempfile::tempdir().unwrap();
        let name = |i: usize| PathBuf::from(format!("/{i}.csv"));
        for i in 0..FILES + 3 {
            save(t.path(), &name(i), &json!({"n":i})).unwrap();
        }
        assert_eq!(list(t.path(), false).unwrap().len(), FILES);
        assert_eq!(read(t.path(), &name(2)), Value::Null);
        assert_eq!(read(t.path(), &name(3))["n"], 3);
        let large = json!({"n":"x".repeat(ONE)});
        assert!(save(t.path(), &name(3), &large).is_err());
        assert_eq!(read(t.path(), &name(3))["n"], 3);
        let most = json!({"n":"x".repeat(ONE - 100)});
        for i in 0..40 {
            save(t.path(), &name(1000 + i), &most).unwrap();
        }
        assert!(fs::metadata(at(t.path())).unwrap().len() < ALL as u64 + 100_000);
        assert_eq!(read(t.path(), &name(1039)), most);
    }
    #[test]
    fn damaged_settings_do_not_stop_a_file_from_opening() {
        let t = tempfile::tempdir().unwrap();
        fs::write(at(t.path()), "[{").unwrap();
        assert_eq!(read(t.path(), Path::new("/a.csv")), Value::Null);
        save(t.path(), Path::new("/a.csv"), &json!({"n":1})).unwrap();
        assert_eq!(read(t.path(), Path::new("/a.csv"))["n"], 1);
        assert_eq!(fs::read_to_string(damaged(t.path())).unwrap(), "[{");
        // A second failure cannot overwrite either the first backup or the current record.
        fs::write(at(t.path()), "[{").unwrap();
        fs::write(damaged(t.path()), "older").unwrap();
        assert!(save(t.path(), Path::new("/a.csv"), &json!({"n":2})).is_err());
        assert_eq!(fs::read_to_string(at(t.path())).unwrap(), "[{");
        assert_eq!(fs::read_to_string(damaged(t.path())).unwrap(), "older");
        clear(t.path()).unwrap();
        assert!(!at(t.path()).exists() && !damaged(t.path()).exists());
    }

    #[test]
    fn an_older_view_profile_survives_a_number_change_and_an_offline_workbook() {
        let t = tempfile::tempdir().unwrap();
        let orders = t.path().join("orders.csv");
        let away = t.path().join("offline/Untitled.xlsx");
        let old = json!([
            {"path":orders, "data":{"views":{"Orders":[{"id":"a","name":"East","filters":[],"sort":[]}]}},
                "extraFromAnotherVersion":{"layout":1}},
            {"path":away,"data":{"numbers":{"decimal":","}}}
        ]);
        fs::write(at(t.path()), old.to_string()).unwrap();
        let mut data = read(t.path(), &orders);
        assert_eq!(data, old[0]["data"]);
        data["numbers"] = json!({"decimal":"."});
        save(t.path(), &orders, &data).unwrap();
        let disk: Value = serde_json::from_slice(&fs::read(at(t.path())).unwrap()).unwrap();
        assert_eq!(disk[0], old[1]);
        assert_eq!(disk[1]["extraFromAnotherVersion"], old[0]["extraFromAnotherVersion"]);
        assert_eq!(disk[1]["data"], data);
        assert_eq!(read(t.path(), &away), old[1]["data"]);
    }

    #[test]
    fn a_new_view_never_replaces_an_unrecognised_profile_or_ambiguous_rows() {
        let t = tempfile::tempdir().unwrap();
        for profile in [
            json!({"version":2,"workbooks":[]}),
            json!([{"path":"orders.csv","data":null}]),
            json!([{"path":"orders.csv","data":{}},{"path":"orders.csv","data":{}}]),
        ] {
            let bytes = profile.to_string();
            fs::write(at(t.path()), &bytes).unwrap();
            assert!(save(t.path(), Path::new("other.csv"), &json!({"numbers":{}})).is_err());
            assert_eq!(fs::read_to_string(at(t.path())).unwrap(), bytes);
            assert!(!damaged(t.path()).exists());
        }
    }

    #[test]
    fn one_eviction_can_satisfy_both_view_limits() {
        let t = tempfile::tempdir().unwrap();
        let data = json!({"views":"v".repeat(ALL / FILES - 32)});
        let profile: Vec<Value> = (0..FILES)
            .map(|i| json!({"path":format!("{i}.csv"),"data":data}))
            .collect();
        fs::write(at(t.path()), serde_json::to_vec(&profile).unwrap()).unwrap();
        save(t.path(), Path::new("last.csv"), &data).unwrap();
        let retained = list(t.path(), false).unwrap();
        assert_eq!(retained.len(), FILES);
        assert_eq!(retained[0].path, Path::new("1.csv"));
        assert_eq!(retained[FILES - 1].path, Path::new("last.csv"));
    }
}
