//! Which apps are on this computer, by the identifier each app declares. This is evidence
//! for keeping a file. One app that cannot be read means nothing can be called left over.
use std::{
    collections::{BTreeSet, HashMap},
    path::{Path, PathBuf},
};

/// Validate a reverse-DNS app identifier that may own files, such as `com.example.MyApp`.
pub(crate) fn valid_owner_id(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    readable_id(id)
        && id.split('.').count() >= 3
        && !lower.starts_with("com.apple.")
        && !lower.starts_with("group.")
        && !lower.contains("quirehut")
        && !lower.contains("foliofern")
}

/// Any identifier an app may declare. Some apps use only one or two parts.
fn readable_id(id: &str) -> bool {
    (2..=180).contains(&id.len())
        && id.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        })
}

/// The identifier in the name of a file or folder kept for an app.
pub(super) fn entry_id(name: &str) -> &str {
    [".plist", ".savedState", ".binarycookies"]
        .iter()
        .find_map(|end| name.strip_suffix(end))
        .unwrap_or(name)
}

fn begins(name: &str, id: &str) -> bool {
    name.strip_prefix(id).is_some_and(|rest| rest.starts_with('.'))
}

fn maker(id: &str) -> Option<(&str, &str)> {
    let mut parts = id.split('.');
    parts.next().zip(parts.next())
}

/// Names that many apps share, because they come from a building block or a common tool.
const SHARED: &[&str] = &[
    "com.adjust",
    "com.amplitude",
    "com.appsflyer",
    "com.bugsnag",
    "com.bugsplat",
    "com.crashlytics",
    "com.datadoghq",
    "com.electron",
    "com.facebook",
    "com.firebase",
    "com.github",
    "com.google.firebase",
    "com.google.gms",
    "com.google.keystone",
    "com.google.softwareupdate",
    "com.launchdarkly",
    "com.microsoft.appcenter",
    "com.mixpanel",
    "com.onesignal",
    "com.oracle.java",
    "com.parse",
    "com.plausiblelabs",
    "com.revenuecat",
    "com.segment",
    "com.sun",
    "com.unity3d",
    "io.fabric",
    "io.sentry",
    "net.hockeyapp",
    "net.java",
    "org.alamofire",
    "org.chromium",
    "org.cocoapods",
    "org.cups",
    "org.gnu",
    "org.llvm",
    "org.nodejs",
    "org.openjdk",
    "org.python",
    "org.sparkle-project",
    "org.swift",
    "org.webkit",
];

fn in_trash(path: &Path) -> bool {
    path.components()
        .any(|part| [".Trash", ".Trashes"].iter().any(|name| part.as_os_str() == *name))
}

/// One place can have two paths, so the object itself decides.
fn object(path: &Path) -> Option<String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(path).ok().map(|m| format!("{}:{}", m.dev(), m.ino()))
    }
    #[cfg(not(unix))]
    path.canonicalize().ok().map(|p| p.to_string_lossy().into_owned())
}

/// What the system knows about an app that was not found in the usual places.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Known {
    No,
    /// The app was seen only on a drive that is not connected.
    Away,
    Yes,
}

#[derive(Default)]
pub(super) struct Installed {
    /// An identifier in lower case, and the apps that contain it.
    ids: HashMap<String, BTreeSet<String>>,
    /// Where an app or a part of one declares the identifier.
    places: HashMap<String, BTreeSet<PathBuf>>,
    /// Names of services in the folders of the system itself.
    system: BTreeSet<String>,
    /// Places or apps that could not be read.
    pub(super) skipped: BTreeSet<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Belongs {
    /// The name is the identifier of the app itself.
    Exactly,
    /// The name starts with it, and no other known app is closer.
    Nearest,
    Other,
}

impl Installed {
    pub(super) fn complete(&self) -> bool {
        self.skipped.is_empty()
    }

    #[cfg(any(unix, test))]
    pub(super) fn add(&mut self, id: &str, app: &str) {
        self.ids
            .entry(id.to_ascii_lowercase())
            .or_default()
            .insert(app.to_ascii_lowercase());
    }

    #[cfg(any(unix, test))]
    pub(super) fn place(&mut self, id: &str, path: &Path) {
        self.places
            .entry(id.to_ascii_lowercase())
            .or_default()
            .insert(path.to_owned());
    }

