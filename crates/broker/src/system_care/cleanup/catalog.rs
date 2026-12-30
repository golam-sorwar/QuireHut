//! Only recognise disposable, versioned cache layouts in the current account.
//! Preferences, cookies, site storage, session files and databases are outside these rules.
mod downloads;
mod extra;
mod project;
pub(crate) mod rules;
use super::{
    super::activity::{Processes, ToolActivity},
    invalid, leftovers, ordinary, CacheWait, CareProgram, CareSource, Pick, Target, MAX_ITEMS,
};
pub(crate) use extra::extra_sources;
use ff_core::{FfError, Result};
pub(super) use project::{project_lease, project_restore};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Kind {
    Copy,
    Project,
    ProjectFolder,
    Leftover,
    LeftoverBlock,
    OldInstaller,
    Thumbnail,
    Script,
    SafeCache,
    CacheFolder,
    Chromium,
    ChromiumBlock,
    Firefox,
    Npm,
    Pip,
    Brew,
    Cargo,
    Composer,
    Go,
}

impl Kind {
    pub(super) fn discardable(self) -> bool {
        matches!(
            self,
            Self::Thumbnail
                | Self::Script
                | Self::SafeCache
                | Self::Chromium
                | Self::ChromiumBlock
                | Self::Firefox
                | Self::Npm
                | Self::Pip
                | Self::Brew
                | Self::Cargo
                | Self::Composer
                | Self::Go
        )
    }
    pub(super) fn trashable(self) -> bool {
        matches!(
            self,
            Self::Copy
                | Self::Leftover
                | Self::LeftoverBlock
                | Self::Project
                | Self::ProjectFolder
                | Self::CacheFolder
                | Self::OldInstaller
        )
    }
    /// Downloads of a tool that installs packages.
    pub(super) fn package(self) -> bool {
        matches!(
            self,
            Self::Npm | Self::Pip | Self::Brew | Self::Cargo | Self::Composer | Self::Go
        )
    }
    pub(super) fn needs_typed_delete(self) -> bool {
        self.package()
    }
    /// Whether the app simply makes it again. A rule can still say that it comes back at a cost.
    fn rebuilds(self) -> bool {
        matches!(
            self,
            Self::Script | Self::SafeCache | Self::Chromium | Self::ChromiumBlock | Self::Firefox
        )
    }
    pub(super) fn is_block(self) -> bool {
        matches!(self, Self::ChromiumBlock | Self::LeftoverBlock)
    }
    pub(super) fn is_folder(self) -> bool {
        matches!(
            self,
            Self::ChromiumBlock | Self::LeftoverBlock | Self::ProjectFolder | Self::CacheFolder
        )
    }
    fn days(self) -> u64 {
        match self {
            Self::Chromium | Self::ChromiumBlock | Self::Firefox => 7,
            Self::SafeCache | Self::CacheFolder => 14,
            _ => 30,
        }
    }
    fn matches(self, name: &str) -> bool {
        let hex = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit());
        match self {
            Self::Thumbnail => name.strip_suffix(".png").is_some_and(|s| hex(s, 32)),
            Self::Script => name.strip_suffix("_0").is_some_and(|s| hex(s, 16)),
            Self::Chromium | Self::Leftover => name
                .split_once('_')
                .is_some_and(|(s, part)| hex(s, 16) && matches!(part, "0" | "1" | "s")),
            Self::Firefox => hex(name, 40),
            Self::Npm => hex(name, 124),
            Self::Pip => name.strip_suffix(".body").is_some_and(|s| hex(s, 56)),
            Self::Brew => name
                .split_once("--")
                .is_some_and(|(s, suffix)| hex(s, 64) && !suffix.is_empty() && !suffix.ends_with(".incomplete")),
            Self::Cargo | Self::Composer | Self::Go => self.archive_name(name),
            Self::SafeCache => rules::pattern_accepts(rules::Pattern::SafeCacheFiles, name),
            Self::OldInstaller => rules::pattern_accepts(rules::Pattern::OldInstallers, name),
            Self::Copy
            | Self::Project
            | Self::ProjectFolder
            | Self::ChromiumBlock
            | Self::LeftoverBlock
            | Self::CacheFolder => false,
        }
    }
}

const BLOCKFILE_INDEX_MAGIC: [u8; 4] = 0xC103_CAC3_u32.to_le_bytes();
const BLOCKFILE_DATA_MAGIC: [u8; 4] = 0xC104_CAC3_u32.to_le_bytes();

