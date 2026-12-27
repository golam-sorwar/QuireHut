//! Automatic observations return category totals. They never mint folder or file grants.
use super::{
    duplicates::managed, label, ordinary, scan, unavailable, Broker, CareFolder, CareRow, Reviews, Scope, MAX_BYTES,
    MAX_DEPTH,
};
use ff_core::{FfError, Result};
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::Path,
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::{Duration, Instant},
};
use ts_rs::TS;

#[derive(Clone, Debug, Default, Serialize, TS)]
#[ts(export)]
pub(super) struct CareSlice {
    name: String,
    logical: u64,
    files: usize,
}

fn family(path: &Path) -> &'static str {
    let extension = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    match extension.as_str() {
        "png" | "heic" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "avif" | "tiff" | "dng" | "raw" | "svg" => {
            "Pictures"
        }
        "mp4" | "m4v" | "mov" | "mkv" | "avi" | "webm" | "mpeg" | "mpg" => "Movies",
        "mp3" | "aac" | "wav" | "flac" | "m4a" | "ogg" => "Music",
        "dmg" | "msi" | "msix" | "pkg" | "deb" | "rpm" | "appimage" | "appinstaller" => "Installers",
        "zip" | "tar" | "7z" | "gz" | "xz" | "rar" | "bz2" => "Archives",
        "pdf" | "doc" | "docx" | "rtf" | "pages" | "md" | "txt" | "ods" | "xlsx" | "csv" | "pptx" | "odt" => {
            "Documents"
        }
        "js" | "ts" | "py" | "go" | "cpp" | "rs" | "tsc" | "vue" | "rb" | "c" | "java" | "swift" | "php" => {
            "Source code"
        }
        "gguf" | "safetensors" | "onnx" => "Models",
        _ => "Other files",
    }
}

fn approved(home: &Path, relative: &str) -> Result<Option<Scope>> {
    let mut path = home.to_path_buf();
    for dir in relative.split('/') {
        path.push(dir);
        match fs::symlink_metadata(&path) {
            Ok(m) if ordinary(&m) && m.is_dir() => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            _ => return Err(unavailable()),
        }
    }
    let scope = Scope::new(&path)?;
    if path != scope.path || scope.path.iter().any(managed) {
        return Err(unavailable());
    }
    Ok(Some(scope))
}

const PERSONAL: [(&str, &str); 3] = [
    ("Downloads", "Downloads"),
    ("Documents", "Documents"),
    ("Desktop", "Desktop"),
];
const LIBRARIES: &[(&str, &str)] = &[
    ("Pictures", "Pictures"),
    ("Music", "Music"),
    ("Movies", "Movies"),
    ("Videos", "Videos"),
    ("Projects", "Projects"),
];
const KNOWN: &[(&str, &str)] = &[
    (".cargo/registry/cache", "Cargo downloads"),
    (".nuget/packages", "NuGet packages"),
    (".gradle/caches", "Gradle caches"),
    (".ollama/models", "Ollama models"),
    (".lmstudio/models", "LM Studio models"),
    #[cfg(unix)]
    (".npm/_cacache", "npm cache"),
    #[cfg(target_os = "macos")]
    ("Library/Caches", "App caches"),
    #[cfg(windows)]
    ("AppData/Local/npm-cache", "npm cache"),
    #[cfg(windows)]
    ("AppData/Local/Temp", "App temporary files"),
    #[cfg(windows)]
    ("AppData/Local/Microsoft/Edge/User Data/Default/Cache", "Edge cache"),
    #[cfg(windows)]
    ("AppData/Local/Google/Chrome/User Data/Default/Cache", "Chrome cache"),
    #[cfg(windows)]
    ("AppData/Local/pip/Cache", "pip cache"),
    (".cache", "Local cache"),
];

struct Walk<'a> {
    stop: &'a AtomicBool,
    until: Instant,
    left: usize,
    seen: HashSet<(u64, u64)>,
}

