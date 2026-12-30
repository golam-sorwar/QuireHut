//! Phase 4: bundle-ID-verified related files, app reset, orphaned file detection,
//! reversible user login items, and safe non-admin system repairs.

use super::{cleanup, label, ordinary, unavailable};
use ff_core::{FfError, Result};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};
use ts_rs::TS;

// --- 1. Bundle ID / Package ID related files & App Reset ---

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareRelatedGroup {
    pub id: String,
    pub category: String,
    pub name: String,
    pub bytes: u64,
    pub selected: bool,
    pub is_cache_or_log: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareRelatedReview {
    pub plan: String,
    pub app_name: String,
    pub owner_id: String,
    pub groups: Vec<CareRelatedGroup>,
    pub preserved_shared: Vec<String>,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareRelatedOutcome {
    pub id: String,
    pub name: String,
    pub status: String,
}

#[derive(Clone)]
struct RelatedTarget {
    id: String,
    name: String,
    path: PathBuf,
    is_dir: bool,
    identity: Option<ff_export::Identity>,
    dir_root: Option<ff_export::transfer::Root>,
}

#[derive(Clone)]
struct RelatedPlan {
    app_name: String,
    targets: HashMap<String, RelatedTarget>,
}

#[derive(Default)]
pub(crate) struct AppActions {
    related: Mutex<HashMap<String, RelatedPlan>>,
    orphans: Mutex<HashMap<String, RelatedTarget>>,
    login_items: Mutex<HashMap<String, LoginTarget>>,
}

/// Validate a reverse-DNS bundle/app identifier (e.g. `com.example.MyApp`).
pub(crate) fn valid_owner_id(id: &str) -> bool {
    let trimmed = id.trim();
    (5..=180).contains(&trimmed.len())
        && trimmed.split('.').count() >= 3
        && !trimmed.contains("..")
        && trimmed.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        })
        && !trimmed.to_ascii_lowercase().starts_with("com.apple.")
        && !trimmed.to_ascii_lowercase().contains("quirehut")
        && !trimmed.to_ascii_lowercase().contains("foliofern")
}

/// Read `CFBundleIdentifier` on macOS using the system's own `/usr/bin/plutil` with a 2 MiB size limit.
/// Never hand-parses untrusted XML/plist documents in the broker.
#[cfg(target_os = "macos")]
pub(crate) fn read_mac_bundle_id(app_bundle: &Path) -> Option<String> {
    let plist = app_bundle.join("Contents/Info.plist");
    let meta = fs::symlink_metadata(&plist).ok()?;
    if !ordinary(&meta) || !meta.is_file() || meta.len() == 0 || meta.len() > (2 << 20) {
        return None;
    }
    let out = std::process::Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleIdentifier", "raw", "-o", "-"])
        .arg(&plist)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let id = String::from_utf8(out.stdout).ok()?.trim().to_owned();
    valid_owner_id(&id).then_some(id)
}

#[cfg(not(target_os = "macos"))]
#[allow(dead_code)]
pub(crate) fn read_mac_bundle_id(_app_bundle: &Path) -> Option<String> {
    None
}

fn dir_size_bounded(path: &Path, left: &mut usize) -> u64 {
    if *left == 0 {
        return 0;
    }
    *left -= 1;
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if !ordinary(&meta) {
        return 0;
    }
    if meta.is_file() {
        return meta.len();
    }
    if !meta.is_dir() {
        return 0;
    }
    let mut total = 0u64;
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    for entry in entries.flatten() {
        if *left == 0 {
            break;
        }
        total = total.saturating_add(dir_size_bounded(&entry.path(), left));
    }
    total
}

fn matches_owner_id(entry_name: &str, owner_id: &str) -> bool {
    let lower_name = entry_name.to_ascii_lowercase();
    let lower_id = owner_id.to_ascii_lowercase();
    lower_name == lower_id
        || lower_name.starts_with(&format!("{lower_id}."))
        || lower_name.ends_with(&format!(".{lower_id}"))
}

