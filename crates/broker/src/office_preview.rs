//! Private, read-only Office pages backed by a normal viewer session.
use crate::{
    store::{to_json, Allowed, FileRef},
    Broker, Command, Reply, Visit,
};
use ff_core::{FfError, Inspection, JobState, OfficePreview, Operation, Result, Secret, Warning};
use ff_export::Identity;
use ff_jobs::{id, Item, Target};
use serde::Deserialize;
use std::{fs, path::Path, time::Duration};
use ts_rs::TS;

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(
    tag = "act",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
#[ts(export)]
pub enum OfficePreviewAsk {
    Open { handle: String },
    Cancel { handle: String },
    Copy { session: String, grant: String },
}
impl Broker {
    pub(crate) fn office_preview(&self, ask: OfficePreviewAsk) -> Result<Reply> {
        match ask {
            OfficePreviewAsk::Copy { session, grant } => {
                if !self.lock().preview_sources.contains_key(&session) {
                    return Err(FfError::invalid("Open a document preview first."));
                }
                let Allowed::File(to) = self.allowed(&grant)? else {
                    return Err(FfError::invalid("Choose a PDF file name."));
                };
                self.run(Command::SaveSession {
                    session,
                    grant,
                    replace_original: false,
                })?;
                to_json(self.add(vec![to]).pop().ok_or(FfError::InputChanged)?)
            }
            OfficePreviewAsk::Cancel { handle } => {
                let job = self.lock().office_jobs.remove(&handle);
                if let Some(job) = job {
                    let _ = self.queue.cancel(&job, None);
                    return to_json(true);
                }
                to_json(false)
            }
            OfficePreviewAsk::Open { handle } => self.read_office(handle),
        }
    }

    fn read_office(&self, handle: String) -> Result<Reply> {
        let file = self.file(&handle)?;
        file.identity.check(&file.path)?;
        let kind = file
            .name
            .rsplit_once('.')
            .map(|(_, e)| e.to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(
            kind.as_str(),
            "docx" | "odt" | "rtf" | "pptx" | "ods" | "txt" | "html" | "htm" | "doc" | "ppt" | "odp" | "xls"
        ) {
            return Err(FfError::invalid("Choose a supported document or presentation."));
        }
        let item = Item {
            name: file.name.clone(),
            inputs: vec![Self::input(&file)],
            guards: vec![(file.path.clone(), file.identity.clone())],
            steps: vec![Operation::OfficeToPdf {
                office: Default::default(),
            }],
            pattern: String::new(),
            target: Target::Draft,
            private: vec![],
            number: None,
        };
        // A preview is disposable. It uses the same worker and limits as an export, without a batch recovery record.
        let job = {
            let mut state = self.lock();
            if state.office_jobs.contains_key(&handle) {
                return Err(FfError::invalid("This document is already opening."));
            }
            let job = self.queue.submit(vec![item])?;
            state.office_jobs.insert(handle.clone(), job.clone());
            job
        };
        let path = self.scratch.join(format!("{}.pdf", id()));
        let staged = self.wait_for_preview(&job, &path);
        self.queue.forget(&job);
        let opened = (|| {
            let warnings = staged?;
            file.identity.check(&file.path)?;
            let pdf = FileRef {
                identity: Identity::of(&path)?,
                path: path.clone(),
                name: format!(
                    "{}.pdf",
                    file.name.rsplit_once('.').map_or("Document", |(stem, _)| stem)
                ),
                password: Secret::default(),
                copy: false,
                from: None,
            };
            let (session, answer) = self.open_file(pdf, vec![], 0, 0)?;
            Ok((session, answer, warnings))
        })();
        let wanted = {
            let mut state = self.lock();
            let wanted = state.office_jobs.get(&handle) == Some(&job);
            if wanted {
                state.office_jobs.remove(&handle);
            }
            if let Ok((session, _, _)) = &opened {
                state.preview_sources.insert(session.clone(), file.clone());
            }
            wanted
        };
        let (session, answer, warnings) = opened.map_err(|error| {
            let _ = fs::remove_file(&path);
            if wanted {
                error
            } else {
                FfError::Cancelled
            }
        })?;
        let result = (|| {
            if !wanted {
                return Err(FfError::Cancelled);
            }
            let mut shown = self.session_info(&session, answer)?;
            if !matches!(shown.info, Inspection::Pdf(_)) {
                return Err(FfError::WorkerCrashed);
            }
            shown.name = file.name.clone();
            self.history.add(&[file.path], Visit::Opened);
            to_json(OfficePreview {
                session: shown,
                name: file.name,
                kind,
                warnings,
            })
        })();
        if result.is_err() {
            let _ = self.run(Command::Close { session });
        }
        result
    }

    fn wait_for_preview(&self, job: &str, path: &Path) -> Result<Vec<Warning>> {
        loop {
            let state = self.queue.snapshot(job)?;
            if state.state.finished() {
                let item = state.items.into_iter().next().ok_or(FfError::WorkerCrashed)?;
                if let Some(error) = item.error {
                    return Err(error);
                }
                if state.state == JobState::Cancelled {
                    return Err(FfError::Cancelled);
                }
                let draft = item
                    .outputs
                    .first()
                    .and_then(|o| self.queue.output(&o.handle))
                    .filter(|o| !o.saved)
                    .ok_or(FfError::WorkerCrashed)?;
                // The queue may be using a different drive. Take ownership before releasing its result.
                if fs::copy(&draft.path, path)? != draft.facts.bytes {
                    return Err(FfError::WorkerCrashed);
                }
                return Ok(draft.facts.warnings);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
