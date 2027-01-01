//! Automatic observations return category totals. They never mint folder or file grants.
mod access;
mod ahead;
use access::Access;
#[cfg(test)]
mod coverage;
pub(crate) mod fast_walk;
mod hidden;
mod platform;
mod selection;
pub(crate) use fast_walk::{clear_map_cache, load_map_cache, mac_snapshots, save_map_cache, MapSession};
pub(super) use hidden::review_area;
use hidden::CareHiddenPlace;
pub(crate) use selection::{forget_selections, selected_files};

pub(super) fn connected_roots(home: &std::path::Path) -> Vec<std::path::PathBuf> {
    platform::roots(home)
        .into_iter()
        .filter(|path| super::insight::local_mount(path))
        .collect()
}

pub(crate) fn hidden_folder(kind: &str, protected: bool) -> ff_core::Result<std::path::PathBuf> {
    let home = std::env::home_dir().ok_or_else(unavailable)?;
    let relative = hidden::location(kind).ok_or_else(unavailable)?;
    let access = Access {
        protected: !cfg!(target_os = "macos") || protected,
        drives: false,
    };
    if access.omits(Path::new(relative)) {
        return Err(unavailable());
    }
    let home = checked_home(&home)?;
    let area = approved(&home.path, relative)?.ok_or_else(unavailable)?;
    if area.key.zip(home.key).is_some_and(|(a, b)| a.0 != b.0) {
        return Err(unavailable());
    }
    home.root.check()?;
    area.root.check()?;
    Ok(area.path)
}

use super::{
    duplicates::managed, label, ordinary, scan, unavailable, Broker, CareFolder, CareRow, Reviews, Scope, MAX_BYTES,
    MAX_DEPTH,
};
use ff_core::{FfError, Result};
use serde::Serialize;
use std::{
    borrow::Cow,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    selection: Option<String>,
    name: String,
    logical: u64,
    files: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    allocated: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    modified: Option<u64>,
}

#[derive(Debug, Default, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(super) struct CareSpaceFacts {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    hidden: Option<Vec<CareHiddenPlace>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    visible: Option<u64>,
    cache_bytes: u64,
    identified: u64,
    unknown: Option<u64>,
    additional: Option<u64>,
    continuing: bool,
    overlap: bool,
    reasons: Vec<String>,
    volumes: Vec<CareDriveVolume>,
    cloud: usize,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
