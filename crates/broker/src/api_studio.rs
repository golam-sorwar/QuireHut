use crate::{
    history::Visit,
    store::{to_json, Allowed},
    Broker, Command, Reply,
};
use ff_core::{recipe::Conflict, ApiProject};
use ff_core::{FfError, Result};
use serde::Deserialize;
use std::{
    collections::BTreeSet,
    fs::File,
    io::Read,
    path::Path,
    sync::{Mutex, MutexGuard},
};
use ts_rs::TS;

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(
    tag = "act",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
#[ts(export)]
pub enum ApiStudioAsk {
    Open {
        handle: String,
    },
    Save {
        grant: String,
        #[serde(default)]
        #[ts(optional)]
        copy: Option<bool>,
        project: ff_core::ApiProject,
    },
    Update {
        handle: String,
        project: ff_core::ApiProject,
    },
    CloseProject {
        handle: String,
    },
    Recover {},
    Draft {
        project: Option<ff_core::ApiProject>,
    },
    Start {
        port: u16,
        routes: Vec<ff_core::MockRoute>,
        samples: ff_core::SampleDefinition,
    },
    Stop {},
    Status {},
    Reset {},
    Send {
        request: Box<ff_core::ApiRequest>,
        #[serde(default)]
        #[ts(optional)]
        source: Option<crate::ApiHistorySource>,
        secrets: Vec<String>,
        #[serde(default)]
        #[ts(optional)]
        uploads: Option<Vec<crate::ApiUpload>>,
        #[serde(default)]
        #[ts(optional)]
        environment: Option<String>,
        #[serde(default)]
        #[ts(optional)]
        operation: Option<String>,
        #[serde(default)]
        #[ts(optional)]
        omit_session_cookies: Option<bool>,
    },
    Cancel {
        operation: String,
    },
    Preview {
        id: String,
        page: usize,
    },
    History {},
    ClearHistory {},
    /// Keeps one reply on this computer, only after a person chose it.
    KeepAnswer {
        answer: Box<crate::api_history::ApiAnswer>,
        // What must not reach the kept reply.
        secrets: Vec<String>,
    },
    KeptAnswers {},
    KeptAnswer {
        id: String,
    },
    DropAnswer {
        id: String,
    },
    Answer {
        id: String,
        offset: usize,
        limit: usize,
    },
    Forget {
        id: String,
    },
    Sheet {
        id: String,
        // What must not reach the sheet.
        secrets: Vec<String>,
    },
    Download {
        id: String,
        grant: String,
    },
    Cookies {
        environment: String,
    },
    DeleteCookie {
        environment: String,
        origin: String,
        path: String,
        name: String,
    },
}
impl Broker {
    pub(crate) fn api_studio(&self, ask: ApiStudioAsk) -> Result<Reply> {
        match ask {
            ApiStudioAsk::Open { handle } => {
                let file = self.file(&handle)?;
                file.identity.check(&file.path)?;
                let result = self.run(Command::RunTool {
                    kind: "api.project.open".into(),
                    handles: vec![handle.clone()],
                    params: serde_json::Value::Null,
                    save_grant: None,
                })?;
                file.identity.check(&file.path)?;
                let Reply::Json(project) = result else {
                    return Err(FfError::WorkerCrashed);
                };
                let mut project: ApiProject = serde_json::from_value(project).map_err(|_| FfError::WorkerCrashed)?;
                let upgraded = project.upgrade();
                if upgraded {
                    older().insert(handle.clone());
                } else {
                    older().remove(&handle);
                }
                self.history.add(std::slice::from_ref(&file.path), Visit::Opened);
                self.api_files
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(handle, (file.path, file.identity));
                let mut answer = serde_json::to_value(project).map_err(|_| FfError::WorkerCrashed)?;
                answer["upgraded"] = upgraded.into();
                Ok(Reply::Json(answer))
            }
            ApiStudioAsk::Save { grant, project, copy } => {
                let Allowed::File(to) = self.allowed(&grant)? else {
                    return Err(FfError::invalid("Choose a project file."));
                };
                let identity = save_project(&self.scratch, &to, for_storage(project)?)?;
                if copy == Some(true) {
                    return to_json(true);
                }
                let handle = ff_jobs::id();
                self.history.add(std::slice::from_ref(&to), Visit::Saved);
                let name = to.file_name().unwrap_or_default().to_string_lossy().into_owned();
                self.api_files
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(handle.clone(), (to, identity));
                to_json(serde_json::json!({"handle":handle,"name":name}))
            }
            ApiStudioAsk::Update { handle, project } => {
                let mut files = self.api_files.lock().unwrap_or_else(|e| e.into_inner());
                let (to, identity) = files
                    .get_mut(&handle)
                    .ok_or_else(|| FfError::invalid("Open this API project again or save a copy."))?;
                let project = for_storage(project)?;
                let earlier = older().contains(&handle);
                let result = (|| -> Result<_> {
                    let kept = earlier.then(|| keep_earlier(&self.scratch, to, identity)).transpose()?;
                    Ok((replace_project(&self.scratch, to, &project, Some(identity))?, kept))
                })();
                let (saved_as, kept) = match result {
                    Err(FfError::InputChanged) => return to_json(serde_json::json!({"changed":true})),
                    other => other?,
                };
                *identity = saved_as;
                older().remove(&handle);
                let saved = to.clone();
                drop(files);
                self.history.add(std::slice::from_ref(&saved), Visit::Saved);
                to_json(
                    serde_json::json!({"handle":handle,"name":saved.file_name().unwrap_or_default().to_string_lossy(),"earlier":kept}),
                )
            }
            ApiStudioAsk::CloseProject { handle } => {
                self.api_files.lock().unwrap_or_else(|e| e.into_inner()).remove(&handle);
                older().remove(&handle);
                to_json(true)
            }
            ApiStudioAsk::Recover {} => {
                let _guard = self.api_draft.lock().unwrap_or_else(|e| e.into_inner());
                if !self.keeps_unsaved() {
                    return to_json(None::<ApiProject>);
                }
                to_json(get_draft(&self.config().join(DRAFT))?)
            }
            ApiStudioAsk::Draft { project } => {
                let _guard = self.api_draft.lock().unwrap_or_else(|e| e.into_inner());
                let keep = self.keeps_unsaved();
                put_draft(&self.config().join(DRAFT), if keep { project } else { None })?;
                to_json(keep)
            }
            ApiStudioAsk::Send {
                request,
                source,
                secrets,
                uploads,
                environment,
                operation,
                omit_session_cookies,
            } => Ok(Reply::Json(self.send_local(
                (*request, source),
                secrets,
                uploads.as_deref().unwrap_or_default(),
                environment.as_deref().unwrap_or_default(),
                operation.as_deref().unwrap_or_default(),
                omit_session_cookies.unwrap_or_default(),
            )?)),
            ApiStudioAsk::Preview { id, page } => Ok(Reply::Json(self.api_preview(&id, page)?)),
            ApiStudioAsk::Cancel { operation } => to_json(self.api_transfer.cancel(&operation)),
            ApiStudioAsk::History {} => to_json(self.api_history.list()),
            ApiStudioAsk::ClearHistory {} => {
                self.api_history.clear()?;
                to_json(true)
            }
            ApiStudioAsk::KeepAnswer { answer, secrets } => to_json(self.api_history.keep_answer(*answer, &secrets)?),
            ApiStudioAsk::KeptAnswers {} => to_json(self.api_history.answers()?),
            ApiStudioAsk::KeptAnswer { id } => to_json(self.api_history.answer(&id)?),
            ApiStudioAsk::DropAnswer { id } => {
                self.api_history.drop_answer(&id)?;
                to_json(true)
            }
            ApiStudioAsk::Answer { id, offset, limit } => {
                Ok(Reply::Json(self.api_transfer.window(&id, offset, limit)?))
            }
            ApiStudioAsk::Sheet { id, secrets } => to_json(self.api_sheet(&id, &secrets)?),
            ApiStudioAsk::Download { id, grant } => {
                self.api_download(&id, &grant)?;
                to_json(true)
            }
            ApiStudioAsk::Forget { id } => {
                self.api_transfer.forget(&id);
                to_json(true)
            }
            ApiStudioAsk::Cookies { environment } => Ok(Reply::Json(self.api_transfer.cookies(&environment))),
            ApiStudioAsk::DeleteCookie {
                environment,
                origin,
                path,
                name,
            } => {
                self.api_transfer.delete(&environment, &origin, &path, &name);
                to_json(true)
            }
            ApiStudioAsk::Start { port, routes, samples } => {
                let mut server = self.mock.lock().unwrap_or_else(|e| e.into_inner());
                if server.is_some() {
                    return Err(FfError::invalid("Stop the server before changing its routes."));
                }
                let tables = if routes.iter().any(|r| r.table.is_some()) {
                    let Reply::Json(mut sample) = self.run(Command::RunTool {
                        kind: "api.sample".into(),
                        handles: vec![],
                        params: serde_json::json!({"definition":samples,"format":"json"}),
                        save_grant: None,
                    })?
                    else {
                        return Err(FfError::WorkerCrashed);
                    };
                    serde_json::from_value(sample["tables"].take())
                        .map_err(|_| FfError::invalid("Generate the sample tables first."))?
                } else {
                    vec![]
                };
                let mock = ff_mail::mock::Mock::start(port, routes, tables)?;
                let status = mock.status();
                *server = Some(mock);
                Ok(Reply::Json(status))
            }
            act => {
                let mut server = self.mock.lock().unwrap_or_else(|e| e.into_inner());
                if matches!(act, ApiStudioAsk::Stop {}) {
                    *server = None
                }
                if let Some(mock) = &*server {
                    if matches!(act, ApiStudioAsk::Reset {}) {
                        mock.reset()
                    }
                    Ok(Reply::Json(mock.status()))
                } else {
                    Ok(Reply::Json(serde_json::json!({"port":null,"activity":[]})))
                }
            }
        }
    }
}

/// Open projects whose file still has an older format. The first save keeps a copy of such a file.
static OLDER: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
fn older() -> MutexGuard<'static, BTreeSet<String>> {
    OLDER.lock().unwrap_or_else(|e| e.into_inner())
}