impl Walk<'_> {
    fn area(&mut self, root: &Scope, total: &mut CareFolder, label_name: &str, personal: bool) -> Result<CareRow> {
        root.root.check()?;
        let mut row = CareRow {
            name: label_name.into(),
            directory: true,
            ..Default::default()
        };
        let mut stack = vec![fs::read_dir(&root.path).map_err(|_| unavailable())?];
        let mut groups = BTreeMap::<&'static str, CareSlice>::new();
        let mut largest = Vec::new();
        let mut local = 25_000;
        while let Some(dir) = stack.last_mut() {
            if self.stop.load(Relaxed) {
                return Err(FfError::Cancelled);
            }
            let Some(entry) = dir.next() else {
                stack.pop();
                continue;
            };
            if self.left == 0 || local == 0 || Instant::now() >= self.until {
                total.scan_limited = Some(true);
                total.truncated = true;
                row.skipped += 1;
                break;
            }
            self.left -= 1;
            local -= 1;
            let Some((entry, meta)) = entry.ok().and_then(|e| e.metadata().ok().map(|m| (e, m))) else {
                row.skipped += 1;
                continue;
            };
            let path = entry.path();
            let name = entry.file_name();
            if managed(&name) || !root.accepts(&path, &meta) || (personal && name.to_string_lossy().starts_with('.')) {
                row.skipped += 1;
                continue;
            }
            if meta.is_dir() {
                total.directories += 1;
                if stack.len() >= MAX_DEPTH {
                    total.truncated = true;
                    total.scan_limited = Some(true);
                    row.skipped += 1;
                } else if let Ok(entries) = fs::read_dir(path) {
                    stack.push(entries);
                } else {
                    row.skipped += 1;
                }
                continue;
            }
            if total.logical.saturating_add(meta.len()) > MAX_BYTES {
                row.skipped += 1;
                continue;
            }
            if !scan::count_once(&entry, &meta, &mut self.seen, &mut total.linked, &mut row.skipped) {
                continue;
            }
            let group = family(&path);
            let slice = groups.entry(group).or_insert_with(|| CareSlice {
                name: group.into(),
                ..Default::default()
            });
            slice.logical += meta.len();
            slice.files += 1;
            row.logical += meta.len();
            row.files += 1;
            total.logical += meta.len();
            total.files += 1;
            if personal && meta.len() > 0 {
                largest.push(CareSlice {
                    name: label(&name),
                    logical: meta.len(),
                    files: 1,
                });
                if largest.len() == 32 {
                    largest.sort_by_key(|s| std::cmp::Reverse(s.logical));
                    largest.truncate(12);
                }
            }
        }
        let mut slices: Vec<_> = groups.into_values().collect();
        slices.sort_by_key(|s| std::cmp::Reverse(s.logical));
        row.breakdown = Some(slices);
        if personal {
            largest.sort_by_key(|s| std::cmp::Reverse(s.logical));
            largest.truncate(12);
            row.largest = Some(largest);
        }
        total.skipped += row.skipped;
        Ok(row)
    }
}

