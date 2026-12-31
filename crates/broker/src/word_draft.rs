//! Recovery of a Word copy that was not saved yet. A draft belongs to one state of its file, so it is never offered
//! for a file that changed since. Beside them stand the templates and texts a person keeps for later, and the letters
//! that go into a folder one by one.
use crate::{
    settings,
    store::{keep_original, revision, to_json, Allowed, FileRef},
    Broker, Reply,
};
use ff_core::{
    protocol::{Answer, Ask, Input},
    recipe::Conflict,
    FfError, JobInput, OpenedFile, Result,
};
use ff_export::{Identity, Outcome};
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

/// Templates and reusable texts. A person saved each one, so neither recovery nor its settings remove them.
const SHELF: &str = "word-shelf.json";
const SHELF_SIZE: u64 = 24 << 20;
const SHELF_ITEMS: usize = 200;

fn shelf(config: &Path) -> Result<Vec<Value>> {
    let path = config.join(SHELF);
    match path.symlink_metadata() {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return Err(FfError::PermissionDenied),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e.into()),
    }
    // A shelf that cannot be read, or that a newer version wrote, is never written over.
    let mut data = settings::read_up_to::<Value>(&path, SHELF_SIZE)
        .ok_or_else(|| FfError::damaged("Your saved templates and texts could not be read. Nothing was changed."))?;
    if data["version"] != 1 {
        return Err(FfError::unsupported(
            "A newer version saved your templates and texts. Nothing was changed.",
        ));
    }
    match data["items"].take() {
        Value::Array(items) => Ok(items),
        _ => Err(FfError::damaged(
            "Your saved templates and texts could not be read. Nothing was changed.",
        )),
    }
}
fn shelf_request(config: &Path, params: &Value) -> Result<Value> {
    let mut items = shelf(config)?;
    let id = params["id"].as_str().unwrap_or_default();
    match params["act"].as_str() {
        Some("shelf") => return Ok(json!(items)),
        Some("keep") => {
            let (name, kind) = (params["name"].as_str().unwrap_or_default().trim(), &params["kind"]);
            let blocks = params["blocks"]
                .as_array()
                .filter(|b| !b.is_empty() && b.len() <= 10_000);
            if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
                return Err(FfError::invalid("Use a name with up to 80 characters."));
            }
            if !matches!(kind.as_str(), Some("template" | "text")) || blocks.is_none() {
                return Err(FfError::PermissionDenied);
            }
            let same =
                |v: &Value| v["kind"] == *kind && v["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name));
            let at = items.iter().position(same);
            if at.is_some() && params["replace"] != true {
                return Err(FfError::invalid(
                    "This name is taken. Choose another one, or replace the saved one.",
                ));
            }
            let item = json!({
                "id": at.map_or_else(|| json!(ff_jobs::id()), |i| items[i]["id"].clone()),
                "name": name, "kind": kind, "blocks": blocks,
            });
            match at {
                Some(i) => items[i] = item,
                None if items.len() >= SHELF_ITEMS => {
                    return Err(FfError::invalid("Remove a saved template or text first."));
                }
                None => items.push(item),
            }
        }
        Some("forget") => {
            let before = items.len();
            items.retain(|v| v["id"] != id);
            if items.len() == before {
                return Ok(json!(items));
            }
        }
        _ => return Err(FfError::PermissionDenied),
    }
    let bytes = serde_json::to_vec(&json!({"version": 1, "items": items})).map_err(|_| FfError::invalid("template"))?;
    if bytes.len() as u64 > SHELF_SIZE {
        return Err(FfError::invalid(
            "There is no room for this. Use smaller pictures, or remove a saved template or text.",
        ));
    }
    settings::write_with(&config.join(SHELF), |f| {
        use std::io::Write;
        Ok(f.write_all(&bytes)?)
    })?;
    Ok(json!(items))
}

/// Another letter in the folder with the number of this row, such as one whose name came from another column.
fn doubled(folder: &Path, name: &str) -> Result<Option<String>> {
    let (Some((number, _)), Some((_, ending))) = (name.split_once('-'), name.rsplit_once('.')) else {
        return Err(FfError::PermissionDenied);
    };
    for item in fs::read_dir(folder)? {
        let other = item?.file_name().to_string_lossy().into_owned();
        let same = other.split_once('-').is_some_and(|(n, _)| n == number)
            && other
                .rsplit_once('.')
                .is_some_and(|(_, e)| e.eq_ignore_ascii_case(ending));
        if same && other != name {
            return Ok(Some(other));
        }
    }
    Ok(None)
}