/// A secret field has no value in the storage type. Never persist a resolved request.
fn save_project(scratch: &Path, to: &Path, project: ApiProject) -> Result<ff_export::Identity> {
    replace_project(scratch, to, &project, None)
}

fn replace_project(
    scratch: &Path,
    to: &Path,
    project: &ApiProject,
    original: Option<&ff_export::Identity>,
) -> Result<ff_export::Identity> {
    if project.requests.is_empty() || project.environments.is_empty() {
        return Err(FfError::invalid("Keep at least one request and one environment."));
    }
    let bytes = serde_json::to_vec_pretty(&project).map_err(|_| FfError::invalid("Check the project fields."))?;
    if bytes.len() > 4 << 20 {
        return Err(FfError::invalid("Keep this API project within 4 MiB."));
    }
    let dir = to.parent().ok_or_else(|| FfError::invalid("Choose a folder."))?;
    let name = to
        .file_name()
        .and_then(|v| v.to_str())
        .ok_or_else(|| FfError::invalid("Choose a file name."))?;
    let staged = scratch.join(ff_jobs::id());
    std::fs::write(&staged, bytes)?;
    // publish verifies a sibling copy by reading it back, then rechecks the input
    // identity immediately before the atomic rename. The identity it gives back is
    // that of the copy, so an outside change right after the rename is not taken as ours.
    let result = match original {
        Some(id) => ff_export::publish_known(&staged, dir, name, Conflict::Replace, &[(to.to_owned(), id.clone())]),
        None => ff_export::publish_known(&staged, dir, name, Conflict::Ask, &[]),
    };
    let _ = std::fs::remove_file(staged);
    result?.1.ok_or(FfError::DestinationExists)
}