fn measure(home: &Path, personal: bool, libraries: bool, stop: &AtomicBool) -> Result<CareFolder> {
    #[cfg(windows)]
    if !super::apps::fixed_drive(home) {
        return Err(unavailable());
    }
    if !home.is_absolute()
        || home.iter().any(managed)
        || home
            .ancestors()
            .any(|p| !fs::symlink_metadata(p).is_ok_and(|m| ordinary(&m) && m.is_dir()))
    {
        return Err(unavailable());
    }
    let home = Scope::new(home)?;
    let space = ff_export::disk::space(&home.path);
    let mut total = CareFolder {
        free: space.map(|s| s.0).filter(|v| *v <= MAX_BYTES),
        capacity: space.and_then(|(f, c)| (c >= f && c > 0 && c <= MAX_BYTES).then_some(c)),
        ..Default::default()
    };
    let mut walk = Walk {
        stop,
        until: Instant::now() + Duration::from_secs(4),
        left: 100_000,
        seen: HashSet::new(),
    };
    for (relative, name) in PERSONAL
        .iter()
        .filter(|_| personal)
        .chain(LIBRARIES.iter().filter(|_| libraries))
        .chain(KNOWN.iter())
    {
        if stop.load(Relaxed) {
            return Err(FfError::Cancelled);
        }
        let scope = match approved(&home.path, relative) {
            Ok(Some(s)) if !s.key.zip(home.key).is_some_and(|(a, b)| a.0 != b.0) => s,
            Ok(None) if !PERSONAL.iter().any(|(path, _)| path == relative) => continue,
            _ => {
                total.skipped += 1;
                continue;
            }
        };
        let personal = PERSONAL
            .iter()
            .chain(LIBRARIES.iter())
            .any(|(path, _)| path == relative);
        match walk.area(&scope, &mut total, name, personal) {
            Ok(row) if row.files > 0 || personal => total.rows.push(row),
            Ok(_) => (),
            Err(FfError::Cancelled) => return Err(FfError::Cancelled),
            Err(_) => total.skipped += 1,
        }
        if scope.root.check().is_err() {
            return Err(unavailable());
        }
    }
    home.root.check()?;
    scan::trim(&mut total);
    Ok(total)
}

impl Reviews {
    pub fn space(&self, broker: &Broker, id: &str, personal: bool, libraries: bool) -> Result<CareFolder> {
        self.task(id, None, |_, stop| {
            if broker.queue.active() > 0 {
                return Err(FfError::invalid("wait for the export to finish"));
            }
            let home = std::env::home_dir().ok_or_else(unavailable)?;
            let mut map = measure(&home, personal, libraries, stop)?;
            map.external_drive = super::insight::external_drive();
            Ok(map)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_personal_check_counts_downloads_and_neither_exposes_cache_names() {
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path().canonicalize().unwrap();
        fs::create_dir_all(home.join(".cache/folder")).unwrap();
        fs::write(home.join(".cache/folder/private.pdf"), b"book").unwrap();
        fs::create_dir(home.join("Downloads")).unwrap();
        fs::write(home.join("Downloads/new.msi"), b"setup").unwrap();
        fs::write(home.join("Downloads/not-local.icloud"), b"cloud").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(home.join("Downloads"), home.join("Desktop")).unwrap();
        let stop = AtomicBool::new(false);
        fs::create_dir(home.join("Projects")).unwrap();
        fs::write(home.join("Projects/example.rs"), b"code").unwrap();
        fs::write(home.join("Projects/.secrets"), b"private").unwrap();
        let automatic = measure(&home, false, false, &stop).unwrap();
        assert_eq!((automatic.logical, automatic.files), (4, 1));
        assert_eq!(automatic.rows[0].breakdown.as_ref().unwrap()[0].name, "Documents");
        let shown = serde_json::to_string(&automatic).unwrap();
        assert!(!shown.contains("private") && !shown.contains("new.msi") && !shown.contains("token"));
        let libraries = measure(&home, false, true, &stop).unwrap();
        assert_eq!((libraries.logical, libraries.files), (8, 2));
        let shown = serde_json::to_string(&libraries).unwrap();
        assert!(shown.contains("example.rs") && !shown.contains("new.msi") && !shown.contains(".secrets"));
        let included = measure(&home, true, false, &stop).unwrap();
        assert_eq!((included.logical, included.files), (9, 2));
        let shown = serde_json::to_string(&included).unwrap();
        assert!(shown.contains("new.msi") && !shown.contains("private") && !shown.contains("not-local"));
        assert!(included.skipped >= 2);
        stop.store(true, Relaxed);
        assert!(matches!(measure(&home, true, true, &stop), Err(FfError::Cancelled)));
    }
}