/// Discover related files for a verified `owner_id` inside `home`, preserving shared group containers
/// used by any other installed app. Never matches by display name alone.
fn discover_related_for_id(
    home: &Path,
    app_name: &str,
    owner_id: &str,
    other_group_ids: &HashSet<String>,
    reset_mode: bool,
) -> Result<(CareRelatedReview, RelatedPlan)> {
    if !valid_owner_id(owner_id) {
        return Err(FfError::invalid("app identifier could not be verified"));
    }
    let home = home.canonicalize().map_err(|_| unavailable())?;
    let mut groups = Vec::new();
    let mut targets = HashMap::new();
    let mut preserved_shared = Vec::new();
    let mut budget = 25_000usize;

    // Mac Library layout (also exercised on any OS in unit tests when `home/Library` exists).
    let mac_places: &[(&str, &str, bool)] = &[
        ("Library/Caches", "Caches", true),
        ("Library/Logs", "Logs", true),
        ("Library/Saved Application State", "Saved state", true),
        ("Library/WebKit", "Web storage", true),
        ("Library/Application Support", "Application support", false),
        ("Library/Preferences", "Settings", false),
        ("Library/Containers", "Containers", false),
        ("Library/LaunchAgents", "Launch agents", false),
    ];
    for &(rel, category, is_cache_or_log) in mac_places {
        let base = home.join(rel);
        let Ok(entries) = fs::read_dir(&base) else {
            continue;
        };
        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let Some(name_str) = file_name.to_str() else { continue };
            if !matches_owner_id(name_str, owner_id) {
                continue;
            }
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if !ordinary(&meta) {
                continue;
            }
            let is_dir = meta.is_dir();
            let bytes = if is_dir {
                dir_size_bounded(&path, &mut budget)
            } else {
                meta.len()
            };
            let id = ff_jobs::id();
            let display = label(file_name.as_os_str());
            let selected = if reset_mode {
                is_cache_or_log || category == "Settings"
            } else {
                is_cache_or_log
            };
            targets.insert(
                id.clone(),
                RelatedTarget {
                    id: id.clone(),
                    name: display.clone(),
                    identity: (!is_dir).then(|| ff_export::Identity::of(&path).ok()).flatten(),
                    dir_root: is_dir.then(|| ff_export::transfer::Root::new(&path).ok()).flatten(),
                    path,
                    is_dir,
                },
            );
            groups.push(CareRelatedGroup {
                id,
                category: category.into(),
                name: display,
                bytes,
                selected,
                is_cache_or_log,
            });
        }
    }

    // Shared Group Containers: keep any container also used by another installed app!
    let group_dir = home.join("Library/Group Containers");
    if let Ok(entries) = fs::read_dir(&group_dir) {
        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let Some(name_str) = file_name.to_str() else { continue };
            if !matches_owner_id(name_str, owner_id) {
                continue;
            }
            let lower = name_str.to_ascii_lowercase();
            if other_group_ids.contains(&lower) {
                preserved_shared.push(label(file_name.as_os_str()));
                continue;
            }
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if !ordinary(&meta) {
                continue;
            }
            let is_dir = meta.is_dir();
            let bytes = if is_dir {
                dir_size_bounded(&path, &mut budget)
            } else {
                meta.len()
            };
            let id = ff_jobs::id();
            let display = label(file_name.as_os_str());
            targets.insert(
                id.clone(),
                RelatedTarget {
                    id: id.clone(),
                    name: display.clone(),
                    identity: (!is_dir).then(|| ff_export::Identity::of(&path).ok()).flatten(),
                    dir_root: is_dir.then(|| ff_export::transfer::Root::new(&path).ok()).flatten(),
                    path,
                    is_dir,
                },
            );
            groups.push(CareRelatedGroup {
                id,
                category: "Group containers".into(),
                name: display,
                bytes,
                selected: false,
                is_cache_or_log: false,
            });
        }
    }

    // Linux personal Flatpak layout (`~/.var/app/<owner_id>`).
    let flatpak_root = home.join(".var/app").join(owner_id);
    if fs::symlink_metadata(&flatpak_root).is_ok_and(|m| ordinary(&m) && m.is_dir()) {
        for &(sub, category, is_cache_or_log) in &[
            ("cache", "Caches", true),
            ("config", "Settings", false),
            ("data", "Application data", false),
        ] {
            let path = flatpak_root.join(sub);
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if !ordinary(&meta) || !meta.is_dir() {
                continue;
            }
            let bytes = dir_size_bounded(&path, &mut budget);
            let id = ff_jobs::id();
            let display = format!("{owner_id} · {sub}");
            let selected = if reset_mode {
                is_cache_or_log || category == "Settings"
            } else {
                is_cache_or_log
            };
            targets.insert(
                id.clone(),
                RelatedTarget {
                    id: id.clone(),
                    name: display.clone(),
                    identity: None,
                    dir_root: ff_export::transfer::Root::new(&path).ok(),
                    path,
                    is_dir: true,
                },
            );
            groups.push(CareRelatedGroup {
                id,
                category: category.into(),
                name: display,
                bytes,
                selected,
                is_cache_or_log,
            });
        }
    }

    groups.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.name.cmp(&b.name)));
    let plan_id = ff_jobs::id();
    let warning = reset_mode.then(|| {
        "Resetting moves this app's caches and settings to Trash. You may be signed out and lose local preferences."
            .to_owned()
    });
    let review = CareRelatedReview {
        plan: plan_id,
        app_name: app_name.to_owned(),
        owner_id: owner_id.to_owned(),
        groups,
        preserved_shared,
        warning,
    };
    let plan = RelatedPlan {
        app_name: app_name.to_owned(),
        targets,
    };
    Ok((review, plan))
}

fn verify_and_trash_target(target: &RelatedTarget) -> Result<()> {
    let meta = fs::symlink_metadata(&target.path).map_err(|_| FfError::InputChanged)?;
    if !ordinary(&meta) || meta.is_dir() != target.is_dir {
        return Err(FfError::InputChanged);
    }
    if let Some(id) = &target.identity {
        id.check(&target.path)?;
    }
    if let Some(root) = &target.dir_root {
        root.check()?;
    }
    cleanup::trash_direct(&target.path)
}