/// The name of the copy of an older file: `Orders (earlier version).api.json`. A number stands before the whole
/// ending, because only a name with that ending is a project.
fn earlier_name(name: &str, n: usize) -> String {
    let at = name
        .len()
        .checked_sub(".api.json".len())
        .filter(|&at| name.is_char_boundary(at) && name[at..].eq_ignore_ascii_case(".api.json"))
        .or_else(|| name.rfind('.').filter(|&at| at > 0))
        .unwrap_or(name.len());
    let number = if n > 1 { format!(" ({n})") } else { String::new() };
    format!("{} (earlier version){number}{}", &name[..at], &name[at..])
}

/// Puts the bytes of an older project beside it, before the file itself takes the new format.
fn keep_earlier(scratch: &Path, file: &Path, known: &ff_export::Identity) -> Result<String> {
    let dir = file.parent().ok_or_else(|| FfError::invalid("Choose a folder."))?;
    let name = file
        .file_name()
        .and_then(|v| v.to_str())
        .ok_or_else(|| FfError::invalid("Choose a file name."))?;
    let staged = scratch.join(ff_jobs::id());
    let result = (|| -> Result<_> {
        let source = File::open(file)?;
        // The name can lead to another file by now. Copy only the file that was opened.
        if ff_export::Identity::of_file(&source)? != *known {
            return Err(FfError::InputChanged);
        }
        let rights = source.metadata()?.permissions();
        std::io::copy(&mut source.take(4 << 20), &mut File::create(&staged)?)?;
        let sha = ff_export::sha256_file(&staged)?;
        let sources = [(file.to_owned(), known.clone())];
        for n in 1..100_000 {
            let wanted = earlier_name(name, n);
            let place = dir.join(&wanted);
            match ff_export::publish(&staged, dir, &wanted, Conflict::Ask, &sources) {
                Ok(_) => {
                    // A private project stays as private in its copy.
                    std::fs::set_permissions(&place, rights)?;
                    return Ok(wanted);
                }
                // A save that failed after its copy was made must not make another one.
                Err(FfError::DestinationExists) => {
                    if place.is_file() && ff_export::sha256_file(&place).is_ok_and(|there| there == sha) {
                        std::fs::set_permissions(&place, rights)?;
                        return Ok(wanted);
                    }
                }
                Err(e) => return Err(e),
            }
        }
        Err(FfError::DestinationExists)
    })();
    let _ = std::fs::remove_file(staged);
    result
}

