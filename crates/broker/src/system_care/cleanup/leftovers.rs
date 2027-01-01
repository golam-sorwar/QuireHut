//! Only a known app layout can qualify. A similar folder name is never a rule.
//! The application label comes from the broker's before-and-after inventory.
use super::{
    catalog::{self, Kind, Scan, Source},
    CareSource, Target,
};
use ff_core::{FfError, Result};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};

struct Product {
    mac: &'static str,
    windows: &'static [&'static str],
    desktop: &'static str,
    flatpak: &'static str,
    profile: &'static str,
}

// Keep channels separate. Different products can use unrelated cache names.
const PRODUCTS: &[Product] = &[
    Product {
        mac: "Visual Studio Code",
        windows: &["Microsoft Visual Studio Code", "Microsoft Visual Studio Code (User)"],
        desktop: "code",
        flatpak: "com.visualstudio.code",
        profile: "Code",
    },
    Product {
        mac: "VSCodium",
        windows: &["VSCodium", "VSCodium (User)"],
        desktop: "codium",
        flatpak: "com.vscodium.codium",
        profile: "VSCodium",
    },
    Product {
        mac: "Cursor",
        windows: &["Cursor", "Cursor (User)"],
        desktop: "cursor",
        flatpak: "",
        profile: "Cursor",
    },
    Product {
        mac: "Windsurf",
        windows: &["Windsurf", "Windsurf (User)"],
        desktop: "windsurf",
        flatpak: "",
        profile: "Windsurf",
    },
    Product {
        mac: "Visual Studio Code - Insiders",
        windows: &[
            "Microsoft Visual Studio Code Insiders",
            "Microsoft Visual Studio Code Insiders (User)",
        ],
        desktop: "code-insiders",
        flatpak: "",
        profile: "Code - Insiders",
    },
    Product {
        mac: "Discord",
        windows: &["Discord"],
        desktop: "discord",
        flatpak: "com.discordapp.Discord",
        profile: "discord",
    },
    Product {
        mac: "Slack",
        windows: &["Slack"],
        desktop: "slack",
        flatpak: "com.slack.Slack",
        profile: "Slack",
    },
    Product {
        mac: "Obsidian",
        windows: &["Obsidian"],
        desktop: "obsidian",
        flatpak: "md.obsidian.Obsidian",
        profile: "obsidian",
    },
];

impl Product {
    fn alias(&self, label: &str) -> bool {
        // A launcher for the same app is evidence against assuming the cache is abandoned.
        let stem = label.strip_suffix("-url-handler").unwrap_or(label);
        self.mac.eq_ignore_ascii_case(label)
            || self.windows.iter().any(|name| name.eq_ignore_ascii_case(label))
            || self.desktop.eq_ignore_ascii_case(stem)
            || (!self.flatpak.is_empty() && self.flatpak.eq_ignore_ascii_case(label))
    }
}

/// Aliases may veto a cleanup but never grant access to a folder.
pub(crate) fn related(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || PRODUCTS.iter().any(|product| product.alias(a) && product.alias(b))
}

pub(crate) fn known_label(label: &str) -> bool {
    PRODUCTS.iter().any(|product| product.alias(label))
}

// Only the package-manager-attested, user-level namespace may reach this
// fallback. Revalidate the ID grammar on each use, including receipt review.
// No search by fuzzy name or traversal of an unknown profile directory.
#[cfg(target_os = "linux")]
fn isolated_profile(home: &Path, id: &str) -> Option<std::path::PathBuf> {
    if id.len() > 160
        || id.split('.').count() < 3
        || !id.split('.').all(|segment| {
            segment.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                && segment
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        })
    {
        return None;
    }
    let base = home.join(".var/app").join(id);
    if !super::super::insight::local_mount(&base) || !catalog::local(&base) {
        return None;
    }
    let component = id.rsplit('.').next()?;
    let mut candidates = [
        base.join("cache"),
        base.join("config").join(id),
        base.join("config").join(component),
    ]
    .into_iter()
    .filter(|profile| {
        let dir = profile.join("Cache/Cache_Data");
        catalog::local(&dir) && indexed(&dir)
    });
    let profile = candidates.next()?;
    candidates.next().is_none().then_some(profile)
}

