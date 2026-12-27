//! Presentation-only discovery. Do not follow links or turn launcher metadata
//! into commands, paths to open, or authority to remove an installation.
use super::*;

pub(super) fn label_ok(s: &str) -> bool {
    s.len() <= 512
        && !s.starts_with(['.', '-', ' '])
        && !s.ends_with(' ')
        && !s.contains(" --")
        && !s.contains("://")
        && s.chars().any(char::is_alphanumeric)
        && s.chars().all(|c| {
            !c.is_control() && !matches!(c,'/'|'\\'|'='|'@'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{fffd}')
        })
}

impl AppLocation {
    pub(super) fn shown(
        &mut self,
        label: &str,
        original: &str,
        at: Option<u64>,
        view_only: bool,
    ) -> Option<&mut AppObservation> {
        if !label_ok(label) {
            self.skipped += 1;
            return None;
        }
        let token = if view_only {
            opaque(&format!(
                "view:{}:{}:{}",
                self.label,
                self.account,
                original.to_lowercase()
            ))
        } else {
            opaque(&original.to_lowercase())
        };
        self.push(label, None, at, token);
        let item = self.entries.last_mut()?;
        if view_only {
            item.view_only = Some(true);
        }
        Some(item)
    }
}

pub(super) fn directory(path: &Path) -> Result<(), AppCoverage> {
    if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir) {
        return Err(AppCoverage::Unavailable);
    }
    #[cfg(windows)]
    if !matches!(path.components().nth(1), Some(Component::RootDir))
        || (!super::fixed_drive(path) && !super::super::insight::local_mount(path))
    {
        return Err(AppCoverage::Unavailable);
    }
    let mut current = PathBuf::new();
    for part in path.components() {
        current.push(part);
        if matches!(part, Component::Prefix(_)) {
            continue;
        }
        let m = fs::symlink_metadata(&current).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                AppCoverage::Missing
            } else {
                AppCoverage::Unavailable
            }
        })?;
        if !m.is_dir() || !ordinary(&m) {
            return Err(AppCoverage::Unavailable);
        }
    }
    Ok(())
}
pub(super) fn local_dir(path: &Path) -> bool {
    directory(path).is_ok()
}

pub(super) fn helper(name: &str) -> bool {
    let n = name.to_lowercase();
    n.starts_with("uninstall ") || n.ends_with(" uninstaller") || n.ends_with(" helper") || n.ends_with(" updater")
}

impl Scan {
    pub(super) fn connected(&mut self, volumes: &[PathBuf]) {
        if !self.display || !self.personal {
            return;
        }
        #[cfg(target_os = "macos")]
        let folders = [("Applications", "app")];
        #[cfg(target_os = "linux")]
        let folders = [
            ("usr/share/applications", "desktop"),
            ("usr/local/share/applications", "desktop"),
            ("Applications", "AppImage"),
        ];
        #[cfg(windows)]
        let folders = [(r"ProgramData\Microsoft\Windows\Start Menu\Programs", "lnk")];
        let mut combined = AppLocation::new("Connected drive", false, AppEvidence::App);
        for volume in volumes.iter().take(16) {
            for (relative, suffix) in folders {
                if self.left == 0 || Instant::now() >= self.until {
                    combined.state = AppCoverage::Limited;
                    break;
                }
                let root = volume.join(relative);
                if !super::super::insight::local_mount(&root) {
                    combined.skipped += 1;
                    continue;
                }
                let start = combined.entries.len();
                match self.discover(&mut combined, &root, Some(suffix)) {
                    Ok(()) | Err(AppCoverage::Missing) => {}
                    Err(_) => combined.skipped += 1,
                }
                for item in &mut combined.entries[start..] {
                    item.view_only = Some(true);
                    if !matches!(item.category.as_deref(), Some("helper" | "system")) {
                        item.category = Some("other".into());
                    }
                }
            }
        }
        if !combined.entries.is_empty() || combined.skipped > 0 || combined.state == AppCoverage::Limited {
            self.sources.push(combined);
        }
    }

