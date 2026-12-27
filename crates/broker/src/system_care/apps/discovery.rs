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
    if !super::fixed_drive(path) {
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
        let recursive = location.kind == AppEvidence::App && matches!(suffix, Some("app" | "desktop")) && !elsewhere;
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
                            if name == "Safari" {
                                item.category = Some("system".into());
                            }
                        }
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
                    Some("app") => self.bundle(location, &path, stem, at, depth > 0 || elsewhere),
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
        #[cfg(target_os = "macos")]
        let title = super::mac::title(path, stem);
        #[cfg(not(target_os = "macos"))]
        let title = stem.to_owned();
        let view = extended || system || web || helper || !displayable(stem) || title != stem;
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