/// A name that only the packed cache of Chromium uses.
pub(super) fn block_name(name: &str) -> bool {
    matches!(name, "index" | "data_0" | "data_1" | "data_2" | "data_3")
        || name
            .strip_prefix("f_")
            .is_some_and(|hex| hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Recognise a Chromium packed block-file cache directory (`index`, `data_0`..`data_3`,
/// optional `f_xxxxxx` external entry files) and reject any directory containing
/// unexpected files, subdirectories, symlinks or Simple Cache entries.
pub(super) fn blockfile_cache(dir: &Path) -> Option<u64> {
    use std::io::Read;
    if !local(dir) {
        return None;
    }
    let mut has_index = false;
    let mut has_data = [false; 4];
    let mut total: u64 = 0;
    let mut entries = 0usize;
    for entry in fs::read_dir(dir).ok()? {
        entries += 1;
        if entries > 50_000 {
            return None;
        }
        let entry = entry.ok()?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).ok()?;
        if !ordinary(&meta) || !meta.is_file() {
            return None;
        }
        let name = entry.file_name();
        let name = name.to_str()?;
        let expected_magic = if name == "index" {
            has_index = true;
            Some(BLOCKFILE_INDEX_MAGIC)
        } else if let Some(slot) = name.strip_prefix("data_").and_then(|s| match s {
            "0" => Some(0usize),
            "1" => Some(1),
            "2" => Some(2),
            "3" => Some(3),
            _ => None,
        }) {
            has_data[slot] = true;
            Some(BLOCKFILE_DATA_MAGIC)
        } else if block_name(name) {
            None
        } else {
            // Any unknown file (Cookies, History, Simple Cache entries, etc.) vetoes the folder.
            return None;
        };
        let file = fs::File::open(&path).ok()?;
        let file_meta = file.metadata().ok()?;
        if !ordinary(&file_meta) || !file_meta.is_file() || !super::move_file::owned_single(&file, &file_meta) {
            return None;
        }
        if let Some(magic) = expected_magic {
            let mut header = [0u8; 4];
            if file_meta.len() < 4 || (&file).read_exact(&mut header).is_err() || header != magic {
                return None;
            }
        }
        total = total.checked_add(file_meta.len()).filter(|n| *n <= super::MAX_BYTES)?;
    }
    (has_index && has_data.iter().all(|present| *present) && total > 0).then_some(total)
}
pub(super) struct Source {
    pub home: PathBuf,
    pub label: String,
    pub dir: PathBuf,
    pub kind: Kind,
    pub locks: Vec<PathBuf>,
}
impl Source {
    fn lock_state(&self) -> std::result::Result<bool, &'static str> {
        let mut locked = false;
        for path in &self.locks {
            match fs::symlink_metadata(path) {
                Ok(_) => locked = true,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => return Err("Not allowed"),
                Err(_) => return Err("Missing or unavailable"),
            }
        }
        Ok(locked)
    }
    fn locked(&self) -> bool {
        self.lock_state() != Ok(false)
    }
    // Supporting evidence can disappear after review. Recheck the index, user
    // profile and lock files on every operation, not just during discovery.
    fn verified(&self) -> bool {
        if self.kind == Kind::Script {
            self.dir
                .parent()
                .and_then(Path::parent)
                .is_some_and(|profile| local(&profile.join("User")))
                && leftovers::indexed(&self.dir)
        } else if self.kind == Kind::Leftover
            || self.label.starts_with("Vivaldi · ")
            || self.kind == Kind::Chromium && self.in_table()
        {
            leftovers::indexed(&self.dir)
        } else {
            true
        }
    }

    fn app_busy(&self) -> bool {
        let names: &[&str] = match self.kind {
            Kind::Script => match self.label.as_str() {
                "VS Code · compiled scripts" => &["code", "code helper", "visual studio code", "electron"],
                "VSCodium · compiled scripts" => &["codium", "codium helper", "vscodium", "electron"],
                "Cursor · compiled scripts" => &["cursor", "cursor helper", "electron"],
                "Windsurf · compiled scripts" => &["windsurf", "windsurf helper", "electron"],
                _ => return true,
            },
            Kind::Chromium | Kind::ChromiumBlock => {
                if self.label.starts_with("Chrome · ") {
                    &["chrome", "google chrome"]
                } else if self.label.starts_with("Chromium · ") {
                    &["chromium"]
                } else if self.label.starts_with("Edge · ") {
                    &["msedge", "microsoft edge"]
                } else if self.label.starts_with("Brave · ") {
                    &["brave", "brave browser"]
                } else if self.label.starts_with("Vivaldi · ") {
                    &["vivaldi"]
                } else {
                    match rules::rule_by_name(&self.label) {
                        Some(rule) if !rule.app_processes.is_empty() => rule.app_processes,
                        _ => return true,
                    }
                }
            }
            Kind::Leftover | Kind::LeftoverBlock => {
                let lower = self.label.to_ascii_lowercase();
                if lower.contains("discord") {
                    &["discord", "electron"]
                } else if lower.contains("slack") {
                    &["slack", "electron"]
                } else if lower.contains("obsidian") {
                    &["obsidian", "electron"]
                } else if lower.contains("vscodium") || lower == "codium" {
                    &["codium", "codium helper", "vscodium", "electron"]
                } else if lower.contains("cursor") {
                    &["cursor", "cursor helper", "electron"]
                } else if lower.contains("windsurf") {
                    &["windsurf", "windsurf helper", "electron"]
                } else if lower.contains("visual studio code") || lower.starts_with("code") {
                    &["code", "code helper", "visual studio code", "electron"]
                } else {
                    &["electron"]
                }
            }
            Kind::SafeCache => match rules::rule_by_name(&self.label) {
                Some(rule) if rule.app_processes.is_empty() => return false,
                Some(rule) => rule.app_processes,
                None => return true,
            },
            _ => return false,
        };
        super::super::activity::may_be_running(names)
    }

    fn in_table(&self) -> bool {
        rules::rule_by_name(&self.label).is_some_and(|rule| !rules::built_in(rule))
    }

    /// The original browsers mark their open profiles with lock files. Everything else is only
    /// known to be closed when none of its programs run.
    fn needs_closed_app(&self) -> bool {
        matches!(self.kind, Kind::Script | Kind::SafeCache) && rules::tool(&self.label).is_none()
            || self.kind == Kind::Chromium && self.in_table()
    }

    fn in_use(&self) -> bool {
        self.locked()
            || match rules::tool(&self.label) {
                Some(tool) => tool.activity() == ToolActivity::Open,
                None => self.needs_closed_app() && self.app_busy(),
            }
    }

    fn accepts(&self, p: &Path) -> bool {
        if rules::is_trap_path(p) {
            return false;
        }
        if matches!(self.kind, Kind::SafeCache | Kind::OldInstaller) {
            if let Some(rule) = rules::rule_by_name(&self.label) {
                return rules::rule_accepts_file(rule, &self.dir, p);
            }
        }
        p.strip_prefix(&self.dir).ok().is_some_and(|rel| {
            let parts = rel.components().count();
            let n = self.kind.depth();
            parts == n + 1
                && rel
                    .components()
                    .take(n)
                    .enumerate()
                    .all(|(level, c)| c.as_os_str().to_str().is_some_and(|s| self.kind.cache_dir(level, s)))
                && p.file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| self.kind.matches(s))
                && self.kind.companions(&self.home, &self.dir, rel)
        })
    }
}
pub(super) fn local(dir: &Path) -> bool {
    directory(dir).is_ok()
}

// Check each parent before addressing its children. Only an absent entry
// under readable, local parents counts as a missing source.
fn directory(dir: &Path) -> std::result::Result<(), &'static str> {
    use std::path::Component;

    if !dir.is_absolute() || dir.components().any(|c| c == Component::ParentDir) {
        return Err("Missing or unavailable");
    }
    #[cfg(windows)]
    if !matches!(dir.components().nth(1), Some(Component::RootDir)) || !super::super::apps::fixed_drive(dir) {
        return Err("Missing or unavailable");
    }
    // A canonical Windows path starts with a verbatim prefix. The bare prefix
    // (\\?\C:) can already be absolute in Rust, but only \\?\C:\ is a directory
    // root. Borrow the real ancestors so we never probe a drive device or
    // normalise an intermediate path before checking it for redirection.
    let ancestors: Vec<_> = dir.ancestors().collect();
    for parent in ancestors.into_iter().rev() {
        match fs::symlink_metadata(parent) {
            Ok(m) if m.is_dir() && ordinary(&m) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err("Missing"),
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => return Err("Not allowed"),
            _ => return Err("Missing or unavailable"),
        }
    }
    Ok(())
}

