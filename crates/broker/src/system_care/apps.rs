//! Display discovery has no authority to remove an app. The narrower original
//! registry and top-level inventory still backs the separate removal review.
#[cfg(any(target_os = "linux", test))]
mod desktop;
mod discovery;
mod facts;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(windows)]
mod windows;
use super::{key, ordinary};
pub(crate) use facts::{app_facts, forget_inventory, reveal};
use serde::Serialize;
use std::{
    collections::hash_map::RandomState,
    fs,
    hash::BuildHasher,
    path::{Component, Path, PathBuf},
    sync::OnceLock,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use ts_rs::TS;

const PER_SOURCE: usize = 512;
const TOTAL: usize = 6_000;

#[derive(Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AppsInventory {
    observed_at: u64,
    sources: Vec<AppLocation>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
enum AppEvidence {
    App,
    Startup,
    Background,
    Data,
}

#[derive(Debug, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
enum AppCoverage {
    Checked,
    Missing,
    Unavailable,
    Limited,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
struct AppLocation {
    label: &'static str,
    account: bool,
    kind: AppEvidence,
    state: AppCoverage,
    #[serde(skip)]
    incomplete: bool,
    skipped: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    excluded: Option<usize>,
    entries: Vec<AppObservation>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
struct AppObservation {
    name: Option<String>,
    version: Option<String>,
    modified: Option<u64>,
    token: String,
    #[serde(rename = "revealToken", skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    reveal_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    publisher: Option<String>,
    #[serde(rename = "sizeBytes", skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    size_bytes: Option<u64>,
    #[serde(rename = "lastOpened", skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    last_opened: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    identity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    origin: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    architecture: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    login: Option<String>,
    #[serde(rename = "viewOnly", skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    view_only: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    owner: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    measure: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Candidate {
    pub(super) name: String,
    pub(super) account: bool,
    pub(super) source: &'static str,
    pub(super) version: Option<String>,
    modified: Option<u64>,
}

impl AppsInventory {
    fn applications(&self) -> impl Iterator<Item = &AppLocation> {
        self.sources.iter().filter(|s| s.kind == AppEvidence::App)
    }

    pub(super) fn candidate(&self, token: &str) -> Option<Candidate> {
        let mut matches = self.applications().flat_map(|source| {
            source
                .entries
                .iter()
                .filter(|e| e.token == token)
                .map(move |entry| (source, entry))
        });
        let (source, entry) = matches.next()?;
        let name = entry.name.as_ref()?;
        if entry.view_only == Some(true)
            || matches.next().is_some()
            || !displayable(name)
            || source.state != AppCoverage::Checked
            || ["quirehut", "foliofern"]
                .iter()
                .any(|key| name.to_ascii_lowercase().contains(key))
        {
            return None;
        }
        Some(Candidate {
            name: name.clone(),
            account: source.account,
            source: source.label,
            version: entry.version.clone(),
            modified: entry.modified,
        })
    }

    pub(super) fn contains(&self, label: &str) -> bool {
        self.applications()
            .flat_map(|s| &s.entries)
            .any(|entry| entry.name.as_deref().is_some_and(|s| super::cleanup::related(s, label)))
    }

    pub(super) fn absent(&self, label: &str) -> bool {
        // A partial source cannot establish absence. Missing registration names on Windows
        // are common, so distinguish unreadable keys from registrations without a display name.
        self.applications().next().is_some()
            && self
                .applications()
                .all(|s| matches!(s.state, AppCoverage::Checked | AppCoverage::Missing) && !s.incomplete)
            && !self.contains(label)
            && !facts::also_seen(label)
    }
}

fn millis(time: SystemTime) -> Option<u64> {
    let ms = time.duration_since(UNIX_EPOCH).ok()?.as_millis();
    (ms <= 8_640_000_000_000_000).then_some(ms as u64)
}

// Reject ambiguous labels as a whole. A clipped or repaired name could spuriously match another app.
pub(super) fn displayable(s: &str) -> bool {
    s.len() <= 160
        && !s.starts_with(['.', '-', ' '])
        && !s.ends_with(' ')
        && !s.contains(" --")
        && s.chars().any(char::is_alphanumeric)
        && s.chars().all(|c| c.is_alphanumeric() || " .-_()+&,[]'!®™".contains(c))
}

fn opaque(value: &str) -> String {
    static SEED: OnceLock<RandomState> = OnceLock::new();
    format!("{:016x}", SEED.get_or_init(RandomState::new).hash_one(value))
}
impl AppLocation {
    fn exclude(&mut self) {
        *self.excluded.get_or_insert(0) += 1;
    }
    fn new(label: &'static str, account: bool, kind: AppEvidence) -> Self {
        Self {
            label,
            account,
            kind,
            state: AppCoverage::Checked,
            incomplete: false,
            skipped: 0,
            excluded: None,
            entries: vec![],
        }
    }

    fn observe(&mut self, name: &str, version: Option<String>, modified: Option<u64>) {
        if !displayable(name) {
            self.skipped += 1;
            return;
        }
        // Only equality within this process matters. The page can compare an earlier app label with
        // a remaining data folder without receiving the names of unrelated personal folders.
        let lower = name.to_lowercase();
        let token = opaque(&lower);
        self.push(name, version, modified, token);
    }

    fn push(&mut self, name: &str, version: Option<String>, modified: Option<u64>, token: String) {
        let lower = name.to_lowercase();
        let name = if self.kind != AppEvidence::Data {
            Some(name.to_string())
        } else if matches!(
            lower.as_str(),
            "quirehut" | "studio.foliofern.desktop" | "foliofern studio"
        ) {
            Some("QuireHut".into())
        } else {
            None
        };
        self.entries.push(AppObservation {
            name,
            version,
            modified,
            token,
            reveal_token: None,
            publisher: None,
            size_bytes: None,
            last_opened: None,
            category: None,
            identity: None,
            origin: None,
            architecture: None,
            login: None,
            view_only: None,
            owner: None,
            measure: None,
        });
    }
}

struct Scan {
    epoch: usize,
    protected: bool,
    display: bool,
    personal: bool,
    observations: facts::Registry,
    login_items: Vec<AppObservation>,
    login_gaps: usize,
    sources: Vec<AppLocation>,
    left: usize,
    until: Instant,
    artwork: std::collections::HashMap<String, Option<String>>,
}

impl Scan {
    fn request_icon(&mut self, location: &AppLocation, source: impl FnOnce() -> Option<String>) {
        if location.kind != AppEvidence::App {
            return;
        }
        if let Some(entry) = location.entries.last() {
            if self.display {
                self.observations.record(entry, source(), None);
                return;
            }
            if let Some(slot) = self.artwork.get_mut(&entry.token) {
                // Even an unavailable first image counts as a match. Never guess which
                // of several installations owns an icon.
                *slot = Some(if slot.is_some() {
                    String::new()
                } else {
                    source().unwrap_or_default()
                });
            }
        }
    }

    fn take(&mut self, location: &mut AppLocation, index: usize) -> bool {
        if self.display && self.epoch != facts::generation()
            || self.left == 0
            || index >= if self.display { 8192 } else { PER_SOURCE }
            || Instant::now() >= self.until
        {
            location.state = AppCoverage::Limited;
            return false;
        }
        self.left -= 1;
        true
    }

    fn folder(&mut self, mut location: AppLocation, root: Option<PathBuf>, suffix: Option<&str>) {
        if !self.artwork.is_empty() && location.kind != AppEvidence::App {
            return;
        }
        // Removal checks only need applications. Never enumerate personal
        // app-data folders for them, or when protected access was declined.
        if location.kind == AppEvidence::Data && !self.display {
            return;
        }
        if self.display && self.epoch != facts::generation() {
            return;
        }
        if location.kind == AppEvidence::Data && !self.protected {
            location.state = AppCoverage::Unavailable;
        } else if self.left == 0 || Instant::now() >= self.until {
            location.state = AppCoverage::Limited;
        } else if let Some(root) = root {
            let result = if self.display && matches!(location.kind, AppEvidence::App | AppEvidence::Startup) {
                self.discover(&mut location, &root, suffix)
            } else {
                self.visit(&mut location, &root, suffix)
            };
            if let Err(state) = result {
                location.state = state;
            }
        } else {
            location.state = AppCoverage::Unavailable;
        }
        self.sources.push(location);
    }

    fn visit(&mut self, location: &mut AppLocation, root: &Path, suffix: Option<&str>) -> Result<(), AppCoverage> {
        if !root.is_absolute() || root.components().any(|c| c == Component::ParentDir) {
            return Err(AppCoverage::Unavailable);
        }
        #[cfg(windows)]
        if !registry::fixed_drive(root) {
            return Err(AppCoverage::Unavailable);
        }
        // Reject links in the root as well as links among the entries. Never descend into an app.
        let mut current = PathBuf::new();
        let mut device = None;
        for part in root.components() {
            current.push(part);
            if matches!(part, Component::Prefix(_)) {
                continue;
            }
            let m = fs::symlink_metadata(&current).map_err(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    AppCoverage::Missing
                } else {
                    AppCoverage::Unavailable
                }
            })?;
            if !m.is_dir() || !ordinary(&m) {
                return Err(AppCoverage::Unavailable);
            }
            device = key(&m).map(|k| k.0);
        }

        let entries = fs::read_dir(root).map_err(|_| AppCoverage::Unavailable)?;
        for (index, entry) in entries.enumerate() {
            if !self.take(location, index) {
                break;
            }
            let Ok(entry) = entry else {
                location.incomplete = true;
                location.skipped += 1;
                continue;
            };
            let leaf = entry.file_name();
            let Some(name) = leaf.to_str() else {
                location.skipped += 1;
                continue;
            };
            let name = match suffix {
                Some(ext) => {
                    let Some((stem, ending)) = name.rsplit_once('.') else {
                        continue;
                    };
                    if !ending.eq_ignore_ascii_case(ext) {
                        continue;
                    }
                    stem
                }
                None => name,
            };
            let Ok(m) = entry.metadata() else {
                location.incomplete = true;
                location.skipped += 1;
                continue;
            };
            if !ordinary(&m) || key(&m).map(|k| k.0) != device {
                if location.kind == AppEvidence::App && super::cleanup::known_label(name) {
                    location.incomplete = true;
                }
                location.skipped += 1;
                continue;
            }
            if m.is_dir() != matches!(suffix, None | Some("app")) {
                continue;
            }
            location.observe(name, None, m.modified().ok().and_then(millis));
            #[cfg(unix)]
            if !self.artwork.is_empty() && displayable(name) {
                #[cfg(target_os = "macos")]
                self.request_icon(location, || entry.path().to_str().map(str::to_owned));
                #[cfg(target_os = "linux")]
                self.request_icon(location, || Some(name.to_string()));
            }
        }
        Ok(())
    }
}

pub(super) fn icon_generation() -> usize {
    facts::generation()
}

pub(super) fn icon_sources(tokens: &[String]) -> Vec<(String, String)> {
    facts::icons(tokens)
}

impl Scan {
    fn new() -> Self {
        Self {
            epoch: facts::generation(),
            protected: false,
            display: false,
            personal: false,
            observations: Default::default(),
            login_items: Vec::new(),
            login_gaps: 0,
            artwork: Default::default(),
            sources: vec![],
            left: TOTAL,
            until: Instant::now() + Duration::from_millis(1500),
        }
    }
}
pub(crate) fn inventory() -> AppsInventory {
    read(Scan::new())
}

// Display evidence can veto a leftover review, never grant permission to modify a file.
pub(crate) fn display_inventory(broker: &crate::Broker) -> AppsInventory {
    // Capture the epoch before reading either setting so an intervening
    // revocation also invalidates a scan which has not visited a root yet.
    let mut scan = Scan::new();
    scan.display = true;
    scan.personal = broker.care_folders();
    scan.protected = broker.care_protected();
    scan.left = 48000;
    scan.until = Instant::now() + Duration::from_secs(8);
    read(scan)
}

fn read(mut scan: Scan) -> AppsInventory {
    let epoch = scan.epoch;
    locations(&mut scan);
    if scan.display {
        if scan.personal && epoch == facts::generation() {
            if let Some(home) = std::env::home_dir() {
                scan.connected(&super::space::connected_roots(&home));
            }
        }
        if !scan.login_items.is_empty() || scan.login_gaps > 0 {
            let mut source = AppLocation::new("Login items inside apps", false, AppEvidence::Startup);
            source.entries = scan.login_items;
            source.skipped = scan.login_gaps;
            scan.sources.push(source);
        }
        if !scan.observations.publish(&mut scan.sources, epoch, scan.personal) {
            scan.sources.clear();
        }
    }
    AppsInventory {
        observed_at: millis(SystemTime::now()).unwrap_or_default(),
        sources: scan.sources,
    }
}

#[cfg(unix)]
fn locations(scan: &mut Scan) {
    use AppEvidence::*;
    let home = std::env::home_dir();
    // Fixed default locations only. A customised XDG layout can be absent or incomplete.
    #[cfg(target_os = "macos")]
    let sources = [
        ("Applications", App, "/Applications", Some("app")),
        ("Applications", App, "Applications", Some("app")),
        ("System applications", App, "/System/Applications", Some("app")),
        ("Utilities", App, "/System/Applications/Utilities", Some("app")),
        ("Launch agents", Startup, "Library/LaunchAgents", Some("plist")),
        ("Launch agents", Startup, "/Library/LaunchAgents", Some("plist")),
        ("Launch daemons", Background, "/Library/LaunchDaemons", Some("plist")),
        ("Application Support", Data, "Library/Application Support", None),
        ("Caches", Data, "Library/Caches", None),
        ("Containers", Data, "Library/Containers", None),
    ];
    #[cfg(not(target_os = "macos"))]
    let sources = [
        ("Desktop launchers", App, ".local/share/applications", Some("desktop")),
        ("Desktop launchers", App, "/usr/share/applications", Some("desktop")),
        ("Local launchers", App, "/usr/local/share/applications", Some("desktop")),
        ("Flatpak", App, ".local/share/flatpak/app", None),
        ("Flatpak", App, "/var/lib/flatpak/app", None),
        (
            "Snap launchers",
            App,
            "/var/lib/snapd/desktop/applications",
            Some("desktop"),
        ),
        ("Autostart", Startup, ".config/autostart", Some("desktop")),
        ("Autostart", Startup, "/etc/xdg/autostart", Some("desktop")),
        ("User services", Background, ".config/systemd/user", Some("service")),
        ("User timers", Background, ".config/systemd/user", Some("timer")),
        (
            "Shared user services",
            Background,
            "/usr/lib/systemd/user",
            Some("service"),
        ),
        ("Shared user timers", Background, "/usr/lib/systemd/user", Some("timer")),
        ("Flatpak data", Data, ".var/app", None),
        ("Settings", Data, ".config", None),
        ("Application data", Data, ".local/share", None),
        ("Caches", Data, ".cache", None),
    ];
    for (label, kind, path, suffix) in sources {
        let account = !Path::new(path).is_absolute();
        // Distro-supplied systemd templates and timers do not establish that
        // an app helper was installed, enabled or running for this person.
        #[cfg(target_os = "linux")]
        if scan.display && kind == Background && !account {
            continue;
        }
        let root = if account {
            home.as_ref().map(|base| base.join(path))
        } else {
            Some(PathBuf::from(path))
        };
        scan.folder(AppLocation::new(label, account, kind), root, suffix);
    }
    if scan.display {
        #[cfg(target_os = "macos")]
        mac::additional(scan);
        #[cfg(target_os = "linux")]
        desktop::additional(scan);
    }
}

#[cfg(windows)]
fn locations(scan: &mut Scan) {
    use AppEvidence::*;
    registry::registrations(scan);
    if scan.display {
        windows::additional(scan);
    }
    let startup = r"Microsoft\Windows\Start Menu\Programs\Startup";
    for (variable, name, kind, tail) in [
        ("APPDATA", "Startup shortcuts", Startup, startup),
        ("ProgramData", "Startup shortcuts", Startup, startup),
        ("LOCALAPPDATA", "Local app data", Data, ""),
        ("APPDATA", "Roaming app data", Data, ""),
    ] {
        let root = std::env::var_os(variable).map(|p| PathBuf::from(p).join(tail));
        let location = AppLocation::new(name, variable != "ProgramData", kind);
        scan.folder(location, root, (kind == Startup).then_some("lnk"));
    }
}

#[cfg(windows)]
pub(super) fn fixed_drive(root: &Path) -> bool {
    registry::fixed_drive(root)
}
#[cfg(windows)]
mod registry {
    use super::*;
    use std::{
        mem::size_of_val,
        ptr::{null, null_mut},
    };
    use windows_sys::Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS},
        Storage::FileSystem::GetDriveTypeW,
        System::Registry::*,
    };

    pub(super) fn fixed_drive(root: &Path) -> bool {
        if !root.is_absolute() || !matches!(root.components().nth(1), Some(Component::RootDir)) {
            return false;
        }
        let Some(Component::Prefix(prefix)) = root.components().next() else {
            return false;
        };
        let (std::path::Prefix::Disk(letter) | std::path::Prefix::VerbatimDisk(letter)) = prefix.kind() else {
            return false;
        };
        let drive = [letter as u16, b':' as u16, b'\\' as u16, 0];
        // SAFETY: drive is a terminated UTF-16 volume root. DRIVE_FIXED is 3.
        unsafe { GetDriveTypeW(drive.as_ptr()) == 3 }
    }

    struct Key(HKEY);

    impl Drop for Key {
        fn drop(&mut self) {
            // SAFETY: only successful opens become owned keys, closed once here.
            unsafe { RegCloseKey(self.0) };
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn value(key: &Key, subkey: &[u16], field: &str, incomplete: &mut bool) -> Option<String> {
        let mut buf = [0u16; 161];
        let mut bytes = size_of_val(&buf) as u32;
        // SAFETY: both names have a terminator. The length is the byte capacity of the live buffer.
        let result = unsafe {
            RegGetValueW(
                key.0,
                subkey.as_ptr(),
                wide(field).as_ptr(),
                RRF_RT_REG_SZ | RRF_NOEXPAND,
                null_mut(),
                buf.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        if result != ERROR_SUCCESS || !bytes.is_multiple_of(2) {
            if result != ERROR_FILE_NOT_FOUND {
                *incomplete = true;
            }
            return None;
        }
        let text = buf.get(..bytes as usize / 2)?.strip_suffix(&[0])?;
        String::from_utf16(text)
            .ok()
            .filter(|s| matches!(field, "DisplayIcon" | "InstallLocation") || discovery::label_ok(s))
    }

    pub(super) fn approved(account: bool, kind: &str, name: &str) -> Option<String> {
        if !matches!(kind, "Run" | "Run32" | "StartupFolder") {
            return None;
        }
        let mut data = [0u8; 12];
        let mut length = data.len() as u32;
        let key = wide(&format!(
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\{kind}"
        ));
        // SAFETY: the two UTF-16 names are terminated, the output points to
        // exactly 12 bytes and only a binary approval record is requested.
        let result = unsafe {
            RegGetValueW(
                if account { HKEY_CURRENT_USER } else { HKEY_LOCAL_MACHINE },
                key.as_ptr(),
                wide(name).as_ptr(),
                RRF_RT_REG_BINARY,
                null_mut(),
                data.as_mut_ptr().cast(),
                &mut length,
            )
        };
        if result != ERROR_SUCCESS {
            return None;
        }
        approval_state(data.get(..length as usize)?)
    }

    // Only the known 12-byte record layout has an on/off interpretation.
    // Unknown values must never make an item look enabled.
    pub(super) fn approval_state(data: &[u8]) -> Option<String> {
        if data.len() != 12 {
            return None;
        }
        match u32::from_le_bytes(data[..4].try_into().ok()?) {
            2 => Some("enabled".into()),
            3 => Some("disabled".into()),
            _ => None,
        }
    }

    // A publisher-specified install folder is useful for revealing a
    // registration only if it is an actual subdirectory of Program Files.
    fn install_folder(key: &Key, subkey: &[u16]) -> Option<PathBuf> {
        let path = value(key, subkey, "InstallLocation", &mut false)?;
        if path.len() < 4
            || path.as_bytes().get(1..3) != Some(b":\\")
            || path[3..].contains([':', '/', '"', '%', '\0'])
            || path[3..]
                .trim_end_matches('\\')
                .split('\\')
                .any(|part| part.is_empty() || part.starts_with('.') || part.ends_with(['.', ' ']))
        {
            return None;
        }
        let path = PathBuf::from(path);
        if !["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
            .iter()
            .filter_map(std::env::var_os)
            .any(|base| path.starts_with(&base) && path != Path::new(&base))
            || !super::super::insight::local_mount(&path)
            || !discovery::local_dir(&path)
        {
            return None;
        }
        Some(path)
    }

    fn component(key: &Key, subkey: &[u16]) -> bool {
        let mut flag = 0u32;
        let mut bytes = 4u32;
        // SAFETY: key and terminated subkey are valid and flag is a DWORD.
        let result = unsafe {
            RegGetValueW(
                key.0,
                subkey.as_ptr(),
                wide("SystemComponent").as_ptr(),
                RRF_RT_REG_DWORD,
                null_mut(),
                (&raw mut flag).cast(),
                &mut bytes,
            )
        };
        (result == ERROR_SUCCESS && flag != 0)
            || value(key, subkey, "ParentKeyName", &mut false).is_some()
            || value(key, subkey, "ReleaseType", &mut false)
                .is_some_and(|s| matches!(s.as_str(), "Update" | "Security Update" | "Hotfix" | "Service Pack"))
    }

    fn size(key: &Key, subkey: &[u16]) -> Option<u64> {
        let mut kib = 0u32;
        let mut bytes = size_of_val(&kib) as u32;
        // SAFETY: both names are terminated and the output is a single DWORD.
        let result = unsafe {
            RegGetValueW(
                key.0,
                subkey.as_ptr(),
                wide("EstimatedSize").as_ptr(),
                RRF_RT_REG_DWORD,
                null_mut(),
                (&raw mut kib).cast(),
                &mut bytes,
            )
        };
        (result == ERROR_SUCCESS && bytes == 4 && kib > 0).then_some(u64::from(kib) * 1024)
    }

    fn inspect(scan: &mut Scan, source: &mut AppLocation, path: &str, view: u32) {
        use AppEvidence::*;
        if scan.left == 0 || Instant::now() >= scan.until {
            source.state = AppCoverage::Limited;
            return;
        }
        let hive = if source.account {
            HKEY_CURRENT_USER
        } else {
            HKEY_LOCAL_MACHINE
        };
        let mut handle = null_mut();
        // SAFETY: path is a fixed, terminated key name. No write permission is requested.
        let result = unsafe {
            RegOpenKeyExW(
                hive,
                wide(path).as_ptr(),
                REG_OPTION_OPEN_LINK,
                KEY_ENUMERATE_SUB_KEYS | KEY_QUERY_VALUE | view,
                &mut handle,
            )
        };
        if result != ERROR_SUCCESS {
            source.state = if result == ERROR_FILE_NOT_FOUND {
                AppCoverage::Missing
            } else {
                AppCoverage::Unavailable
            };
            return;
        }
        let key = Key(handle);
        for index in 0.. {
            if !scan.take(source, index) {
                break;
            }
            let mut name = [0u16; 256];
            let mut len = name.len() as u32;
            // SAFETY: lengths are in UTF-16 units. For Run and RunOnce only the value name is
            // requested. Null data and length pointers keep commands and arguments out of memory.
            let result = unsafe {
                if source.kind == Startup {
                    RegEnumValueW(
                        key.0,
                        index as u32,
                        name.as_mut_ptr(),
                        &mut len,
                        null(),
                        null_mut(),
                        null_mut(),
                        null_mut(),
                    )
                } else {
                    RegEnumKeyExW(
                        key.0,
                        index as u32,
                        name.as_mut_ptr(),
                        &mut len,
                        null(),
                        null_mut(),
                        null_mut(),
                        null_mut(),
                    )
                }
            };
            match result {
                ERROR_NO_MORE_ITEMS => break,
                ERROR_MORE_DATA => {
                    source.incomplete = true;
                    source.skipped += 1;
                    continue;
                }
                ERROR_SUCCESS if (len as usize) < name.len() => {}
                _ => {
                    source.state = AppCoverage::Unavailable;
                    break;
                }
            }
            if scan.display && source.kind == App && component(&key, &name[..=len as usize]) {
                source.exclude();
                continue;
            }
            let (label, version) = if source.kind == App {
                let subkey = &name[..=len as usize];
                (
                    value(&key, subkey, "DisplayName", &mut source.incomplete),
                    value(&key, subkey, "DisplayVersion", &mut false),
                )
            } else {
                (String::from_utf16(&name[..len as usize]).ok(), None)
            };
            if let Some(label) = label {
                if scan.display {
                    let account = source.account;
                    let origin = source.label;
                    let kind = source.kind;
                    let Some(entry) = source.shown(&label, &label, None, !displayable(&label)) else {
                        continue;
                    };
                    entry.version = version;
                    if kind == Startup {
                        entry.login =
                            approved(account, if origin == "Run (32-bit)" { "Run32" } else { origin }, &label);
                    }
                } else {
                    source.observe(&label, version, None);
                }
                if source.kind == App && scan.display {
                    if let Some(item) = source.entries.last_mut() {
                        let subkey = &name[..=len as usize];
                        item.publisher = value(&key, subkey, "Publisher", &mut false);
                        item.size_bytes = size(&key, subkey);
                    }
                }
                if source.kind == App && scan.display && !source.account {
                    if let Some(item) = source.entries.last() {
                        let subkey = &name[..=len as usize];
                        let dir = install_folder(&key, subkey);
                        scan.observations
                            .record(item, value(&key, subkey, "DisplayIcon", &mut false), dir.as_deref());
                    }
                } else if source.kind == App && (scan.display || !scan.artwork.is_empty()) {
                    scan.request_icon(source, || {
                        if source.account {
                            return None;
                        }
                        value(&key, &name[..=len as usize], "DisplayIcon", &mut false)
                    });
                }
            } else {
                source.skipped += 1;
            }
        }
    }

    pub(super) fn registrations(scan: &mut Scan) {
        use AppEvidence::*;
        for (account, view) in [(true, 0), (false, KEY_WOW64_64KEY), (false, KEY_WOW64_32KEY)] {
            if view == KEY_WOW64_32KEY && cfg!(target_pointer_width = "32") {
                continue;
            }
            for (name, kind) in [("Uninstall", App), ("Run", Startup), ("RunOnce", Startup)] {
                if !scan.artwork.is_empty() && kind != App {
                    continue;
                }
                let label = match (name, view == KEY_WOW64_32KEY) {
                    ("Run", false) => "Run",
                    ("Run", true) => "Run (32-bit)",
                    ("RunOnce", false) => "RunOnce",
                    ("RunOnce", true) => "RunOnce (32-bit)",
                    (_, false) => "Installed Apps registrations",
                    (_, true) => "Installed Apps registrations (32-bit)",
                };
                let mut source = AppLocation::new(label, account, kind);
                inspect(
                    scan,
                    &mut source,
                    &format!(r"Software\Microsoft\Windows\CurrentVersion\{name}"),
                    view,
                );
                scan.sources.push(source);
            }
        }
        if !scan.artwork.is_empty() {
            return;
        }
        if scan.display {
            return;
        }
        let mut services = AppLocation::new("Services and drivers", false, Background);
        inspect(scan, &mut services, r"SYSTEM\CurrentControlSet\Services", 0);
        scan.sources.push(services);
    }
}

// Read indexed attributes only. Do not descend into a bundle, open its contents or ask for an import.
#[cfg(target_os = "macos")]
mod indexed {
    use super::*;
    use std::{
        ffi::{c_void, CStr},
        os::unix::ffi::OsStrExt,
        ptr::null,
    };
    type Ref = *const c_void;

    #[link(name = "CoreServices", kind = "framework")]
    unsafe extern "C" {
        fn MDItemCreateWithURL(allocator: Ref, url: Ref) -> Ref;
        fn MDItemCopyAttribute(item: Ref, key: Ref) -> Ref;
        static kMDItemPublishers: Ref;
        static kMDItemExecutableArchitectures: Ref;
        static kMDItemLastUsedDate: Ref;
        static kMDItemFSSize: Ref;
        static kMDItemVersion: Ref;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFURLCreateFromFileSystemRepresentation(allocator: Ref, path: *const u8, size: isize, directory: u8) -> Ref;
        fn CFRelease(value: Ref);
        fn CFGetTypeID(value: Ref) -> usize;
        fn CFNumberGetTypeID() -> usize;
        fn CFNumberGetValue(value: Ref, kind: isize, output: *mut c_void) -> u8;
        fn CFArrayGetTypeID() -> usize;
        fn CFArrayGetCount(value: Ref) -> isize;
        fn CFArrayGetValueAtIndex(value: Ref, index: isize) -> Ref;
        fn CFDateGetTypeID() -> usize;
        fn CFDateGetAbsoluteTime(value: Ref) -> f64;
        fn CFStringGetTypeID() -> usize;
        fn CFStringGetLength(value: Ref) -> isize;
        fn CFStringGetCString(value: Ref, data: *mut libc::c_char, length: isize, encoding: u32) -> u8;
    }

    struct Owned(Ref);
    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: only non-null Create and Copy results are owned.
            if !self.0.is_null() {
                unsafe { CFRelease(self.0) };
            }
        }
    }

    fn text(value: Ref) -> Option<String> {
        let mut buf = [0u8; 161];
        // SAFETY: check the object type before copying at most 160 UTF-8 bytes plus the terminator.
        unsafe {
            if value.is_null()
                || CFGetTypeID(value) != CFStringGetTypeID()
                || CFStringGetCString(value, buf.as_mut_ptr().cast(), buf.len() as isize, 0x0800_0100) == 0
            {
                return None;
            }
        }
        let label = CStr::from_bytes_until_nul(&buf).ok()?.to_str().ok()?;
        // SAFETY: this is the same checked string, still held by the caller. Reject a shortened
        // string if an embedded NUL terminated the UTF-8 conversion early.
        let units = unsafe { CFStringGetLength(value) };
        (label.encode_utf16().count() as isize == units && displayable(label)).then(|| label.to_owned())
    }

    pub(super) fn append(item: &mut AppObservation, path: &Path) {
        let bytes = path.as_os_str().as_bytes();
        // SAFETY: the path slice stays live through the call. Each value is type checked while its
        // owning object is alive. Never read a second value from an ambiguous publisher list.
        unsafe {
            let url = Owned(CFURLCreateFromFileSystemRepresentation(
                null(),
                bytes.as_ptr(),
                bytes.len() as isize,
                1,
            ));
            if url.0.is_null() {
                return;
            }
            let entry = Owned(MDItemCreateWithURL(null(), url.0));
            if entry.0.is_null() {
                return;
            }
            let get = |key| Owned(MDItemCopyAttribute(entry.0, key));
            item.version = text(get(kMDItemVersion).0);
            let architectures = get(kMDItemExecutableArchitectures);
            if !architectures.0.is_null() && CFGetTypeID(architectures.0) == CFArrayGetTypeID() {
                let count = CFArrayGetCount(architectures.0);
                if (1..=8).contains(&count) {
                    let values = (0..count)
                        .filter_map(|i| text(CFArrayGetValueAtIndex(architectures.0, i)))
                        .collect::<Vec<_>>();
                    let intel = values.iter().any(|a| matches!(a.as_str(), "x86_64" | "i386"));
                    let arm = values.iter().any(|a| matches!(a.as_str(), "arm64" | "arm64e"));
                    item.architecture = match (intel, arm) {
                        (true, true) => Some("Universal".into()),
                        (false, true) => Some("Apple silicon".into()),
                        (true, false) if values.len() == count as usize => Some("Intel".into()),
                        _ => None,
                    };
                }
            }
            let publishers = get(kMDItemPublishers);
            if !publishers.0.is_null()
                && CFGetTypeID(publishers.0) == CFArrayGetTypeID()
                && CFArrayGetCount(publishers.0) == 1
            {
                item.publisher = text(CFArrayGetValueAtIndex(publishers.0, 0));
            }
            let date = get(kMDItemLastUsedDate);
            if !date.0.is_null() && CFGetTypeID(date.0) == CFDateGetTypeID() {
                let ms = (CFDateGetAbsoluteTime(date.0) + 978_307_200.) * 1000.;
                if ms.is_finite() && ms > 0. && millis(SystemTime::now()).is_some_and(|now| ms <= now as f64) {
                    item.last_opened = Some(ms as u64);
                }
            }
            let size = get(kMDItemFSSize);
            let mut n = 0i64;
            // kCFNumberSInt64Type. Exclude directory record lengths and tiny values.
            if !size.0.is_null()
                && CFGetTypeID(size.0) == CFNumberGetTypeID()
                && CFNumberGetValue(size.0, 4, (&raw mut n).cast()) != 0
                && (1_048_576..=super::super::MAX_BYTES as i64).contains(&n)
            {
                item.size_bytes = Some(n as u64);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use AppEvidence::*;

    #[test]
    fn published_estimates_stay_out_of_removal_identity() {
        let mut source = AppLocation::new("Applications", true, App);
        source.observe("Example", None, Some(40));
        let token = source.entries[0].token.clone();
        let mut inventory = AppsInventory {
            observed_at: 20,
            sources: vec![source],
        };
        let prior = inventory.candidate(&token);
        let entry = &mut inventory.sources[0].entries[0];
        let value = serde_json::to_value(&*entry).unwrap();
        assert!(value.get("lastOpened").is_none());
        assert!(value.get("sizeBytes").is_none());
        entry.size_bytes = Some(1024);
        entry.last_opened = Some(10);
        entry.publisher = Some("Example Co".into());
        let value = serde_json::to_value(&*entry).unwrap();
        assert_eq!(value["lastOpened"], 10);
        assert_eq!(value["sizeBytes"], 1024);
        assert_eq!(prior, inventory.candidate(&token));
    }

    #[test]
    fn only_a_unique_app_is_reviewable_and_incomplete_inventories_cannot_authorize_leftovers() {
        let mut source = AppLocation::new("Applications", true, App);
        source.observe("Slack", None, Some(40));
        let token = source.entries[0].token.clone();
        let mut inventory = AppsInventory {
            observed_at: 0,
            sources: vec![source],
        };
        assert_eq!(inventory.candidate(&token).unwrap().name, "Slack");
        assert!(!inventory.absent("com.slack.Slack"));
        inventory.sources[0].observe("slack", None, None);
        assert!(inventory.candidate(&token).is_none());
        inventory.sources[0].entries.clear();
        inventory.sources[0].observe("QuireHut", None, None);
        assert!(inventory.candidate(&inventory.sources[0].entries[0].token).is_none());
        assert!(inventory.absent("Slack"));
        inventory.sources[0].incomplete = true;
        assert!(!inventory.absent("Slack"));
        inventory.sources[0].incomplete = false;
        inventory.sources[0].state = AppCoverage::Limited;
        assert!(!inventory.absent("Slack"));
    }

    fn scan() -> Scan {
        Scan {
            until: Instant::now() + Duration::from_secs(30),
            ..Scan::new()
        }
    }

    #[test]
    fn only_a_top_level_launchers_label_and_metadata_leave_the_broker() {
        let dir = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        let root = &dir.path().canonicalize().unwrap();
        #[cfg(windows)]
        let root = dir.path();
        fs::write(root.join("Editor.desktop"), "Exec=hidden --token=secret").unwrap();
        fs::write(root.join("notes.txt"), "not a launcher").unwrap();
        fs::create_dir(root.join("Subfolder.desktop")).unwrap();
        fs::write(root.join("Subfolder.desktop").join("Private.desktop"), []).unwrap();
        let mut review = scan();
        review.folder(
            AppLocation::new("Autostart", true, Startup),
            Some(root.to_path_buf()),
            Some("desktop"),
        );
        let source = &review.sources[0];
        assert_eq!(source.state, AppCoverage::Checked);
        assert_eq!(source.entries.len(), 1);
        assert_eq!(source.entries[0].name.as_deref(), Some("Editor"));
        let json = serde_json::to_string(source).unwrap();
        assert!(
            !json.contains("secret") && !json.contains("Private") && !json.contains(root.to_string_lossy().as_ref())
        );
    }

    #[test]
    fn private_roots_require_display_permission_and_a_current_generation() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().canonicalize().unwrap();
        fs::create_dir(base.join("Private")).unwrap();
        let visit = |scan: &mut Scan| scan.folder(AppLocation::new("Settings", true, Data), Some(base.clone()), None);
        let mut inventory = scan();
        visit(&mut inventory);
        assert!(inventory.sources.is_empty());
        inventory.display = true;
        visit(&mut inventory);
        assert_eq!(inventory.sources[0].state, AppCoverage::Unavailable);
        assert!(inventory.sources[0].entries.is_empty());
        inventory.protected = true;
        visit(&mut inventory);
        assert_eq!(inventory.sources[1].state, AppCoverage::Checked);
        assert_eq!(inventory.sources[1].entries.len(), 1);
        inventory.epoch = facts::generation().wrapping_sub(1);
        visit(&mut inventory);
        assert_eq!(inventory.sources.len(), 2);
        assert!(!inventory
            .observations
            .publish(&mut inventory.sources, inventory.epoch, true));
    }

    #[test]
    fn personal_folder_names_are_withheld_but_different_scans_can_match_them() {
        let mut data = AppLocation::new("Settings", true, Data);
        data.observe("editor", None, None);
        data.observe("Sensitive personal folder", None, None);
        data.observe("studio.foliofern.desktop", None, None);
        let mut apps = AppLocation::new("Applications", false, App);
        apps.observe("Editor", None, None);
        assert_eq!(apps.entries[0].token, data.entries[0].token);
        assert_ne!(apps.entries[0].token, data.entries[1].token);
        assert_eq!(data.entries[2].name.as_deref(), Some("QuireHut"));
        let json = serde_json::to_string(&data).unwrap();
        assert!(!json.contains("editor") && !json.contains("Sensitive") && !json.contains("foliofern"));
    }

    #[test]
    fn ambiguous_names_and_paths_do_not_become_inventory_labels() {
        for label in [
            "../secret",
            r"C:\private",
            "tool --token",
            "arg=value",
            "a\u{202e}p",
            "user@example.org",
            ".hidden",
        ] {
            assert!(!displayable(label));
        }
        assert!(!displayable(&"x".repeat(161)));
        assert!(displayable("Atlas Draw (64-bit)"));
    }

    #[cfg(unix)]
    #[test]
    fn links_in_the_root_or_in_the_listing_are_skipped() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        fs::create_dir(root.join("Bundles")).unwrap();
        fs::create_dir(root.join("Bundles/One.app")).unwrap();
        symlink(root.join("Bundles"), root.join("Alias")).unwrap();
        symlink(root.join("Bundles/One.app"), root.join("Bundles/Two.app")).unwrap();
        let mut review = scan();
        for path in ["Bundles", "Alias/One.app", "Missing"] {
            review.folder(
                AppLocation::new("Applications", false, App),
                Some(root.join(path)),
                Some("app"),
            );
        }
        assert_eq!(review.sources[0].skipped, 1);
        assert_eq!(review.sources[0].entries.len(), 1);
        assert_eq!(review.sources[1].state, AppCoverage::Unavailable);
        assert_eq!(review.sources[2].state, AppCoverage::Missing);
    }

    #[test]
    fn exhausted_budgets_are_visible_as_partial_coverage() {
        let mut source = AppLocation::new("Agents", false, Background);
        let mut review = scan();
        assert!(!review.take(&mut source, PER_SOURCE));
        assert_eq!(source.state, AppCoverage::Limited);
        review.left = 1;
        assert!(review.take(&mut source, 0));
        review.folder(AppLocation::new("Apps", false, App), None, None);
        assert_eq!(review.sources[0].state, AppCoverage::Limited);
        review.left = TOTAL;
        review.until = Instant::now();
        assert!(!review.take(&mut source, 0));
    }
}
