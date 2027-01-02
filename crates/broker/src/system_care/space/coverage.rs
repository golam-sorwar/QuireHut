//! Independent fixtures. The 33 paths are a new synthetic sample derived
//! from the plan's published categories, not the owner's private home.
use super::{measure, measure_map, Access, AtomicBool, Phase};
use std::{collections::BTreeMap, fs, path::Path};

const MAC: [(&str, &str, &str); 33] = [
    ("Library/Caches/com.example.app", "cache", "App caches"),
    ("Library/Developer/Xcode/DerivedData/Test", "build", "Developer tools"),
    ("Library/Caches/Homebrew/downloads", "packages", "Package downloads"),
    ("Library/Logs/DiagnosticReports", "logs", "App data"),
    (
        "Library/Containers/com.apple.mail/Data/Library/Mail Downloads",
        "attachments",
        "App data",
    ),
    (
        "Library/Application Support/MobileSync/Backup/phone",
        "backups",
        "Phone backups",
    ),
    (
        "Library/Developer/CoreSimulator/Devices",
        "simulators",
        "Developer tools",
    ),
    (".android/avd/test.avd", "android", "Developer tools"),
    ("Library/Android/sdk", "android", "Developer tools"),
    (".ollama/models/blobs", "models", "Ollama models"),
    (".pyenv/versions/3", "languages", "Developer tools"),
    (".nvm/versions/node", "languages", "Developer tools"),
    (".rustup/toolchains/stable", "languages", "Developer tools"),
    ("Projects/quiet/.venv", "projects", "Projects"),
    ("Projects/quiet/node_modules", "projects", "Projects"),
    ("Projects/quiet/.git/objects", "history", "Projects"),
    (
        "Applications/Install macOS Test.app/Contents",
        "installer",
        "Installers",
    ),
    ("Library/Application Support/AnExample", "appData", "App data"),
    (
        "Library/Containers/com.docker.docker/Data/vms/0/data",
        "docker",
        "Virtual machines",
    ),
    ("Virtual Machines/Linux.vmwarevm", "vm", "Virtual machines"),
    ("Library/Messages/Attachments", "messages", "App data"),
    ("Library/Mail/V10", "mail", "App data"),
    ("Pictures/Local.photoslibrary/originals", "photos", "Pictures"),
    ("Movies/TV/Media", "media", "App data"),
    ("Library/Application Support/Slack", "chat", "App data"),
    ("Library/Group Containers/UBF8T346G9.Office", "office", "App data"),
    ("Library/Group Containers/group.com.apple.notes", "notes", "App data"),
    (".vscode/extensions", "extensions", "Developer tools"),
    (".gradle/caches", "packages", "Gradle caches"),
    (".m2/repository", "packages", "Package downloads"),
    (".npm/_cacache", "packages", "npm cache"),
    (".cache/huggingface/hub", "models", "AI models"),
    ("Unexpected archive", "other", "Other hidden folders"),
];

fn sample(home: &Path, dir: &str, blocks: usize) -> (u64, u64) {
    let path = home.join(dir);
    fs::create_dir_all(&path).unwrap();
    let file = path.join("private-fixture.bin");
    let bytes = blocks * 65536;
    fs::write(&file, vec![blocks as u8; bytes]).unwrap();
    #[cfg(unix)]
    let disk = {
        use std::os::unix::fs::MetadataExt;
        fs::metadata(file).unwrap().blocks() * 512
    };
    // Fixtures contain only fully written, non-sparse multiples of 64 KiB.
    #[cfg(windows)]
    let disk = bytes as u64;
    (bytes as u64, disk)
}