fn sources(home: &Path, browser: bool) -> Vec<Source> {
    let mut list = Vec::new();
    #[cfg(target_os = "macos")]
    let cache = home.join("Library/Caches");
    #[cfg(windows)]
    let cache = home.join("AppData/Local");
    #[cfg(target_os = "linux")]
    let cache = home.join(".cache");
    if !browser {
        let mut add = |name: &str, dir: PathBuf, kind: Kind| {
            list.push(Source {
                home: home.to_path_buf(),
                label: name.into(),
                dir,
                kind,
                locks: vec![],
            })
        };
        if cfg!(target_os = "linux") {
            for size in ["normal", "large", "x-large", "xx-large"] {
                add(
                    &format!("Thumbnail cache · {size}"),
                    cache.join("thumbnails").join(size),
                    Kind::Thumbnail,
                );
            }
        }
        if cfg!(target_os = "macos") {
            add("Homebrew downloads", cache.join("Homebrew/downloads"), Kind::Brew);
        }
        let npm = if cfg!(windows) {
            cache.join("npm-cache")
        } else {
            home.join(".npm")
        };
        add("npm downloads", npm.join("_cacache/content-v2/sha512"), Kind::Npm);
        let pip = if cfg!(windows) {
            cache.join("pip/Cache")
        } else {
            cache.join("pip")
        };
        add("pip downloads", pip.join("http-v2"), Kind::Pip);
        add("Cargo downloads", home.join(".cargo/registry/cache"), Kind::Cargo);
        let composer = if cfg!(windows) {
            "Composer/files"
        } else {
            "composer/files"
        };
        add("Composer downloads", cache.join(composer), Kind::Composer);
        add("Go module downloads", home.join("go/pkg/mod/cache/download"), Kind::Go);
        // Compiled JavaScript has its own Chromium store, separate from remote
        // page content, settings, source, extensions, chat and editor backups.
        let config = home.join(if cfg!(target_os = "macos") {
            "Library/Application Support"
        } else if cfg!(windows) {
            "AppData/Roaming"
        } else {
            ".config"
        });
        for (app, folder) in [
            ("VS Code", "Code"),
            ("VSCodium", "VSCodium"),
            ("Cursor", "Cursor"),
            ("Windsurf", "Windsurf"),
        ] {
            let profile = config.join(folder);
            let dir = profile.join("Code Cache/js");
            let locks = [
                "SingletonLock",
                "SingletonSocket",
                "SingletonCookie",
                "lockfile",
                "LOCK",
            ]
            .into_iter()
            .map(|name| profile.join(name))
            .chain([dir.join("LOCK")])
            .collect();
            list.push(Source {
                home: home.to_path_buf(),
                label: format!("{app} · compiled scripts"),
                kind: Kind::Script,
                dir,
                locks,
            });
        }
        list.extend(rules::extra_rule_sources(home, false));
        return list;
    }
    #[cfg(target_os = "macos")]
    let products = [
        ("Chrome", "Google/Chrome"),
        ("Chromium", "Chromium"),
        ("Edge", "Microsoft Edge"),
        ("Brave", "BraveSoftware/Brave-Browser"),
        ("Vivaldi", "Vivaldi"),
    ];
    #[cfg(target_os = "linux")]
    let products = [
        ("Chrome", "google-chrome"),
        ("Chromium", "chromium"),
        ("Edge", "microsoft-edge"),
        ("Brave", "BraveSoftware/Brave-Browser"),
        ("Vivaldi", "vivaldi"),
    ];
    #[cfg(windows)]
    let products = [
        ("Chrome", "Google/Chrome/User Data"),
        ("Chromium", "Chromium/User Data"),
        ("Edge", "Microsoft/Edge/User Data"),
        ("Brave", "BraveSoftware/Brave-Browser/User Data"),
        ("Vivaldi", "Vivaldi/User Data"),
    ];
    for (product, suffix) in products {
        let base = cache.join(suffix);
        #[cfg(target_os = "macos")]
        let config = home.join("Library/Application Support").join(suffix);
        #[cfg(target_os = "linux")]
        let config = home.join(".config").join(suffix);
        #[cfg(windows)]
        let config = base.clone();
        let mut profiles = vec!["Default".to_string()];
        if local(&base) {
            for entry in fs::read_dir(&base).into_iter().flatten().take(128).flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.strip_prefix("Profile ").is_some_and(|v| v.parse::<u16>().is_ok()) && profiles.len() < 12 {
                    profiles.push(name);
                }
            }
        }
        for profile in profiles {
            let dir = base.join(&profile).join("Cache/Cache_Data");
            // Require a companion profile and either a split index or a block-file cache for Vivaldi.
            // Source discovery runs again when a move is confirmed.
            if product == "Vivaldi"
                && (!local(&config.join(&profile))
                    || !local(&dir)
                    || (!leftovers::indexed(&dir) && blockfile_cache(&dir).is_none()))
            {
                continue;
            }
            list.push(Source {
                home: home.to_path_buf(),
                label: format!("{product} · {profile}"),
                dir: dir.clone(),
                kind: Kind::Chromium,
                locks: vec![
                    config.join("SingletonLock"),
                    config.join("SingletonSocket"),
                    config.join("SingletonCookie"),
                    config.join("lockfile"),
                    dir.join("LOCK"),
                ],
            });
        }
    }
    #[cfg(target_os = "macos")]
    let (base, config) = (
        cache.join("Firefox/Profiles"),
        home.join("Library/Application Support/Firefox/Profiles"),
    );
    #[cfg(target_os = "linux")]
    let (base, config) = (cache.join("mozilla/firefox"), home.join(".mozilla/firefox"));
    #[cfg(windows)]
    let (base, config) = (
        cache.join("Mozilla/Firefox/Profiles"),
        home.join("AppData/Roaming/Mozilla/Firefox/Profiles"),
    );
    if local(&base) {
        for (index, e) in fs::read_dir(&base).into_iter().flatten().take(12).flatten().enumerate() {
            let profile = config.join(e.file_name());
            list.push(Source {
                home: home.to_path_buf(),
                label: format!("Firefox · profile {}", index + 1),
                dir: e.path().join("cache2/entries"),
                kind: Kind::Firefox,
                locks: vec![
                    profile.join("lock"),
                    profile.join(".parentlock"),
                    profile.join("parent.lock"),
                ],
            });
        }
    }
    list.extend(rules::extra_rule_sources(home, true));
    list
}

