//! What a person set for one spreadsheet on this computer: filter views that the file can't hold, and how numbers are
//! typed and shown. It belongs to the place of the file and never goes into it.
use crate::{settings, Broker, Reply};
use ff_core::{FfError, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

const FILES: usize = 200;
/// Bytes for one file, and for all of them together.
const ONE: usize = 256 << 10;
const ALL: usize = 8 << 20;

#[derive(Serialize, Deserialize, Clone)]
struct Kept {
    path: PathBuf,
    data: Value,
}
fn at(config: &Path) -> PathBuf {
    config.join("spreadsheets.json")
}
/// Damaged settings are as good as none. They are written again with the next change.
fn list(config: &Path) -> Vec<Kept> {
    settings::read_up_to(&at(config), 2 * ALL as u64).unwrap_or_default()
}
fn write(config: &Path, kept: &[Kept]) -> Result<()> {
    if kept.is_empty() {
        return clear(config);
    }
    let bytes = serde_json::to_vec(kept).map_err(|_| FfError::invalid("settings"))?;
    settings::write_with(&at(config), |f| Ok(f.write_all(&bytes)?))
}
pub(crate) fn clear(config: &Path) -> Result<()> {
    match fs::remove_file(at(config)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}
fn read(config: &Path, path: &Path) -> Value {
    let found = list(config).into_iter().find(|k| k.path == path);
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
    let mut kept = list(config);
    // A new spreadsheet that was never saved is gone after its session.
    kept.retain(|k| k.path != path && (!k.path.ends_with("Untitled.xlsx") || k.path.exists()));
    if !object.is_empty() {
        kept.push(Kept {
            path: path.to_owned(),
            data: data.clone(),
        });
    }
    let mut all: usize = kept.iter().map(|k| size(&k.data)).sum();
    let mut old = kept.len().saturating_sub(FILES);
    for k in &kept[..kept.len().saturating_sub(1)] {
        if all <= ALL {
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
        let on = own && self.keep_note_recents();
        let _turn = self.api_draft.lock().unwrap_or_else(|e| e.into_inner());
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
        if from == to || !self.keep_note_recents() {
            return;
        }
        let _turn = self.api_draft.lock().unwrap_or_else(|e| e.into_inner());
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
        assert_eq!(list(t.path()).len(), FILES);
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
    }
}
