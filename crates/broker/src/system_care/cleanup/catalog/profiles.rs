//! Where browsers keep the cache of each profile, and the folder with the locks that belongs to it.
//! A cache without its profile is named with a status and never offered.
use super::{super::super::label, directory, rules, Kind, Source, UNVERIFIED};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// How many profiles of one browser are looked at, in all its places together.
const PROFILES: usize = 12;
const SHOWN: usize = 40;
/// How many names in one folder of profiles are read.
const NAMES: usize = 4096;
const PAGES: &str = "Cache/Cache_Data";

#[derive(Default)]
pub(super) struct Found {
    pub sources: Vec<Source>,
    /// What could not become a source, with its status.
    pub gaps: Vec<(String, &'static str)>,
}

/// One installation of a browser. A Snap can keep more than one version of its settings.
struct Place {
    cache: PathBuf,
    profiles: Vec<PathBuf>,
    /// The end of each label, because a plan finds its source by the label.
    packed: &'static str,
}

pub(super) fn find(home: &Path) -> Found {
    let mut found = Found::default();
    chromium(home, &mut found);
    firefox(home, &mut found);
    found.sources.extend(rules::extra_rule_sources(home, true));
    found
}

#[cfg(target_os = "macos")]
const PRODUCTS: [(&str, &str); 5] = [
    ("Chrome", "Google/Chrome"),
    ("Chromium", "Chromium"),
    ("Edge", "Microsoft Edge"),
    ("Brave", "BraveSoftware/Brave-Browser"),
    ("Vivaldi", "Vivaldi"),
];
#[cfg(target_os = "linux")]
const PRODUCTS: [(&str, &str); 5] = [
    ("Chrome", "google-chrome"),
    ("Chromium", "chromium"),
    ("Edge", "microsoft-edge"),
    ("Brave", "BraveSoftware/Brave-Browser"),
    ("Vivaldi", "vivaldi"),
];
#[cfg(windows)]
const PRODUCTS: [(&str, &str); 5] = [
    ("Chrome", "Google/Chrome/User Data"),
    ("Chromium", "Chromium/User Data"),
    ("Edge", "Microsoft/Edge/User Data"),
    ("Brave", "BraveSoftware/Brave-Browser/User Data"),
    ("Vivaldi", "Vivaldi/User Data"),
];

fn chromium_places(home: &Path, product: &str, folder: &str, with_revisions: bool) -> Vec<Place> {
    #[cfg(target_os = "macos")]
    let (cache, profiles) = ("Library/Caches", "Library/Application Support");
    #[cfg(target_os = "linux")]
    let (cache, profiles) = (".cache", ".config");
    #[cfg(windows)]
    let (cache, profiles) = ("AppData/Local", "AppData/Local");
    let mut places = vec![Place {
        cache: home.join(cache).join(folder),
        profiles: vec![home.join(profiles).join(folder)],
        packed: "",
    }];
    if cfg!(target_os = "linux") {
        places.extend(packaged(home, product, folder, with_revisions));
    }
    places
}

/// The Flatpak and the Snap of a browser have a home folder of their own.
fn packaged(home: &Path, product: &str, folder: &str, with_revisions: bool) -> Vec<Place> {
    let id = match product {
        "Chrome" => "com.google.Chrome",
        "Chromium" => "org.chromium.Chromium",
        "Edge" => "com.microsoft.Edge",
        "Brave" => "com.brave.Browser",
        _ => "com.vivaldi.Vivaldi",
    };
    let app = home.join(".var/app").join(id);
    let snap = home.join("snap").join(product.to_ascii_lowercase());
    let mut places = vec![Place {
        cache: app.join("cache").join(folder),
        profiles: vec![app.join("config").join(folder)],
        packed: " · Flatpak",
    }];
    match product {
        // This Snap keeps its profiles outside the usual folder. Chromium then leaves the cache in the profile.
        "Chromium" => places.push(Place {
            cache: snap.join("common/chromium"),
            profiles: vec![snap.join("common/chromium")],
            packed: " · Snap",
        }),
        "Brave" | "Vivaldi" => places.push(Place {
            cache: snap.join("common/.cache").join(folder),
            profiles: if with_revisions {
                revisions(&snap)
                    .into_iter()
                    .map(|revision| revision.join(".config").join(folder))
                    .collect()
            } else {
                Vec::new()
            },
            packed: " · Snap",
        }),
        // Chrome and Edge are not published as Snaps.
        _ => {}
    }
    places
}

/// The settings of each version of a Snap. An older version can still be open after an update, so
/// the locks of all of them count.
fn revisions(snap: &Path) -> Vec<PathBuf> {
    let (names, gap) = folders(snap);
    if gap.is_some() {
        // All revisions share one cache. A partial list cannot establish that it is free.
        return Vec::new();
    }
    names
        .into_iter()
        .filter(|name| {
            let number = name.strip_prefix('x').unwrap_or(name);
            !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
        })
        .map(|name| snap.join(name))
        .collect()
}

/// Keep links as candidates so that the directory check can refuse them rather than
/// silently dropping a possible owner. Never follow them to read profile settings.
fn folders(dir: &Path) -> (Vec<String>, Option<&'static str>) {
    let mut names = Vec::new();
    if let Err(status) = directory(dir) {
        return (names, (status != "Missing").then_some(status));
    }
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => return (names, Some("Not allowed")),
        Err(_) => return (names, Some("Partial")),
    };
    let mut gap = None;
    for (at, entry) in entries.enumerate() {
        if at == NAMES {
            gap = Some("Partial");
            break;
        }
        let Ok(entry) = entry else {
            gap = Some("Partial");
            continue;
        };
        match entry.file_type() {
            Ok(kind) if kind.is_dir() || kind.is_symlink() => match entry.file_name().into_string() {
                Ok(name) => names.push(name),
                Err(_) => gap = Some("Partial"),
            },
            Ok(_) => {}
            Err(_) => gap = Some("Partial"),
        }
    }
    names.sort_unstable();
    (names, gap)
}