pub(super) struct Scan {
    pub picks: Vec<Pick>,
    pub sources: Vec<CareSource>,
    pub skipped: usize,
    pub limited: bool,
}

fn old_enough(target: &Target, kind: Kind) -> bool {
    target.identity.len > 0
        && target
            .identity
            .modified()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|t| t >= Duration::from_secs(kind.days() * 86400))
}
pub(super) fn home() -> Result<PathBuf> {
    let h = std::env::home_dir().ok_or_else(invalid)?;
    if !local(&h) {
        return Err(invalid());
    }
    h.canonicalize().map_err(|_| invalid())
}

// Resolve the catalogue once per operation rather than enumerating every
// other browser profile for each of thousands of selected entries.
#[derive(Default)]
pub(super) struct Rules {
    sources: Vec<Source>,
    editor_sample: Option<(String, Instant, bool)>,
    tool_sample: Option<(String, Instant, ToolUse)>,
    idle: Idle,
}

/// The processes that were open when the person said that nothing is installing.
pub(super) type Idle = HashMap<CareProgram, Processes>;

#[derive(Clone, PartialEq, Eq)]
pub(super) enum ToolUse {
    Free,
    /// Only the person can say whether these open programs are installing or building something.
    Ask(Vec<CareProgram>),
    Busy,
}

/// The programs to name beside a cache or build folder that needs an answer first.
pub(super) fn open_programs(source: &str) -> Option<Vec<CareProgram>> {
    match rules::tool(source)?.activity() {
        ToolActivity::Shared(open) => Some(sorted(open.into_keys())),
        _ => None,
    }
}

fn sorted(programs: impl Iterator<Item = CareProgram>) -> Vec<CareProgram> {
    let mut programs: Vec<_> = programs.collect();
    programs.sort();
    programs
}

impl Rules {
    pub(super) fn for_picks(items: &[Pick], idle: Idle) -> Self {
        let sources = items
            .first()
            .zip(home().ok())
            .map(|(item, home)| Self::resolve(&home, item))
            .unwrap_or_default();
        Self {
            sources,
            idle,
            ..Self::default()
        }
    }

    fn resolve(home: &Path, item: &Pick) -> Vec<Source> {
        match item.kind {
            Kind::Leftover | Kind::LeftoverBlock => leftovers::source(home, &item.source).into_iter().collect(),
            Kind::Copy | Kind::Project | Kind::ProjectFolder | Kind::CacheFolder => vec![],
            Kind::OldInstaller => rules::installer_source(home).into_iter().collect(),
            kind => sources(
                home,
                rules::rule_by_name(&item.source).map_or(
                    matches!(kind, Kind::Firefox | Kind::Chromium | Kind::ChromiumBlock),
                    |rule| rule.browser,
                ),
            ),
        }
    }

    /// For a question before anything changes. It can't approve a move.
    pub(super) fn for_tools(idle: Idle) -> Self {
        Self {
            idle,
            ..Self::default()
        }
    }

    /// Whether the package or build tool that owns this cache may be working with it.
    pub(super) fn tool_use(&mut self, item: &Pick) -> ToolUse {
        let Some(tool) = rules::tool(&item.source) else {
            return ToolUse::Free;
        };
        if let Some((name, at, found)) = &self.tool_sample {
            if name == &item.source && at.elapsed() < Duration::from_millis(250) {
                return found.clone();
            }
        }
        let found = match tool.activity() {
            ToolActivity::Closed => ToolUse::Free,
            ToolActivity::Open => ToolUse::Busy,
            // A process that started after the answer needs a new answer.
            ToolActivity::Shared(mut now) => {
                now.retain(|program, open| !self.idle.get(program).is_some_and(|seen| open.is_subset(seen)));
                if now.is_empty() {
                    ToolUse::Free
                } else {
                    ToolUse::Ask(sorted(now.into_keys()))
                }
            }
        };
        self.tool_sample = Some((item.source.clone(), Instant::now(), found.clone()));
        found
    }

    /// Whether a held item may go back to its own place.
    pub(super) fn restorable(&mut self, item: &Pick, held: &Target) -> bool {
        match item.kind {
            Kind::ProjectFolder | Kind::CacheFolder => held.open_dir().is_ok(),
            kind if kind.is_block() => held.open_block().is_ok() && blockfile_cache(&held.path()).is_some(),
            _ => self.known(item),
        }
    }

    pub(super) fn eligible(&mut self, item: &Pick) -> bool {
        self.known(item)
            && rules::rule_by_name(&item.source)
                .is_none_or(|rule| rules::rule_accepts_content(rule, &item.target.path()))
            // Reading a large folder takes time, so this comes last.
            && self.tool_use(item) == ToolUse::Free
    }

    fn known(&mut self, item: &Pick) -> bool {
        if !local(&item.target.parent.path) {
            return false;
        }
        if item.kind == Kind::ProjectFolder {
            let path = item.target.path();
            return rules::eligible_project_build_dir(&path, &AtomicBool::new(false)).is_some()
                && item.target.open_dir().is_ok();
        }
        if item.kind == Kind::CacheFolder {
            let (Some(rule), Ok(home)) = (rules::rule_by_name(&item.source), home()) else {
                return false;
            };
            return !super::super::activity::may_be_running(rule.app_processes)
                && rules::eligible_cache_folder(
                    rule,
                    &home.join(rule.place),
                    &item.target.path(),
                    &AtomicBool::new(false),
                )
                .is_some()
                && item.target.open_dir().is_ok();
        }
        if item.kind.is_folder() {
            let path = item.target.path();
            let base_kind = match item.kind {
                Kind::ChromiumBlock => Kind::Chromium,
                Kind::LeftoverBlock => Kind::Leftover,
                _ => return false,
            };
            let Some(source) = self
                .sources
                .iter()
                .find(|s| s.kind == base_kind && s.label == item.source && s.dir == path)
            else {
                return false;
            };
            return !source.locked()
                && !source.app_busy()
                && blockfile_cache(&path).is_some()
                && item.target.open_block().is_ok();
        }
        let min_days = rules::rule_by_name(&item.source)
            .map(|r| r.min_days)
            .unwrap_or_else(|| item.kind.days());
        if !rules::older_than_days(&item.target, min_days) {
            return false;
        }
        if item.kind == Kind::Project {
            return project::eligible(item);
        }
        let path = item.target.path();
        let Some(source) = self
            .sources
            .iter()
            .find(|s| s.kind == item.kind && s.label == item.source && s.accepts(&path))
        else {
            return false;
        };
        if source.locked() || !source.verified() {
            return false;
        }
        if source.needs_closed_app() {
            // Profile lock markers are checked for every entry. Also look for
            // running apps without repeatedly taking a full process snapshot.
            if let Some((name, at, blocked)) = &self.editor_sample {
                if name == &source.label && (*blocked || at.elapsed() < Duration::from_millis(250)) {
                    return !blocked;
                }
            }
            let blocked = source.app_busy();
            self.editor_sample = Some((source.label.clone(), Instant::now(), blocked));
            return !blocked;
        }
        true
    }
}