pub(crate) const DRAFT: &str = "api-draft.json";
fn for_storage(mut project: ApiProject) -> Result<ApiProject> {
    project.check_storage()?;
    project.upgrade();
    Ok(project)
}

pub(crate) fn clear_draft(config: &Path) -> Result<()> {
    put_draft(&config.join(DRAFT), None)
}
fn put_draft(path: &Path, project: Option<ApiProject>) -> Result<()> {
    if let Some(project) = project {
        let project = for_storage(project)?;
        if serde_json::to_vec_pretty(&project).map_or(true, |bytes| bytes.len() > 4 << 20) {
            return Err(FfError::invalid("Keep this API project within 4 MiB."));
        }
        crate::settings::write(path, &project)
    } else {
        match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}

fn get_draft(path: &Path) -> Result<Option<ApiProject>> {
    if !path.try_exists()? {
        return Ok(None);
    }
    let mut project: ApiProject = crate::settings::read(path)
        .ok_or_else(|| FfError::invalid("Could not read the API recovery file. Open your saved project."))?;
    project.check_opening()?;
    project.upgrade();
    Ok(Some(project))
}

#[test]
fn the_project_file_contains_only_the_names_of_secret_fields() {
    let dir = tempfile::tempdir().unwrap();
    let destination = dir.path().join("Orders.json");
    let source = serde_json::json!({
        "name":"Orders",
        "environments":[{"name":"Local","variables":[{"kind":"secret","name":"token"}]}],
        "requests":[{"name":"All","address":"http://localhost:9001/orders","method":"GET","format":"text","body":"",
            "query":[],"headers":[{"kind":"secret","name":"Authorization"}]}],
        "samples":{"seed":7,"tables":[]},"routes":[]
    });
    let project: ApiProject = serde_json::from_value(source.clone()).unwrap();
    save_project(dir.path(), &destination, project.clone()).unwrap();
    assert!(matches!(
        save_project(dir.path(), &destination, project),
        Err(FfError::DestinationExists)
    ));
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(destination).unwrap()).unwrap();
    assert_eq!(saved, source);
    let mut invalid = saved;
    invalid["requests"][0]["headers"][0]["value"] = serde_json::json!("synthetic-only");
    assert!(
        serde_json::from_value::<ApiStudioAsk>(serde_json::json!({"act":"save","grant":"a","project":invalid}))
            .is_err()
    );
}
#[cfg(test)]
mod project_tests {
    use super::*;
    use ff_export::Identity;
    use serde_json::json;
    use std::fs;

    fn old() -> ApiProject {
        serde_json::from_value(
            json!({"name":"Orders","environments":[{"name":"Local","variables":[{"kind":"secret","name":"token"}]}],
     "requests":[{"name":"All","address":"http://localhost:9001/orders","method":"GET","body":"","format":"text",
       "query":[],"headers":[{"kind":"plain","name":"Authorization","value":"Bearer {{token}}"}]}],
     "samples":{"seed":7,"tables":[]},"routes":[]}),
        )
        .unwrap()
    }

    #[test]
    fn saves_upgrade_without_changing_the_open_file_and_never_clobber_other_edits() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Orders.json");
        let project = old();
        assert!(project.format.is_none());
        fs::write(&file, serde_json::to_vec(&project).unwrap()).unwrap();
        let first = Identity::of(&file).unwrap();
        let current = for_storage(project).unwrap();
        assert_eq!(current.format, Some(3));
        first.check(&file).unwrap();
        replace_project(dir.path(), &file, &current, Some(&first)).unwrap();
        let saved: ApiProject = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(saved, current);
        let next = Identity::of(&file).unwrap();
        fs::write(&file, "outside edits").unwrap();
        assert!(replace_project(dir.path(), &file, &current, Some(&next)).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"outside edits");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_change_right_after_a_save_is_not_taken_as_our_own() {
        let dir = tempfile::tempdir().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let file = dir.path().join("Orders.json");
        let mut project = for_storage(old()).unwrap();
        for round in 0..60 {
            fs::write(&file, "before").unwrap();
            let first = Identity::of(&file).unwrap();
            project.name = format!("Round {round}");
            let known = std::thread::scope(|s| {
                // Another program writes as soon as it sees the new file.
                let outside = s.spawn(|| {
                    while fs::read(&file).is_ok_and(|now| now == b"before") {}
                    fs::write(&file, "outside edits").unwrap();
                });
                let known = replace_project(scratch.path(), &file, &project, Some(&first)).unwrap();
                outside.join().unwrap();
                known
            });
            assert!(matches!(
                replace_project(scratch.path(), &file, &project, Some(&known)),
                Err(FfError::InputChanged)
            ));
            assert_eq!(fs::read(&file).unwrap(), b"outside edits");
        }
    }

