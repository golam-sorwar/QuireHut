//! An explicit size check. No file opens, model parsing, folder grants or cleanup plans.
use super::{directory, home, local, ordinary, FfError, Kind, Result};
use crate::system_care::{key, label, MAX_BYTES};
use serde::Serialize;
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::{Duration, Instant, UNIX_EPOCH},
};
use ts_rs::TS;

const MODEL_LIMIT: usize = 32;
const PER_SOURCE: usize = 4096;

#[derive(Serialize, TS)]
#[ts(export)]
pub(crate) struct CareExtraReview {
    sources: Vec<CareExtraSource>,
}

#[derive(Serialize, TS)]
#[ts(export)]
struct CareExtraSource {
    name: String,
    status: String,
    bytes: Option<u64>,
    files: usize,
    models: Vec<CareLocalModel>,
}

#[derive(Serialize, TS)]
#[ts(export)]
struct CareLocalModel {
    name: String,
    bytes: u64,
    modified: Option<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Layout {
    Studio,
    Hub,
    Gradle,
    NuGet,
    Editor,
    Logs,
    Reports,
    Managed,
    Web,
}

impl Layout {
    fn descend(self, depth: usize, name: &str) -> bool {
        if name.starts_with('.') || name.len() > 160 {
            return false;
        }
        match self {
            Self::Studio => depth < 2,
            Self::Hub => match depth {
                0 => name.starts_with("models--") && name.len() > 8,
                1 => name == "blobs",
                _ => false,
            },
            Self::Gradle => match depth {
                0 => name.starts_with("gradle-") && (name.ends_with("-bin") || name.ends_with("-all")),
                1 => name.bytes().all(|c| c.is_ascii_alphanumeric()),
                2 => name.starts_with("gradle-"),
                3 => name == "lib",
                4 => matches!(name, "plugins" | "agents"),
                _ => false,
            },
            Self::NuGet => depth == 0,
            Self::Editor | Self::Logs => false,
            Self::Reports => depth < 2,
            Self::Managed | Self::Web => depth < 6,
        }
    }