pub(super) fn first_file(dir: &Path) -> Option<PathBuf> {
    rules::first_regular_file(dir)
}

pub(super) fn what_comes_back(source: &str) -> Option<&'static str> {
    rules::rule_by_name(source).map(|rule| rule.what_comes_back)
}

/// Only these may be freed later without another question.
pub(super) fn released_later(item: &Pick) -> bool {
    item.kind.rebuilds()
        && rules::rule_by_name(&item.source).map_or(item.kind != Kind::SafeCache, |rule| {
            rule.risk == rules::Risk::Rebuilds && rule.disposal == rules::Disposal::OneClickDelete
        })
}

#[cfg(test)]
pub(super) fn eligible_at(home: &Path, item: &Pick) -> bool {
    Rules {
        sources: Rules::resolve(home, item),
        ..Rules::default()
    }
    .eligible(item)
}

pub(super) fn restricted(browser: bool, stop: &AtomicBool) -> Result<Scan> {
    // Browser profile discovery itself can trigger an OS prompt.
    let mut result = if browser {
        scan(Vec::new(), stop)?
    } else {
        scan(
            sources(&home()?, false)
                .into_iter()
                .filter(|s| s.kind != Kind::Script && !rules::rule_by_name(&s.label).is_some_and(|r| r.needs_protected))
                .collect(),
            stop,
        )?
    };
    result.sources.push(CareSource {
        name: if browser { "Browser profiles" } else { "Editor caches" }.into(),
        status: "Permission needed".into(),
        count: 0,
        waiting: None,
        returns: None,
    });
    Ok(result)
}

pub(super) fn discover(browser: bool, stop: &AtomicBool) -> Result<Scan> {
    scan(sources(&home()?, browser), stop)
}

/// Whole build folders, whole tool caches and old installers. They all go to the system Trash,
/// so they are never in one group with caches that can be freed at once.
pub(super) fn folders(protected: bool, personal: bool, stop: &AtomicBool) -> Result<Scan> {
    let home = home()?;
    let installers = personal.then(|| rules::installer_source(&home)).flatten();
    let mut result = scan(installers.into_iter().collect(), stop)?;
    let (picks, sources) = rules::discover_cache_folders(&home, protected, stop);
    result.picks.extend(picks);
    result.sources.extend(sources);
    if personal {
        let (picks, source) = rules::discover_project_build_dirs(&home, stop);
        result.picks.extend(picks);
        result.sources.push(source);
    } else {
        result.sources.push(CareSource {
            name: "Projects and installers".into(),
            status: "Permission needed".into(),
            count: 0,
            waiting: None,
            returns: None,
        });
    }
    if stop.load(Relaxed) {
        return Err(FfError::Cancelled);
    }
    Ok(result)
}

// Keep a single directory reader per active source. Alternating entries lets a smaller
// cache or a later browser profile appear even when the first cache fills a whole batch.
struct Walk {
    source: Source,
    pending: Vec<(PathBuf, usize)>,
    current: Option<(fs::ReadDir, usize)>,
    status: &'static str,
    locked: bool,
    waiting: CacheWait,
    picks: Vec<Pick>,
}

impl Walk {
    fn new(source: Source) -> Self {
        let mut pending = vec![];
        let mut picks = vec![];
        let mut waiting = CacheWait::default();
        let status = if let Err(status) = directory(&source.dir) {
            status
        } else if let Err(status) = source.lock_state() {
            status
        } else if matches!(source.kind, Kind::Chromium | Kind::Leftover) {
            if let Some(bytes) = blockfile_cache(&source.dir) {
                if source.locked() || source.app_busy() {
                    waiting.locked = bytes;
                    "In use or locked"
                } else if let Ok(target) = Target::new_dir(&source.dir, bytes) {
                    let kind = if source.kind == Kind::Chromium {
                        Kind::ChromiumBlock
                    } else {
                        Kind::LeftoverBlock
                    };
                    picks.push(Pick {
                        id: ff_jobs::id(),
                        source: source.label.clone(),
                        kind,
                        target,
                        keeper: None,
                    });
                    "Checked"
                } else {
                    "Partial"
                }
            } else if source.in_use() {
                if source.verified() {
                    pending.push((source.dir.clone(), 0));
                }
                "In use or locked"
            } else if !source.verified() {
                "Unverified cache layout"
            } else {
                pending.push((source.dir.clone(), 0));
                "Checked"
            }
        } else if source.in_use() {
            // Metadata only. A locked walk never creates a selectable item, even
            // when a later read error changes its display status to Partial.
            if source.verified() {
                pending.push((source.dir.clone(), 0));
            }
            "In use or locked"
        } else if !source.verified() {
            "Unverified cache layout"
        } else {
            pending.push((source.dir.clone(), 0));
            "Checked"
        };
        Self {
            source,
            pending,
            current: None,
            status,
            locked: status == "In use or locked",
            waiting,
            picks,
        }
    }

    fn active(&self) -> bool {
        self.current.is_some() || !self.pending.is_empty()
    }