struct CareDriveVolume {
    name: String,
    free: u64,
    capacity: u64,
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
        if !super::insight::local_mount(&path) {
            return Err(unavailable());
        }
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

const PERSONAL: &[(&str, &str)] = &[
    ("Downloads", "Downloads"),
    ("Documents", "Documents"),
    ("Desktop", "Desktop"),
];

// Legacy quick-reading areas. Access checks are applied before probing any named root.
const LIBRARIES: &[(&str, &str)] = &[
    ("Movies", "Movies"),
    ("Videos", "Videos"),
    ("Pictures", "Pictures"),
    ("Music", "Music"),
    ("Projects", "Projects"),
    ("Developer", "Projects"),
    ("Code", "Projects"),
    ("Repos", "Projects"),
    ("src", "Projects"),
    ("VirtualBox VMs", "Virtual machines"),
    ("Virtual Machines", "Virtual machines"),
    ("Parallels", "Virtual machines"),
    #[cfg(target_os = "macos")]
    ("Library/Application Support/MobileSync/Backup", "Phone backups"),
    #[cfg(target_os = "macos")]
    ("Library/Application Support", "App data"),
    #[cfg(target_os = "macos")]
    (".Trash", "Trash"),
    #[cfg(target_os = "linux")]
    (".local/share/Trash/files", "Trash"),
    #[cfg(target_os = "linux")]
    (".local/share", "App data"),
    #[cfg(target_os = "linux")]
    (".var/app", "App data"),
    #[cfg(windows)]
    ("Apple/MobileSync/Backup", "Phone backups"),
    #[cfg(windows)]
    ("AppData/Roaming/Apple Computer/MobileSync/Backup", "Phone backups"),
    #[cfg(windows)]
    ("AppData/Local", "App data"),
    #[cfg(windows)]
    ("AppData/Roaming", "App data"),
];

const KNOWN: &[(&str, &str)] = &[
    #[cfg(target_os = "macos")]
    ("Library/Caches", "App caches"),
    #[cfg(windows)]
    ("AppData/Local/Temp", "App temporary files"),
    #[cfg(windows)]
    ("AppData/Local/Microsoft/Edge/User Data/Default/Cache", "Edge cache"),
    #[cfg(windows)]
    ("AppData/Local/Google/Chrome/User Data/Default/Cache", "Chrome cache"),
    (".cache", "Local cache"),
    (".cargo/registry/cache", "Cargo downloads"),
    (".nuget/packages", "NuGet packages"),
    (".gradle/caches", "Gradle caches"),
    (".ollama/models", "Ollama models"),
    (".lmstudio/models", "LM Studio models"),
    #[cfg(unix)]
    (".npm/_cacache", "npm cache"),
    #[cfg(windows)]
    ("AppData/Local/npm-cache", "npm cache"),
    #[cfg(windows)]
    ("AppData/Local/pip/Cache", "pip cache"),
];

const EXTRA: &[(&str, &str)] = &[
    ("Applications", "Apps"),
    #[cfg(target_os = "macos")]
    ("Library/Developer", "Developer tools"),
    #[cfg(target_os = "linux")]
    (".local/share/flatpak/app", "Apps"),
    #[cfg(target_os = "linux")]
    (".local/share/flatpak/runtime", "Flatpak runtimes"),
    #[cfg(target_os = "linux")]
    (".rustup/toolchains", "Developer tools"),
    #[cfg(windows)]
    ("AppData/Local/Programs", "Apps"),
    #[cfg(windows)]
    ("AppData/Local/Android/Sdk", "Developer tools"),
    #[cfg(windows)]
    ("AppData/Local/Docker", "Developer tools"),
];

#[cfg(target_os = "macos")]
const SYSTEM: &[(&str, &str)] = &[
    ("Applications", "Apps"),
    ("System/Applications", "Apps"),
    ("Library/Developer", "Developer tools"),
    ("System/Library", "System"),
    ("private/var/vm", "Memory and sleep files"),
    ("Library/Audio", "Sound libraries and plug-ins"),
    ("Library/Application Support/Logic", "Sound libraries and plug-ins"),
    ("Library/Application Support/GarageBand", "Sound libraries and plug-ins"),
    (".Spotlight-V100", "Search index"),
    ("Library/Updates", "System updates"),
    (
        "Library/Application Support/com.apple.idleassetsd",
        "Apple models and wallpapers",
    ),
];
#[cfg(target_os = "linux")]
const SYSTEM: &[(&str, &str)] = &[
    ("opt", "Apps"),
    ("usr/bin", "Apps"),
    ("usr/local/bin", "Apps"),
    ("var/lib/flatpak/app", "Apps"),
    ("var/lib/flatpak/runtime", "Flatpak runtimes"),
    ("var/lib/snapd/snaps", "Snap packages"),
    ("var/cache/apt/archives", "Package downloads"),
    ("usr/lib", "System"),
    ("usr/share", "System"),
    ("var/log", "System logs"),
    ("boot", "Boot files"),
];
#[cfg(windows)]
const SYSTEM: &[(&str, &str)] = &[
    ("Program Files", "Apps"),
    ("Program Files (x86)", "Apps"),
    ("Windows", "System"),
    ("Windows.old", "Previous Windows"),
    ("ProgramData/Microsoft/Search/Data", "Search index"),
];

fn cache(label: &str) -> bool {
    matches!(
        label,
        "Local cache" | "App caches" | "Edge cache" | "Chrome cache" | "App temporary files"
    )
}

struct Walk<'a> {
    home: &'a Path,
    access: Access,
    stop: &'a AtomicBool,
    revision: Option<usize>,
    until: Instant,
    left: usize,
    seen: HashSet<(u64, u64)>,
    deep: bool,
    facts: CareSpaceFacts,
    #[cfg(target_os = "linux")]
    boundaries: HashSet<std::path::PathBuf>,
}

fn private_name(path: &Path) -> String {
    path.components()
        .next()
        .map(|n| label(n.as_os_str()))
        .unwrap_or_default()
}

