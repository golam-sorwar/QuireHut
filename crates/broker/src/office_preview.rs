//! Private, read-only Office pages backed by a normal viewer session.
use crate::{
    store::{keep_original, to_json, Allowed, FileRef},
    Broker, Command, Reply, Visit,
};
use ff_core::{
    recipe::Conflict, FfError, Inspection, JobInput, JobState, OfficePreview, Operation, RenameRule, Result, Secret,
    Warning,
};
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
    Open {
        handle: String,
    },
    Cancel {
        handle: String,
    },
    Copy {
        session: String,
        grant: String,
    },
    Text {
        session: String,
        grant: String,
        markdown: bool,
    },
    Rename {
        handle: String,
        name: String,
    },
    Duplicate {
        handle: String,
        grant: String,
    },
}
fn office_kind(name: &str) -> Result<String> {
    let kind = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(
        kind.as_str(),
        "docx" | "odt" | "rtf" | "pptx" | "ods" | "txt" | "html" | "htm" | "doc" | "ppt" | "odp" | "xls"
    ) {
        return Err(FfError::invalid("Choose a supported document or presentation."));
    }
    Ok(kind)
}

fn same_kind(file: &FileRef, name: &str) -> bool {
    let Some((stem, extension)) = name.rsplit_once('.') else {
        return false;
    };
    !stem.trim().is_empty() && office_kind(&file.name).is_ok_and(|kind| extension.eq_ignore_ascii_case(&kind))
}

impl Broker {
    pub(crate) fn office_preview(&self, ask: OfficePreviewAsk) -> Result<Reply> {
        match ask {
            OfficePreviewAsk::Text {
                session,
                grant,
                markdown,
            } => self.export_text(session, &grant, markdown),
            OfficePreviewAsk::Rename { handle, name } => self.rename_document(handle, name),
            OfficePreviewAsk::Duplicate { handle, grant } => self.duplicate_document(&handle, &grant),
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

    fn rename_document(&self, handle: String, name: String) -> Result<Reply> {
        let file = self.file(&handle)?;
        file.identity.check(&file.path)?;
        if file.copy
            || name == file.name
            || !same_kind(&file, &name)
            || name.contains(['/', '\\'])
            || name.trim() != name
        {
            return Err(FfError::invalid(
                "Choose a different file name and keep the original extension.",
            ));
        }
        let paths = std::slice::from_ref(&file.path);
        let rules = [RenameRule::Mapping {
            pairs: [(file.name.clone(), name.clone())].into(),
        }];
        // The transactional rename keeps its recovery record local. Never send the path manifest to the screen.
        self.noting_rename(paths, || {
            file.identity.check(&file.path)?;
            ff_export::rename::apply(paths, &rules).map(|_| ())
        })?;
        let path = file.path.with_file_name(&name);
        file.identity.check(&path)?;
        let mut handles = vec![];
        {
            let mut state = self.lock();
            let update = |other: &mut FileRef| {
                if other.path != file.path || other.identity != file.identity {
                    return false;
                }
                other.name = name.clone();
                other.path = path.clone();
                true
            };
            for (id, other) in state.files.iter_mut() {
                if update(other) {
                    handles.push(id.clone());
                }
            }
            for other in state.preview_sources.values_mut() {
                update(other);
            }
        }
        self.history.renamed(&[(&file.path, &path)]);
        self.reading.apply_renames([(file.path.as_path(), path.as_path())]);
        to_json(serde_json::json!({"handles":handles,"name":name}))
    }

    fn duplicate_document(&self, handle: &str, grant: &str) -> Result<Reply> {
        let file = self.file(handle)?;
        file.identity.check(&file.path)?;
        let Allowed::File(to) = self.allowed(grant)? else {
            return Err(FfError::invalid("Choose a file name."));
        };
        let name = to
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| same_kind(&file, n))
            .ok_or_else(|| FfError::invalid("Keep the original file extension."))?;
        let guards = [(file.path.clone(), file.identity)];
        keep_original(&to, &guards)?;
        ff_export::publish(
            &file.path,
            to.parent().unwrap_or(Path::new(".")),
            name,
            Conflict::Ask,
            &guards,
        )?;
        self.history.add(std::slice::from_ref(&to), Visit::Saved);
        to_json(self.add(vec![to]).pop().ok_or(FfError::InputChanged)?)
    }

    fn export_text(&self, session: String, grant: &str, markdown: bool) -> Result<Reply> {
        let source = self
            .lock()
            .preview_sources
            .get(&session)
            .cloned()
            .ok_or_else(|| FfError::invalid("Open a document preview first."))?;
        let Allowed::File(to) = self.allowed(grant)? else {
            return Err(FfError::invalid("Choose a text file name."));
        };
        let preview = self.source(&JobInput {
            handle: session,
            revision: String::new(),
        })?;
        let guards = vec![
            (source.path, source.identity),
            (preview.path.clone(), preview.identity.clone()),
        ];
        keep_original(&to, &guards)?;
        let ext = if markdown { "md" } else { "txt" };
        if !to.extension().is_some_and(|s| s.eq_ignore_ascii_case(ext)) {
            return Err(FfError::invalid(format!("Choose a file ending in .{ext}.")));
        }
        // Closing the reader deletes its PDF. Give this job a separate private input
        // that is released by forgetJob even if the reader closes during export.
        let path = self.scratch.join(format!("{}.pdf", id()));
        let job = (|| {
            if fs::copy(&preview.path, &path)? != preview.identity.len {
                return Err(FfError::InputChanged);
            }
            preview.identity.check(&preview.path)?;
            let step = if markdown {
                Operation::PdfToMarkdown { pictures: false }
            } else {
                Operation::PdfToText {}
            };
            let mut input = Self::input(&preview);
            input.path = path.clone();
            self.queue.submit(vec![Item {
                name: source.name,
                inputs: vec![input],
                guards: vec![guards[0].clone(), (path.clone(), Identity::of(&path)?)],
                steps: vec![step],
                pattern: String::new(),
                target: Target::File(to),
                private: vec![path.clone()],
                resumed_number: None,
            }])
        })();
        if job.is_err() {
            let _ = fs::remove_file(path);
        }
        to_json(job?)
    }

    fn read_office(&self, handle: String) -> Result<Reply> {
        let file = self.file(&handle)?;
        file.identity.check(&file.path)?;
        let kind = office_kind(&file.name)?;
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
            resumed_number: None,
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