// --- 2. Orphaned files (check ALL app locations first!) ---

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareOrphanItem {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub token: Option<String>,
    pub name: String,
    pub category: String,
    pub bytes: u64,
    pub status: String,
    pub can_trash: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareOrphans {
    pub complete: bool,
    pub skipped_locations: Vec<String>,
    pub items: Vec<CareOrphanItem>,
}

/// Inspect installed apps across all provided roots and find reverse-DNS library entries
/// matching no installed app. If ANY app root could not be read, marks every entry `"Not sure"`
/// with `can_trash = false` and issues no tokens.
fn find_orphans_in(
    home: &Path,
    installed_ids: &HashSet<String>,
    skipped_locations: Vec<String>,
) -> (CareOrphans, HashMap<String, RelatedTarget>) {
    let complete = skipped_locations.is_empty();
    let mut items = Vec::new();
    let mut targets = HashMap::new();
    let mut budget = 25_000usize;

    let locations: &[(&str, &str)] = &[
        ("Library/Caches", "Caches"),
        ("Library/Application Support", "Application support"),
        ("Library/Preferences", "Settings"),
        ("Library/Containers", "Containers"),
        ("Library/Saved Application State", "Saved state"),
        ("Library/Logs", "Logs"),
        (".var/app", "Flatpak data"),
    ];
    for &(rel, category) in locations {
        let base = home.join(rel);
        let Ok(entries) = fs::read_dir(&base) else {
            continue;
        };
        for entry in entries.flatten() {
            if items.len() >= 120 {
                break;
            }
            let file_name = entry.file_name();
            let Some(raw) = file_name.to_str() else { continue };
            let candidate_id = raw
                .strip_suffix(".plist")
                .or_else(|| raw.strip_suffix(".savedState"))
                .unwrap_or(raw);
            if !valid_owner_id(candidate_id) {
                continue;
            }
            let lower_id = candidate_id.to_ascii_lowercase();
            if installed_ids
                .iter()
                .any(|inst| lower_id == *inst || lower_id.starts_with(&format!("{inst}.")))
            {
                continue;
            }
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if !ordinary(&meta) {
                continue;
            }
            let is_dir = meta.is_dir();
            let bytes = if is_dir {
                dir_size_bounded(&path, &mut budget)
            } else {
                meta.len()
            };
            let display = label(file_name.as_os_str());
            if complete {
                let tok = ff_jobs::id();
                targets.insert(
                    tok.clone(),
                    RelatedTarget {
                        id: tok.clone(),
                        name: display.clone(),
                        identity: (!is_dir).then(|| ff_export::Identity::of(&path).ok()).flatten(),
                        dir_root: is_dir.then(|| ff_export::transfer::Root::new(&path).ok()).flatten(),
                        path,
                        is_dir,
                    },
                );
                items.push(CareOrphanItem {
                    token: Some(tok),
                    name: display,
                    category: category.into(),
                    bytes,
                    status: "No matching installed app".into(),
                    can_trash: true,
                });
            } else {
                items.push(CareOrphanItem {
                    token: None,
                    name: display,
                    category: category.into(),
                    bytes,
                    status: "Not sure".into(),
                    can_trash: false,
                });
            }
        }
    }
    items.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.name.cmp(&b.name)));
    (
        CareOrphans {
            complete,
            skipped_locations,
            items,
        },
        targets,
    )
}

fn collect_installed_bundle_ids() -> (HashSet<String>, Vec<String>) {
    let mut ids = HashSet::new();
    let mut skipped = Vec::new();
    #[cfg(target_os = "macos")]
    {
        let mut roots = vec![
            PathBuf::from("/Applications"),
            PathBuf::from("/System/Applications"),
            PathBuf::from("/System/Applications/Utilities"),
        ];
        if let Some(home) = std::env::home_dir() {
            let user_apps = home.join("Applications");
            if user_apps.exists() {
                roots.push(user_apps);
            }
        }
        for root in roots {
            match fs::read_dir(&root) {
                Ok(entries) => {
                    for entry in entries.flatten() {
                        let path = entry.path();
                        if path
                            .extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|e| e.eq_ignore_ascii_case("app"))
                        {
                            if let Some(id) = read_mac_bundle_id(&path) {
                                ids.insert(id.to_ascii_lowercase());
                            }
                        }
                    }
                }
                Err(_) => skipped.push(root.to_string_lossy().into_owned()),
            }
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(home) = std::env::home_dir() {
            let fp = home.join(".local/share/flatpak/app");
            if fp.exists() {
                match fs::read_dir(&fp) {
                    Ok(entries) => {
                        for e in entries.flatten() {
                            if let Some(s) = e.file_name().to_str() {
                                ids.insert(s.to_ascii_lowercase());
                            }
                        }
                    }
                    Err(_) => skipped.push("User Flatpak apps".into()),
                }
            }
        }
    }
    (ids, skipped)
}

// --- 3. Reversible User Login Items (Phase 4.9) ---

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareLoginItem {
    pub token: String,
    pub name: String,
    pub source: String,
    pub enabled: bool,
    pub controllable: bool,
    pub caution: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub caution_reason: Option<String>,
}

#[derive(Clone)]
enum LoginTarget {
    #[cfg(target_os = "macos")]
    MacLaunchAgent { path: PathBuf, enabled: bool },
    #[cfg(target_os = "linux")]
    LinuxAutostart { path: PathBuf, enabled: bool },
    #[cfg(windows)]
    WindowsRun { value_name: String },
    #[allow(dead_code)]
    SystemManaged,
}

