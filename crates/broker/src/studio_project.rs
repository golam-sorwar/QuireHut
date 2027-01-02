//! Saved studio settings refer to a revision, never a path. Even a hostile project cannot
//! ask the broker to open a file. The person opens the original and chooses any placed images.
use crate::{
    recovery::work::{FILES, MOST},
    store::{revision, FileRef},
    Broker,
};
use ff_core::{recipe::Conflict, FfError, JobInput, Result};
use ff_export::{publish, Outcome};
use serde::{Deserialize, Serialize};
use std::{fs, io::Read, path::Path};

const LIMIT: u64 = 5 << 20;
const EXT: &str = "qhstudio";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    version: u8,
    studio: String,
    sources: Vec<String>,
    data: String,
}

fn invalid() -> FfError {
    FfError::invalid("choose a supported QuireHut project for this studio")
}

impl Project {
    fn check(&self, studio: &str) -> Result<()> {
        if self.version != 1
            || self.studio != studio
            || !matches!(studio, "image" | "audio" | "video")
            || self.sources.is_empty()
            || self.sources.len() > if studio == "image" { FILES + 1 } else { 1 }
            || self
                .sources
                .iter()
                .any(|r| r.len() != 16 || !r.bytes().all(|b| b.is_ascii_hexdigit()))
            || self.data.len() > MOST
            || !self.data.starts_with('{')
        {
            return Err(invalid());
        }
        Ok(())
    }

    fn read(path: &Path, studio: &str) -> Result<Self> {
        if !path.symlink_metadata()?.is_file() || path.extension().and_then(|s| s.to_str()) != Some(EXT) {
            return Err(invalid());
        }
        let mut bytes = Vec::new();
        fs::File::open(path)?.take(LIMIT + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > LIMIT {
            return Err(invalid());
        }
        let p: Self = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        p.check(studio)?;
        Ok(p)
    }
}

impl Broker {
    fn project_file(&self, source: &JobInput) -> Result<FileRef> {
        let file = self.file(&source.handle)?;
        if file.copy || !file.password.0.is_empty() || self.scratches().iter().any(|dir| file.path.starts_with(dir)) {
            return Err(FfError::invalid(
                "save a permanent copy of the source and open it first",
            ));
        }
        file.identity.check(&file.path)?;
        if revision(&file.identity) != source.revision {
            return Err(FfError::InputChanged);
        }
        Ok(file)
    }

    pub(crate) fn save_studio(
        &self,
        studio: String,
        source: JobInput,
        extras: Vec<String>,
        data: String,
    ) -> Result<bool> {
        if extras.len() > FILES {
            return Err(invalid());
        }
        let mut files = vec![self.project_file(&source)?];
        for handle in extras {
            let revision = revision(&self.file(&handle)?.identity);
            files.push(self.project_file(&JobInput { handle, revision })?);
        }
        let project = Project {
            version: 1,
            studio,
            sources: files.iter().map(|f| revision(&f.identity)).collect(),
            data,
        };
        project.check(&project.studio)?;
        let bytes = serde_json::to_vec(&project).map_err(|_| invalid())?;
        if bytes.len() as u64 > LIMIT {
            return Err(invalid());
        }
        let Some(to) = self.shell.pick_save(&format!("{}.{EXT}", project.studio)) else {
            return Ok(false);
        };
        if to.extension().and_then(|s| s.to_str()) != Some(EXT) {
            return Err(FfError::invalid("use a new name ending in .qhstudio"));
        }
        let dir = to.parent().ok_or_else(invalid)?;
        let name = to.file_name().and_then(|s| s.to_str()).ok_or_else(invalid)?;
        let guards = files.into_iter().map(|f| (f.path, f.identity)).collect::<Vec<_>>();
        let staged = self.scratch.join(ff_jobs::id());
        let result = (|| {
            use std::io::Write;
            let mut out = fs::File::create_new(&staged)?;
            out.write_all(&bytes)?;
            out.sync_all()?;
            drop(out);
            publish(&staged, dir, name, Conflict::Ask, &guards)
        })();
        let _ = fs::remove_file(staged);
        Ok(matches!(result?, Outcome::Saved(_)))
    }

    pub(crate) fn load_studio(&self, studio: &str, source: &JobInput) -> Result<Option<(String, Vec<String>)>> {
        let Some(path) = self.shell.pick_files(false, &[EXT]).into_iter().next() else {
            return Ok(None);
        };
        let p = Project::read(&path, studio)?;
        self.project_file(source)?;
        if p.sources[0] != source.revision {
            return Err(FfError::InputChanged);
        }
        Ok(Some((p.data, p.sources.into_iter().skip(1).collect())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_known_projects_for_this_studio_can_open() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.qhstudio");
        let mut project = Project {
            version: 1,
            studio: "image".into(),
            sources: vec!["0123456789abcdef".into()],
            data: "{}".into(),
        };
        fs::write(&path, serde_json::to_vec(&project).unwrap()).unwrap();
        assert_eq!(Project::read(&path, "image").unwrap().data, "{}");
        assert!(Project::read(&path, "video").is_err());
        project.version = 2;
        assert!(project.check("image").is_err());
        project.version = 1;
        project.sources.push("../other".into());
        assert!(project.check("image").is_err());
        fs::write(&path, vec![0; LIMIT as usize + 1]).unwrap();
        assert!(Project::read(&path, "image").is_err());
    }
}