/// The places that hold this profile. Its locks are checked in each of them.
fn owners<'a>(place: &'a Place, name: &str) -> std::result::Result<Vec<&'a PathBuf>, &'static str> {
    let mut owners = Vec::new();
    for dir in &place.profiles {
        match directory(&dir.join(name)) {
            Ok(()) => owners.push(dir),
            Err("Missing") => {}
            Err(status) => return Err(status),
        }
    }
    if owners.is_empty() {
        return Err(UNVERIFIED);
    }
    Ok(owners)
}

fn numbered(name: &str) -> bool {
    name.strip_prefix("Profile ").is_some_and(|n| n.parse::<u16>().is_ok())
}

// Check every owner: a readable profile cannot answer for an inaccessible one.
fn has_preferences(owners: &[&PathBuf], name: &str) -> std::result::Result<bool, &'static str> {
    let mut found = false;
    for owner in owners {
        match fs::symlink_metadata(owner.join(name).join("Preferences")) {
            Ok(metadata) if metadata.is_file() && super::ordinary(&metadata) => found = true,
            Ok(_) => return Err(UNVERIFIED),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => return Err("Not allowed"),
            Err(_) => return Err("Partial"),
        }
    }
    Ok(found)
}

fn chromium_title(product: &str, name: &str, place: &Place) -> String {
    let shown: String = label(name.as_ref()).chars().take(SHOWN).collect();
    format!("{product} · {shown}{}", place.packed)
}

fn collision_title(label: &str) -> Option<&str> {
    let (title, number) = label.strip_suffix(')')?.rsplit_once(" (")?;
    if number.starts_with(['0', '+']) || !(2..=PROFILES).contains(&number.parse::<usize>().ok()?) {
        return None;
    }
    Some(title)
}

impl super::super::Cleanup {
    /// Collision numbers depend on the other profiles present at the time. Keep the
    /// exception across scans and old receipts, but don't merge ordinary names like
    /// “Work” and “Work (2)”. Only a shortened, sanitised or shared title can collide.
    pub(crate) fn chromium_alias(source: &str, ignored: &str) -> bool {
        let title = match (collision_title(source), collision_title(ignored)) {
            (Some(a), _) if a == ignored => a,
            (_, Some(b)) if b == source => b,
            (Some(a), Some(b)) if a == b => a,
            _ => return false,
        };
        let Some((product, profile)) = title.split_once(" · ") else {
            return false;
        };
        PRODUCTS.iter().any(|(name, _)| *name == product)
            && (profile.chars().count() == SHOWN
                || profile.contains(char::REPLACEMENT_CHARACTER)
                || profile == "profiles"
                || cfg!(target_os = "linux")
                    && (profile.ends_with(" · Flatpak")
                        || matches!(product, "Chromium" | "Brave" | "Vivaldi") && profile.ends_with(" · Snap")))
    }
}