/// Security, backup and sync tools require an extra warning before disabling.
pub(crate) fn login_caution_reason(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    if [
        "1password",
        "bitwarden",
        "keepass",
        "defender",
        "crowdstrike",
        "sentinel",
        "malwarebytes",
        "antivirus",
        "firewall",
        "little snitch",
        "lulu",
        "tailscale",
        "wireguard",
        "vpn",
        "gpg",
        "yubikey",
        "okta",
        "duo",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        return Some("This looks like a security or password tool. Turning it off may reduce protection.");
    }
    if [
        "dropbox",
        "onedrive",
        "google drive",
        "googledrive",
        "icloud",
        "syncthing",
        "nextcloud",
        "backblaze",
        "arq",
        "time machine",
        "carbon copy",
        "superduper",
        "backup",
        "sync",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        return Some("This looks like a backup or sync tool. Turning it off may stop automatic backups or file sync.");
    }
    None
}

/// List personal macOS LaunchAgents (`~/Library/LaunchAgents`) for reversible enable/disable.
#[cfg(target_os = "macos")]
fn list_mac_launch_agents(home: &Path, items: &mut Vec<CareLoginItem>, map: &mut HashMap<String, LoginTarget>) {
    let dir = home.join("Library/LaunchAgents");
    let Ok(entries) = fs::read_dir(&dir) else { return };
    for entry in entries.flatten().take(128) {
        let fname = entry.file_name();
        let Some(raw) = fname.to_str() else { continue };
        let (base_name, enabled) = if let Some(b) = raw.strip_suffix(".plist") {
            (b, true)
        } else if let Some(b) = raw.strip_suffix(".plist.disabled") {
            (b, false)
        } else {
            continue;
        };
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !ordinary(&meta) || !meta.is_file() {
            continue;
        }
        let display = label(std::ffi::OsStr::new(base_name));
        let reason = login_caution_reason(&display);
        let token = ff_jobs::id();
        map.insert(token.clone(), LoginTarget::MacLaunchAgent { path, enabled });
        items.push(CareLoginItem {
            token,
            name: display,
            source: "LaunchAgents".into(),
            enabled,
            controllable: true,
            caution: reason.is_some(),
            caution_reason: reason.map(String::from),
        });
    }
}

/// Toggle a macOS user LaunchAgent by lossless atomic rename between `.plist` and `.plist.disabled`.
#[cfg(any(target_os = "macos", test))]
fn toggle_mac_launch_agent(path: &Path, want_enabled: bool) -> Result<PathBuf> {
    let meta = fs::symlink_metadata(path).map_err(|_| FfError::InputChanged)?;
    if !ordinary(&meta) || !meta.is_file() {
        return Err(FfError::InputChanged);
    }
    let name = path.file_name().and_then(|n| n.to_str()).ok_or_else(unavailable)?;
    let parent = path.parent().ok_or_else(unavailable)?;
    let next_name = if want_enabled {
        name.strip_suffix(".disabled").unwrap_or(name).to_owned()
    } else if name.ends_with(".disabled") {
        name.to_owned()
    } else {
        format!("{name}.disabled")
    };
    let dest = parent.join(&next_name);
    if dest == path {
        return Ok(dest);
    }
    if fs::symlink_metadata(&dest).is_ok() {
        return Err(FfError::DestinationExists);
    }
    fs::rename(path, &dest)?;
    Ok(dest)
}