pub(super) fn source(home: &Path, label: &str) -> Option<Source> {
    if label.is_empty() {
        return None;
    }
    let product = PRODUCTS.iter().find(|p| {
        if cfg!(target_os = "macos") {
            p.mac == label
        } else if cfg!(windows) {
            p.windows.contains(&label)
        } else {
            p.desktop == label || p.flatpak == label
        }
    });
    let Some(product) = product else {
        #[cfg(target_os = "linux")]
        return Some(cache_source(home, label, &isolated_profile(home, label)?));
        #[cfg(not(target_os = "linux"))]
        return None;
    };
    let base = if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else if cfg!(windows) {
        home.join("AppData/Roaming")
    } else if label == product.flatpak {
        home.join(".var/app").join(product.flatpak).join("config")
    } else {
        home.join(".config")
    };
    Some(cache_source(home, label, &base.join(product.profile)))
}

fn cache_source(home: &Path, label: &str, root: &Path) -> Source {
    let dir = root.join("Cache/Cache_Data");
    let locks = [
        "SingletonLock",
        "SingletonSocket",
        "SingletonCookie",
        "lockfile",
        "LOCK",
    ]
    .into_iter()
    .map(|name| root.join(name))
    .chain([dir.join("LOCK")])
    .collect();
    Source {
        home: home.to_path_buf(),
        label: label.to_owned(),
        kind: Kind::Leftover,
        dir,
        locks,
    }
}

/// Require both pieces of the split index in addition to the individual record names.
/// Only check file metadata. Do not parse the index or expose its contents.
pub(super) fn indexed(dir: &Path) -> bool {
    ["index", "index-dir/the-real-index"]
        .iter()
        .all(|name| Target::new(&dir.join(name)).is_ok_and(|t| t.identity.len > 0))
}