    fn step(&mut self, count: &mut usize, skipped: &mut usize) {
        if self.current.is_none() {
            let Some((dir, level)) = self.pending.pop() else {
                return;
            };
            if !local(&dir) {
                *skipped += 1;
                self.status = "Partial";
                return;
            }
            let reader = match fs::read_dir(dir) {
                Ok(reader) => reader,
                Err(e) => {
                    *skipped += 1;
                    self.status = if e.kind() == std::io::ErrorKind::PermissionDenied {
                        "Not allowed"
                    } else {
                        "Partial"
                    };
                    return;
                }
            };
            self.current = Some((reader, level));
        }
        let Some((reader, level)) = self.current.as_mut() else {
            return;
        };
        let Some(entry) = reader.next() else {
            self.current = None;
            return;
        };
        *count += 1;
        let Ok(e) = entry else {
            self.status = "Partial";
            *skipped += 1;
            return;
        };
        let name = e.file_name();
        let n = name.to_string_lossy();
        if matches!(self.source.kind, Kind::SafeCache | Kind::OldInstaller) {
            let path = e.path();
            if rules::is_trap_path(&path) {
                return;
            }
            if let Ok(m) = fs::symlink_metadata(&path) {
                if m.is_dir() && ordinary(&m) {
                    let max_depth = rules::rule_by_name(&self.source.label).map_or(0, rules::walk_depth);
                    if *level < max_depth {
                        self.pending.push((path, *level + 1));
                    }
                    return;
                }
            }
        }
        if *level < self.source.kind.depth() {
            if self.source.kind.cache_dir(*level, &n) {
                if e.metadata().is_ok_and(|m| ordinary(&m) && m.is_dir()) {
                    self.pending.push((e.path(), *level + 1));
                } else {
                    self.status = "Partial";
                    *skipped += 1;
                }
            }
            return;
        }
        if !matches!(self.source.kind, Kind::SafeCache | Kind::OldInstaller) && !self.source.kind.matches(&n) {
            return;
        }
        if matches!(self.source.kind, Kind::SafeCache | Kind::OldInstaller) && !self.source.accepts(&e.path()) {
            return;
        }
        let Ok(target) = Target::new(&e.path()) else {
            self.status = "Partial";
            *skipped += 1;
            return;
        };
        if !self.source.accepts(&target.path())
            || rules::rule_by_name(&self.source.label)
                .is_some_and(|rule| !rules::rule_accepts_content(rule, &target.path()))
        {
            self.status = "Partial";
            *skipped += 1;
            return;
        }
        let min_days = rules::rule_by_name(&self.source.label)
            .map(|r| r.min_days)
            .unwrap_or_else(|| self.source.kind.days());
        let recent = !rules::older_than_days(&target, min_days);
        if recent || self.locked {
            *skipped += 1;
            let bucket = if recent {
                &mut self.waiting.recent
            } else {
                &mut self.waiting.locked
            };
            if let Some(size) = bucket
                .checked_add(target.identity.len)
                .filter(|s| *s <= super::super::MAX_BYTES)
            {
                *bucket = size;
            } else {
                self.status = "Partial";
            }
            return;
        }
        self.picks.push(Pick {
            id: ff_jobs::id(),
            source: self.source.label.clone(),
            kind: self.source.kind,
            target,
            keeper: None,
        });
    }
}

pub(super) fn scan(sources: Vec<Source>, stop: &AtomicBool) -> Result<Scan> {
    scan_up_to(sources, stop, MAX_ITEMS)
}