fn chromium_source(home: &Path, dir: PathBuf, title: String, owners: &[&PathBuf]) -> Source {
    let locks = owners
        .iter()
        .flat_map(|dir| ["SingletonLock", "SingletonSocket", "SingletonCookie", "lockfile"].map(|name| dir.join(name)))
        .collect();
    Source {
        home: home.to_path_buf(),
        label: title,
        dir,
        kind: Kind::Chromium,
        locks,
    }
}

/// A whole cache can leave no source to discover. Discard checks only its original
/// location and label; Undo also needs the profile and every current owner's locks.
pub(in crate::system_care::cleanup) fn chromium_receipt(
    home: &Path,
    dir: &Path,
    label: &str,
    restoring: bool,
) -> Option<Source> {
    let (product, _) = label.split_once(" · ")?;
    let (_, folder) = PRODUCTS.into_iter().find(|(name, _)| *name == product)?;
    let name = dir.ancestors().nth(2)?.file_name()?.to_str()?;
    let place = chromium_places(home, product, folder, restoring)
        .into_iter()
        .find(|place| place.cache.join(name).join(PAGES) == dir)?;
    let title = chromium_title(product, name, &place);
    if label != title && collision_title(label) != Some(title.as_str()) {
        return None;
    }
    let owners = if restoring {
        let owners = owners(&place, name).ok()?;
        if name != "Default" && !numbered(name) && !has_preferences(&owners, name).ok()? {
            return None;
        }
        owners
    } else {
        Vec::new()
    };
    Some(chromium_source(home, dir.to_owned(), label.to_owned(), &owners))
}

fn chromium(home: &Path, found: &mut Found) {
    for (product, folder) in PRODUCTS {
        let mut count = 0;
        let mut partial = false;
        for place in chromium_places(home, product, folder, true) {
            let (mut names, gap) = folders(&place.cache);
            if let Some(status) = gap {
                found
                    .gaps
                    .push((format!("{product} · profiles{}", place.packed), status));
                if names.is_empty() {
                    continue;
                }
            }
            names.retain(|name| directory(&place.cache.join(name).join(PAGES)) != Err("Missing"));
            names.sort_by_key(|name| (name != "Default", !numbered(name), name.len(), name.clone()));
            if place.packed.is_empty() && names.first().is_none_or(|name| name != "Default") {
                // The usual place is always named, also when the browser is not there.
                names.insert(0, "Default".into());
            }
            for name in names {
                if count == PROFILES {
                    partial = true;
                    break;
                }
                let title = found.unused(chromium_title(product, &name, &place));
                let dir = place.cache.join(&name).join(PAGES);
                let custom = name != "Default" && !numbered(&name);
                let owners = match owners(&place, &name) {
                    Ok(owners) => owners,
                    // Nothing is there that would need a profile.
                    Err(_) if !custom && directory(&dir) == Err("Missing") => place.profiles.iter().collect(),
                    Err(UNVERIFIED) if custom && directory(&dir) == Err("Missing or unavailable") => continue,
                    Err(status) => {
                        count += 1;
                        found.gaps.push((title, status));
                        continue;
                    }
                };
                // Only inspect settings under checked parents. An arbitrary folder name alone
                // cannot distinguish a profile from another cache in this directory.
                if custom {
                    match has_preferences(&owners, &name) {
                        Ok(true) => {}
                        Ok(false) => continue,
                        Err(status) => {
                            count += 1;
                            found.gaps.push((title, status));
                            continue;
                        }
                    }
                }
                count += 1;
                let mut source = chromium_source(home, dir, title, &owners);
                // Only discovery checks this lock. It moves with the whole cache.
                source.locks.push(source.dir.join("LOCK"));
                found.sources.push(source);
            }
        }
        if partial {
            found.gaps.push((format!("{product} · more profiles"), "Partial"));
        }
    }
}