fn photo(name: &str) -> bool {
    name.ends_with(".photoslibrary") || name.ends_with(".photolibrary")
}
/// The library of an app. It looks like one file, and taking a part away damages it.
pub(super) fn library(name: &str) -> bool {
    photo(name)
        || [
            ".aplibrary",
            ".migratedphotolibrary",
            ".photoboothlibrary",
            ".imovielibrary",
            ".fcpbundle",
            ".musiclibrary",
            ".tvlibrary",
            ".theater",
            ".sparsebundle",
            ".backupbundle",
        ]
        .iter()
        .any(|end| name.ends_with(end))
}
/// A folder that an app shows as one document. It can move as a whole, and its parts can't.
pub(super) fn package(name: &str) -> bool {
    library(name)
        || [
            ".app",
            ".bundle",
            ".band",
            ".logicx",
            ".rtfd",
            ".pages",
            ".numbers",
            ".key",
            ".xcodeproj",
            ".pkg",
            ".dvdmedia",
        ]
        .iter()
        .any(|end| name.ends_with(end))
}
/// What the system itself calls one document, for kinds that are not listed above.
#[cfg(target_os = "macos")]
pub(super) fn system_package(path: &Path) -> bool {
    path.to_str().is_none_or(|path| {
        objc2::rc::autoreleasepool(|_| {
            objc2_app_kit::NSWorkspace::sharedWorkspace()
                .isFilePackageAtPath(&objc2_foundation::NSString::from_str(path))
        })
    })
}
#[cfg(not(target_os = "macos"))]
pub(super) fn system_package(_: &Path) -> bool {
    false
}
/// Desktop and Documents can belong to iCloud while they keep their usual place.
#[cfg(target_os = "macos")]
pub(super) fn synced(path: &Path) -> bool {
    use objc2_foundation::{NSFileManager, NSURL};
    objc2::rc::autoreleasepool(|_| {
        NSURL::from_file_path(path).is_none_or(|url| NSFileManager::defaultManager().isUbiquitousItemAtURL(&url))
    })
}
#[cfg(not(target_os = "macos"))]
pub(super) fn synced(_: &Path) -> bool {
    false
}
pub(super) fn managed_package(name: &str) -> bool {
    library(name)
        || [".app", ".band", ".logicx", ".xcodeproj"]
            .iter()
            .any(|end| name.ends_with(end))
}

pub(super) fn cloud(name: &str) -> bool {
    name.ends_with(".icloud")
        || matches!(
            name,
            "icloud drive"
                | "onedrive"
                | "mobile documents"
                | "cloudstorage"
                | "dropbox"
                | "google drive"
                | "googledrive"
                | "nextcloud"
        )
        || name.starts_with("onedrive - ")
        || name.starts_with("dropbox (")
}

fn detail(relative: &Path, category: &str, names: bool) -> Cow<'static, str> {
    if names {
        let first = private_name(relative);
        if matches!(
            category,
            "App data"
                | "Phone backups"
                | "Virtual machines"
                | "Projects"
                | "Ollama models"
                | "LM Studio models"
                | "Apps"
        ) || photo(&first.to_ascii_lowercase())
        {
            return Cow::Owned(first);
        }
    }
    Cow::Borrowed(family(relative))
}

fn combined(slices: &mut Vec<CareSlice>, mut slice: CareSlice) {
    if let Some(old) = slices.iter_mut().find(|r| r.name == slice.name) {
        old.logical += slice.logical;
        old.files += slice.files;
        old.allocated = old.allocated.zip(slice.allocated).map(|(a, b)| a + b);
        old.modified = old.modified.max(slice.modified);
    } else {
        if slice.name.is_empty() {
            slice.name = "Other files".into();
        }
        slices.push(slice);
    }
}

fn top(slices: &mut Vec<CareSlice>, count: usize) {
    slices.sort_by_key(|s| std::cmp::Reverse(s.allocated.unwrap_or(s.logical)));
    slices.truncate(count);
}