    fn accepts(self, depth: usize, name: &str) -> bool {
        match self {
            Self::Studio => depth == 2 && !name.starts_with('.') && name.ends_with(".gguf"),
            Self::Hub => depth == 2 && matches!(name.len(), 40 | 64) && name.bytes().all(|c| c.is_ascii_hexdigit()),
            Self::Gradle => {
                (depth == 2 && name.starts_with("gradle-") && name.ends_with(".zip"))
                    || (matches!(depth, 4 | 5) && name.ends_with(".jar"))
            }
            Self::NuGet => depth == 1 && name.ends_with(".dat"),
            Self::Editor => depth == 0 && Kind::Chromium.matches(name),
            Self::Reports => [".log", ".crash", ".ips", ".dmp", ".log.1"]
                .iter()
                .any(|suffix| name.ends_with(suffix)),
            Self::Managed => !name.starts_with('.'),
            Self::Web => {
                Kind::Chromium.matches(name) || name.len() == 40 && name.bytes().all(|c| c.is_ascii_hexdigit())
            }
            Self::Logs => {
                depth == 0
                    && (name == "server.log"
                        || name
                            .strip_prefix("server-")
                            .and_then(|s| s.strip_suffix(".log"))
                            .is_some_and(|s| s.parse::<u16>().is_ok()))
            }
        }
    }
}

fn locations(home: &Path) -> Vec<(&'static str, PathBuf, Layout)> {
    let nuget = if cfg!(windows) {
        "AppData/Local/NuGet/v3-cache"
    } else {
        ".local/share/NuGet/http-cache"
    };
    let mut list = vec![
        ("LM Studio", home.join(".lmstudio/models"), Layout::Studio),
        ("Hugging Face", home.join(".cache/huggingface/hub"), Layout::Hub),
        ("NuGet", home.join(nuget), Layout::NuGet),
        ("Gradle", home.join(".gradle/wrapper/dists"), Layout::Gradle),
    ];
    if !cfg!(target_os = "linux") {
        let path = if cfg!(windows) {
            "AppData/Local/Ollama"
        } else {
            ".ollama/logs"
        };
        list.push(("Ollama", home.join(path), Layout::Logs));
    }
    let base = home.join(if cfg!(target_os = "macos") {
        "Library/Application Support"
    } else if cfg!(windows) {
        "AppData/Roaming"
    } else {
        ".config"
    });
    for (name, dir) in [
        ("Visual Studio Code", "Code"),
        ("VSCodium", "VSCodium"),
        ("Cursor", "Cursor"),
        ("Windsurf", "Windsurf"),
        ("Slack", "Slack"),
        ("Discord", "discord"),
        ("Obsidian", "obsidian"),
    ] {
        list.push((name, base.join(dir).join("Cache/Cache_Data"), Layout::Editor));
    }
    // These are estimates for the owning application. None of these roots
    // can mint a token or add an item to a move or deletion plan.
    let locations: &[(&str, &str, Layout)] = if cfg!(target_os = "macos") {
        &[
            (
                "Safari page cache",
                "Library/Containers/com.apple.Safari/Data/Library/Caches/com.apple.Safari/WebKitCache",
                Layout::Web,
            ),
            ("Arc page cache", "Library/Caches/Arc/User Data", Layout::Web),
            (
                "Opera page cache",
                "Library/Caches/com.operasoftware.Opera",
                Layout::Web,
            ),
            (
                "Spotify cache and offline music",
                "Library/Caches/com.spotify.client",
                Layout::Managed,
            ),
            ("Zoom cache", "Library/Caches/us.zoom.xos", Layout::Managed),
            ("App logs and crash reports", "Library/Logs", Layout::Reports),
            (
                "Xcode build folders",
                "Library/Developer/Xcode/DerivedData",
                Layout::Managed,
            ),
        ]
    } else if cfg!(windows) {
        &[
            (
                "Opera page cache",
                "AppData/Local/Opera Software/Opera Stable",
                Layout::Web,
            ),
            (
                "Arc page cache",
                "AppData/Local/Packages/TheBrowserCompany.Arc_ttt1ap7aakyb4/LocalCache/Local/Arc/User Data",
                Layout::Web,
            ),
            (
                "Spotify cache and offline music",
                "AppData/Local/Spotify/Storage",
                Layout::Managed,
            ),
            (
                "App logs and crash reports",
                "AppData/Local/CrashDumps",
                Layout::Reports,
            ),
            (
                "Visual Studio cache",
                "AppData/Local/Microsoft/VisualStudio/ComponentModelCache",
                Layout::Managed,
            ),
        ]
    } else {
        &[
            ("Opera page cache", ".cache/opera", Layout::Web),
            ("Spotify cache and offline music", ".cache/spotify", Layout::Managed),
            ("Zoom cache", ".cache/zoom", Layout::Managed),
            ("App logs and crash reports", ".local/state", Layout::Reports),
        ]
    };
    list.extend(
        locations
            .iter()
            .map(|(name, path, layout)| (*name, home.join(path), *layout)),
    );
    list
}

impl CareExtraSource {
    fn add(&mut self, layout: Layout, root: &Path, file: &Path, m: &fs::Metadata) -> bool {
        let Some(total) = self.bytes.unwrap_or(0).checked_add(m.len()).filter(|n| *n <= MAX_BYTES) else {
            return false;
        };
        if matches!(layout, Layout::Hub | Layout::Studio) {
            let name = if layout == Layout::Hub {
                let Some(component) = file.strip_prefix(root).ok().and_then(|p| p.iter().next()) else {
                    return false;
                };
                label(component).trim_start_matches("models--").replace("--", " · ")
            } else {
                label(file.file_name().unwrap_or_default())
            };
            let modified = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|t| t.as_millis() as u64)
                .filter(|n| *n <= MAX_BYTES);
            if let Some(model) = self.models.iter_mut().find(|row| row.name == name) {
                // A Hub model spans several blobs. GGUF files with the same leaf
                // in different directories are distinct, even if labels coincide.
                if layout != Layout::Hub {
                    return false;
                }
                model.bytes += m.len();
                model.modified = model.modified.zip(modified).map(|(a, b)| a.max(b));
            } else {
                if self.models.len() >= MODEL_LIMIT {
                    return false;
                }
                self.models.push(CareLocalModel {
                    name,
                    bytes: m.len(),
                    modified,
                });
            }
        }
        self.bytes = Some(total);
        self.files += 1;
        true
    }
}

