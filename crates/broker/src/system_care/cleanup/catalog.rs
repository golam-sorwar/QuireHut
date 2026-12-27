//! Only recognise disposable, versioned cache layouts in the current account.
//! Preferences, cookies, site storage, session files and databases are outside these rules.
mod downloads;
mod extra;
use super::{invalid, leftovers, ordinary, CareSource, Pick, Target, MAX_ITEMS};
pub(crate) use extra::extra_sources;
use ff_core::{FfError, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Kind {
    Copy,
    Leftover,
    Thumbnail,
    Chromium,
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
                | Self::Chromium
                | Self::Firefox
                | Self::Npm
                | Self::Pip
                | Self::Brew
                | Self::Cargo
                | Self::Composer
                | Self::Go
        )
    }
    fn days(self) -> u64 {
        match self {
            Self::Chromium | Self::Firefox => 7,
            _ => 30,
        }
    }
    fn matches(self, name: &str) -> bool {
        let hex = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit());
        match self {
            Self::Thumbnail => name.strip_suffix(".png").is_some_and(|s| hex(s, 32)),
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
            Self::Copy => false,
        }
    }
}
pub(super) struct Source {
    pub label: String,
    pub dir: PathBuf,
    pub kind: Kind,
    pub locks: Vec<PathBuf>,
}
impl Source {
    fn locked(&self) -> bool {
        self.locks
            .iter()
            .any(|p| !matches!(fs::symlink_metadata(p),Err(e) if e.kind()==std::io::ErrorKind::NotFound))
    }
    fn accepts(&self, p: &Path) -> bool {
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
                && self.kind.companions(&self.dir, rel)
        })
    }
}
pub(super) fn local(dir: &Path) -> bool {
    directory(dir).is_ok()
}

// Check each parent before addressing its children. Only an absent entry
// under readable, local parents counts as a missing source.
fn directory(dir: &Path) -> std::result::Result<(), &'static str> {
    if !dir.is_absolute() {
        return Err("Missing or unavailable");
    }
    #[cfg(windows)]
    if !super::super::apps::fixed_drive(dir) {
        return Err("Missing or unavailable");
    }
    let mut parent = PathBuf::new();
    for component in dir.components() {
        parent.push(component);
        if !parent.is_absolute() {
            continue;
        }
        match fs::symlink_metadata(&parent) {
            Ok(m) if m.is_dir() && ordinary(&m) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err("Missing"),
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
            // Require a companion profile and a split index for each newly supported layout.
            // Source discovery runs again when a move is confirmed.
            if product == "Vivaldi" && (!local(&config.join(&profile)) || !local(&dir) || !leftovers::indexed(&dir)) {
                continue;
            }
            list.push(Source {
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

pub(super) fn eligible(item: &Pick) -> bool {
    let Ok(h) = home() else {
        return false;
    };
    eligible_at(&h, item)
}

pub(super) fn eligible_at(home: &Path, item: &Pick) -> bool {
    let browser = matches!(item.kind, Kind::Firefox | Kind::Chromium);
    let path = item.target.path();
    local(&item.target.parent.path)
        && old_enough(&item.target, item.kind)
        && if item.kind == Kind::Leftover {
            leftovers::source(home, &item.source)
                .is_some_and(|s| s.accepts(&path) && !s.locked() && leftovers::indexed(&s.dir))
        } else {
            sources(home, browser)
                .into_iter()
                .any(|s| s.kind == item.kind && s.accepts(&path) && !s.locked())
        }
}

pub(super) fn discover(browser: bool, stop: &AtomicBool) -> Result<Scan> {
    scan(sources(&home()?, browser), stop)
}

// Keep a single directory reader per active source. Alternating entries lets a smaller
// cache or a later browser profile appear even when the first cache fills a whole batch.
struct Walk {
    source: Source,
    pending: Vec<(PathBuf, usize)>,
    current: Option<(fs::ReadDir, usize)>,
    status: &'static str,
    picks: Vec<Pick>,
}

impl Walk {
    fn new(source: Source) -> Self {
        let mut pending = vec![];
        let status = if let Err(status) = directory(&source.dir) {
            status
        } else if source.locked() {
            "In use or locked"
        } else if source.kind == Kind::Leftover && !leftovers::indexed(&source.dir) {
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
            picks: vec![],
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
            let Ok(reader) = fs::read_dir(dir) else {
                *skipped += 1;
                self.status = "Partial";
                return;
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
        if !self.source.kind.matches(&n) {
            return;
        }
        let Ok(target) = Target::new(&e.path()) else {
            self.status = "Partial";
            *skipped += 1;
            return;
        };
        if !old_enough(&target, self.source.kind) {
            *skipped += 1;
            return;
        }
        if !self.source.accepts(&target.path()) {
            self.status = "Partial";
            *skipped += 1;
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
    let mut scan = Scan {
        picks: vec![],
        sources: vec![],
        skipped: 0,
        limited: false,
    };
    let mut count = 0;
    let mut found = 0;
    let start = Instant::now();
    let mut walks = Vec::new();
    for source in sources {
        if stop.load(Relaxed) {
            return Err(FfError::Cancelled);
        }
        if start.elapsed() > Duration::from_secs(5) {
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
            if count >= 20_000 || start.elapsed() > Duration::from_secs(5) || found >= MAX_ITEMS {
                scan.limited = true;
                break 'review;
            }
            let before = walk.picks.len();
            walk.step(&mut count, &mut scan.skipped);
            found += walk.picks.len() - before;
        }
    }
    for walk in walks {
        let status = if walk.active() { "Partial" } else { walk.status };
        scan.sources.push(CareSource {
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
                dir,
                kind: Kind::Chromium,
                label: name.into(),
                locks: vec![],
            }
        };
        let sources = vec![profile("Large", MAX_ITEMS + 1), profile("Small", 1)];
        let result = scan(sources, &AtomicBool::new(false)).unwrap();
        assert!(result.limited);
        assert_eq!(result.picks.len(), MAX_ITEMS);
        assert_eq!(result.sources[0].status, "Partial");
        assert_eq!(result.sources[0].count, MAX_ITEMS - 1);
        assert_eq!(result.sources[1].status, "Checked");
        assert_eq!(result.sources[1].count, 1);
        assert_eq!(result.picks.last().unwrap().source, "Small");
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
                    dir: dir.clone(),
                    kind: Kind::Chromium,
                    label: "Browser".into(),
                    locks: vec![dir.join("lock")],
                }],
                &AtomicBool::new(false),
            )
            .unwrap()
        };
        assert_eq!(check().picks.len(), 1);
        fs::write(dir.join("lock"), b"").unwrap();
        assert_eq!(check().picks.len(), 0);
        assert!(Kind::Npm.matches(&"a".repeat(124)));
        assert!(Kind::Pip.matches(&format!("{}.body", "a".repeat(56))));
        assert!(!Kind::Firefox.matches("sessionstore.jsonlz4"));
    }
}