fn add_row(total: &mut CareFolder, mut row: CareRow) {
    if let Some(old) = total.rows.iter_mut().find(|other| other.name == row.name) {
        old.logical += row.logical;
        old.files += row.files;
        old.allocated = old.allocated.zip(row.allocated).map(|(a, b)| a + b);
        old.skipped += row.skipped;
        let groups = old.breakdown.get_or_insert_default();
        for slice in row.breakdown.take().unwrap_or_default() {
            combined(groups, slice);
        }
        let large = old.largest.get_or_insert_default();
        large.extend(row.largest.take().unwrap_or_default());
        top(large, 24);
    } else {
        total.rows.push(row);
    }
}
impl Walk<'_> {
    #[allow(clippy::too_many_arguments)]
    fn area(
        &mut self,
        root: &Scope,
        total: &mut CareFolder,
        category: &'static str,
        names: bool,
        personal: bool,
        roots: &HashSet<std::path::PathBuf>,
        mut ledger: Option<&mut hidden::Ledger>,
    ) -> Result<CareRow> {
        root.root.check()?;
        let mut row = CareRow {
            name: category.into(),
            directory: true,
            allocated: Some(0),
            ..Default::default()
        };
        let mut groups = BTreeMap::<Cow<'static, str>, CareSlice>::new();
        let mut largest = Vec::new();
        let mut local = if self.deep { 2_000_000 } else { 5_000 };
        let (home, access) = (self.home, self.access);
        #[cfg(target_os = "linux")]
        let boundaries = &self.boundaries;
        // Without a mount below this root, no entry can match the scan's mount table.
        #[cfg(target_os = "linux")]
        let nested_mounts = boundaries
            .iter()
            .any(|path| path != &root.path && path.starts_with(&root.path));
        // Protected and online-only places are recognised by name, before anything asks about them.
        let skip = |entry: &fs::DirEntry| {
            #[cfg(target_os = "linux")]
            if nested_mounts && boundaries.contains(&entry.path()) {
                return true;
            }
            let mut name = entry.file_name();
            name.make_ascii_lowercase();
            cloud(&name.to_string_lossy())
                || !access.protected && entry.path().strip_prefix(home).is_ok_and(|p| access.omits(p))
        };
        ahead::with(&skip, |ahead| {
            ahead.read(root.path.clone(), (hidden::Area::root(category), 1));
            let (stop, revision, until) = (self.stop, self.revision, self.until);
            let current = || !stop.load(Relaxed) && revision.is_none_or(|n| n == selection::revision());
            'folders: while let Some(batch) = ahead.next(|| current() && Instant::now() < until) {
                let (inherited, depth): (hidden::Area, usize) = batch.tag;
                let entries = match batch.entries {
                    Ok(entries) => entries,
                    Err(_) if depth == 1 => return Err(unavailable()),
                    Err(_) => {
                        row.skipped += 1;
                        if ledger.is_some() && self.facts.reasons.len() < 64 {
                            let in_home = batch.dir.strip_prefix(self.home).ok();
                            self.facts.reasons.push(
                                in_home
                                    .and_then(access::denial)
                                    .unwrap_or_else(|| inherited.reason())
                                    .into(),
                            );
                        }
                        continue;
                    }
                };
                for entry in entries {
                    if !current() {
                        return Err(FfError::Cancelled);
                    }
                    if self.left == 0 || local == 0 || Instant::now() >= self.until {
                        break 'folders;
                    }
                    self.left -= 1;
                    local -= 1;
                    let Ok(ahead::Seen { entry, meta, allocated }) = entry else {
                        row.skipped += 1;
                        continue;
                    };
                    let path = entry.path();
                    #[cfg(target_os = "linux")]
                    if meta.is_none() && boundaries.contains(&path) {
                        row.skipped += 1;
                        continue;
                    }
                    let name = path.file_name().ok_or_else(unavailable)?;
                    let lower = name.to_string_lossy().to_ascii_lowercase();
                    #[cfg(windows)]
                    if category == "Memory and sleep files"
                        && !matches!(lower.as_str(), "pagefile.sys" | "swapfile.sys" | "hiberfil.sys")
                    {
                        continue;
                    }
                    if ledger.is_some() && inherited.excludes(&lower) {
                        row.skipped += 1;
                        continue;
                    }
                    let meta = match meta {
                        Some(Ok(m)) => m,
                        // The reader already checked the name and place. Only a skipped entry needs a reason.
                        None => {
                            if cloud(&lower) {
                                self.facts.cloud += 1;
                            } else if !self.facts.reasons.iter().any(|r| r == "Protected app data") {
                                self.facts.reasons.push("Protected app data".into());
                            }
                            row.skipped += 1;
                            continue;
                        }
                        Some(Err(e)) => {
                            if e.kind() == std::io::ErrorKind::PermissionDenied && self.facts.reasons.len() < 64 {
                                if let Some(reason) = path.strip_prefix(home).ok().and_then(access::denial) {
                                    self.facts.reasons.push(reason.into());
                                }
                            }
                            row.skipped += 1;
                            continue;
                        }
                    };
                    #[cfg(windows)]
                    if category == "Memory and sleep files" && !meta.is_file() {
                        continue;
                    }
                    if meta.is_dir() && roots.contains(&path) {
                        // A more specific area (e.g. phone backups inside app data) has its own reading.
                        continue;
                    }
                    let bundle =
                        lower.ends_with(".app") && category == "Apps" || photo(&lower) && category == "Pictures";
                    if !root.accepts(&path, &meta)
                        || ledger.is_none() && !bundle && managed_package(&lower)
                        || (personal && lower.starts_with('.'))
                        || category == "App data"
                            && matches!(
                                lower.as_str(),
                                "cookies" | "passwords" | "keychains" | "credentials" | "wallet" | "mail" | "secrets"
                            )
                    {
                        row.skipped += 1;
                        continue;
                    }
                    let relative = path.strip_prefix(&root.path).map_err(|_| unavailable())?;
                    let area = if ledger.is_some() {
                        inherited.child(relative, &lower, &meta)
                    } else {
                        inherited
                    };
                    if meta.is_dir() {
                        total.directories += 1;
                        if depth >= MAX_DEPTH {
                            total.truncated = true;
                            total.scan_limited = Some(true);
                            row.skipped += 1;
                        } else {
                            ahead.read(path, (area, depth + 1));
                        }
                        continue;
                    }
                    let Some(allocated) = allocated else {
                        row.skipped += 1;
                        #[cfg(windows)]
                        if category == "Memory and sleep files" {
                            self.facts.reasons.push(category.into());
                        }
                        continue;
                    };
                    if total.logical.saturating_add(meta.len()) > MAX_BYTES
                        || total.allocated.unwrap_or(0).saturating_add(allocated) > MAX_BYTES
                    {
                        row.skipped += 1;
                        continue;
                    }
                    if !scan::count_once(&entry, &meta, &mut self.seen, &mut total.linked, &mut row.skipped) {
                        continue;
                    }
                    total.logical += meta.len();
                    *total.allocated.get_or_insert(0) += allocated;
                    total.files += 1;
                    if cache(area.category) {
                        self.facts.cache_bytes += meta.len();
                    }
                    if let Some(data) = ledger.as_mut() {
                        data.add(area, &root.path, relative, &meta, allocated);
                        continue;
                    }
                    let group = detail(relative, category, names);
                    let key = if groups.len() < 256 || groups.contains_key(&group) {
                        group
                    } else {
                        "Other files".into()
                    };
                    let modified = names
                        .then(|| {
                            meta.modified()
                                .ok()?
                                .duration_since(std::time::UNIX_EPOCH)
                                .ok()
                                .map(|d| d.as_millis() as u64)
                        })
                        .flatten()
                        .filter(|n| *n <= MAX_BYTES);
                    let slice = groups.entry(key).or_insert_with_key(|key| CareSlice {
                        name: key.to_string(),
                        allocated: Some(0),
                        ..Default::default()
                    });
                    slice.logical += meta.len();
                    *slice.allocated.get_or_insert(0) += allocated;
                    slice.modified = slice.modified.max(modified);
                    slice.files += 1;
                    row.logical += meta.len();
                    *row.allocated.get_or_insert(0) += allocated;
                    row.files += 1;
                    if names
                        && personal
                        && meta.len() > 0
                        && !matches!(category, "App data" | "Phone backups" | "Trash" | "Virtual machines")
                        && !photo(&private_name(relative).to_ascii_lowercase())
                    {
                        largest.push(CareSlice {
                            selection: None,
                            name: label(name),
                            logical: meta.len(),
                            files: 1,
                            allocated: Some(allocated),
                            modified,
                        });
                        if largest.len() == 48 {
                            top(&mut largest, 24);
                        }
                    }
                }
            }
            if !current() {
                return Err(FfError::Cancelled);
            }
            if ahead.open > 0 || self.left == 0 || local == 0 || Instant::now() >= self.until {
                total.scan_limited = Some(true);
                total.truncated = true;
                row.skipped += 1;
            }
            Ok(())
        })?;
        let mut slices: Vec<_> = groups.into_values().collect();
        slices.sort_by_key(|s| std::cmp::Reverse(s.allocated.unwrap_or(s.logical)));
        row.breakdown = Some(slices);
        if personal {
            top(&mut largest, 24);
            row.largest = Some(largest);
        }
        total.skipped += row.skipped;
        Ok(row)
    }
}