    /// How many apps on this computer declare the identifier. `more` are places that the system knows.
    /// What lies in the Trash, is gone or is a part of another counted app doesn't count.
    pub(super) fn copies(&self, id: &str, more: Vec<PathBuf>) -> usize {
        let places = self.places.get(&id.to_ascii_lowercase());
        let mut found: Vec<PathBuf> = Vec::new();
        let mut seen = BTreeSet::new();
        for path in places.into_iter().flatten().cloned().chain(more) {
            let real = path.canonicalize().ok().filter(|p| !in_trash(p) && !in_trash(&path));
            if let Some((real, object)) = real.and_then(|p| object(&p).map(|o| (p, o))) {
                if seen.insert(object) {
                    found.push(real);
                }
            }
        }
        found
            .iter()
            .filter(|path| !found.iter().any(|app| app != *path && path.starts_with(app)))
            .count()
    }

    /// Whether an entry of the library belongs to `app`. `known` asks the system about an
    /// identifier that was not found in the usual places.
    pub(super) fn belongs(&self, name: &str, app: &str, known: &dyn Fn(&str) -> Known) -> Belongs {
        let (entry, app) = (entry_id(name).to_ascii_lowercase(), app.to_ascii_lowercase());
        let own = |apps: &BTreeSet<String>| apps.iter().all(|a| *a == app);
        if entry == app {
            return match self.ids.get(&entry) {
                Some(apps) if !own(apps) => Belongs::Other,
                _ => Belongs::Exactly,
            };
        }
        if !self.complete() || !begins(&entry, &app) {
            return Belongs::Other;
        }
        let closer = self
            .ids
            .iter()
            .any(|(id, apps)| id.len() > app.len() && (*id == entry || begins(&entry, id)) && !own(apps));
        // An app kept outside the usual places is found by asking for each longer name.
        let mut end = entry.len();
        while end > app.len() {
            if known(&entry[..end]) != Known::No && !self.ids.get(&entry[..end]).is_some_and(own) {
                return Belongs::Other;
            }
            end = entry[..end].rfind('.').unwrap_or(0);
        }
        if closer {
            Belongs::Other
        } else {
            Belongs::Nearest
        }
    }

