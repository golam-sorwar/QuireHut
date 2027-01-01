//! Where browsers keep the cache of each profile, and the folder with the locks that belongs to it.
//! A cache without its profile is named with a status and never offered.
use super::{super::super::label, directory, local, rules, Kind, Source, UNVERIFIED};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// How many profiles of one browser are looked at, in all its places together.
const PROFILES: usize = 12;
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

fn chromium_places(home: &Path, product: &str, folder: &str) -> Vec<Place> {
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
        places.extend(packaged(home, product, folder));
    }
    places
}

/// The Flatpak and the Snap of a browser have a home folder of their own.
fn packaged(home: &Path, product: &str, folder: &str) -> Vec<Place> {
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
            profiles: revisions(&snap)
                .into_iter()
                .map(|revision| revision.join(".config").join(folder))
                .filter(|profiles| local(profiles))
                .collect(),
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
    let (names, _) = folders(snap);
    names
        .into_iter()
        .filter(|name| {
            let number = name.strip_prefix('x').unwrap_or(name);
            !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
        })
        .map(|name| snap.join(name))
        .collect()
}

/// The names of the real folders in `dir`, in order, and whether some may be missing.
fn folders(dir: &Path) -> (Vec<String>, bool) {
    let mut names = Vec::new();
    if !local(dir) {
        return (names, false);
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return (names, true);
    };
    let mut partial = false;
    for (at, entry) in entries.enumerate() {
        let Ok(entry) = entry else {
            partial = true;
            break;
        };
        if at == NAMES {
            partial = true;
            break;
        }
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            if let Ok(name) = entry.file_name().into_string() {
                names.push(name);
            }
        }
    }
    names.sort_unstable();
    (names, partial)
}

/// The places that hold this profile. Its locks are checked in each of them.
fn owners<'a>(place: &'a Place, name: &str) -> std::result::Result<Vec<&'a PathBuf>, &'static str> {
    let owners: Vec<_> = place.profiles.iter().filter(|dir| local(&dir.join(name))).collect();
    if !owners.is_empty() {
        return Ok(owners);
    }
    let denied = place
        .profiles
        .iter()
        .any(|dir| directory(&dir.join(name)) == Err("Not allowed"));
    Err(if denied { "Not allowed" } else { UNVERIFIED })
}

fn numbered(name: &str) -> bool {
    name.strip_prefix("Profile ").is_some_and(|n| n.parse::<u16>().is_ok())
}

fn chromium(home: &Path, found: &mut Found) {
    for (product, folder) in PRODUCTS {
        let mut count = 0;
        let mut partial = false;
        for place in chromium_places(home, product, folder) {
            let (mut names, cut) = folders(&place.cache);
            partial |= cut;
            names.retain(|name| {
                (name == "Default"
                    || numbered(name)
                    // A profile can have any name. Its settings tell it from the other folders here.
                    || place
                        .profiles
                        .iter()
                        .any(|dir| fs::symlink_metadata(dir.join(name).join("Preferences")).is_ok_and(|m| m.is_file())))
                    && directory(&place.cache.join(name).join(PAGES)) != Err("Missing")
            });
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
                count += 1;
                let shown: String = label(name.as_ref()).chars().take(40).collect();
                let title = found.unused(format!("{product} · {shown}{}", place.packed));
                let dir = place.cache.join(&name).join(PAGES);
                let owners = match owners(&place, &name) {
                    Ok(owners) => owners,
                    // Nothing is there that would need a profile.
                    Err(_) if directory(&dir) == Err("Missing") => place.profiles.iter().collect(),
                    Err(status) => {
                        found.gaps.push((title, status));
                        continue;
                    }
                };
                let locks = owners
                    .iter()
                    .flat_map(|dir| {
                        ["SingletonLock", "SingletonSocket", "SingletonCookie", "lockfile"].map(|name| dir.join(name))
                    })
                    .chain([dir.join("LOCK")])
                    .collect();
                found.sources.push(Source {
                    home: home.to_path_buf(),
                    label: title,
                    dir,
                    kind: Kind::Chromium,
                    locks,
                });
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
        if directory(&place.cache) == Err("Not allowed") {
            count += 1;
            found.gaps.push((format!("Firefox · profile {count}"), "Not allowed"));
            continue;
        }
        let (names, cut) = folders(&place.cache);
        partial |= cut;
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