fn inspect(name: &str, root: &Path, layout: Layout, stop: &AtomicBool, until: Instant) -> Result<CareExtraSource> {
    let mut source = CareExtraSource {
        name: name.into(),
        status: "Checked".into(),
        bytes: None,
        files: 0,
        models: vec![],
    };
    if let Err(state) = directory(root) {
        source.status = state.into();
        return Ok(source);
    }
    if layout == Layout::Editor
        && (!local(&root.join("index-dir"))
            || !["index", "index-dir/the-real-index"].iter().all(|entry| {
                fs::symlink_metadata(root.join(entry)).is_ok_and(|m| ordinary(&m) && m.is_file() && m.len() > 0)
            }))
    {
        source.status = "Unverified".into();
        return Ok(source);
    }
    let device = fs::symlink_metadata(root).ok().and_then(|m| key(&m)).map(|k| k.0);
    let mut todo = vec![(root.to_path_buf(), 0)];
    let mut seen = HashSet::new();
    let mut left = PER_SOURCE;
    let mut partial = false;
    'folders: while let Some((dir, depth)) = todo.pop() {
        if stop.load(Relaxed) {
            return Err(FfError::Cancelled);
        }
        if left == 0 || Instant::now() >= until {
            partial = true;
            break;
        }
        if !local(&dir) {
            partial = true;
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            partial = true;
            continue;
        };
        for entry in entries {
            if stop.load(Relaxed) {
                return Err(FfError::Cancelled);
            }
            if left == 0 || Instant::now() >= until {
                partial = true;
                break 'folders;
            }
            left -= 1;
            let Ok(entry) = entry else {
                partial = true;
                continue;
            };
            let leaf = entry.file_name();
            let Some(name) = leaf.to_str() else {
                partial = true;
                continue;
            };
            if !layout.descend(depth, name) && !layout.accepts(depth, name) {
                continue;
            }
            let Ok(m) = entry.metadata() else {
                partial = true;
                continue;
            };
            if !ordinary(&m) || key(&m).is_some_and(|k| Some(k.0) != device || !seen.insert(k)) {
                partial = true;
                continue;
            }
            if m.is_dir() && layout.descend(depth, name) {
                todo.push((entry.path(), depth + 1));
            } else if m.is_file() && layout.accepts(depth, name) && !source.add(layout, root, &entry.path(), &m) {
                partial = true;
                break 'folders;
            }
        }
    }
    if partial {
        source.status = "Partial".into();
    }
    source.models.sort_by_key(|m| std::cmp::Reverse(m.bytes));
    Ok(source)
}

#[cfg(test)]
fn review(home: &Path, stop: &AtomicBool) -> Result<CareExtraReview> {
    authorised_review(home, true, stop)
}
fn authorised_review(home: &Path, protected: bool, stop: &AtomicBool) -> Result<CareExtraReview> {
    let until = Instant::now() + Duration::from_secs(3);
    let mut sources = vec![];
    for (name, dir, layout) in locations(home) {
        if stop.load(Relaxed) {
            return Err(FfError::Cancelled);
        }
        if !protected && dir.starts_with(home.join("Library")) {
            sources.push(CareExtraSource {
                name: name.into(),
                status: "Permission needed".into(),
                bytes: None,
                files: 0,
                models: vec![],
            });
        } else {
            sources.push(inspect(name, &dir, layout, stop, until)?);
        }
    }
    sources.sort_by_key(|s| std::cmp::Reverse(s.bytes));
    Ok(CareExtraReview { sources })
}