pub(super) fn review(home: &Path, label: &str, stop: &AtomicBool) -> Result<Scan> {
    if stop.load(Relaxed) {
        return Err(FfError::Cancelled);
    }
    let Some(source) = source(home, label) else {
        return Ok(Scan {
            picks: vec![],
            skipped: 0,
            limited: false,
            sources: vec![CareSource {
                waiting: None,
                returns: None,
                excluded: vec![],
                name: "App cache".into(),
                status: "No supported cache rule".into(),
                count: 0,
            }],
        });
    };
    catalog::scan(vec![source], stop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system_care::cleanup::{move_file, new_directory, vault, Cleanup, Receipt};
    use std::{
        fs,
        path::PathBuf,
        time::{Duration, SystemTime},
    };

    fn label() -> &'static str {
        if cfg!(target_os = "linux") {
            "com.discordapp.Discord"
        } else {
            "Discord"
        }
    }

    fn fixture(home: &Path) -> PathBuf {
        let dir = source(home, label()).unwrap().dir;
        fs::create_dir_all(dir.join("index-dir")).unwrap();
        fs::write(dir.join("index"), b"index").unwrap();
        fs::write(dir.join("index-dir/the-real-index"), b"fixture").unwrap();
        let file = dir.join("0011223344556677_0");
        fs::write(&file, b"old item").unwrap();
        fs::File::options()
            .write(true)
            .open(file)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(31 * 86400))
            .unwrap();
        dir
    }

    #[test]
    fn only_known_products_can_reference_cache_layouts() {
        assert!(related(
            "Microsoft Visual Studio Code (User)",
            "Microsoft Visual Studio Code"
        ));
        assert!(related("code", "com.visualstudio.code"));
        assert!(related("code-url-handler", "Visual Studio Code"));
        assert!(!related("Visual Studio Code", "Visual Studio Code - Insiders"));
        assert!(!related("Slack", "Slack Notes"));
        let d = tempfile::tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        let stop = AtomicBool::new(false);
        for unknown in [
            "..",
            "Discord/../../work",
            "Discord\\files",
            "Example",
            "code-url-handler",
        ] {
            let result = review(&home, unknown, &stop).unwrap();
            assert!(result.picks.is_empty());
            assert_eq!(result.sources[0].status, "No supported cache rule");
        }
        stop.store(true, Relaxed);
        assert!(matches!(review(&home, label(), &stop), Err(FfError::Cancelled)));
    }

    #[test]
    fn editors_require_exact_channel_and_never_grant_a_guess() {
        assert!(known_label("Cursor"));
        assert!(known_label("Windsurf"));
        assert!(known_label("code-insiders"));
        assert!(!known_label(""));
        assert!(!related("Windsurf", "Windsurf Beta"));
        assert!(!related("Cursor", "Cursor Preview"));
        assert!(!related("code", "code-insiders"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn exact_flatpak_profiles_require_one_index_and_exclude_personal_data() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let id = "org.example.Studio";
        let base = home.join(".var/app").join(id);
        let profile = base.join("config/Studio");
        let dir = profile.join("Cache/Cache_Data");
        fs::create_dir_all(dir.join("index-dir")).unwrap();
        fs::write(dir.join("index"), b"index").unwrap();
        fs::write(profile.join("Preferences"), b"private").unwrap();
        assert!(source(&home, id).is_none());
        fs::write(dir.join("index-dir/the-real-index"), b"check").unwrap();
        let file = dir.join("0011223344556677_0");
        fs::write(&file, b"old").unwrap();
        fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(31 * 86400))
            .unwrap();
        let scan = || review(&home, id, &AtomicBool::new(false)).unwrap();
        let result = scan();
        assert_eq!(result.picks.len(), 1);
        assert_eq!(result.picks[0].target.path(), file);
        for bad in [
            "org.example.Studio/../../work",
            "org..Studio",
            "Studio",
            "org.example.Studio2",
        ] {
            assert!(source(&home, bad).is_none());
        }
        fs::write(profile.join("LOCK"), b"busy").unwrap();
        assert!(scan().picks.is_empty());
        assert!(!catalog::eligible_at(&home, &result.picks[0]));
        let second = base.join("cache/Cache/Cache_Data");
        fs::create_dir_all(second.join("index-dir")).unwrap();
        fs::write(second.join("index"), b"index").unwrap();
        fs::write(second.join("index-dir/the-real-index"), b"check").unwrap();
        assert!(source(&home, id).is_none());
        assert_eq!(fs::read(profile.join("Preferences")).unwrap(), b"private");
    }

    #[test]
    fn unrelated_profile_files_recent_entries_and_active_caches_are_excluded() {
        let d = tempfile::tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        let dir = fixture(&home);
        for name in [
            "Cookies",
            "Session Storage",
            "Preferences",
            "notes.txt",
            "0011223344556677_1",
        ] {
            fs::write(dir.join(name), b"keep").unwrap();
        }
        let source = source(&home, label()).unwrap();
        let inspect = || review(&home, label(), &AtomicBool::new(false)).unwrap();
        let report = inspect();
        assert_eq!(report.picks.len(), 1);
        let item = &report.picks[0];
        assert_eq!(item.target.leaf, "0011223344556677_0");
        assert!(catalog::eligible_at(&home, item));
        fs::write(&source.locks[0], b"busy").unwrap();
        assert!(inspect().picks.is_empty());
        assert!(!catalog::eligible_at(&home, item));
        fs::rename(&source.locks[0], dir.join("inactive")).unwrap();
        fs::rename(dir.join("index"), dir.join("noindex")).unwrap();
        assert!(inspect().picks.is_empty());
        assert!(!catalog::eligible_at(&home, item));
    }

    #[test]
    fn leftover_recovery_is_separate_from_purge_and_restores_identical_bytes() {
        let d = tempfile::tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        fixture(&home);
        let root = vault(&home, true).unwrap();
        let folder = new_directory(&root.path.join(ff_jobs::id())).unwrap();
        let receipt = Receipt {
            when: 1,
            picks: review(&home, label(), &AtomicBool::new(false)).unwrap().picks,
        };
        crate::settings::write(&folder.path.join("receipt.json"), &receipt).unwrap();
        let p = &receipt.picks[0];
        let held = p.held(&folder).unwrap();
        move_file::move_one(&p.target, &held).unwrap();
        let report = Cleanup::default().recovery(&home).unwrap();
        let batch = &report.batches[0];
        assert_eq!(batch.leftover, Some(true));
        assert!(!batch.cache);
        assert!(move_file::discard(&held).is_err());
        assert!(catalog::eligible_at(&home, p));
        move_file::move_one(&held, &p.target).unwrap();
        assert_eq!(fs::read(p.target.path()).unwrap(), b"old item");
    }

    #[cfg(unix)]
    #[test]
    fn redirected_index_is_not_evidence_of_a_cache() {
        let d = tempfile::tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        let dir = fixture(&home);
        let marker = dir.join("index");
        fs::rename(&marker, home.join("outside")).unwrap();
        std::os::unix::fs::symlink(home.join("outside"), marker).unwrap();
        assert!(review(&home, label(), &AtomicBool::new(false))
            .unwrap()
            .picks
            .is_empty());
    }
}