#[test]
fn consent_names_every_sample_and_accounts_for_the_same_bytes_only_once() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().canonicalize().unwrap();
    let mut expected = BTreeMap::new();
    let mut total = 0;
    for (i, (dir, kind, category)) in MAC.iter().copied().enumerate() {
        let (bytes, disk) = sample(&home, dir, if kind == "other" { 1 } else { 1 + i % 3 });
        if matches!(kind, "cache" | "packages" | "models") {
            let key = (kind != "models").then(|| format!("{kind}|{category}"));
            assert_eq!(super::review_area(&Path::new(dir).join("item")), key, "{dir}");
        }
        let tuple = expected
            .entry((kind.to_string(), category.to_string()))
            .or_insert((0_u64, 0_u64, 0_usize));
        tuple.0 += bytes;
        tuple.1 += disk;
        tuple.2 += 1;
        total += disk;
    }
    let report = measure_map(&home, true, true, &AtomicBool::new(false), Phase::Fixture, Access::FULL).unwrap();
    let facts = report.space.as_ref().unwrap();
    assert_eq!(report.files, MAC.len());
    assert_eq!(report.allocated, Some(total));
    let mut named = 0;
    let mut hidden = 0;
    for place in facts.hidden.as_ref().unwrap() {
        let v = serde_json::to_value(place).unwrap();
        let kind = v["kind"].as_str().unwrap();
        let name = v["category"].as_str().unwrap();
        let usage = v["allocated"].as_u64().unwrap();
        let sizes = (
            v["logical"].as_u64().unwrap(),
            usage,
            v["files"].as_u64().unwrap() as usize,
        );
        assert_eq!(
            expected.remove(&(kind.to_string(), name.to_string())),
            Some(sizes),
            "{kind} in {name}"
        );
        if kind != "other" {
            assert_ne!(v["name"], "Other hidden folders");
            named += usage;
        }
        hidden += usage;
    }
    assert!(expected.is_empty());
    assert!(named * 100 >= 95 * total);
    assert_eq!(
        facts.visible.unwrap() + hidden + facts.unknown.unwrap(),
        report.capacity.unwrap() - report.free.unwrap()
    );
    let json = serde_json::to_string(&report).unwrap();
    for private in [
        "private-fixture",
        "quiet",
        "AnExample",
        "Unexpected archive",
        "Local.photoslibrary",
        "selection",
        "token",
    ] {
        assert!(!json.contains(private), "{private}");
    }
}

#[test]
fn additional_platform_places_and_only_the_actual_editor_script_caches_are_distinguished() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().canonicalize().unwrap();
    for (dir, _) in [
        ("AppData/Local/Temp", "temporary"),
        ("AppData/Local/Docker/wsl", "docker"),
        ("AppData/Local/wsl", "wsl"),
        ("AppData/Roaming/Apple Computer/MobileSync/Backup", "backups"),
        (".local/share/containers/storage", "docker"),
        (".local/share/flatpak/runtime", "flatpak"),
        (".var/app/test", "appData"),
        (".config/Code/CachedData", "appData"),
    ] {
        sample(&home, dir, 1);
    }
    let base = if cfg!(target_os = "macos") {
        "Library/Application Support"
    } else if cfg!(windows) {
        "AppData/Roaming"
    } else {
        ".config"
    };
    for editor in ["Code", "Cursor", "Windsurf", "VSCodium"] {
        sample(&home, &format!("{base}/{editor}/Code Cache/js"), 1);
    }
    let measured = measure(&home, true, true, &AtomicBool::new(false)).unwrap();
    let facts = measured.space.unwrap();
    let hidden = serde_json::to_value(facts.hidden).unwrap();
    let rows = hidden.as_array().unwrap();
    let mut scripts = 0;
    for (kind, label) in [
        ("codeCache", "VS Code · compiled scripts"),
        ("codiumCache", "VSCodium · compiled scripts"),
        ("cursorCache", "Cursor · compiled scripts"),
        ("windsurfCache", "Windsurf · compiled scripts"),
    ] {
        let row = rows.iter().find(|row| row["kind"] == kind).unwrap();
        assert_eq!(row["category"], "App caches");
        assert_eq!(row["name"], label);
        assert_eq!(row["files"], 1);
        assert_eq!(row["logical"], 65536);
        scripts += row["logical"].as_u64().unwrap();
    }
    let temporary = rows.iter().find(|row| row["kind"] == "temporary").unwrap();
    assert_eq!(temporary["category"], "App temporary files");
    assert_eq!(temporary["files"], 1);
    assert_eq!(temporary["logical"], 65536);
    assert_eq!(scripts, 4 * 65536);
    assert_eq!(facts.cache_bytes, scripts + temporary["logical"].as_u64().unwrap());
    for kind in ["docker", "wsl", "backups", "flatpak", "appData"] {
        assert!(
            hidden.as_array().unwrap().iter().any(|row| row["kind"] == kind),
            "{kind}"
        );
    }
}

#[test]
fn hidden_project_bytes_stay_in_projects_cloud_is_skipped_and_keys_are_anonymous() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().canonicalize().unwrap();
    let (_, visible) = sample(&home, "Projects/demo/src", 1);
    let (_, build) = sample(&home, "Projects/demo/target", 2);
    let (_, history) = sample(&home, "Projects/demo/.git", 1);
    let (_, secrets) = sample(&home, ".ssh", 1);
    sample(&home, "Library/CloudStorage/remote", 8);
    sample(&home, "Documents/OneDrive - Test", 8);
    fs::hard_link(
        home.join("Projects/demo/target/private-fixture.bin"),
        home.join("Projects/demo/target/link.bin"),
    )
    .unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(home.join("Library/CloudStorage"), home.join("Projects/demo/shortcut")).unwrap();
    let stop = AtomicBool::new(false);
    let declined = measure(&home, false, false, &stop).unwrap();
    assert!(declined.space.unwrap().hidden.is_none());
    let report = measure(&home, true, true, &stop).unwrap();
    let facts = report.space.as_ref().unwrap();
    assert_eq!(facts.visible, Some(visible));
    assert_eq!(facts.cloud, 2);
    assert_eq!(report.linked, 1);
    assert_eq!(report.allocated, Some(visible + build + history + secrets));
    let projects = report.rows.iter().find(|r| r.name == "Projects").unwrap();
    assert_eq!(projects.allocated, Some(visible + build + history));
    assert_eq!(projects.largest.as_ref().unwrap().len(), 1);
    let hidden = serde_json::to_string(&facts.hidden).unwrap();
    for secret in [".ssh", "private-fixture", "shortcut", "remote", "link.bin", "selection"] {
        assert!(!hidden.contains(secret));
    }
}