fn reconcile(facts: &mut CareSpaceFacts, total: &CareFolder) {
    let used = total.capacity.zip(total.free).and_then(|(c, f)| c.checked_sub(f));
    let measured = total.allocated.unwrap_or(0);
    // Shared extents, snapshots or a concurrent change can make allocation exceed volume usage.
    // We cannot attribute the excess to a file. Show the separate readings, never scale the claims.
    facts.overlap = used.is_some_and(|n| n < measured);
    facts.identified = if facts.overlap { 0 } else { measured };
    if facts.overlap {
        // Do not turn shared blocks into an invented breakdown of volume usage.
        facts.visible = None;
        facts.hidden = None;
    }
    facts.unknown = used.map(|n| n - facts.identified);
}

#[derive(Clone, Copy)]
enum Phase {
    First,
    Full,
    #[cfg(test)]
    Fixture,
}

fn checked_home(home: &Path) -> Result<Scope> {
    #[cfg(windows)]
    if !super::apps::fixed_drive(home) {
        return Err(unavailable());
    }
    if !home.is_absolute()
        || home.parent().is_none()
        || matches!(
            home.to_str(),
            Some("/home" | "/Users" | "/Volumes" | "/var" | "/private")
        )
        || home.iter().any(managed)
        || !super::insight::local_mount(home)
        || home
            .ancestors()
            .any(|p| !fs::symlink_metadata(p).is_ok_and(|m| ordinary(&m) && m.is_dir()))
    {
        return Err(unavailable());
    }
    Scope::new(home)
}

