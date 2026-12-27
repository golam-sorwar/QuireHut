use crate::{
    store::{to_json, Allowed},
    Broker, Command, Reply,
};
use ff_core::{recipe::Conflict, ApiProject};
use ff_core::{FfError, Result};
use serde::Deserialize;
use std::path::Path;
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
        project: ff_core::ApiProject,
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
        request: ff_core::ApiRequest,
        secrets: Vec<String>,
    },
}
impl Broker {
    pub(crate) fn api_studio(&self, ask: ApiStudioAsk) -> Result<Reply> {
        match ask {
            ApiStudioAsk::Open { handle } => self.run(Command::RunTool {
                kind: "api.project.open".into(),
                handles: vec![handle],
                params: serde_json::Value::Null,
                save_grant: None,
            }),
            ApiStudioAsk::Save { grant, project } => {
                let Allowed::File(to) = self.allowed(&grant)? else {
                    return Err(FfError::invalid("Choose a project file."));
                };
                save_project(&self.scratch, &to, project)?;
                to_json(true)
            }
            ApiStudioAsk::Send { request, secrets } => {
                let port = self
                    .mock
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_ref()
                    .map(ff_mail::mock::Mock::port);
                Ok(Reply::Json(ff_mail::local_client::send(request, &secrets, port)?))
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

/// A secret field has no value in the storage type. Never persist a resolved request.
fn save_project(scratch: &Path, to: &Path, project: ApiProject) -> Result<()> {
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
    let result = ff_export::publish(&staged, dir, name, Conflict::Ask, &[]);
    let _ = std::fs::remove_file(staged);
    result.map(|_| ())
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