#[test]
fn separate_protected_data_choice_applies_to_the_first_scan_and_full_walk() {
    // Exercise the Mac policy explicitly on all hosts. These are isolated,
    // fabricated folders. No tests call home_dir(), system roots or the OS UI.
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().canonicalize().unwrap();
    let stop = AtomicBool::new(false);
    let withheld = Access {
        protected: false,
        drives: false,
    };
    for dir in [
        "Downloads",
        "Library/Developer/Xcode/DerivedData",
        "Library/Caches/Example.app",
    ] {
        assert!(!withheld.omits(Path::new(dir)));
        sample(&home, dir, 1);
    }
    let blocked = [
        "Library/Mail/V10",
        "Library/Messages/Attachments",
        "Library/Safari",
        "Library/Containers/com.apple.mail/Data",
        "Library/Group Containers/group.com.apple.notes",
        "Library/Application Support/MobileSync/Backup/test",
        "Library/Application Support/Google/Chrome",
        "Library/Application Support/Firefox/Profiles",
        "Library/Caches/com.apple.Safari",
        "Library/Caches/Mozilla",
        "Library/Caches/Google/Chrome/Default",
        "Library/Keychains",
        "Pictures/Example.photoslibrary",
        ".Trash",
    ];
    for dir in blocked {
        assert!(withheld.omits(Path::new(dir)), "{dir}");
        sample(&home, dir, 2);
    }
    let first = measure_map(&home, true, true, &stop, Phase::First, withheld).unwrap();
    assert_eq!((first.files, first.logical), (1, 65536));
    let without = measure_map(&home, true, true, &stop, Phase::Fixture, withheld).unwrap();
    assert_eq!(without.files, 3);
    assert_eq!(without.logical, 3 * 65536);
    assert!(without
        .space
        .as_ref()
        .unwrap()
        .reasons
        .iter()
        .any(|r| r == "Protected app data"));
    let hidden = serde_json::to_string(&without.space.as_ref().unwrap().hidden).unwrap();
    for denied in [
        "Messages",
        "Mail",
        "Safari",
        "Photos library",
        "Phone and tablet backups",
        "Notes",
        "Keychains",
    ] {
        assert!(!hidden.contains(denied), "{denied}");
    }
    let full = measure_map(&home, true, true, &stop, Phase::Fixture, Access::FULL).unwrap();
    assert_eq!(full.files, 3 + blocked.len());
    assert_eq!(full.logical, without.logical + (blocked.len() as u64) * 2 * 65536);
    assert!(!full
        .space
        .as_ref()
        .unwrap()
        .reasons
        .iter()
        .any(|r| r == "Protected app data"));
    let revoked = measure_map(&home, true, true, &stop, Phase::Fixture, withheld).unwrap();
    assert_eq!(revoked.logical, without.logical);
    assert_eq!(revoked.allocated, without.allocated);
    assert_eq!(revoked.files, without.files);
}

#[test]
fn audio_and_device_updates_are_measured_separately_and_never_grant_cleanup() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().canonicalize().unwrap();
    sample(&home, "Library/Audio/Plug-Ins/Components", 1);
    sample(&home, "Library/Application Support/Logic", 1);
    sample(&home, "Library/iTunes/iPhone Software Updates", 1);
    sample(&home, "Library/iTunes/iPad Software Updates", 1);
    let report = measure(&home, true, true, &AtomicBool::new(false)).unwrap();
    let facts = report.space.unwrap();
    assert_eq!(facts.cache_bytes, 0);
    let hidden = serde_json::to_value(facts.hidden).unwrap();
    for kind in ["sound", "phoneUpdates"] {
        let place = hidden
            .as_array()
            .unwrap()
            .iter()
            .find(|place| place["kind"] == kind)
            .unwrap();
        assert_eq!(place["files"], 2);
        assert_eq!(place["logical"], 2 * 65536);
        assert!(place.get("token").is_none() && place.get("selection").is_none());
    }
}