#[cfg(test)]
fn measure_map(
    home: &Path,
    personal: bool,
    libraries: bool,
    stop: &AtomicBool,
    phase: Phase,
    access: Access,
) -> Result<CareFolder> {
    measure_at(home, personal, libraries, stop, phase, access, selection::revision())
}

fn measure_at(
    home: &Path,
    personal: bool,
    libraries: bool,
    stop: &AtomicBool,
    phase: Phase,
    access: Access,
    revision: usize,
) -> Result<CareFolder> {
    if stop.load(Relaxed) || revision != selection::revision() {
        return Err(FfError::Cancelled);
    }
    let home = checked_home(home)?;
    let deep = !matches!(phase, Phase::First);
    let system = matches!(phase, Phase::Full);
    let mut total = CareFolder {
        allocated: Some(0),
        ..Default::default()
    };
    let mut walk = Walk {
        home: &home.path,
        access,
        stop,
        revision: (personal || libraries || access.drives).then_some(revision),
        deep,
        until: Instant::now()
            + if deep {
                Duration::from_secs(300)
            } else {
                Duration::from_millis(1250)
            },
        left: if deep { 5_000_000 } else { 50_000 },
        seen: HashSet::new(),
        #[cfg(target_os = "linux")]
        boundaries: platform::boundaries().ok_or_else(unavailable)?,

        facts: CareSpaceFacts {
            continuing: !deep,
            ..Default::default()
        },
    };
    let opted_in = personal && libraries;
    let mut ledger = (opted_in && deep).then(hidden::Ledger::default);
    let mut areas = Vec::new();
    if let Some(data) = ledger.as_mut() {
        walk.area(&home, &mut total, "", false, false, &HashSet::new(), Some(data))?;
    }
    for &(relative, label) in PERSONAL
        .iter()
        .filter(|_| personal)
        .chain(KNOWN)
        .chain(EXTRA.iter().filter(|_| deep))
        .chain(LIBRARIES.iter().filter(|_| libraries))
    {
        if ledger.is_some() {
            break;
        }
        let files = PERSONAL.iter().chain(LIBRARIES).any(|(path, _)| *path == relative);
        let names = files || libraries && matches!(label, "Apps" | "Ollama models" | "LM Studio models");
        areas.push((home.path.as_path(), relative, label, names && !opted_in, files));
    }
    if system {
        let start = home.path.ancestors().last().ok_or_else(unavailable)?;
        #[cfg(windows)]
        if let Some(data) = ledger.as_mut() {
            if let Ok(root) = Scope::new(start) {
                let area = walk.area(
                    &root,
                    &mut total,
                    "Memory and sleep files",
                    false,
                    false,
                    &HashSet::new(),
                    Some(data),
                );
                match area {
                    Ok(_) => root.root.check()?,
                    Err(FfError::Cancelled) => return Err(FfError::Cancelled),
                    Err(_) => walk.facts.reasons.push("Memory and sleep files".into()),
                }
            }
        }
        for &(relative, label) in SYSTEM {
            if ledger.is_none()
                && matches!(
                    label,
                    "Memory and sleep files"
                        | "Search index"
                        | "System updates"
                        | "Apple models and wallpapers"
                        | "Sound libraries and plug-ins"
                )
            {
                continue;
            }
            areas.push((start, relative, label, libraries && label == "Apps", false));
        }
    }
    let roots = areas.iter().map(|(base, relative, ..)| base.join(relative)).collect();
    for (base, relative, name, names, files) in areas {
        if stop.load(Relaxed) {
            return Err(FfError::Cancelled);
        }
        if (base == home.path.as_path() || relative.starts_with("Library/Application Support/"))
            && access.omits(Path::new(relative))
        {
            total.skipped += 1;
            walk.facts.reasons.push("Protected app data".into());
            continue;
        }
        let scope = match approved(base, relative) {
            Ok(Some(s)) if !s.key.zip(home.key).is_some_and(|(a, b)| a.0 != b.0) => s,
            #[cfg(target_os = "macos")]
            Ok(Some(s)) if ledger.is_some() && platform::shared_system(&home.path, &s.path) => s,
            Ok(None) if !PERSONAL.iter().any(|(path, _)| *path == relative) => continue,
            _ => {
                total.skipped += 1;
                walk.facts.reasons.push(name.into());
                continue;
            }
        };
        match walk.area(&scope, &mut total, name, names, files, &roots, ledger.as_mut()) {
            Ok(_) if ledger.is_some() => (),
            Ok(row) if row.files > 0 || files || row.skipped > 0 => add_row(&mut total, row),
            Ok(_) => (),
            Err(FfError::Cancelled) => return Err(FfError::Cancelled),
            Err(_) => {
                total.skipped += 1;
                walk.facts.reasons.push(name.into());
            }
        }
        scope.root.check()?;
    }
    home.root.check()?;
    if let Some((free, capacity)) =
        ff_export::disk::space(&home.path).filter(|(f, c)| c >= f && *c > 0 && *c <= MAX_BYTES)
    {
        total.free = Some(free);
        total.capacity = Some(capacity);
        if system {
            walk.facts.additional = platform::additional(&home.path, free, capacity);
        }
    }
    if system && access.drives {
        walk.facts.volumes = platform::volumes(&home.path);
    }
    if let Some(ledger) = ledger {
        ledger.finish(&mut total, &mut walk.facts, &home, stop, revision, access)?;
    }
    if walk
        .revision
        .is_some_and(|generation| generation != selection::revision())
    {
        return Err(FfError::Cancelled);
    }
    walk.facts.reasons.sort();
    walk.facts.reasons.dedup();
    scan::trim(&mut total);
    reconcile(&mut walk.facts, &total);
    total.space = Some(walk.facts);
    Ok(total)
}