fn firefox_places(home: &Path) -> Vec<Place> {
    let place = |cache: &str, profiles: &[&str]| Place {
        cache: home.join(cache),
        profiles: profiles.iter().map(|dir| home.join(dir)).collect(),
        packed: "",
    };
    if cfg!(target_os = "macos") {
        vec![place(
            "Library/Caches/Firefox/Profiles",
            &["Library/Application Support/Firefox/Profiles"],
        )]
    } else if cfg!(windows) {
        vec![place(
            "AppData/Local/Mozilla/Firefox/Profiles",
            &["AppData/Roaming/Mozilla/Firefox/Profiles"],
        )]
    } else {
        // New installations follow the XDG folders. An older `.mozilla` stays in use where it exists.
        vec![
            place(
                ".cache/mozilla/firefox",
                &[".mozilla/firefox", ".config/mozilla/firefox"],
            ),
            place(
                "snap/firefox/common/.cache/mozilla/firefox",
                &[
                    "snap/firefox/common/.mozilla/firefox",
                    "snap/firefox/common/.config/mozilla/firefox",
                ],
            ),
            place(
                ".var/app/org.mozilla.firefox/cache/mozilla/firefox",
                &[
                    ".var/app/org.mozilla.firefox/.mozilla/firefox",
                    ".var/app/org.mozilla.firefox/config/mozilla/firefox",
                ],
            ),
        ]
    }
}

fn firefox(home: &Path, found: &mut Found) {
    let mut count = 0;
    let mut partial = false;
    for place in firefox_places(home) {
        let (names, gap) = folders(&place.cache);
        if let Some(status) = gap {
            let title = found.unused("Firefox · profiles".into());
            found.gaps.push((title, status));
        }
        for name in names {
            let dir = place.cache.join(&name).join("cache2/entries");
            if directory(&dir) == Err("Missing") {
                continue;
            }
            if count == PROFILES {
                partial = true;
                break;
            }
            count += 1;
            let title = format!("Firefox · profile {count}");
            match owners(&place, &name) {
                Ok(owners) => found.sources.push(Source {
                    home: home.to_path_buf(),
                    label: title,
                    dir,
                    kind: Kind::Firefox,
                    locks: owners
                        .iter()
                        .flat_map(|dir| ["lock", ".parentlock", "parent.lock"].map(|lock| dir.join(&name).join(lock)))
                        .collect(),
                }),
                Err(status) => found.gaps.push((title, status)),
            }
        }
    }
    if partial {
        found
            .gaps
            .push((format!("Firefox · profile {} and later", count + 1), "Partial"));
    }
}

impl Found {
    /// Two folder names can look the same on the screen.
    fn unused(&self, title: String) -> String {
        let taken = |title: &str| {
            self.sources.iter().any(|s| s.label == title) || self.gaps.iter().any(|(name, _)| name == title)
        };
        if !taken(&title) {
            return title;
        }
        (2..)
            .map(|n| format!("{title} ({n})"))
            .find(|title| !taken(title))
            .unwrap_or(title)
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    #[test]
    fn undo_of_the_only_snap_cache_checks_locks_in_every_revision() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let snap = home.join("snap/vivaldi");
        let dir = snap.join("common/.cache/vivaldi/Profile 1").join(PAGES);
        let owners = ["12", "x13"].map(|n| snap.join(n).join(".config/vivaldi"));
        for owner in &owners {
            fs::create_dir_all(owner.join("Profile 1")).unwrap();
        }
        fs::create_dir_all(&dir).unwrap();
        let original = find(&home).sources.into_iter().find(|s| s.dir == dir).unwrap();
        fs::rename(&dir, home.join("held")).unwrap();
        assert!(!find(&home).sources.iter().any(|s| s.dir.starts_with(&snap)));
        let restored = chromium_receipt(&home, &dir, &original.label, true).unwrap();
        assert_eq!(restored.locks.len(), 8);
        assert!(!restored.locked());
        for owner in &owners {
            let lock = owner.join("SingletonLock");
            fs::write(&lock, b"open").unwrap();
            assert!(restored.locked());
            fs::remove_file(lock).unwrap();
            fs::remove_dir(owner.join("Profile 1")).unwrap();
        }
        assert!(chromium_receipt(&home, &dir, &original.label, true).is_none());
        assert!(chromium_receipt(&home, &dir, &original.label, false).is_some());
    }