/// List Linux user autostart entries (`~/.config/autostart/*.desktop`).
#[cfg(target_os = "linux")]
fn list_linux_autostart(home: &Path, items: &mut Vec<CareLoginItem>, map: &mut HashMap<String, LoginTarget>) {
    let dir = home.join(".config/autostart");
    let Ok(entries) = fs::read_dir(&dir) else { return };
    for entry in entries.flatten().take(128) {
        let fname = entry.file_name();
        let Some(raw) = fname.to_str() else { continue };
        let Some(base_name) = raw.strip_suffix(".desktop") else {
            continue;
        };
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !ordinary(&meta) || !meta.is_file() || meta.len() > 64 * 1024 {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else { continue };
        let enabled = !text.lines().any(|l| l.trim().eq_ignore_ascii_case("Hidden=true"));
        let display = text
            .lines()
            .find_map(|l| l.strip_prefix("Name="))
            .map(|s| label(std::ffi::OsStr::new(s.trim())))
            .unwrap_or_else(|| label(std::ffi::OsStr::new(base_name)));
        let reason = login_caution_reason(&display);
        let token = ff_jobs::id();
        map.insert(token.clone(), LoginTarget::LinuxAutostart { path, enabled });
        items.push(CareLoginItem {
            token,
            name: display,
            source: "Autostart".into(),
            enabled,
            controllable: true,
            caution: reason.is_some(),
            caution_reason: reason.map(String::from),
        });
    }
}

/// Toggle `Hidden=true` in a user `~/.config/autostart/*.desktop` file cleanly with exact undo.
#[cfg(any(target_os = "linux", test))]
fn toggle_linux_autostart(path: &Path, want_enabled: bool) -> Result<()> {
    let meta = fs::symlink_metadata(path).map_err(|_| FfError::InputChanged)?;
    if !ordinary(&meta) || !meta.is_file() || meta.len() > 64 * 1024 {
        return Err(FfError::InputChanged);
    }
    let text = fs::read_to_string(path)?;
    let mut lines: Vec<String> = text
        .lines()
        .filter(|l| !l.trim().to_ascii_lowercase().starts_with("hidden="))
        .map(String::from)
        .collect();
    if !want_enabled {
        lines.push("Hidden=true".into());
    }
    let mut out = lines.join("\n");
    out.push('\n');
    crate::settings::write_with(path, |f| {
        use std::io::Write;
        f.write_all(out.as_bytes())?;
        Ok(())
    })
}

#[cfg(windows)]
fn list_windows_run(items: &mut Vec<CareLoginItem>, map: &mut HashMap<String, LoginTarget>) {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::ERROR_SUCCESS,
        System::Registry::{RegCloseKey, RegEnumValueW, RegOpenKeyExW, RegQueryValueExW, HKEY_CURRENT_USER, KEY_READ},
    };
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let run_path = wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let approved_path = wide(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
    let mut hrun = std::ptr::null_mut();
    // SAFETY: wide string is NUL-terminated and hrun receives the opened key handle.
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, run_path.as_ptr(), 0, KEY_READ, &raw mut hrun) } != ERROR_SUCCESS {
        return;
    }
    let mut happroved = std::ptr::null_mut();
    // SAFETY: optional read-only handle for StartupApproved status.
    let has_approved = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            approved_path.as_ptr(),
            0,
            KEY_READ,
            &raw mut happroved,
        )
    } == ERROR_SUCCESS;
    for index in 0..128u32 {
        let mut name_buf = [0u16; 260];
        let mut name_len = name_buf.len() as u32;
        // SAFETY: buffers are valid and properly sized.
        let status = unsafe {
            RegEnumValueW(
                hrun,
                index,
                name_buf.as_mut_ptr(),
                &raw mut name_len,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        if status != ERROR_SUCCESS {
            break;
        }
        let Ok(value_name) = String::from_utf16(&name_buf[..name_len as usize]) else {
            continue;
        };
        let mut enabled = true;
        if has_approved {
            let mut data = [0u8; 16];
            let mut data_len = data.len() as u32;
            let wname = wide(&value_name);
            // SAFETY: reads Task Manager's StartupApproved binary record.
            if unsafe {
                RegQueryValueExW(
                    happroved,
                    wname.as_ptr(),
                    null(),
                    null_mut(),
                    data.as_mut_ptr(),
                    &raw mut data_len,
                )
            } == ERROR_SUCCESS
                && data_len >= 1
            {
                // Even byte 0 (0x02, 0x06) = enabled; odd byte 0 (0x03, 0x07) = disabled.
                enabled = data[0] % 2 == 0;
            }
        }
        let display = label(std::ffi::OsStr::new(&value_name));
        let reason = login_caution_reason(&display);
        let token = ff_jobs::id();
        map.insert(token.clone(), LoginTarget::WindowsRun { value_name });
        items.push(CareLoginItem {
            token,
            name: display,
            source: "Current user Run".into(),
            enabled,
            controllable: true,
            caution: reason.is_some(),
            caution_reason: reason.map(String::from),
        });
    }
    if has_approved {
        // SAFETY: balances successful RegOpenKeyExW.
        unsafe { RegCloseKey(happroved) };
    }
    // SAFETY: balances successful RegOpenKeyExW.
    unsafe { RegCloseKey(hrun) };
}

#[cfg(windows)]
fn toggle_windows_run(value_name: &str, want_enabled: bool) -> Result<()> {
    use windows_sys::Win32::{
        Foundation::ERROR_SUCCESS,
        System::Registry::{
            RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_BINARY,
        },
    };
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let path = wide(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
    let mut key = std::ptr::null_mut();
    // SAFETY: creates or opens the user's own StartupApproved\Run key (same switch as Task Manager).
    if unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            path.as_ptr(),
            0,
            std::ptr::null(),
            0,
            KEY_SET_VALUE,
            std::ptr::null(),
            &raw mut key,
            std::ptr::null_mut(),
        )
    } != ERROR_SUCCESS
    {
        return Err(unavailable());
    }
    let mut record = [0u8; 12];
    record[0] = if want_enabled { 0x02 } else { 0x03 };
    let wname = wide(value_name);
    // SAFETY: writes the 12-byte StartupApproved flag matching Windows Task Manager.
    let status = unsafe { RegSetValueExW(key, wname.as_ptr(), 0, REG_BINARY, record.as_ptr(), record.len() as u32) };
    // SAFETY: balances successful RegCreateKeyExW.
    unsafe { RegCloseKey(key) };
    if status != ERROR_SUCCESS {
        return Err(unavailable());
    }
    Ok(())
}

