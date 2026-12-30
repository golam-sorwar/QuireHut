//! New pictures of a spreadsheet that is not saved yet. The recovery copy only names them, and their bytes lie beside
//! it. A picture goes when no recovery copy names it any more.
use crate::{notebook::read_bytes, settings, Broker};
use ff_core::{
    protocol::{Answer, Ask, Input},
    FfError, Result,
};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

const MOST: usize = 1000;
const BYTES: u64 = 8 << 20;

/// The name is made from the bytes. It comes from the page and becomes the name of a file, so nothing else may be in it.
fn is_name(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}
fn collect(v: &Value, out: &mut BTreeSet<String>) -> Result<()> {
    match v {
        Value::Array(list) => list.iter().try_for_each(|v| collect(v, out)),
        Value::Object(map) => {
            if map.get("op").is_some_and(|op| op == "picture") {
                if let Some(id) = map.get("source").and_then(Value::as_str) {
                    if !is_name(id) || out.len() >= MOST {
                        return Err(FfError::PermissionDenied);
                    }
                    out.insert(id.to_owned());
                }
            }
            map.values().try_for_each(|v| collect(v, out))
        }
        _ => Ok(()),
    }
}
fn names(steps: &Value) -> Result<BTreeSet<String>> {
    let mut out = BTreeSet::new();
    collect(steps, &mut out)?;
    Ok(out)
}
fn place(config: &Path, id: &str) -> PathBuf {
    config.join("sheet-drafts").join(format!("picture-{id}"))
}
fn there(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.is_file())
}
/// Removes the pictures that none of these recovery copies names. One that can't be read keeps all of them.
pub(super) fn prune(config: &Path, drafts: &[PathBuf]) -> Result<()> {
    let entries = match fs::read_dir(config.join("sheet-drafts")) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    let mut loose = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let id = name
            .to_str()
            .and_then(|n| n.strip_prefix("picture-"))
            .filter(|n| is_name(n));
        if let Some(id) = id {
            if entry.file_type()?.is_file() {
                loose.push((id.to_owned(), entry.path()));
            }
        }
    }
    for draft in drafts {
        if loose.is_empty() {
            return Ok(());
        }
        // An older writer may have escaped the name. A truncated but valid UTF-8 file proves nothing.
        let Ok((_, bytes)) = read_bytes(draft, super::draft::MAX_BYTES) else {
            return Ok(());
        };
        let Ok(record) = serde_json::from_slice::<Value>(&bytes) else {
            return Ok(());
        };
        if !record.is_array() && !super::draft::known(&record) {
            return Ok(());
        }
        let text = record.to_string();
        loose.retain(|(id, _)| !text.contains(id.as_str()));
    }
    for (_, path) in loose {
        fs::remove_file(path)?;
    }
    Ok(())
}
/// The pictures that these changes name and that are here.
pub(crate) fn kept(config: &Path, steps: &Value) -> Result<Vec<Input>> {
    let all = names(steps)?.into_iter().map(|id| (place(config, &id), id));
    let own = all.filter(|(path, _)| there(path));
    Ok(own
        .map(|(path, name)| Input {
            path,
            name,
            ..Default::default()
        })
        .collect())
}
impl Broker {
    /// Lets the worker of this workbook write each new picture that has no copy yet. Gives back what has to be put
    /// beside the recovery copy.
    pub(super) fn pictures_to_keep(&self, handle: &str, steps: &Value) -> Result<Vec<(String, Vec<u8>)>> {
        let mut out = Vec::new();
        for id in names(steps)? {
            if there(&place(self.config(), &id)) {
                continue;
            }
            let file = self.file(handle)?;
            let worker = self.table_worker(handle, &file, false)?;
            let staged = self.scratch.join(ff_jobs::id());
            let ask = Ask::RunTool {
                kind: "table.picture".into(),
                inputs: vec![Self::input(&file)],
                params: json!({ "keep": id }),
                out: Some(staged.clone()),
            };
            let written = worker.ask(None, ask).and_then(|(answer, _)| {
                let small = staged.metadata()?.len() <= BYTES;
                if !matches!(answer, Answer::Tool(_)) || !small {
                    return Err(FfError::WorkerCrashed);
                }
                Ok(fs::read(&staged)?)
            });
            let _ = fs::remove_file(&staged);
            out.push((id, written?));
        }
        Ok(out)
    }
}
pub(super) fn keep(config: &Path, pictures: &[(String, Vec<u8>)]) -> Result<()> {
    for (id, bytes) in pictures {
        settings::write_with(&place(config, id), |f| {
            use std::io::Write;
            f.write_all(bytes)?;
            Ok(())
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_picture_stays_as_long_as_a_recovery_copy_names_it() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = ("a".repeat(32), "b".repeat(32));
        keep(t.path(), &[(a.clone(), vec![1]), (b.clone(), vec![2])]).unwrap();
        let steps = json!([{"op":"book","stages":[[{"steps":[{"op":"picture","id":1,"source":a}]}]],"sheets":[]}]);
        let draft = t.path().join("sheet-drafts/sheet-0000000000000000.json");
        fs::write(&draft, steps.to_string()).unwrap();
        let drafts = std::slice::from_ref(&draft);
        prune(t.path(), drafts).unwrap();
        let found = kept(t.path(), &steps).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].name.as_str(), fs::read(&found[0].path).unwrap()),
            (a.as_str(), vec![1])
        );
        assert!(!place(t.path(), &b).exists());
        prune(t.path(), &[]).unwrap();
        assert!(kept(t.path(), &steps).unwrap().is_empty());
        assert!(draft.exists());
    }
    #[test]
    fn old_escaped_picture_names_and_truncated_drafts_survive_pruning() {
        let t = tempfile::tempdir().unwrap();
        let id = "a".repeat(32);
        let other = "f".repeat(32);
        keep(t.path(), &[(id.clone(), vec![1]), (other.clone(), vec![2])]).unwrap();
        let draft = t.path().join("sheet-drafts/sheet-0000000000000000.json");
        let drafts = std::slice::from_ref(&draft);
        let old = json!({"edits":[],"steps":[{"op":"picture","source":id}]}).to_string();
        fs::write(&draft, &old[..old.len() / 2]).unwrap();
        prune(t.path(), drafts).unwrap();
        assert!(place(t.path(), &id).exists() && place(t.path(), &other).exists());
        fs::write(&draft, r#"{"edits":[],"version":2}"#).unwrap();
        prune(t.path(), drafts).unwrap();
        assert!(place(t.path(), &id).exists() && place(t.path(), &other).exists());
        fs::write(&draft, old.replace(&id, &"\\u0061".repeat(32))).unwrap();
        prune(t.path(), drafts).unwrap();
        assert_eq!(fs::read(place(t.path(), &id)).unwrap(), [1]);
        assert!(!place(t.path(), &other).exists());
    }
    #[test]
    fn a_name_can_not_lead_to_another_file() {
        let t = tempfile::tempdir().unwrap();
        for name in ["../../settings.json", "", "A".repeat(32).as_str(), "a/b"] {
            let steps = json!([{"op":"picture","id":1,"source":name}]);
            assert!(kept(t.path(), &steps).is_err(), "{name}");
        }
        // Other changes can have a field of this name.
        assert!(kept(t.path(), &json!([{"op":"note","source":"../x"}]))
            .unwrap()
            .is_empty());
    }
}