    pub(super) fn discover(
        &mut self,
        location: &mut AppLocation,
        root: &Path,
        suffix: Option<&str>,
    ) -> Result<(), AppCoverage> {
        directory(root)?;
        let device = fs::symlink_metadata(root).ok().and_then(|m| key(&m)).map(|k| k.0);
        let mut pending = vec![(root.to_owned(), 0usize)];
        let mut count = 0;
        let elsewhere = matches!(location.label, "Downloads" | "Desktop");
        let connected = location.label == "Connected drive";
        let recursive =
            location.kind == AppEvidence::App && matches!(suffix, Some("app" | "desktop" | "lnk")) && !elsewhere;
        while let Some((dir, depth)) = pending.pop() {
            if !local_dir(&dir) {
                location.skipped += 1;
                continue;
            }
            let Ok(entries) = fs::read_dir(&dir) else {
                if depth == 0 {
                    return Err(AppCoverage::Unavailable);
                }
                location.skipped += 1;
                continue;
            };
            for entry in entries {
                if !self.take(location, count) {
                    return Ok(());
                }
                count += 1;
                let Ok(entry) = entry else {
                    location.skipped += 1;
                    continue;
                };
                let path = entry.path();
                let leaf = entry.file_name();
                let Some(name) = leaf.to_str() else {
                    location.skipped += 1;
                    continue;
                };
                let stem = match suffix {
                    Some(ext) => name
                        .rsplit_once('.')
                        .filter(|(_, end)| end.eq_ignore_ascii_case(ext))
                        .map(|(stem, _)| stem),
                    None => Some(name),
                };
                if stem.is_none() && !recursive {
                    continue;
                }
                let Ok(m) = entry.metadata() else {
                    location.skipped += 1;
                    continue;
                };
                if !ordinary(&m) || key(&m).map(|k| k.0) != device {
                    // Show an alias as a protected reference only. Do not resolve
                    // the target, probe the volume or request artwork for the link.
                    if m.file_type().is_symlink() && suffix == Some("app") && stem.is_some() {
                        let name = stem.unwrap_or_default();
                        if let Some(item) = location.shown(name, name, None, true) {
                            item.origin = Some("App link".into());
                            item.identity = Some(opaque(&name.to_lowercase()));
                            if name.eq_ignore_ascii_case("Safari") {
                                item.category = Some("system".into());
                            }
                        }
                        // Shown links are complete display observations. Invalid
                        // labels have already been counted by shown().
                        continue;
                    }
                    location.skipped += 1;
                    continue;
                }
                let Some(stem) = stem else {
                    if m.is_dir() && !name.starts_with('.') && !super::super::duplicates::managed(&leaf) {
                        if root == Path::new("/System/Applications") && name == "Utilities" {
                            continue;
                        }
                        if depth >= 6 || path.as_os_str().len() > 4096 {
                            location.skipped += 1;
                        } else {
                            pending.push((path, depth + 1));
                        }
                    }
                    continue;
                };
                if m.is_dir() != matches!(suffix, None | Some("app")) {
                    location.exclude();
                    continue;
                }
                let at = m.modified().ok().and_then(millis);
                match suffix {
                    Some("app") => self.bundle(location, &path, stem, at, depth > 0 || elsewhere || connected),
                    #[cfg(windows)]
                    Some("lnk") if connected => {
                        // Never read a shortcut or resolve its target.
                        if let Some(item) = location.shown(stem, stem, at, true) {
                            item.origin = Some("Start menu shortcut".into());
                            item.identity = Some(opaque(&stem.to_lowercase()));
                        }
                    }
                    #[cfg(target_os = "linux")]
                    Some("desktop") => super::desktop::launcher(self, location, &path, stem, at),
                    #[cfg(target_os = "linux")]
                    Some("AppImage") => super::desktop::app_image(location, stem, &m, at),
                    #[cfg(target_os = "linux")]
                    None if location.label == "Flatpak" => {
                        if let Some(item) = location.shown(stem, stem, at, !displayable(stem)) {
                            item.origin = Some("Flatpak".into());
                            item.identity = Some(opaque(&stem.to_lowercase()));
                            item.measure = Some(true);
                            self.observations.record(item, Some(stem.into()), Some(&path));
                        }
                    }
                    _ => {
                        #[cfg(windows)]
                        let account = location.account;
                        if let Some(item) = location.shown(stem, stem, at, false) {
                            #[cfg(windows)]
                            {
                                item.login = super::registry::approved(account, "StartupFolder", name);
                            }
                            #[cfg(not(windows))]
                            let _ = item;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn bundle(
        &mut self,
        location: &mut AppLocation,
        path: &Path,
        stem: &str,
        at: Option<u64>,
        extended: bool,
    ) {
        let system = matches!(location.label, "System applications" | "Utilities")
            || stem == "Safari"
            || path.starts_with("/System");
        let elsewhere = matches!(location.label, "Downloads" | "Desktop" | "Running apps elsewhere");
        let web = path.ancestors().any(|dir| {
            dir.file_name().and_then(|n| n.to_str()).is_some_and(|s| {
                matches!(
                    s,
                    "Chrome Apps.localized" | "Chrome Apps" | "Edge Apps.localized" | "Edge Apps"
                )
            })
        });
        let helper = helper(stem);
        // A directory suffix alone does not establish an application. Avoid
        // asking the system for metadata or icon access for an unverified folder.
        #[cfg(target_os = "macos")]
        let bundle = ["Contents", "Wrapper"]
            .iter()
            .any(|name| fs::symlink_metadata(path.join(name)).is_ok_and(|m| m.is_dir() && ordinary(&m)));
        #[cfg(not(target_os = "macos"))]
        let bundle = true;
        #[cfg(target_os = "macos")]
        let title = if bundle {
            super::mac::title(path, stem)
        } else {
            stem.to_owned()
        };
        #[cfg(not(target_os = "macos"))]
        let title = stem.to_owned();
        let view = !bundle || extended || system || web || helper || !displayable(stem) || title != stem;
        let Some(item) = location.shown(&title, stem, at, view) else {
            return;
        };
        item.identity = Some(opaque(&stem.to_lowercase()));
        item.category = if helper {
            Some("helper")
        } else if system {
            Some("system")
        } else if web {
            Some("web")
        } else if elsewhere {
            Some("other")
        } else {
            None
        }
        .map(str::to_owned);
        if !bundle {
            item.origin = Some("Unverified app folder".into());
            return;
        }
        if web {
            item.origin = Some("Web app".into())
        } else if path.ancestors().any(|p| p.ends_with("Setapp")) {
            item.origin = Some("Setapp".into())
        }
        #[cfg(target_os = "macos")]
        super::mac::details(self, item, path);
        if item.size_bytes.is_none() {
            item.measure = Some(true);
        }
        self.observations
            .record(item, path.to_str().map(str::to_owned), Some(path));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    #[test]
    fn a_listed_link_is_not_a_coverage_gap_and_never_grants_access() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().canonicalize().unwrap();
        std::os::unix::fs::symlink(dir.join("missing"), dir.join("Safari.app")).unwrap();
        let mut scan = Scan {
            display: true,
            ..Scan::new()
        };
        scan.folder(
            AppLocation::new("Applications", false, AppEvidence::App),
            Some(dir),
            Some("app"),
        );
        let source = &scan.sources[0];
        assert_eq!(source.entries.len(), 1);
        assert_eq!(source.skipped, 0);
        let item = &source.entries[0];
        assert_eq!(item.category.as_deref(), Some("system"));
        assert_eq!(item.view_only, Some(true));
        assert!(item.reveal_token.is_none());
    }

    #[test]
    fn connected_apps_only_use_distributed_launcher_folders_and_are_read_only() {
        let d = tempfile::tempdir().unwrap();
        let base = d.path().canonicalize().unwrap();
        #[cfg(target_os = "macos")]
        let folder = base.join("Applications");
        #[cfg(windows)]
        let folder = base.join(r"ProgramData\Microsoft\Windows\Start Menu\Programs");
        #[cfg(target_os = "linux")]
        let folder = base.join("usr/share/applications");
        fs::create_dir_all(&folder).unwrap();
        #[cfg(target_os = "macos")]
        fs::create_dir(folder.join("Example.app")).unwrap();
        #[cfg(windows)]
        fs::write(folder.join("Example.lnk"), b"private target").unwrap();
        #[cfg(target_os = "linux")]
        fs::write(
            folder.join("Example.desktop"),
            b"[Desktop Entry]\nName=Example\nExec=private",
        )
        .unwrap();
        fs::create_dir(base.join("Hidden.app")).unwrap();
        let mut scan = Scan {
            display: true,
            ..Scan::new()
        };
        scan.connected(std::slice::from_ref(&base));
        assert!(scan.sources.is_empty());
        scan.personal = true;
        scan.connected(&[base]);
        let source = &scan.sources[0];
        assert_eq!(source.entries.len(), 1);
        assert_eq!(source.entries[0].name.as_deref(), Some("Example"));
        assert_eq!(source.entries[0].view_only, Some(true));
        assert_eq!(source.entries[0].category.as_deref(), Some("other"));
        assert!(!serde_json::to_string(source).unwrap().contains("private"));
    }

    #[test]
    fn nested_apps_are_visible_and_never_grant_removal() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().canonicalize().unwrap();
        let deep = dir.join("Tools/More");
        fs::create_dir_all(&deep).unwrap();
        for name in ["App #1", "München’s — Test", "文字 Suite", "Uninstall Demo"] {
            fs::create_dir(deep.join(format!("{name}.app"))).unwrap();
        }
        for i in 0..600 {
            fs::create_dir(dir.join(format!("Tool {i}.app"))).unwrap();
        }
        fs::create_dir_all(dir.join("Tool 0.app/Contents/Hidden.app")).unwrap();
        let mut scan = Scan {
            display: true,
            until: Instant::now() + Duration::from_secs(60),
            ..Scan::new()
        };
        scan.folder(
            AppLocation::new("Applications", false, AppEvidence::App),
            Some(dir),
            Some("app"),
        );
        let source = &scan.sources[0];
        assert_eq!(source.state, AppCoverage::Checked);
        assert_eq!(source.entries.len(), 604);
        #[cfg(target_os = "macos")]
        {
            let placeholder = source
                .entries
                .iter()
                .find(|e| e.name.as_deref() == Some("Tool 1"))
                .unwrap();
            assert_eq!(placeholder.origin.as_deref(), Some("Unverified app folder"));
            assert_eq!(placeholder.view_only, Some(true));
            assert_ne!(placeholder.measure, Some(true));
        }
        assert!(source
            .entries
            .iter()
            .any(|entry| entry.category.as_deref() == Some("helper")));
        let nested = source
            .entries
            .iter()
            .find(|e| e.name.as_deref() == Some("App #1"))
            .unwrap();
        assert_eq!(nested.view_only, Some(true));
        let token = nested.token.clone();
        let inventory = AppsInventory {
            sources: scan.sources,
            observed_at: 0,
        };
        assert!(inventory.candidate(&token).is_none());
    }
    #[test]
    fn broad_names_are_displays_only() {
        for value in ["C# Tools", "東京’s — Studio", "Version: 2"] {
            assert!(label_ok(value));
        }
        for value in [
            "file:///tmp/x",
            "foo --secret",
            r"C:\Users\private",
            "a\u{202e}p",
            "name@example.com",
        ] {
            assert!(!label_ok(value));
        }
    }
}