fn scan_up_to(sources: Vec<Source>, stop: &AtomicBool, item_limit: usize) -> Result<Scan> {
    let mut scan = Scan {
        picks: vec![],
        sources: vec![],
        skipped: 0,
        limited: false,
    };
    let mut count = 0;
    let mut found = 0;
    let mut receipt_size = 128;
    let start = Instant::now();
    let mut walks = Vec::new();
    for source in sources {
        if stop.load(Relaxed) {
            return Err(FfError::Cancelled);
        }
        if start.elapsed() > Duration::from_secs(15) {
            scan.limited = true;
            break;
        }
        walks.push(Walk::new(source));
    }
    'review: while walks.iter().any(Walk::active) {
        for walk in walks.iter_mut().filter(|walk| walk.active()) {
            if stop.load(Relaxed) {
                return Err(FfError::Cancelled);
            }
            if count >= 100_000 || start.elapsed() > Duration::from_secs(15) || found >= item_limit {
                scan.limited = true;
                break 'review;
            }
            let before = walk.picks.len();
            walk.step(&mut count, &mut scan.skipped);
            if walk.picks.len() > before {
                // A very long account path may fill the record before the item
                // count does. Never offer a group that cannot be journalled.
                receipt_size += serde_json::to_vec(&walk.picks[before]).map_err(|_| invalid())?.len() + 1;
                if receipt_size > super::MAX_RECEIPT {
                    walk.picks.pop();
                    scan.limited = true;
                    break 'review;
                }
                found += 1;
            }
        }
    }
    for walk in walks {
        let status = if walk.active() { "Partial" } else { walk.status };
        scan.sources.push(CareSource {
            returns: None,
            waiting: (walk.waiting.recent != 0 || walk.waiting.locked != 0).then_some(walk.waiting),
            name: walk.source.label,
            status: status.into(),
            count: walk.picks.len(),
        });
        scan.picks.extend(walk.picks);
    }
    Ok(scan)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn canonical_directory_checks_distinguish_absence_and_blocked_ancestors() {
        let home = tempfile::tempdir().unwrap();
        let base = home.path().canonicalize().unwrap();
        let profile = base.join("Cache #1").join("Local");
        fs::create_dir_all(&profile).unwrap();
        assert_eq!(directory(&profile), Ok(()));
        assert_eq!(directory(&profile.join("missing")), Err("Missing"));
        fs::write(profile.join("file"), b"keep").unwrap();
        assert_eq!(
            directory(&profile.join("file").join("nested")),
            Err("Missing or unavailable")
        );
        // PathBuf::join normalises ".." for verbatim paths, so preserve the original spelling here.
        let mut upward = profile.as_os_str().to_owned();
        upward.push(std::path::MAIN_SEPARATOR_STR);
        upward.push("..");
        assert!(!local(Path::new(&upward)));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&profile, base.join("redirect")).unwrap();
            assert_eq!(directory(&base.join("redirect/missing")), Err("Missing or unavailable"));
        }
    }

    #[cfg(windows)]
    #[test]
    fn verbatim_drive_root_is_checked_without_probing_the_bare_device_prefix() {
        use std::path::{Component, Prefix};

        let home = tempfile::Builder::new().prefix("care-home-").tempdir().unwrap();
        let raw = home.path().join("Downloads");
        fs::create_dir(&raw).unwrap();
        let canonical = raw.canonicalize().unwrap();
        let Some(Component::Prefix(prefix)) = canonical.components().next() else {
            panic!("a canonical Windows path has a drive prefix");
        };
        assert!(matches!(prefix.kind(), Prefix::VerbatimDisk(_)));
        assert!(!local(Path::new(prefix.as_os_str())));
        assert!(local(canonical.ancestors().last().unwrap()));
        assert!(local(&raw));
        assert!(local(&canonical));

        let file = raw.join("fixture.txt");
        fs::write(&file, b"local").unwrap();
        let selected = Target::new(&file).unwrap();
        assert_eq!(selected.parent.path, canonical);
        assert!(local(&selected.parent.path));
        assert!(Target::new(&selected.path()).is_ok());
    }

    #[test]
    fn one_large_cache_cannot_fill_the_batch_before_the_next_profile_is_seen() {
        let d = tempfile::tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        let profile = |name: &str, count: usize| {
            let dir = home.join(name);
            fs::create_dir(&dir).unwrap();
            for index in 0..count {
                let target = dir.join(format!("{index:016x}_0"));
                fs::write(&target, b"synthetic").unwrap();
                fs::File::options()
                    .write(true)
                    .open(&target)
                    .unwrap()
                    .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(100000))
                    .unwrap();
            }
            Source {
                home: home.clone(),
                dir,
                kind: Kind::Chromium,
                label: name.into(),
                locks: vec![],
            }
        };
        let limit = 128;
        let sources = vec![profile("Large", limit + 1), profile("Small", 1)];
        let result = scan_up_to(sources, &AtomicBool::new(false), limit).unwrap();
        assert!(result.limited);
        assert_eq!(result.picks.len(), limit);
        assert_eq!(result.sources[0].status, "Partial");
        assert_eq!(result.sources[0].count, limit - 1);
        assert_eq!(result.sources[1].status, "Checked");
        assert_eq!(result.sources[1].count, 1);
        assert_eq!(result.picks.last().unwrap().source, "Small");
    }

    #[test]
    fn editor_bytecode_requires_a_real_profile_both_indexes_and_no_locks() {
        let d = tempfile::tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        let scripts = sources(&home, false)
            .into_iter()
            .filter(|s| s.kind == Kind::Script)
            .collect::<Vec<_>>();
        assert_eq!(scripts.len(), 4);
        for app in ["VS Code", "VSCodium", "Cursor", "Windsurf"] {
            assert!(scripts
                .iter()
                .any(|source| source.label == format!("{app} · compiled scripts")));
        }
        for source in scripts {
            let dir = &source.dir;
            fs::create_dir_all(dir.join("index-dir")).unwrap();
            let js = dir.join("0123456789abcdef_0");
            fs::write(&js, b"compiled").unwrap();
            assert!(source.accepts(&js));
            for name in [
                "storage.json",
                "Cookies",
                "workspace.json",
                "0123456789abcdef_1",
                "0123456789abcdef_0.txt",
            ] {
                assert!(!source.accepts(&dir.join(name)));
            }
            assert!(!source.verified());
            fs::write(dir.join("index"), b"metadata").unwrap();
            fs::write(dir.join("index-dir/the-real-index"), b"metadata").unwrap();
            assert!(!source.verified());
            let profile = dir.parent().unwrap().parent().unwrap();
            fs::create_dir(profile.join("User")).unwrap();
            assert!(source.verified());
            assert!(!source.locked());
            fs::write(profile.join("SingletonLock"), b"editor").unwrap();
            assert!(source.locked());
            assert!(!source.accepts(&profile.join("User/0123456789abcdef_0")));
            fs::remove_file(dir.join("index")).unwrap();
            assert!(!source.verified());
        }
    }

    #[test]
    fn vivaldi_needs_its_own_profile_and_index_even_after_preview() {
        let d = tempfile::tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        #[cfg(target_os = "linux")]
        let (cache, profile) = (".cache/vivaldi", ".config/vivaldi");
        #[cfg(target_os = "macos")]
        let (cache, profile) = ("Library/Caches/Vivaldi", "Library/Application Support/Vivaldi");
        #[cfg(windows)]
        let (cache, profile) = ("AppData/Local/Vivaldi/User Data", "AppData/Local/Vivaldi/User Data");
        let dir = home.join(cache).join("Default/Cache/Cache_Data");
        let root = home.join(profile);
        fs::create_dir_all(root.join("Default")).unwrap();
        fs::create_dir_all(dir.join("index-dir")).unwrap();
        let target = dir.join("0123456789abcdef_0");
        fs::write(&target, b"synthetic").unwrap();
        fs::File::options()
            .write(true)
            .open(&target)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(100000))
            .unwrap();
        let discover = || scan(sources(&home, true), &AtomicBool::new(false)).unwrap();
        assert!(discover().picks.is_empty());
        fs::write(dir.join("index"), b"index").unwrap();
        let index = dir.join("index-dir/the-real-index");
        fs::write(&index, b"index").unwrap();
        let result = discover();
        let item = &result.picks[0];
        assert_eq!(item.source, "Vivaldi · Default");
        assert!(eligible_at(&home, item));
        let lock = root.join("SingletonCookie");
        fs::write(&lock, b"lock").unwrap();
        assert!(!eligible_at(&home, item));
        fs::remove_file(lock).unwrap();
        fs::remove_file(index).unwrap();
        assert!(!eligible_at(&home, item));
        assert!(discover().picks.is_empty());
    }

    #[test]
    fn only_old_cache_records_match_and_a_browser_lock_vetoes_the_review() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().canonicalize().unwrap();
        let target = dir.join("0123456789abcdef_0");
        fs::write(&target, b"synthetic").unwrap();
        fs::File::options()
            .write(true)
            .open(&target)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(100000))
            .unwrap();
        fs::write(dir.join("Cookies"), b"protected").unwrap();
        fs::write(dir.join("0123456789abcdef_1"), b"fresh").unwrap();
        let check = || {
            scan(
                vec![Source {
                    home: dir.clone(),
                    dir: dir.clone(),
                    kind: Kind::Chromium,
                    label: "Browser".into(),
                    locks: vec![dir.join("lock")],
                }],
                &AtomicBool::new(false),
            )
            .unwrap()
        };
        let open = check();
        assert_eq!(open.picks.len(), 1);
        assert_eq!(open.sources[0].waiting.as_ref().unwrap().recent, 5);
        fs::write(dir.join("lock"), b"").unwrap();
        let blocked = check();
        assert!(blocked.picks.is_empty());
        let waiting = blocked.sources[0].waiting.as_ref().unwrap();
        assert_eq!(waiting.recent, 5);
        assert_eq!(waiting.locked, 9);
        assert_eq!(blocked.sources[0].status, "In use or locked");
        assert!(Kind::Npm.matches(&"a".repeat(124)));
        assert!(Kind::Pip.matches(&format!("{}.body", "a".repeat(56))));
        assert!(!Kind::Firefox.matches("sessionstore.jsonlz4"));
    }

    #[test]
    fn windows_chromium_blockfile_cache_moves_as_whole_folder_when_closed_and_never_mixes_personal_files() {
        let d = tempfile::Builder::new().prefix("care-blockfile-").tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        let cache = home.join("Chrome/Default/Cache/Cache_Data");
        fs::create_dir_all(&cache).unwrap();

        let index_magic = 0xC103_CAC3_u32.to_le_bytes();
        let block_magic = 0xC104_CAC3_u32.to_le_bytes();
        let mut idx = index_magic.to_vec();
        idx.extend_from_slice(&[0u8; 64]);
        fs::write(cache.join("index"), &idx).unwrap();
        for i in 0..4 {
            let mut blk = block_magic.to_vec();
            blk.extend_from_slice(&[i as u8; 128]);
            fs::write(cache.join(format!("data_{i}")), &blk).unwrap();
        }
        fs::write(cache.join("f_000001"), b"external cached body").unwrap();
        fs::write(cache.join("f_0a1b2c"), b"second cached body").unwrap();

        let make_source = |locks: Vec<PathBuf>, kind: Kind, label: &str| Source {
            home: home.clone(),
            dir: cache.clone(),
            kind,
            label: label.into(),
            locks,
        };

        // 1. Recognises the whole block-file folder as one pick (not per-file).
        let found = scan(
            vec![make_source(vec![], Kind::Chromium, "Vivaldi · Default")],
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(found.picks.len(), 1, "block-file cache must be one folder pick");
        assert_eq!(found.picks[0].kind, Kind::ChromiumBlock);
        assert_eq!(found.picks[0].target.path(), cache);
        assert!(found.picks[0].kind.discardable() && released_later(&found.picks[0]));

        // 2. Chromium-based app leftovers (Slack, Discord) also recognise block-file folders as Trash-only.
        let leftover_found = scan(
            vec![make_source(vec![], Kind::Leftover, "Slack")],
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(leftover_found.picks.len(), 1);
        assert_eq!(leftover_found.picks[0].kind, Kind::LeftoverBlock);
        assert!(leftover_found.picks[0].kind.trashable() && !leftover_found.picks[0].kind.discardable());

        // 3. Any personal or unexpected file inside Cache_Data vetoes the entire folder.
        fs::write(cache.join("Cookies"), b"secret").unwrap();
        let contaminated = scan(
            vec![make_source(vec![], Kind::Chromium, "Vivaldi · Default")],
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(contaminated.picks.is_empty());
        fs::remove_file(cache.join("Cookies")).unwrap();

        // 4. Mixing a Simple Cache entry vetoes the block-file rule.
        fs::write(cache.join("0123456789abcdef_0"), b"mixed").unwrap();
        let mixed = scan(
            vec![make_source(vec![], Kind::Chromium, "Vivaldi · Default")],
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(mixed.picks.iter().all(|p| p.target.path() != cache));
        fs::remove_file(cache.join("0123456789abcdef_0")).unwrap();

        // 5. Active browser lock vetoes the block-file cache.
        let lock = home.join("Chrome/lockfile");
        fs::write(&lock, b"busy").unwrap();
        let locked = scan(
            vec![make_source(vec![lock.clone()], Kind::Chromium, "Vivaldi · Default")],
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(locked.picks.is_empty());
        assert_eq!(locked.sources[0].status, "In use or locked");
        fs::remove_file(&lock).unwrap();

        // 6. Whole-folder move to Recovery, restart discovery, restore, and verified file-by-file discard.
        use crate::system_care::cleanup::{self, move_file};
        let pick = &found.picks[0];
        let root = cleanup::vault(&home, true).unwrap();
        let batch = ff_jobs::id();
        let receipt = cleanup::Receipt {
            when: cleanup::now(),
            picks: vec![pick.clone()],
        };
        let dir = cleanup::journal(&root, &batch, &receipt).unwrap();
        let held = pick.held(&dir).unwrap();
        move_file::move_dir(&pick.target, &held).unwrap();
        assert!(!cache.exists());
        let rec = cleanup::Cleanup::default().recovery(&home).unwrap();
        assert_eq!(rec.batches.len(), 1);
        assert!(rec.batches[0].cache);
        assert_eq!(rec.batches[0].items.len(), 1);
        // Restore whole folder back intact.
        move_file::move_dir(&held, &pick.target).unwrap();
        assert_eq!(fs::read(cache.join("f_000001")).unwrap(), b"external cached body");
        // Move again and permanently discard file by file.
        move_file::move_dir(&pick.target, &held).unwrap();
        // A removal that stopped halfway can be finished, also after Finder showed the folder.
        fs::remove_file(held.path().join("data_1")).unwrap();
        fs::rename(held.path().join("data_2"), held.path().join("pending-data_2")).unwrap();
        fs::write(held.path().join(".DS_Store"), b"view").unwrap();
        fs::write(held.path().join("Cookies"), b"secret").unwrap();
        assert!(move_file::discard_block_dir(&held).is_err());
        assert!(held.path().join("f_000001").exists());
        fs::remove_file(held.path().join("Cookies")).unwrap();
        fs::write(root.path.join(".DS_Store"), b"view").unwrap();
        fs::write(dir.path.join(".DS_Store"), b"view").unwrap();
        move_file::discard_block_dir(&held).unwrap();
        assert!(!held.path().exists());
        let rec = cleanup::Cleanup::default().recovery(&home).unwrap();
        assert_eq!((rec.batches.len(), rec.unavailable), (0, 0));
        cleanup::capacity(&root, 1).unwrap();
        assert!(!dir.path.exists());
    }
}