    #[test]
    fn a_flatpak_receipt_keeps_its_collision_number_after_the_profiles_disappear() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let app = home.join(".var/app/com.google.Chrome");
        let shown = "é".repeat(40);
        let [first, second] = ["a", "b"].map(|tail| {
            let name = format!("{shown}{tail}");
            let dir = app.join("cache/google-chrome").join(&name).join(PAGES);
            let profile = app.join("config/google-chrome").join(name);
            fs::create_dir_all(&dir).unwrap();
            fs::create_dir_all(&profile).unwrap();
            fs::write(profile.join("Preferences"), b"{}").unwrap();
            (dir, profile)
        });
        let (dir, profile) = second;
        let title = format!("Chrome · {shown} · Flatpak");
        let label = format!("{title} (2)");
        assert!(find(&home).sources.iter().any(|s| s.dir == dir && s.label == label));
        fs::remove_dir(first.0).unwrap();
        fs::rename(&dir, home.join("held")).unwrap();
        assert!(chromium_receipt(&home, &dir, &label, true).is_some());
        fs::remove_file(profile.join("Preferences")).unwrap();
        assert!(chromium_receipt(&home, &dir, &label, true).is_none());
        fs::remove_dir_all(app).unwrap();
        assert!(chromium_receipt(&home, &dir, &label, false).is_some());
        for suffix in [" (1)", " (02)", " (+2)", " (13)", " (2) (3)", " (2) extra"] {
            assert!(chromium_receipt(&home, &dir, &format!("{title}{suffix}"), false).is_none());
        }
    }

    #[test]
    fn a_receipt_cannot_change_the_browser_installation_profile_or_cache_location() {
        let home = Path::new("/home/example");
        let root = home.join("snap/chromium/common/chromium");
        let dir = root.join("Default").join(PAGES);
        let title = "Chromium · Default · Snap";
        assert!(chromium_receipt(home, &dir, title, false).is_some());
        for wrong in [
            "Chrome · Default · Snap",
            "Chromium · Default",
            "Chromium · Default · Flatpak",
            "Chromium · Work · Snap",
        ] {
            assert!(chromium_receipt(home, &dir, wrong, false).is_none());
        }
        for wrong in [
            root.join("extra/Default").join(PAGES),
            root.join("Default/Cache/Data"),
            dir.join("index"),
        ] {
            assert!(chromium_receipt(home, &wrong, title, false).is_none());
        }
    }

    #[test]
    fn a_custom_profile_reports_inaccessible_preferences_instead_of_disappearing() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let work = home.join(".config/google-chrome/Work");
        fs::create_dir_all(home.join(".cache/google-chrome/Work").join(PAGES)).unwrap();
        fs::create_dir_all(&work).unwrap();
        let prefs = work.join("Preferences");
        let check = |status| {
            let found = find(&home);
            assert!(found.sources.iter().all(|s| s.label != "Chrome · Work"));
            assert!(found.gaps.contains(&("Chrome · Work".into(), status)));
        };
        symlink(&home, &prefs).unwrap();
        check(UNVERIFIED);
        fs::remove_file(&prefs).unwrap();
        fs::write(&prefs, b"{}").unwrap();
        fs::set_permissions(&work, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::symlink_metadata(&prefs).is_err() {
            check("Not allowed");
        }
        fs::set_permissions(&work, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(find(&home).sources.iter().any(|s| s.label == "Chrome · Work"));
    }

    #[test]
    fn a_readable_firefox_profile_cannot_hide_an_inaccessible_second_owner() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let other = home.join(".config/mozilla/firefox");
        fs::create_dir_all(home.join(".cache/mozilla/firefox/example/cache2/entries")).unwrap();
        fs::create_dir_all(home.join(".mozilla/firefox/example")).unwrap();
        fs::create_dir_all(&other).unwrap();
        let check = || {
            let mut found = Found::default();
            firefox(&home, &mut found);
            found
        };
        assert_eq!(check().sources.len(), 1);
        symlink(&home, other.join("example")).unwrap();
        assert!(check().sources.is_empty());
        fs::remove_file(other.join("example")).unwrap();
        fs::create_dir(other.join("example")).unwrap();
        fs::set_permissions(&other, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::read_dir(&other).is_err() {
            let blocked = check();
            assert!(blocked.sources.is_empty());
            assert_eq!(blocked.gaps[0].1, "Not allowed");
        }
        fs::set_permissions(&other, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(check().sources[0].locks.len(), 6);
    }
}
