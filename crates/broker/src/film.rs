use crate::Broker;
use ff_core::film::{Film, FilmFile, FilmProject, VERSION};
use ff_core::FfError;
use ff_core::Result;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

const PRIVATE: &str = "film-project.json";

#[derive(Debug, Clone, PartialEq)]
pub struct OpenedFilmProject {
    pub project: FilmProject,
    pub files: Vec<Option<PathBuf>>,
    pub missing: Vec<String>,
}

fn digest(path: &Path) -> Result<String> {
    let mut f = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 16 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let bytes: [u8; 32] = hasher.finalize().into();
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

pub fn build_project(film: &Film, sources: &[PathBuf]) -> Result<FilmProject> {
    let mut files = Vec::with_capacity(sources.len());
    for p in sources {
        files.push(FilmFile {
            name: file_name(p),
            digest: digest(p)?,
        });
    }
    Ok(FilmProject {
        version: film.version,
        film: film.clone(),
        files,
    })
}

pub fn write_project(path: &Path, project: &FilmProject) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    // Refuse to replace a project that belongs to a newer version.
    if path.exists() {
        if let Ok(old) = read_project(path) {
            if old.version > VERSION {
                return Err(FfError::unsupported(format!(
                    "film version {} is not supported",
                    old.version
                )));
            }
        }
    }
    let text = serde_json::to_string_pretty(project).map_err(|_| FfError::invalid("film project"))?;
    let tmp = path.with_extension("quirefilm.tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

pub fn read_project(path: &Path) -> Result<FilmProject> {
    let text = fs::read_to_string(path)?;
    let project: FilmProject =
        serde_json::from_str(&text).map_err(|e| FfError::unsupported(format!("film project: {e}")))?;
    if project.version == 0 || project.version > VERSION {
        return Err(FfError::unsupported(format!(
            "film version {} is not supported",
            project.version
        )));
    }
    project.film.check()?;
    Ok(project)
}

pub fn resolve_files(project: &FilmProject, near: &Path) -> OpenedFilmProject {
    let dir = near.parent().unwrap_or(near);
    let mut files = Vec::with_capacity(project.files.len());
    let mut missing = Vec::new();
    for item in &project.files {
        let candidate = dir.join(&item.name);
        let found = match digest(&candidate) {
            Ok(d) if d == item.digest => Some(candidate),
            _ => None,
        };
        if found.is_none() {
            missing.push(item.name.clone());
        }
        files.push(found);
    }
    OpenedFilmProject {
        project: project.clone(),
        files,
        missing,
    }
}

impl Broker {
    pub fn keep_film_project(&self, project: &FilmProject) -> Result<PathBuf> {
        let path = self.scratch.join(PRIVATE);
        write_project(&path, project)?;
        Ok(path)
    }

    pub fn read_kept_film_project(&self) -> Result<Option<FilmProject>> {
        let path = self.scratch.join(PRIVATE);
        if !path.exists() {
            return Ok(None);
        }
        read_project(&path).map(Some)
    }

    pub fn save_film_project(&self, film: &Film, sources: &[PathBuf], to: &Path) -> Result<()> {
        let project = build_project(film, sources)?;
        write_project(to, &project)?;
        let _ = self.keep_film_project(&project);
        Ok(())
    }

    pub fn open_film_project(&self, from: &Path) -> Result<OpenedFilmProject> {
        let project = read_project(from)?;
        let mut opened = resolve_files(&project, from);
        for (i, item) in project.files.iter().enumerate() {
            if opened.files[i].is_some() {
                continue;
            }
            // A missing file is asked for again.
            let picked = self.shell.pick_files(false, &[]);
            let Some(path) = picked.into_iter().next() else {
                continue;
            };
            let ok = digest(&path).map(|d| d == item.digest).unwrap_or(false);
            if ok {
                opened.files[i] = Some(path);
                if let Some(pos) = opened.missing.iter().position(|n| n == &item.name) {
                    opened.missing.remove(pos);
                }
            } else {
                opened.files[i] = Some(path);
                if let Some(pos) = opened.missing.iter().position(|n| n == &item.name) {
                    opened.missing.remove(pos);
                }
            }
        }
        let _ = self.keep_film_project(&opened.project);
        Ok(opened)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ff_core::film::{Clip, Film, VERSION};

    fn film() -> Film {
        Film {
            clips: vec![Clip {
                from: 0,
                to: 1000,
                ..Clip::default()
            }],
            ..Film::default()
        }
    }

    #[test]
    fn saves_and_reads_a_project_file() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("clip.mp4");
        fs::write(&src, b"video").unwrap();
        let project = build_project(&film(), std::slice::from_ref(&src)).unwrap();
        let path = dir.path().join("cut.quirefilm");
        write_project(&path, &project).unwrap();
        let back = read_project(&path).unwrap();
        assert_eq!(back.version, VERSION);
        assert_eq!(back.files.len(), 1);
        assert_eq!(back.files[0].name, "clip.mp4");
        assert!(!back.files[0].digest.is_empty());
        assert_ne!(back.files[0].digest, "clip.mp4");
    }

    #[test]
    fn an_unknown_newer_version_is_refused_and_stays_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cut.quirefilm");
        let text = r#"{"version":99,"film":{"version":99,"width":1920,"height":1080,"fps":30.0,"clips":[],"titles":[],"overlays":[],"sounds":[],"subtitles":[]},"files":[]}"#;
        fs::write(&path, text).unwrap();
        let err = read_project(&path).unwrap_err().to_string();
        assert!(err.contains("not supported"), "{err}");
        let after = fs::read_to_string(&path).unwrap();
        assert_eq!(after, text);
    }

    #[test]
    fn a_missing_file_is_reported_for_asking_again() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("clip.mp4");
        fs::write(&src, b"video").unwrap();
        let project = build_project(&film(), &[src]).unwrap();
        let path = dir.path().join("cut.quirefilm");
        write_project(&path, &project).unwrap();
        fs::remove_file(dir.path().join("clip.mp4")).unwrap();
        let opened = resolve_files(&project, &path);
        assert_eq!(opened.missing, vec!["clip.mp4".to_string()]);
        assert!(opened.files[0].is_none());
    }
}
