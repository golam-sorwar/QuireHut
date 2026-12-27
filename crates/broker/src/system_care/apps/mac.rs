//! AppKit is a second source of evidence. A running bundle outside the
//! standard directories is a display reference, never a removal candidate.
use super::*;
use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSApplicationActivationPolicy, NSWorkspace};
use objc2_foundation::{NSFileManager, NSString};

pub(super) fn title(path: &Path, stem: &str) -> String {
    let Some(s) = path.to_str() else { return stem.into() };
    autoreleasepool(|_| {
        let visible = NSFileManager::defaultManager()
            .displayNameAtPath(&NSString::from_str(s))
            .to_string();
        let name = visible.strip_suffix(".app").unwrap_or(&visible);
        if discovery::label_ok(name) {
            name.to_string()
        } else {
            stem.to_owned()
        }
    })
}

pub(super) fn details(scan: &mut Scan, item: &mut AppObservation, path: &Path) {
    indexed::append(item, path);
    if discovery::local_dir(&path.join("Contents/_MASReceipt"))
        && fs::symlink_metadata(path.join("Contents/_MASReceipt/receipt")).is_ok_and(|m| ordinary(&m) && m.is_file())
    {
        item.origin = Some("App Store".into());
    }
    if discovery::local_dir(&path.join("Wrapper"))
        && fs::symlink_metadata(path.join("Wrapper/iTunesMetadata.plist")).is_ok_and(|m| ordinary(&m) && m.is_file())
    {
        item.architecture = Some("iPhone or iPad".into());
    }
    included(scan, item, &path.join("Contents/Library/LoginItems"), "app");
    included(scan, item, &path.join("Contents/Library/LaunchAgents"), "plist");
}

fn included(scan: &mut Scan, item: &AppObservation, helpers: &Path, extension: &str) {
    match discovery::directory(helpers) {
        Ok(()) => {}
        Err(AppCoverage::Missing) => return,
        Err(_) => {
            scan.login_gaps += 1;
            return;
        }
    }
    let mut login = AppLocation::new("Login items inside apps", false, AppEvidence::Startup);
    if let Ok(entries) = fs::read_dir(helpers) {
        for entry in entries {
            if scan.login_items.len() + login.entries.len() >= 1024 || scan.left == 0 || Instant::now() >= scan.until {
                scan.login_gaps += 1;
                break;
            }
            scan.left -= 1;
            let Ok(entry) = entry else {
                scan.login_gaps += 1;
                continue;
            };
            if !entry.path().extension().is_some_and(|ext| ext == extension) {
                continue;
            }
            let bundle = extension == "app";
            if !entry.metadata().is_ok_and(|m| ordinary(&m) && m.is_dir() == bundle) {
                scan.login_gaps += 1;
                continue;
            }
            let Some(name) = entry.path().file_stem().and_then(|s| s.to_str()).map(str::to_owned) else {
                scan.login_gaps += 1;
                continue;
            };
            // An embedded service is evidence of ownership only. Its plist
            // may contain sensitive arguments and says nothing about consent.
            let label = if bundle {
                title(&entry.path(), &name)
            } else {
                name.clone()
            };
            if let Some(helper) = login.shown(&label, &name, None, true) {
                helper.owner = item.name.clone();
                if !bundle {
                    helper.origin = Some("Included launch agent".into());
                }
            }
        }
        scan.login_items.extend(login.entries);
        scan.login_gaps += login.skipped;
    } else {
        scan.login_gaps += 1
    }
}

pub(super) fn additional(scan: &mut Scan) {
    let home = std::env::home_dir();
    for label in ["Downloads", "Desktop"]
        .into_iter()
        .take(if scan.personal { 2 } else { 0 })
    {
        scan.folder(
            AppLocation::new(label, true, AppEvidence::App),
            home.as_ref().map(|d| d.join(label)),
            Some("app"),
        );
    }
    autoreleasepool(|_| {
        let workspace = NSWorkspace::sharedWorkspace();
        let mut running = AppLocation::new("Running apps elsewhere", true, AppEvidence::App);
        let mut known = scan
            .sources
            .iter()
            .filter(|s| s.kind == AppEvidence::App)
            .flat_map(|s| s.entries.iter())
            .filter_map(|e| e.identity.clone())
            .collect::<std::collections::HashSet<_>>();
        let mut safari = AppLocation::new("Safari in Launch Services", false, AppEvidence::App);
        if let Some(url) = workspace.URLForApplicationWithBundleIdentifier(&NSString::from_str("com.apple.Safari")) {
            if let Some(path) = url
                .to_file_path()
                .filter(|p| p.ends_with("Safari.app") && p.is_absolute())
            {
                let key = opaque("safari");
                if known.insert(key.clone()) {
                    if let Some(entry) = safari.shown("Safari", "Safari", None, true) {
                        entry.category = Some("system".into());
                        entry.identity = Some(key);
                        if (path.starts_with("/Applications") || path.starts_with("/System"))
                            && discovery::local_dir(&path)
                        {
                            scan.observations
                                .record(entry, path.to_str().map(str::to_owned), Some(&path));
                        }
                    }
                }
            }
        }
        scan.sources.push(safari);
        let apps = workspace.runningApplications();
        for (i, app) in apps.iter().enumerate() {
            if !scan.take(&mut running, i) {
                break;
            }
            if app.isTerminated() || app.activationPolicy() != NSApplicationActivationPolicy::Regular {
                continue;
            }
            let Some(path) = app.bundleURL().and_then(|u| u.to_file_path()) else {
                running.skipped += 1;
                continue;
            };
            if !path.is_absolute() || !path.extension().is_some_and(|e| e == "app") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                running.skipped += 1;
                continue;
            };
            let identity = opaque(&stem.to_lowercase());
            if !known.insert(identity.clone()) {
                continue;
            }
            let name = app
                .localizedName()
                .map(|n| n.to_string())
                .unwrap_or_else(|| stem.into());
            if let Some(item) = running.shown(&name, stem, None, true) {
                item.category = Some(if path.starts_with("/System") { "system" } else { "other" }.into());
                item.origin = Some("Running app".into());
                item.identity = Some(identity);
            }
        }
        scan.sources.push(running);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn embedded_services_are_owned_but_never_assumed_enabled() {
        let d = tempfile::tempdir().unwrap();
        let base = d.path().canonicalize().unwrap();
        let app = base.join("Demo.app");
        let library = app.join("Contents/Library");
        fs::create_dir_all(library.join("LoginItems/Assistant.app")).unwrap();
        fs::create_dir_all(library.join("LaunchAgents")).unwrap();
        fs::write(library.join("LaunchAgents/test.demo.plist"), b"secret").unwrap();
        std::os::unix::fs::symlink(
            library.join("LaunchAgents/test.demo.plist"),
            library.join("LaunchAgents/linked.plist"),
        )
        .unwrap();
        let mut scan = Scan {
            display: true,
            ..Scan::new()
        };
        let mut location = AppLocation::new("Applications", false, AppEvidence::App);
        let owner = location.shown("Demo", "Demo", None, true).unwrap();
        details(&mut scan, owner, &app);
        assert_eq!(scan.login_items.len(), 2);
        assert_eq!(scan.login_gaps, 1);
        assert!(scan
            .login_items
            .iter()
            .all(|item| item.owner.as_deref() == Some("Demo") && item.login.is_none() && item.view_only == Some(true)));
        assert!(!serde_json::to_string(&scan.login_items).unwrap().contains("secret"));
    }
}