    #[test]
    fn recovered_work_with_a_token_can_be_read_and_is_not_written_again() {
        let dir = tempfile::tempdir().unwrap();
        let draft = dir.path().join("draft.json");
        let mut project = old();
        project.requests[0].headers[0] = ff_core::ApiField::Plain {
            name: "X-Entry".into(),
            value: ["eyJhbGciOiJIUzI1NiJ9", "eyJzdWIiOiIxIn0", "c2ln"].join("."),
        };
        fs::write(&draft, serde_json::to_vec(&project).unwrap()).unwrap();
        let read = get_draft(&draft).unwrap().unwrap();
        assert_eq!(read.requests[0].headers, project.requests[0].headers);
        let error = put_draft(&draft, Some(read)).unwrap_err().to_string();
        assert!(error.contains("from request 1 and"), "{error}");
    }

    #[test]
    fn projects_and_recovery_only_keep_slots() {
        let dir = tempfile::tempdir().unwrap();
        let mut project = old();
        let draft = dir.path().join("draft.json");
        put_draft(&draft, Some(project.clone())).unwrap();
        assert_eq!(get_draft(&draft).unwrap().unwrap().format, Some(3));
        project.requests[0].headers[0] = ff_core::ApiField::Plain {
            name: "Authorization".into(),
            value: "Bearer synthetic-value".into(),
        };
        assert!(put_draft(&draft, Some(project)).is_err());
        assert!(!fs::read_to_string(&draft).unwrap().contains("synthetic-value"));
        put_draft(&draft, None).unwrap();
        assert_eq!(get_draft(&draft).unwrap(), None);
        let mut future = old();
        future.format = Some(4);
        assert!(for_storage(future).is_err());
    }

    #[test]
    fn an_older_file_is_copied_byte_for_byte_before_it_takes_the_new_format() {
        let dir = tempfile::tempdir().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let file = dir.path().join("Orders.api.json");
        // The spaces and the order of the fields are a person's own.
        let status = |value: &str| json!([{"kind":"status","field":"","value":value}]);
        let mut project = serde_json::to_value(old()).unwrap();
        project["format"] = json!(2);
        project["checks"] = json!([status("200"), status("404")]);
        let former = format!("  {project}\n\n");
        fs::write(&file, &former).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        }
        let known = Identity::of(&file).unwrap();
        let copy = dir.path().join("Orders (earlier version).api.json");
        // Another file with that name is never touched.
        fs::write(&copy, "mine").unwrap();
        let kept = keep_earlier(scratch.path(), &file, &known).unwrap();
        assert_eq!(kept, "Orders (earlier version) (2).api.json");
        // Trying again finds the copy that was made, and makes it private if that failed before.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir.path().join(&kept), fs::Permissions::from_mode(0o644)).unwrap();
        }
        assert_eq!(keep_earlier(scratch.path(), &file, &known).unwrap(), kept);
        assert_eq!(fs::read(&copy).unwrap(), b"mine");
        assert_eq!(fs::read_to_string(dir.path().join(&kept)).unwrap(), former);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&dir.path().join(&kept)), 0o600);
        }
        let current = for_storage(serde_json::from_value(project).unwrap()).unwrap();
        replace_project(scratch.path(), &file, &current, Some(&known)).unwrap();
        let saved: ApiProject = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(saved.requests[0].checks.as_ref().unwrap()[0].value, "200");
        assert_eq!(saved.checks.unwrap()[0][0].value, "404");
        // A file that changed outside is neither copied nor replaced.
        assert!(matches!(
            keep_earlier(scratch.path(), &file, &known),
            Err(FfError::InputChanged)
        ));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
        assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 0);
        assert_eq!(earlier_name("Orders.json", 1), "Orders (earlier version).json");
        assert_eq!(earlier_name("Orders", 1), "Orders (earlier version)");
    }
}