impl Broker {
    /// One letter for one person as a file in the chosen folder. A file that is there already stays as it is, so the
    /// same request can be made again after a failure or a restart. It counts only when it is the letter of this row,
    /// because another list can give the same name to somebody else.
    fn letter(&self, handles: &[String], params: &Value) -> Result<Value> {
        let folder = self.folder(params["grant"].as_str().unwrap_or_default())?;
        let mut ask = params["letter"].clone();
        let name = params["name"].as_str().unwrap_or_default().to_owned();
        let format = ask["format"].as_str().unwrap_or_default();
        if !matches!(handles.len(), 1 | 2)
            || !matches!(format, "docx" | "pdf")
            || ff_export::sanitise(&name) != name
            || !name.ends_with(&format!(".{format}"))
        {
            return Err(FfError::PermissionDenied);
        }
        ask["layout"] = json!("single");
        if let Some(other) = doubled(&folder, &name)? {
            return Err(FfError::invalid(format!(
                "The folder has “{other}” for this row. Choose another folder, or check that letter first."
            )));
        }
        let target = folder.join(&name);
        let there = match target.symlink_metadata() {
            Ok(meta) if meta.is_file() => Some(Identity::of(&target)?),
            Ok(_) => {
                return Ok(
                    json!({"state": "conflict", "problem": "Something else in the folder already has this name."}),
                )
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        ask["there"] = json!(there.is_some());
        let mut files: Vec<FileRef> = vec![];
        for handle in handles {
            files.push(self.source(&JobInput {
                handle: handle.clone(),
                revision: String::new(),
            })?);
        }
        let guards: Vec<(PathBuf, Identity)> = files.iter().map(|f| (f.path.clone(), f.identity.clone())).collect();
        let check = || guards.iter().try_for_each(|(path, file)| file.check(path));
        check()?;
        let staged = self.scratch.join(ff_jobs::id());
        let mut inputs: Vec<Input> = files.iter().map(Self::input).collect();
        if there.is_some() {
            let letter = Input {
                path: target.clone(),
                name: name.clone(),
                password: Default::default(),
            };
            inputs.insert(inputs.len() - 1, letter);
        }
        let made = self.compares.ask(
            None,
            Ask::RunTool {
                kind: "words.letters".into(),
                inputs,
                params: ask,
                out: Some(staged.clone()),
            },
        );
        let saved = (|| {
            let Answer::Tool(answer) = made?.0 else {
                return Err(FfError::WorkerCrashed);
            };
            check()?;
            // The name was reviewed on the page. Another one means that the list or the settings changed since.
            if answer["results"][0]["name"] != name.as_str() {
                return Err(FfError::InputChanged);
            }
            let raced = || FfError::invalid("A file with this name came or changed just now. Try this letter again.");
            if let Some(letter) = &there {
                letter.check(&target).map_err(|_| raced())?;
                let found = &answer["results"][0];
                return Ok(json!({"state": found["state"], "problem": found["problem"]}));
            }
            keep_original(&target, &guards)?;
            match ff_export::publish(&staged, &folder, &name, Conflict::Skip, &guards)? {
                Outcome::Saved(_) => Ok(json!({"state": "saved", "warnings": answer["warnings"]})),
                Outcome::Skipped => Err(raced()),
            }
        })();
        let _ = fs::remove_file(&staged);
        for f in files.iter().filter(|f| f.copy) {
            let _ = fs::remove_file(&f.path);
        }
        saved
    }

    /// Opens the copy that was just saved here, to read it back or to go on with its letters.
    fn saved_copy(&self, grant: &str) -> Result<OpenedFile> {
        let Allowed::File(path) = self.allowed(grant)? else {
            return Err(FfError::PermissionDenied);
        };
        let known = |e: &std::ffi::OsStr| ["docx", "zip"].iter().any(|k| e.eq_ignore_ascii_case(k));
        if !path.extension().is_some_and(known) {
            return Err(FfError::PermissionDenied);
        }
        self.add(vec![path])
            .pop()
            .filter(|f| f.error.is_none())
            .ok_or(FfError::InputChanged)
    }

    pub(crate) fn word_draft(&self, handles: &[String], params: &Value) -> Result<Reply> {
        match params["act"].as_str() {
            Some("letter") => return self.letter(handles, params).map(Reply::Json),
            Some("saved") if handles.is_empty() => {
                return self
                    .saved_copy(params["grant"].as_str().unwrap_or_default())
                    .and_then(to_json)
            }
            Some("shelf" | "keep" | "forget") => {
                if !handles.is_empty() {
                    return Err(FfError::PermissionDenied);
                }
                let _turn = self.word_drafts.lock().unwrap_or_else(|e| e.into_inner());
                return shelf_request(self.config(), params).map(Reply::Json);
            }
            _ => {}
        }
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_templates_stay_after_a_restart_and_a_damaged_shelf_is_never_written_over() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path();
        let keep = |name: &str, replace: bool| {
            let blocks = json!([{"text": name, "locked": false}]);
            shelf_request(
                config,
                &json!({"act":"keep","name":name,"kind":"template","blocks":blocks,"replace":replace}),
            )
        };
        keep("Offer", false).unwrap();
        assert!(keep("offer", false).is_err());
        assert_eq!(keep("offer", true).unwrap().as_array().unwrap().len(), 1);
        // Recovery is cleared on its own. What a person saved on purpose is not a part of it.
        prune(config, true).unwrap();
        let all = shelf_request(config, &json!({"act":"shelf"})).unwrap();
        assert_eq!(all[0]["name"], "offer");
        let gone = shelf_request(config, &json!({"act":"forget","id":all[0]["id"]})).unwrap();
        assert_eq!(gone, json!([]));
        for broken in ["{\"version\":2,\"items\":[]}", "not a shelf"] {
            fs::write(config.join(SHELF), broken).unwrap();
            assert!(shelf_request(config, &json!({"act":"shelf"})).is_err());
            assert!(keep("New", false).is_err());
            assert_eq!(fs::read_to_string(config.join(SHELF)).unwrap(), broken);
        }
    }

    #[test]
    fn a_folder_with_another_letter_for_the_same_row_is_noticed() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("0002-Bob.docx"), "x").unwrap();
        fs::write(dir.path().join("0002-notes.txt"), "x").unwrap();
        assert_eq!(doubled(dir.path(), "0002-Bob.docx").unwrap(), None);
        assert_eq!(
            doubled(dir.path(), "0002-Robert.docx").unwrap().unwrap(),
            "0002-Bob.docx"
        );
        assert_eq!(doubled(dir.path(), "0003-Ann.docx").unwrap(), None);
    }
}