// --- 4. Non-admin safe system repairs (Phase 4.10) ---

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareRepairTask {
    pub id: String,
    pub title: String,
    pub description: String,
    pub available: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareRepairResult {
    pub id: String,
    pub ok: bool,
    pub message: String,
}

pub(crate) fn repair_tasks() -> Vec<CareRepairTask> {
    vec![
        CareRepairTask {
            id: "refresh-finder".into(),
            title: if cfg!(target_os = "macos") {
                "Refresh Finder".into()
            } else if cfg!(windows) {
                "Refresh desktop icons".into()
            } else {
                "Refresh desktop launchers".into()
            },
            description: if cfg!(target_os = "macos") {
                "Restarts Finder for your account when windows or icons freeze. No administrator rights needed.".into()
            } else if cfg!(windows) {
                "Notifies Windows Explorer to redraw file icons and associations without restarting your PC.".into()
            } else {
                "Updates the desktop launcher cache for your account without administrator rights.".into()
            },
            available: true,
        },
        CareRepairTask {
            id: "rebuild-thumbnails".into(),
            title: "Rebuild preview thumbnails".into(),
            description: "Clears your account's thumbnail preview cache so missing or broken icons redraw fresh."
                .into(),
            available: true,
        },
        CareRepairTask {
            id: "clear-font-cache".into(),
            title: "Rebuild user font cache".into(),
            description: "Resets your own account's font cache when newly installed fonts do not appear.".into(),
            available: cfg!(any(target_os = "macos", target_os = "linux")),
        },
    ]
}

pub(crate) fn run_repair(id: &str) -> Result<CareRepairResult> {
    match id {
        "refresh-finder" => {
            #[cfg(target_os = "macos")]
            {
                let ok = std::process::Command::new("/usr/bin/killall")
                    .arg("Finder")
                    .status()
                    .is_ok_and(|s| s.success());
                Ok(CareRepairResult {
                    id: id.into(),
                    ok,
                    message: if ok {
                        "Finder refreshed.".into()
                    } else {
                        "Could not refresh Finder right now.".into()
                    },
                })
            }
            #[cfg(windows)]
            {
                use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
                // SAFETY: SHChangeNotify with NULL pointers refreshes Explorer associations for this session.
                unsafe {
                    SHChangeNotify(
                        SHCNE_ASSOCCHANGED as i32,
                        SHCNF_IDLIST,
                        std::ptr::null(),
                        std::ptr::null(),
                    )
                };
                Ok(CareRepairResult {
                    id: id.into(),
                    ok: true,
                    message: "Asked Windows Explorer to refresh desktop icons and associations.".into(),
                })
            }
            #[cfg(target_os = "linux")]
            {
                let ok = std::env::home_dir()
                    .map(|h| h.join(".local/share/applications"))
                    .filter(|p| p.is_dir())
                    .and_then(|dir| {
                        std::process::Command::new("/usr/bin/update-desktop-database")
                            .arg(dir)
                            .status()
                            .ok()
                    })
                    .is_some_and(|s| s.success());
                Ok(CareRepairResult {
                    id: id.into(),
                    ok,
                    message: if ok {
                        "User desktop launcher cache refreshed.".into()
                    } else {
                        "Desktop launcher refresh tool is not installed on this system.".into()
                    },
                })
            }
        }
        "rebuild-thumbnails" => {
            #[cfg(target_os = "macos")]
            {
                let ok = std::process::Command::new("/usr/bin/qlmanage")
                    .args(["-r", "cache"])
                    .status()
                    .is_ok_and(|s| s.success());
                Ok(CareRepairResult {
                    id: id.into(),
                    ok,
                    message: if ok {
                        "Quick Look thumbnail cache reset. Previews will rebuild as you browse.".into()
                    } else {
                        "Could not reset Quick Look cache right now.".into()
                    },
                })
            }
            #[cfg(target_os = "linux")]
            {
                let mut moved = 0usize;
                if let Some(home) = std::env::home_dir() {
                    let root = home.join(".cache/thumbnails");
                    for sub in ["normal", "large", "x-large", "xx-large", "fail"] {
                        let dir = root.join(sub);
                        if let Ok(entries) = fs::read_dir(&dir) {
                            for e in entries.flatten().take(4096) {
                                let p = e.path();
                                if fs::symlink_metadata(&p).is_ok_and(|m| ordinary(&m) && m.is_file())
                                    && cleanup::trash_direct(&p).is_ok()
                                {
                                    moved += 1;
                                }
                            }
                        }
                    }
                }
                Ok(CareRepairResult {
                    id: id.into(),
                    ok: true,
                    message: format!("Moved {moved} cached thumbnails to Trash. Previews will rebuild automatically."),
                })
            }
            #[cfg(windows)]
            {
                use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
                // SAFETY: refreshes shell icon/thumbnail state for current user without admin rights.
                unsafe {
                    SHChangeNotify(
                        SHCNE_ASSOCCHANGED as i32,
                        SHCNF_IDLIST,
                        std::ptr::null(),
                        std::ptr::null(),
                    )
                };
                Ok(CareRepairResult {
                    id: id.into(),
                    ok: true,
                    message: "Refreshed Windows thumbnail and icon notifications for your session.".into(),
                })
            }
        }
        "clear-font-cache" => {
            #[cfg(target_os = "macos")]
            {
                let ok = std::process::Command::new("/usr/bin/atsutil")
                    .args(["databases", "-removeUser"])
                    .status()
                    .is_ok_and(|s| s.success());
                Ok(CareRepairResult {
                    id: id.into(),
                    ok,
                    message: if ok {
                        "User font cache cleared. macOS will rebuild it automatically.".into()
                    } else {
                        "Could not clear the user font cache right now.".into()
                    },
                })
            }
            #[cfg(target_os = "linux")]
            {
                let ok = std::process::Command::new("/usr/bin/fc-cache")
                    .arg("-f")
                    .status()
                    .is_ok_and(|s| s.success());
                Ok(CareRepairResult {
                    id: id.into(),
                    ok,
                    message: if ok {
                        "User font cache rebuilt.".into()
                    } else {
                        "Font cache tool (fc-cache) is not available.".into()
                    },
                })
            }
            #[cfg(windows)]
            {
                Ok(CareRepairResult {
                    id: id.into(),
                    ok: false,
                    message:
                        "Clearing the Windows font cache requires administrator rights, which QuireHut never asks for."
                            .into(),
                })
            }
        }
        _ => Err(FfError::invalid("unknown repair task")),
    }
}

impl AppActions {
    pub(crate) fn preview_related(
        &self,
        app_name: &str,
        owner_id: &str,
        reset_mode: bool,
    ) -> Result<CareRelatedReview> {
        let home = std::env::home_dir().ok_or_else(unavailable)?;
        let (installed, _) = collect_installed_bundle_ids();
        let lower_target = owner_id.to_ascii_lowercase();
        let other_ids: HashSet<String> = installed.into_iter().filter(|id| id != &lower_target).collect();
        let (review, plan) = discover_related_for_id(&home, app_name, owner_id, &other_ids, reset_mode)?;
        let mut store = self.related.lock().unwrap_or_else(|e| e.into_inner());
        if store.len() >= 16 {
            store.clear();
        }
        store.insert(review.plan.clone(), plan);
        Ok(review)
    }

    pub(crate) fn trash_related(&self, plan_id: &str, selected_ids: &[String]) -> Result<Vec<CareRelatedOutcome>> {
        let plan = self
            .related
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(plan_id)
            .ok_or_else(|| FfError::invalid("review the related files again"))?;
        if selected_ids.is_empty() || selected_ids.len() > 256 {
            return Err(FfError::invalid("choose related files to move to Trash"));
        }
        // Refuse if the app itself is currently running.
        let lower = plan.app_name.to_ascii_lowercase();
        if super::activity::may_be_running(&[lower.as_str()]) {
            return Err(FfError::invalid("close the app before moving its files to Trash"));
        }
        let mut outcomes = Vec::new();
        for id in selected_ids {
            let Some(target) = plan.targets.get(id) else {
                continue;
            };
            let status = match verify_and_trash_target(target) {
                Ok(()) => "trashed",
                Err(_) => "skipped",
            };
            outcomes.push(CareRelatedOutcome {
                id: target.id.clone(),
                name: target.name.clone(),
                status: status.into(),
            });
        }
        Ok(outcomes)
    }

    pub(crate) fn scan_orphans(&self) -> Result<CareOrphans> {
        let home = std::env::home_dir().ok_or_else(unavailable)?;
        let (installed, skipped) = collect_installed_bundle_ids();
        let (report, targets) = find_orphans_in(&home, &installed, skipped);
        let mut store = self.orphans.lock().unwrap_or_else(|e| e.into_inner());
        *store = targets;
        Ok(report)
    }

    pub(crate) fn trash_orphans(&self, tokens: &[String]) -> Result<Vec<CareRelatedOutcome>> {
        if tokens.is_empty() || tokens.len() > 120 {
            return Err(FfError::invalid("select orphaned items to move to Trash"));
        }
        let mut store = self.orphans.lock().unwrap_or_else(|e| e.into_inner());
        let mut outcomes = Vec::new();
        for tok in tokens {
            let Some(target) = store.remove(tok) else {
                continue;
            };
            let status = match verify_and_trash_target(&target) {
                Ok(()) => "trashed",
                Err(_) => "skipped",
            };
            outcomes.push(CareRelatedOutcome {
                id: target.id,
                name: target.name,
                status: status.into(),
            });
        }
        Ok(outcomes)
    }

    pub(crate) fn list_login_items(&self) -> Vec<CareLoginItem> {
        let mut items = Vec::new();
        let mut map = HashMap::new();
        #[cfg(target_os = "macos")]
        if let Some(home) = std::env::home_dir() {
            list_mac_launch_agents(&home, &mut items, &mut map);
        }
        #[cfg(target_os = "linux")]
        if let Some(home) = std::env::home_dir() {
            list_linux_autostart(&home, &mut items, &mut map);
        }
        #[cfg(windows)]
        list_windows_run(&mut items, &mut map);
        items.sort_by(|a, b| a.name.cmp(&b.name));
        *self.login_items.lock().unwrap_or_else(|e| e.into_inner()) = map;
        items
    }

    pub(crate) fn set_login_item(&self, token: &str, enabled: bool) -> Result<bool> {
        let mut map = self.login_items.lock().unwrap_or_else(|e| e.into_inner());
        let entry = map.get_mut(token).ok_or_else(unavailable)?;
        match entry {
            #[cfg(target_os = "macos")]
            LoginTarget::MacLaunchAgent { path, enabled: cur } => {
                let next = toggle_mac_launch_agent(path, enabled)?;
                *path = next;
                *cur = enabled;
                Ok(enabled)
            }
            #[cfg(target_os = "linux")]
            LoginTarget::LinuxAutostart { path, enabled: cur } => {
                toggle_linux_autostart(path, enabled)?;
                *cur = enabled;
                Ok(enabled)
            }
            #[cfg(windows)]
            LoginTarget::WindowsRun { value_name } => {
                toggle_windows_run(value_name, enabled)?;
                Ok(enabled)
            }
            LoginTarget::SystemManaged => Err(FfError::invalid("manage this item in system settings")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn related_files_match_only_by_bundle_id_preserve_shared_groups_and_preselect_only_caches() {
        let d = tempfile::Builder::new().prefix("care-related-").tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        fs::create_dir_all(home.join("Library/Caches/com.example.Studio")).unwrap();
        fs::write(home.join("Library/Caches/com.example.Studio/cache.bin"), b"12345").unwrap();
        fs::create_dir_all(home.join("Library/Application Support/com.example.Studio")).unwrap();
        fs::write(
            home.join("Library/Application Support/com.example.Studio/prefs.db"),
            b"prefs",
        )
        .unwrap();
        // Unrelated app with a similar display name MUST NOT match!
        fs::create_dir_all(home.join("Library/Application Support/Studio")).unwrap();
        fs::write(home.join("Library/Application Support/Studio/notes.txt"), b"personal").unwrap();
        // Shared Group Container used by another installed app MUST stay preserved!
        fs::create_dir_all(home.join("Library/Group Containers/group.com.example.Studio")).unwrap();
        fs::write(
            home.join("Library/Group Containers/group.com.example.Studio/shared.db"),
            b"shared",
        )
        .unwrap();

        let mut others = HashSet::new();
        others.insert("group.com.example.studio".into());

        let (review, _plan) = discover_related_for_id(&home, "Studio", "com.example.Studio", &others, false).unwrap();
        assert_eq!(review.groups.len(), 2, "must match cache + app support only");
        let cache = review.groups.iter().find(|g| g.category == "Caches").unwrap();
        let support = review
            .groups
            .iter()
            .find(|g| g.category == "Application support")
            .unwrap();
        assert!(cache.selected, "caches start selected");
        assert!(!support.selected, "settings/app support start unselected");
        assert!(
            !review.groups.iter().any(|g| g.name == "Studio"),
            "name-only folder must never match"
        );
        assert_eq!(review.preserved_shared, vec!["group.com.example.Studio"]);
    }

    #[test]
    fn orphans_mark_every_item_not_sure_with_no_action_when_any_app_location_failed() {
        let d = tempfile::Builder::new().prefix("care-orphans-").tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        fs::create_dir_all(home.join("Library/Caches/com.removed.OldApp")).unwrap();
        fs::write(home.join("Library/Caches/com.removed.OldApp/a.bin"), b"abc").unwrap();
        fs::create_dir_all(home.join("Library/Caches/com.kept.LiveApp")).unwrap();
        fs::write(home.join("Library/Caches/com.kept.LiveApp/b.bin"), b"def").unwrap();

        let mut installed = HashSet::new();
        installed.insert("com.kept.liveapp".into());

        // Incomplete scan: skipped location -> Not sure, no token, no Trash action!
        let (incomplete, targets_inc) = find_orphans_in(&home, &installed, vec!["/Applications".into()]);
        assert!(!incomplete.complete);
        assert!(targets_inc.is_empty());
        assert_eq!(incomplete.items.len(), 1);
        assert_eq!(incomplete.items[0].status, "Not sure");
        assert!(!incomplete.items[0].can_trash);
        assert!(incomplete.items[0].token.is_none());

        // Complete scan: only removed app appears with a Trash token!
        let (complete, targets_ok) = find_orphans_in(&home, &installed, vec![]);
        assert!(complete.complete);
        assert_eq!(complete.items.len(), 1);
        assert_eq!(complete.items[0].name, "com.removed.OldApp");
        assert!(complete.items[0].can_trash);
        assert!(targets_ok.contains_key(complete.items[0].token.as_ref().unwrap()));
    }

    #[test]
    fn login_items_toggle_with_exact_undo_and_flag_security_backup_sync_tools() {
        assert!(login_caution_reason("com.dropbox.DropboxMacUpdate").is_some());
        assert!(login_caution_reason("com.1password.browser-support").is_some());
        assert!(login_caution_reason("com.example.WidgetHelper").is_none());

        let d = tempfile::Builder::new().prefix("care-login-").tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        // Test Mac LaunchAgent toggle + undo
        fs::create_dir_all(home.join("Library/LaunchAgents")).unwrap();
        let plist = home.join("Library/LaunchAgents/com.example.helper.plist");
        fs::write(&plist, b"<plist/>").unwrap();
        let disabled = toggle_mac_launch_agent(&plist, false).unwrap();
        assert!(disabled.to_string_lossy().ends_with(".plist.disabled"));
        assert!(!plist.exists());
        let restored = toggle_mac_launch_agent(&disabled, true).unwrap();
        assert_eq!(restored, plist);
        assert_eq!(fs::read(&plist).unwrap(), b"<plist/>");

        // Test Linux autostart .desktop toggle + undo
        fs::create_dir_all(home.join(".config/autostart")).unwrap();
        let desktop = home.join(".config/autostart/example.desktop");
        fs::write(&desktop, "[Desktop Entry]\nName=Example\nExec=/usr/bin/example\n").unwrap();
        toggle_linux_autostart(&desktop, false).unwrap();
        assert!(fs::read_to_string(&desktop).unwrap().contains("Hidden=true"));
        toggle_linux_autostart(&desktop, true).unwrap();
        assert!(!fs::read_to_string(&desktop).unwrap().contains("Hidden=true"));
    }
}