pub(crate) fn extra_sources(protected: bool, stop: &AtomicBool) -> Result<CareExtraReview> {
    authorised_review(&home()?, protected, stop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    #[test]
    fn managed_locations_report_only_estimates_without_exposing_log_names_or_browser_secrets() {
        let d = tempfile::tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        let roots = locations(&home);
        for (name, path, _) in &roots {
            match *name {
                "App logs and crash reports" => {
                    make(&path.join("private/project.ips"), b"report");
                    make(&path.join("private/draft"), b"secret");
                }
                "Opera page cache" => {
                    make(&path.join("Cache/Cache_Data/abcdef0123456789_0"), b"data");
                    make(&path.join("Cookies"), b"secret");
                }
                "Spotify cache and offline music" => make(&path.join("album/offline.dat"), b"audio"),
                _ => {}
            }
        }
        let result = review(&home, &AtomicBool::new(false)).unwrap();
        let amount = |name| result.sources.iter().find(|row| row.name == name).unwrap().bytes;
        assert_eq!(amount("App logs and crash reports"), Some(6));
        assert_eq!(amount("Opera page cache"), Some(4));
        assert_eq!(amount("Spotify cache and offline music"), Some(5));
        let answer = serde_json::to_string(&result).unwrap();
        assert!(!answer.contains("offline.dat") && !answer.contains("project.ips") && !answer.contains("Cookies"));
        assert!(!answer.contains("token") && !answer.contains("plan"));
    }

    #[test]
    fn size_estimates_and_reviewed_rules_look_in_the_same_places() {
        use super::super::rules::{System, RULES};
        let home = Path::new("/home/demo");
        let roots = locations(home);
        for (estimate, rule) in [
            ("Safari page cache", "Safari · WebKit cache"),
            ("Arc page cache", "Arc · Default"),
            ("Opera page cache", "Opera · Default"),
            ("NuGet", "NuGet HTTP cache"),
        ] {
            let Some((_, root, _)) = roots.iter().find(|(name, _, _)| *name == estimate) else {
                continue;
            };
            let rule = RULES
                .iter()
                .find(|r| r.name == rule && r.system == System::current())
                .unwrap();
            assert!(home.join(rule.place).starts_with(root), "{estimate}");
        }
    }

    #[test]
    fn only_model_metadata_and_recognised_cache_sizes_leave_the_broker() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let where_is = |name| locations(&home).into_iter().find(|(n, _, _)| *n == name).unwrap().1;
        let studio = where_is("LM Studio");
        make(&studio.join("owner/display/tool.gguf"), b"no-parse");
        make(&studio.join("owner/display/history.json"), b"secret");
        make(&studio.join("unrelated.gguf"), b"secret");
        let hub = where_is("Hugging Face");
        for name in ["a", "b"] {
            make(&hub.join("models--maker--dataset/blobs").join(name.repeat(64)), b"blob");
        }
        make(&hub.join("datasets--hidden/blobs").join("b".repeat(64)), b"secret");
        make(&hub.join("models--maker--dataset/snapshots/user"), b"secret");
        make(&where_is("NuGet").join("account/nupkg_package.dat"), b"archive");
        make(&where_is("NuGet").join("account/private.nupkg"), b"secret");
        make(
            &where_is("Gradle").join("gradle-8.8-bin/a1/gradle-8.8/lib/tool.jar"),
            b"library",
        );
        let slack = where_is("Slack");
        make(&slack.join("index"), b"index");
        make(&slack.join("index-dir/the-real-index"), b"index");
        make(&slack.join("1234567890abcdef_0"), b"example");
        make(&slack.join("messages.sqlite"), b"secret");
        make(&where_is("Discord").join("1234567890abcdef_0"), b"unverified");
        let data = review(&home, &AtomicBool::new(false)).unwrap();
        let row = |name| data.sources.iter().find(|s| s.name == name).unwrap();
        assert_eq!(row("LM Studio").models[0].name, "tool.gguf");
        assert_eq!(row("LM Studio").models[0].bytes, 8);
        assert!(row("LM Studio").models[0].modified.is_some());
        assert_eq!(row("Hugging Face").models.len(), 1);
        assert_eq!(row("Hugging Face").models[0].bytes, 8);
        for name in ["NuGet", "Gradle", "Slack"] {
            assert_eq!(row(name).bytes, Some(7));
            assert_eq!(row(name).files, 1);
        }
        assert_eq!(row("Discord").status, "Unverified");
        assert_eq!(row("Discord").bytes, None);
        assert_eq!(row("Visual Studio Code").status, "Missing");
        let json = serde_json::to_string(&data).unwrap();
        for word in [
            "secret",
            "private.nupkg",
            "messages.sqlite",
            "history.json",
            "account",
            "hidden",
            "no-parse",
            "nupkg_package",
            "1234567890abcdef",
            "tool.jar",
            "blob",
        ] {
            assert!(!json.contains(word));
        }
    }

    #[test]
    fn stopping_or_hitting_a_limit_cannot_report_a_complete_review() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().canonicalize().unwrap();
        assert!(matches!(review(&dir, &AtomicBool::new(true)), Err(FfError::Cancelled)));
        let read = |until| inspect("demo", &dir, Layout::Studio, &AtomicBool::new(false), until).unwrap();
        let expired = read(Instant::now());
        assert_eq!(expired.status, "Partial");
        assert_eq!(expired.bytes, None);
        for n in 0..=MODEL_LIMIT {
            make(&dir.join(format!("vendor/model/{n}.gguf")), b"file");
        }
        let limited = read(Instant::now() + Duration::from_secs(3));
        assert_eq!(limited.models.len(), MODEL_LIMIT);
        assert_eq!(limited.status, "Partial");
    }

    #[cfg(unix)]
    #[test]
    fn the_check_never_follows_a_link_to_an_unrelated_folder() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().canonicalize().unwrap();
        let root = dir.join("studio");
        make(&dir.join("outside/model/tool.gguf"), b"protected");
        fs::create_dir(&root).unwrap();
        std::os::unix::fs::symlink(dir.join("outside"), root.join("vendor")).unwrap();
        let row = inspect(
            "demo",
            &root,
            Layout::Studio,
            &AtomicBool::new(false),
            Instant::now() + Duration::from_secs(3),
        )
        .unwrap();
        assert_eq!(row.status, "Partial");
        assert_eq!(row.bytes, None);
        assert!(row.models.is_empty());
    }
}