#[cfg(test)]
fn measure(home: &Path, personal: bool, libraries: bool, stop: &AtomicBool) -> Result<CareFolder> {
    measure_map(home, personal, libraries, stop, Phase::Fixture, Access::FULL)
}

impl Reviews {
    pub fn space(&self, broker: &Broker, id: &str, personal: bool, libraries: bool) -> Result<CareFolder> {
        self.drive(broker, id, personal, libraries, Phase::First)
    }
    pub fn space_deep(&self, broker: &Broker, id: &str, personal: bool, libraries: bool) -> Result<CareFolder> {
        self.drive(broker, id, personal, libraries, Phase::Full)
    }
    fn drive(&self, broker: &Broker, id: &str, personal: bool, libraries: bool, phase: Phase) -> Result<CareFolder> {
        self.task(id, None, |_, stop| {
            if broker.queue.active() > 0 {
                return Err(FfError::invalid("wait for the export to finish"));
            }
            let revision = selection::revision();
            let folders = broker.care_folders();
            if (personal || libraries) && !folders {
                return Err(FfError::Cancelled);
            }
            let home = std::env::home_dir().ok_or_else(unavailable)?;
            let access = Access {
                protected: !cfg!(target_os = "macos") || (personal || libraries) && broker.care_protected(),
                drives: !cfg!(target_os = "macos") || folders,
            };
            let mut map = measure_at(&home, personal, libraries, stop, phase, access, revision)?;
            map.external_drive = super::insight::external_drive();
            if revision != selection::revision() {
                return Err(FfError::Cancelled);
            }
            Ok(map)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_replaced_permission_snapshot_cannot_publish_new_file_choices() {
        let folder = tempfile::tempdir().unwrap();
        let previous = selection::revision().wrapping_sub(1);
        let result = measure_at(
            folder.path(),
            true,
            true,
            &AtomicBool::new(false),
            Phase::Fixture,
            Access::FULL,
            previous,
        );
        assert!(matches!(result, Err(FfError::Cancelled)));
    }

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

    #[test]
    fn coverage_measures_the_difference_without_scaling_unknown_space() {
        let mut facts = CareSpaceFacts::default();
        for (used, allocated, known, unknown) in
            [(100, 70, 70, 30), (100, 80, 80, 20), (100, 101, 0, 100), (0, 0, 0, 0)]
        {
            let total = CareFolder {
                capacity: Some(500),
                free: Some(500 - used),
                allocated: Some(allocated),
                ..Default::default()
            };
            reconcile(&mut facts, &total);
            assert_eq!(facts.identified, known);
            assert_eq!(facts.unknown, Some(unknown));
            assert_eq!(facts.identified + facts.unknown.unwrap(), used);
            assert_eq!(facts.overlap, allocated > used);
        }
        reconcile(&mut facts, &CareFolder::default());
        assert_eq!(facts.unknown, None);
    }

    #[test]
    fn libraries_count_a_sparse_disk_once_and_keep_the_photo_library_together() {
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path().canonicalize().unwrap();
        for group in [
            "Movies",
            "Pictures/Memories.photoslibrary",
            "Projects",
            "VirtualBox VMs/Test",
            ".cache",
        ] {
            fs::create_dir_all(home.join(group)).unwrap();
        }
        let film = home.join("Movies/holiday.mp4");
        fs::write(&film, vec![1u8; 65536]).unwrap();
        fs::hard_link(&film, home.join("Projects/holiday.mp4")).unwrap();
        let picture = home.join("Pictures/Memories.photoslibrary/private.jpg");
        fs::write(&picture, b"local").unwrap();
        let cache = home.join(".cache/protected.bin");
        fs::write(&cache, b"cached").unwrap();
        let disk = home.join("VirtualBox VMs/Test/virtual.vdi");
        fs::File::create(&disk).unwrap().set_len(64 << 20).unwrap();
        let stop = AtomicBool::new(false);
        let result = measure(&home, false, true, &stop).unwrap();
        let facts = result.space.as_ref().unwrap();
        assert_eq!(facts.cache_bytes, 6);
        assert_eq!(result.linked, 1);
        assert_eq!(result.logical, (64 << 20) + 65536 + 11);
        assert_eq!(result.files, 4);
        assert_eq!(
            result.allocated,
            Some(result.rows.iter().map(|r| r.allocated.unwrap()).sum::<u64>())
        );
        assert_eq!(
            facts.identified + facts.unknown.unwrap(),
            result.capacity.unwrap() - result.free.unwrap()
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let actual = [film, picture, cache, disk]
                .iter()
                .map(|p| fs::metadata(p).unwrap().blocks() * 512)
                .sum::<u64>();
            assert_eq!(result.allocated, Some(actual));
        }
        let shown = serde_json::to_string(&result).unwrap();
        assert!(shown.contains("Memories.photoslibrary") && shown.contains("Movies"));
        assert!(!shown.contains("private.jpg") && !shown.contains("protected.bin") && !shown.contains("virtual.vdi"));
    }

    #[test]
    fn early_and_complete_readings_distinguish_limits_from_counts() {
        let folder = tempfile::tempdir().unwrap();
        let home = folder.path().canonicalize().unwrap();
        fs::create_dir(home.join("Movies")).unwrap();
        fs::write(home.join("Movies/Film.mov"), b"frames").unwrap();
        let stop = AtomicBool::new(false);
        let quick = measure_map(&home, false, true, &stop, Phase::First, Access::FULL).unwrap();
        assert!(quick.space.unwrap().continuing);
        let measured = measure(&home, false, true, &stop).unwrap();
        assert!(!measured.space.unwrap().continuing);
        assert_eq!(measured.rows[0].name, "Movies");
        assert_eq!(measured.rows[0].logical, 6);
    }
}