    /// Whether nothing installed can own this identifier. `None` means it is not certain.
    pub(super) fn orphan(&self, id: &str, known: &dyn Fn(&str) -> Known) -> Option<bool> {
        let entry = id.to_ascii_lowercase();
        let mut end = entry.len();
        let mut away = false;
        loop {
            let known = known(&entry[..end]);
            if self.ids.contains_key(&entry[..end]) || known == Known::Yes {
                return Some(false);
            }
            away |= known == Known::Away;
            match entry[..end].rfind('.') {
                Some(at) => end = at,
                None => break,
            }
        }
        // The app can come back with its drive and still need its files.
        if away {
            return None;
        }
        // The system brings these services. No app list can say whether a file of theirs is still needed.
        if self.system.iter().any(|name| entry == *name || begins(&entry, name)) {
            return None;
        }
        if SHARED.iter().any(|name| entry == *name || begins(&entry, name)) {
            return None;
        }
        // Helpers and command line tools often use the name of their maker only.
        let shared = self
            .ids
            .keys()
            .chain(&self.system)
            .any(|other| maker(other) == maker(&entry));
        (self.complete() && !shared).then_some(true)
    }
}

#[cfg(target_os = "macos")]
pub(super) use mac::{collect, places, read_bundle_id, running};

/// Whether the system knows an app with this identifier anywhere, also on another drive.
pub(super) fn known(id: &str) -> Known {
    if cfg!(windows) {
        Known::Yes
    } else {
        known_at(&places(id), Path::new("/Volumes"))
    }
}

/// `volumes` holds one folder for each connected drive.
fn known_at(places: &[PathBuf], volumes: &Path) -> Known {
    let places = || places.iter().filter(|p| !in_trash(p));
    if places().any(|p| p.exists()) {
        Known::Yes
    } else if places().any(|p| on_missing_drive(p, volumes)) {
        Known::Away
    } else {
        Known::No
    }
}

/// An empty folder can stay behind when a drive goes. It then lies on the drive of `volumes` itself.
fn on_missing_drive(path: &Path, volumes: &Path) -> bool {
    let Some(name) = path.strip_prefix(volumes).ok().and_then(|p| p.components().next()) else {
        return false;
    };
    let drive = |path: &Path| object(path).and_then(|o| Some(o.split_once(':')?.0.to_owned()));
    let found = drive(&volumes.join(name));
    found.is_none() || found == drive(volumes)
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use crate::system_care::{label, ordinary};
    use objc2::rc::autoreleasepool;
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::NSString;
    use std::{collections::HashSet, fs, sync::Mutex};

    const MOST_APPS: usize = 4096;
    const DEEPEST: usize = 4;

    /// Read the identifier with the system's own reader, in a process of its own and with a size limit.
    pub(in crate::system_care) fn read_bundle_id(bundle: &Path) -> Option<String> {
        let mut plist = bundle.join("Contents/Info.plist");
        if fs::symlink_metadata(&plist).is_err() {
            // Apps for iPhone and iPad keep the real app one level down.
            let inner = fs::read_dir(bundle.join("Wrapper"))
                .into_iter()
                .flatten()
                .flatten()
                .take(16)
                .map(|e| e.path())
                .find(|p| p.extension().is_some_and(|e| e == "app"));
            plist = inner.map_or_else(|| bundle.join("Info.plist"), |p| p.join("Info.plist"));
        }
        let meta = fs::symlink_metadata(&plist).ok()?;
        if !ordinary(&meta) || !meta.is_file() || meta.len() == 0 || meta.len() > (2 << 20) {
            return None;
        }
        let out = std::process::Command::new("/usr/bin/plutil")
            .args(["-extract", "CFBundleIdentifier", "raw", "-o", "-"])
            .arg(&plist)
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .ok()?;
        let id = String::from_utf8(out.stdout).ok()?.trim().to_owned();
        (out.status.success() && readable_id(&id)).then_some(id)
    }

    /// Programs that an app carries inside itself.
    fn nested(app: &Path) -> Vec<PathBuf> {
        [
            "Contents/Library/LoginItems",
            "Contents/Library/SystemExtensions",
            "Contents/Applications",
            "Contents/Helpers",
            "Contents/Frameworks",
            "Contents/MacOS",
            "Contents/PlugIns",
            "Contents/Resources",
            "Contents/XPCServices",
        ]
        .iter()
        .filter_map(|dir| fs::read_dir(app.join(dir)).ok())
        .flat_map(|entries| entries.flatten().take(1024))
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| matches!(e, "app" | "xpc" | "appex" | "systemextension"))
                && p.is_dir()
        })
        .collect()
    }

    fn apps_in(dir: &Path, depth: usize, found: &mut Vec<PathBuf>, skipped: &mut BTreeSet<String>) {
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(e) if depth == 0 && e.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) => {
                skipped.insert(label(dir.file_name().unwrap_or(dir.as_os_str())));
                return;
            }
        };
        for entry in entries {
            let Ok(entry) = entry else {
                skipped.insert(label(dir.file_name().unwrap_or(dir.as_os_str())));
                continue;
            };
            let mut path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_symlink() {
                // A link into the system or to nothing holds no app of the person.
                match path.canonicalize() {
                    Ok(real) if !real.starts_with("/System") => path = real,
                    _ => continue,
                }
            }
            if !path.is_dir() {
                continue;
            }
            if found.len() >= MOST_APPS {
                skipped.insert("More apps than can be checked".into());
                return;
            }
            if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("app")) {
                found.push(path);
            } else if meta.is_symlink() || depth == DEEPEST {
                skipped.insert(label(path.file_name().unwrap_or_default()));
            } else if !entry.file_name().to_string_lossy().starts_with('.') {
                apps_in(&path, depth + 1, found, skipped);
            }
        }
    }

    /// Parts that other apps load. Each can keep files under its own identifier.
    const PARTS: &[(&str, &[&str])] = &[
        ("Address Book Plug-Ins", &["bundle"]),
        ("Audio/Plug-Ins/Components", &["component"]),
        ("Audio/Plug-Ins/HAL", &["driver", "plugin"]),
        ("Audio/Plug-Ins/VST", &["vst"]),
        ("Audio/Plug-Ins/VST3", &["vst3"]),
        ("Automator", &["action"]),
        ("ColorPickers", &["colorPicker"]),
        ("CoreMediaIO/Plug-Ins/DAL", &["plugin"]),
        ("Extensions", &["kext"]),
        ("Internet Plug-Ins", &["plugin", "webplugin", "bundle"]),
        ("PreferencePanes", &["prefPane"]),
        ("QuickLook", &["qlgenerator"]),
        ("Screen Savers", &["saver"]),
        ("Services", &["service", "app"]),
        ("Spotlight", &["mdimporter"]),
    ];

    /// Plug-ins directly in their folder, or in a folder of their maker.
    fn parts_in(library: &Path, found: &mut Vec<PathBuf>, skipped: &mut BTreeSet<String>) {
        fn read(dir: &Path, ends: &[&str], deeper: bool, found: &mut Vec<PathBuf>, skipped: &mut BTreeSet<String>) {
            let entries = match fs::read_dir(dir) {
                Ok(entries) => entries,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
                Err(_) => {
                    skipped.insert(label(dir.file_name().unwrap_or_default()));
                    return;
                }
            };
            for path in entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
                if found.len() >= MOST_APPS {
                    skipped.insert("More apps than can be checked".into());
                    return;
                }
                let end = path.extension().and_then(|e| e.to_str());
                if end.is_some_and(|end| ends.iter().any(|e| e.eq_ignore_ascii_case(end))) {
                    found.push(path);
                } else if end.is_none() && deeper {
                    read(&path, ends, false, found, skipped);
                }
            }
        }
        for (place, ends) in PARTS {
            read(&library.join(place), ends, true, found, skipped);
        }
    }

    pub(super) fn collect_from(roots: &[PathBuf], libraries: &[PathBuf], services: &[PathBuf]) -> Installed {
        let mut found = Vec::new();
        let mut out = Installed::default();
        for root in roots {
            apps_in(root, 0, &mut found, &mut out.skipped);
        }
        for library in libraries {
            parts_in(library, &mut found, &mut out.skipped);
        }
        found.sort();
        found.dedup();
        let (work, out) = (Mutex::new(found.into_iter()), Mutex::new(out));
        // Each identifier is read by a short system process, so several run at once.
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| loop {
                    let next = work.lock().unwrap_or_else(|e| e.into_inner()).next();
                    let Some(app) = next else { break };
                    let id = read_bundle_id(&app);
                    let inner: Vec<_> = nested(&app).iter().map(|p| (p.clone(), read_bundle_id(p))).collect();
                    let mut out = out.lock().unwrap_or_else(|e| e.into_inner());
                    let Some(id) = id else {
                        out.skipped.insert(label(app.file_name().unwrap_or_default()));
                        continue;
                    };
                    out.add(&id, &id);
                    out.place(&id, &app);
                    for (path, helper) in inner {
                        match helper {
                            Some(helper) => {
                                out.add(&helper, &id);
                                out.place(&helper, &path);
                            }
                            None => {
                                out.skipped.insert(label(path.file_name().unwrap_or_default()));
                            }
                        }
                    }
                });
            }
        });
        let mut out = out.into_inner().unwrap_or_else(|e| e.into_inner());
        // Background services count as installed even when no app carries them.
        for dir in services {
            match fs::read_dir(dir) {
                Ok(entries) => {
                    for name in entries.flatten().filter_map(|e| e.file_name().into_string().ok()) {
                        let id = entry_id(name.strip_suffix(".disabled").unwrap_or(&name));
                        if !out.ids.contains_key(&id.to_ascii_lowercase()) {
                            out.add(id, id);
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => {
                    out.skipped.insert(label(dir.file_name().unwrap_or_default()));
                }
            }
        }
        out
    }

    pub(super) fn system_in(dir: &Path, out: &mut Installed) {
        match fs::read_dir(dir) {
            Ok(entries) => out.system.extend(
                entries
                    .flatten()
                    .filter_map(|e| e.file_name().into_string().ok())
                    .map(|name| entry_id(&name).to_ascii_lowercase()),
            ),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => {
                out.skipped.insert(label(dir.file_name().unwrap_or_default()));
            }
        }
    }

    pub(in crate::system_care) fn collect(home: &Path) -> Installed {
        let mut out = collect_from(
            &[
                PathBuf::from("/Applications"),
                home.join("Applications"),
                PathBuf::from("/Library/Input Methods"),
                home.join("Library/Input Methods"),
            ],
            &[PathBuf::from("/Library"), home.join("Library")],
            &[
                home.join("Library/LaunchAgents"),
                PathBuf::from("/Library/LaunchAgents"),
                PathBuf::from("/Library/LaunchDaemons"),
                PathBuf::from("/Library/PrivilegedHelperTools"),
            ],
        );
        for dir in ["/System/Library/LaunchAgents", "/System/Library/LaunchDaemons"] {
            system_in(Path::new(dir), &mut out);
        }
        for id in running_ids() {
            if !out.ids.contains_key(&id) {
                out.add(&id, &id);
            }
        }
        out
    }

    fn running_ids() -> HashSet<String> {
        autoreleasepool(|_| {
            NSWorkspace::sharedWorkspace()
                .runningApplications()
                .iter()
                .filter_map(|app| app.bundleIdentifier())
                .map(|id| id.to_string().to_ascii_lowercase())
                .collect()
        })
    }

    /// Every place where the system has seen an app with this identifier, also ones that are gone.
    pub(in crate::system_care) fn places(id: &str) -> Vec<PathBuf> {
        autoreleasepool(|_| {
            NSWorkspace::sharedWorkspace()
                .URLsForApplicationsWithBundleIdentifier(&NSString::from_str(id))
                .iter()
                .filter_map(|url| url.to_file_path())
                .collect()
        })
    }

    /// Whether the app or one of its helpers is open. An empty list means it could not be read.
    pub(in crate::system_care) fn running(id: &str) -> bool {
        let (ids, id) = (running_ids(), id.to_ascii_lowercase());
        ids.is_empty() || ids.iter().any(|open| *open == id || begins(open, &id))
    }
}

#[cfg(target_os = "linux")]
pub(super) fn collect(home: &Path) -> Installed {
    let mut out = flatpaks(&[home.join(".local/share/flatpak/app"), "/var/lib/flatpak/app".into()]);
    // Another place for Flatpaks is not followed, so the list would have a gap.
    if ["FLATPAK_USER_DIR", "FLATPAK_SYSTEM_DIR"]
        .iter()
        .any(|name| std::env::var_os(name).is_some())
        || std::env::var_os("XDG_DATA_HOME").is_some_and(|v| Path::new(&v) != home.join(".local/share"))
        || std::fs::read_dir("/etc/flatpak/installations.d").is_ok_and(|mut d| d.next().is_some())
    {
        out.skipped.insert("Another Flatpak installation".into());
    }
    out
}

#[cfg(any(target_os = "linux", test))]
fn flatpaks(roots: &[std::path::PathBuf]) -> Installed {
    let mut out = Installed::default();
    for (index, root) in roots.iter().enumerate() {
        match std::fs::read_dir(root) {
            Ok(entries) => {
                for entry in entries {
                    match entry.ok().and_then(|e| e.file_name().into_string().ok()) {
                        Some(id) => {
                            out.add(&id, &id);
                            out.place(&id, &root.join(&id));
                        }
                        None => {
                            out.skipped.insert("A Flatpak app".into());
                        }
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => {
                let name = if index == 0 {
                    "Your Flatpak apps"
                } else {
                    "Shared Flatpak apps"
                };
                out.skipped.insert(name.into());
            }
        }
    }
    out
}

#[cfg(not(target_os = "macos"))]
pub(super) fn places(_: &str) -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(target_os = "linux")]
pub(super) fn running(id: &str) -> bool {
    super::packages::flatpak_running(id)
}

// Windows keeps no owner identifier with app data, so nothing is ever offered there.
#[cfg(windows)]
pub(super) fn collect(_: &Path) -> Installed {
    let mut out = Installed::default();
    out.skipped.insert("Installed apps".into());
    out
}
#[cfg(windows)]
pub(super) fn running(_: &str) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unknown(_: &str) -> Known {
        Known::No
    }

    #[test]
    fn a_file_belongs_to_the_app_with_the_longest_matching_identifier() {
        let mut apps = Installed::default();
        apps.add("com.example.Browser", "com.example.Browser");
        apps.add("com.example.Browser.helper", "com.example.Browser");
        apps.add("com.example.Browser.canary", "com.example.Browser.canary");
        let of = |name| apps.belongs(name, "com.example.Browser", &unknown);
        assert_eq!(of("com.example.Browser"), Belongs::Exactly);
        assert_eq!(of("com.example.browser.plist"), Belongs::Exactly);
        assert_eq!(of("com.example.Browser.helper"), Belongs::Nearest);
        assert_eq!(of("com.example.Browser.canary"), Belongs::Other);
        assert_eq!(of("com.example.Browser.canary.helper"), Belongs::Other);
        assert_eq!(of("com.example.BrowserTools"), Belongs::Other);
        assert_eq!(of("TEAM.com.example.Browser"), Belongs::Other);
        // An app outside the usual places is still another app.
        let beta = |id: &str| match id {
            "com.example.browser.beta" => Known::Yes,
            _ => Known::No,
        };
        assert_eq!(
            apps.belongs("com.example.Browser.beta.plist", "com.example.Browser", &beta),
            Belongs::Other
        );
        // With a gap in the list only the exact name is certain.
        apps.skipped.insert("Unread.app".into());
        assert_eq!(
            apps.belongs("com.example.Browser.helper", "com.example.Browser", &unknown),
            Belongs::Other
        );
        assert_eq!(
            apps.belongs("com.example.Browser", "com.example.Browser", &unknown),
            Belongs::Exactly
        );
    }

    #[test]
    fn a_file_is_left_over_only_when_no_app_maker_or_gap_can_explain_it() {
        let mut apps = Installed::default();
        apps.add("md.example", "md.example");
        apps.add("com.maker.editor", "com.maker.editor");
        assert_eq!(apps.orphan("org.gone.Tool", &unknown), Some(true));
        assert_eq!(apps.orphan("com.maker.editor.cache", &unknown), Some(false));
        // An identifier with two parts protects the files that begin with it.
        assert_eq!(apps.orphan("md.example.Updater", &unknown), Some(false));
        // The same maker still has an app here.
        assert_eq!(apps.orphan("com.maker.updater", &unknown), None);
        let seen = |id: &str| if id == "org.gone.tool" { Known::Yes } else { Known::No };
        assert_eq!(apps.orphan("org.gone.Tool", &seen), Some(false));
        apps.skipped.insert("Unread.app".into());
        assert_eq!(apps.orphan("org.gone.Tool", &unknown), None);
    }

    #[cfg(unix)]
    #[test]
    fn files_of_an_app_on_a_drive_that_is_not_connected_are_never_sure() {
        let d = tempfile::tempdir().unwrap();
        let volumes = d.path().join("Volumes");
        std::fs::create_dir_all(volumes.join("Left behind")).unwrap();
        let app = |at: &str| vec![volumes.join(at).join("Studio.app")];
        assert_eq!(known_at(&app("Backup"), &volumes), Known::Away);
        assert_eq!(known_at(&app("Left behind"), &volumes), Known::Away);
        // An app that was deleted from this computer or lies in a Trash is gone.
        assert_eq!(known_at(&[d.path().join("Studio.app")], &volumes), Known::No);
        assert_eq!(known_at(&app("Backup/.Trashes/501"), &volumes), Known::No);
        assert_eq!(known_at(&[], &volumes), Known::No);

        let apps = Installed::default();
        let studio = |id: &str| match id {
            "org.gone.studio" => known_at(&app("Backup"), &volumes),
            _ => Known::No,
        };
        assert_eq!(apps.orphan("org.gone.Studio", &studio), None);
        assert_eq!(apps.orphan("org.gone.Studio.helper", &studio), None);
        assert_eq!(apps.orphan("org.gone.Other", &studio), Some(true));
    }

    #[test]
    fn a_name_that_many_apps_share_is_never_left_over() {
        let apps = Installed::default();
        for name in [
            "com.crashlytics.data",
            "org.cups.PrintingPrefs",
            "org.swift.swiftpm",
            "com.crashlytics",
        ] {
            assert_eq!(apps.orphan(name, &unknown), None, "{name}");
        }
        assert_eq!(apps.orphan("org.swiftly.Notes", &unknown), Some(true));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn files_of_a_service_that_the_system_brings_are_never_sure() {
        let d = tempfile::tempdir().unwrap();
        for name in ["org.example.printd.plist", "net.sample.Sync.agent.plist"] {
            std::fs::write(d.path().join(name), b"made up").unwrap();
        }
        let mut apps = Installed::default();
        assert_eq!(apps.orphan("org.example.printd", &unknown), Some(true));
        mac::system_in(d.path(), &mut apps);
        assert!(apps.complete());
        for name in [
            "org.example.printd",
            "org.example.printd.settings",
            "net.sample.Sync.agent",
        ] {
            assert_eq!(apps.orphan(name, &unknown), None, "{name}");
        }
        assert_eq!(apps.orphan("org.other.Notes", &unknown), Some(true));
    }

    #[test]
    fn copies_are_counted_once_and_not_in_the_trash_or_after_they_are_gone() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        let at = |name: &str| {
            let path = root.join(name);
            std::fs::create_dir_all(&path).unwrap();
            path
        };
        let mut apps = Installed::default();
        let first = at("Apps/Studio.app");
        apps.place("com.example.Studio", &first);
        apps.place("com.example.Studio", &at("Apps/Studio.app/Contents/Helpers/Studio.app"));
        let count = |more: Vec<PathBuf>| apps.copies("com.example.studio", more);
        assert_eq!(count(vec![first.clone(), first.join("../Studio.app")]), 1);
        assert_eq!(count(vec![at(".Trash/Studio.app"), root.join("Gone.app")]), 1);
        assert_eq!(count(vec![at("Drive/Studio renamed.app")]), 2);
        assert_eq!(apps.copies("com.example.Other", Vec::new()), 0);
    }

    #[test]
    fn personal_and_shared_flatpaks_are_both_installed() {
        let d = tempfile::tempdir().unwrap();
        let (own, shared) = (d.path().join("own"), d.path().join("shared"));
        std::fs::create_dir_all(own.join("org.example.Notes")).unwrap();
        std::fs::create_dir_all(shared.join("net.sample.Player")).unwrap();
        std::fs::create_dir_all(shared.join("org.example.Notes")).unwrap();
        let apps = flatpaks(&[own, shared, d.path().join("missing")]);
        assert!(apps.complete());
        assert_eq!(apps.copies("org.example.Notes", Vec::new()), 2);
        assert_eq!(apps.orphan("org.example.Notes", &unknown), Some(false));
        assert_eq!(apps.orphan("net.sample.Player", &unknown), Some(false));
        assert_eq!(apps.orphan("io.absent.Game", &unknown), Some(true));
        std::fs::write(d.path().join("file"), b"").unwrap();
        assert!(!flatpaks(&[d.path().join("file")]).complete());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn apps_in_subfolders_and_inside_other_apps_are_found_and_an_unread_app_is_a_gap() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        let app = |path: &str, id: &str| {
            let contents = root.join(path).join("Contents");
            std::fs::create_dir_all(&contents).unwrap();
            let text = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>{id}</string></dict></plist>"
            );
            std::fs::write(contents.join("Info.plist"), text).unwrap();
        };
        app("Apps/Suite/Writer.app", "com.example.Writer");
        app(
            "Apps/Suite/Writer.app/Contents/Library/LoginItems/Agent.app",
            "net.other.Agent",
        );
        app("Apps/Short.app", "md.short");
        std::fs::create_dir_all(root.join("Agents")).unwrap();
        std::fs::write(root.join("Agents/org.service.sync.plist"), b"").unwrap();
        for (path, id) in [
            ("Library/PreferencePanes/Tablet.prefPane", "net.pen.Tablet"),
            ("Library/Screen Savers/Waves.saver", "net.waves.Saver"),
            ("Library/QuickLook/Notes.qlgenerator", "org.notes.Look"),
            ("Library/Audio/Plug-Ins/VST3/Maker/Echo.vst3", "net.sound.Echo"),
        ] {
            app(path, id);
        }
        let read = || {
            mac::collect_from(
                &[root.join("Apps"), root.join("Missing")],
                &[root.join("Library")],
                &[root.join("Agents")],
            )
        };
        let apps = read();
        assert!(apps.complete(), "{:?}", apps.skipped);
        for id in [
            "com.example.Writer",
            "net.other.Agent",
            "md.short.Updater",
            "org.service.sync",
            "net.pen.Tablet",
            "net.waves.Saver",
            "org.notes.Look",
            "net.sound.Echo.cache",
        ] {
            assert_eq!(apps.orphan(id, &unknown), Some(false), "{id}");
        }
        assert_eq!(
            apps.belongs("net.other.Agent", "com.example.Writer", &unknown),
            Belongs::Other
        );
        std::fs::create_dir_all(root.join("Apps/Broken.app/Contents")).unwrap();
        let apps = read();
        assert_eq!(apps.skipped.iter().collect::<Vec<_>>(), ["Broken.app"]);
        assert_eq!(apps.orphan("org.gone.Tool", &unknown), None);
    }
}
