//! Only public launcher fields are used. No Exec strings, untrusted icon
//! paths, desktop actions or environment substitutions reach a consumer.
use super::*;

#[derive(Default)]
struct Fields {
    name: Option<String>,
    hidden: bool,
    no_display: bool,
    off: bool,
    conditional: bool,
    game: bool,
    icon: Option<String>,
    flatpak: Option<String>,
    web: bool,
}
fn parse(raw: &str, locale: &str) -> Option<Fields> {
    let mut entry = Fields::default();
    let mut inside = false;
    let mut rank = 0;
    let lang = locale.split('_').next()?;
    for line in raw.lines().map(str::trim) {
        if line.starts_with('[') {
            if inside {
                break;
            }
            inside = line == "[Desktop Entry]";
            continue;
        }
        if !inside {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.starts_with("Name") {
            let priority = if key == "Name" {
                1
            } else if let Some(tag) = key.strip_prefix("Name[").and_then(|v| v.strip_suffix(']')) {
                if tag == locale {
                    3
                } else if tag == lang {
                    2
                } else {
                    0
                }
            } else {
                0
            };
            if priority > rank && discovery::label_ok(value) {
                entry.name = Some(value.into());
                rank = priority
            }
        } else {
            match key {
                "Type" if value != "Application" => return None,
                "Icon" if displayable(value) => entry.icon = Some(value.into()),
                "Hidden" => entry.hidden = value == "true",
                "NoDisplay" => entry.no_display = value == "true",
                "X-GNOME-Autostart-enabled" => entry.off = value == "false",
                "OnlyShowIn" | "NotShowIn" | "TryExec" | "AutostartCondition" => entry.conditional = true,
                "Categories" => entry.game = value.split(';').any(|c| c == "Game"),
                "X-Flatpak" if displayable(value) => entry.flatpak = Some(value.into()),
                "X-WebApp-URL" => entry.web = true,
                _ => {}
            }
        }
    }
    inside.then_some(entry)
}

#[cfg(target_os = "linux")]
pub(super) fn launcher(scan: &mut Scan, location: &mut AppLocation, path: &Path, stem: &str, at: Option<u64>) {
    use std::{io::Read, os::unix::fs::OpenOptionsExt};
    let read = || {
        let f = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
            .ok()?;
        let m = f.metadata().ok()?;
        if !m.is_file() || m.len() > 128 * 1024 || !ordinary(&m) {
            return None;
        }
        let mut data = String::new();
        f.take(128 * 1024 + 1).read_to_string(&mut data).ok()?;
        if data.len() > 128 * 1024 {
            return None;
        }
        let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .filter_map(|s| std::env::var(s).ok())
            .find(|s| !s.is_empty())
            .unwrap_or_default();
        parse(&data, locale.split('.').next().unwrap_or_default())
    };
    let Some(fields) = read() else {
        location.skipped += 1;
        return;
    };
    let startup = location.kind == AppEvidence::Startup;
    if !startup && (fields.hidden || fields.no_display) {
        location.exclude();
        return;
    }
    // XDG permits a personal Hidden=true override without a Name. Dropping
    // it would incorrectly surface the shared registration as enabled.
    let Some(name) = fields.name.as_deref().or((startup && fields.hidden).then_some(stem)) else {
        location.skipped += 1;
        return;
    };
    let snap = location.label == "Snap launchers";
    let steam = stem.starts_with("steam_app_");
    let Some(item) = location.shown(name, stem, at, !startup) else {
        return;
    };
    if startup {
        // The launcher may explicitly name its Flatpak owner. It remains a
        // declaration only and confers no authority over the named package.
        if let Some(id) = fields.flatpak.as_ref().filter(|id| id.split('.').count() >= 3) {
            item.owner = Some(id.clone());
        }
        item.login = if fields.hidden {
            Some("hidden")
        } else if fields.off {
            Some("disabled")
        } else if fields.conditional {
            None
        } else {
            Some("enabled")
        }
        .map(str::to_owned);
        return;
    }
    item.identity = Some(opaque(&fields.flatpak.as_deref().unwrap_or(stem).to_lowercase()));
    item.origin = if fields.flatpak.is_some() {
        Some("Flatpak")
    } else if snap {
        Some("Snap")
    } else if steam {
        Some("Steam")
    } else {
        None
    }
    .map(str::to_owned);
    item.category = if fields.game || steam {
        Some("games")
    } else if fields.web || stem.starts_with("chrome-") || stem.starts_with("msedge-") {
        Some("web")
    } else if discovery::helper(name) {
        Some("helper")
    } else {
        None
    }
    .map(str::to_owned);
    scan.observations.record(
        item,
        fields.icon.or_else(|| displayable(stem).then(|| stem.to_owned())),
        None,
    );
}

#[cfg(target_os = "linux")]
pub(super) fn app_image(location: &mut AppLocation, stem: &str, m: &fs::Metadata, at: Option<u64>) {
    use std::os::unix::fs::PermissionsExt;
    if m.permissions().mode() & 0o111 == 0 {
        location.exclude();
        return;
    }
    if let Some(item) = location.shown(stem, stem, at, true) {
        item.category = Some("other".into());
        item.origin = Some("AppImage file".into());
        item.size_bytes = Some(m.len());
    }
}

#[cfg(target_os = "linux")]
pub(super) fn additional(scan: &mut Scan) {
    let home = std::env::home_dir();
    for label in ["Applications", "Downloads", "Desktop"] {
        if label != "Applications" && !scan.personal {
            continue;
        }
        scan.folder(
            AppLocation::new(label, true, AppEvidence::App),
            home.as_ref().map(|p| p.join(label)),
            Some("AppImage"),
        );
    }
    // A personal registration overrides the shared launcher with the same desktop ID.
    let personal = scan
        .sources
        .iter()
        .filter(|s| s.account && s.kind == AppEvidence::Startup)
        .flat_map(|s| s.entries.iter().map(|e| e.token.clone()))
        .collect::<std::collections::HashSet<_>>();
    for source in scan
        .sources
        .iter_mut()
        .filter(|s| s.kind == AppEvidence::Startup && !s.account)
    {
        let before = source.entries.len();
        source.entries.retain(|e| !personal.contains(&e.token));
        if source.entries.len() != before {
            source.excluded = Some(before - source.entries.len() + source.excluded.unwrap_or_default());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_current_desktop_names_and_status_are_used() {
        let text="[Desktop Entry]\nType=Application\nName=Editor\nName[fr]=Éditeur\nName[fr_CA]=Mon Éditeur\nExec=private --token=secret\nIcon=/private/path\nHidden=true\nNoDisplay=true\nX-GNOME-Autostart-enabled=false\n[Desktop Action Open]\nName=Other";
        let result = parse(text, "fr_CA").unwrap();
        assert_eq!(result.name.as_deref(), Some("Mon Éditeur"));
        assert!(result.hidden && result.no_display && result.off);
        assert!(result.icon.is_none());
        assert_eq!(parse(text, "fr_BE").unwrap().name.as_deref(), Some("Éditeur"));
        assert_eq!(parse(text, "zh_CN").unwrap().name.as_deref(), Some("Editor"));
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn hidden_personal_override_without_a_name_is_not_enabled() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().canonicalize().unwrap();
        fs::write(base.join("Editor.desktop"), "[Desktop Entry]\nHidden=true\n").unwrap();
        let mut scan = Scan {
            display: true,
            ..Scan::new()
        };
        scan.folder(
            AppLocation::new("Autostart", true, AppEvidence::Startup),
            Some(base),
            Some("desktop"),
        );
        let item = &scan.sources[0].entries[0];
        assert_eq!(item.login.as_deref(), Some("hidden"));
        assert_eq!(item.token, opaque("editor"));
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn launcher_metadata_does_not_authorise_a_removal() {
        let d = tempfile::tempdir().unwrap();
        let base = d.path().canonicalize().unwrap();
        fs::create_dir(base.join("Tools")).unwrap();
        fs::write(
            base.join("Tools/display-im6.q16.desktop"),
            "[Desktop Entry]\nName=ImageMagick\nExec=secret\n",
        )
        .unwrap();
        fs::write(
            base.join("Hidden.desktop"),
            "[Desktop Entry]\nName=Hidden Helper\nNoDisplay=true\n",
        )
        .unwrap();
        let mut scan = Scan {
            display: true,
            ..Scan::new()
        };
        scan.folder(
            AppLocation::new("Desktop launchers", true, AppEvidence::App),
            Some(base),
            Some("desktop"),
        );
        let source = &scan.sources[0];
        assert_eq!(source.excluded, Some(1));
        assert_eq!(source.entries.len(), 1);
        assert_eq!(source.entries[0].name.as_deref(), Some("ImageMagick"));
        assert_eq!(source.entries[0].view_only, Some(true));
        assert!(!serde_json::to_string(source).unwrap().contains("secret"));
    }
}
