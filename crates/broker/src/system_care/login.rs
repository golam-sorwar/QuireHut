//! The person's own login items, turned off and on again without losing the original entry.
//! Items that the system or an administrator manages are left to the system's settings.
use super::{label, unavailable};
use ff_core::{FfError, Result};
use serde::Serialize;
use std::{collections::HashMap, sync::Mutex};
use ts_rs::TS;

const MOST: usize = 128;

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareLoginItem {
    pub token: String,
    pub name: String,
    pub source: &'static str,
    pub enabled: bool,
    /// What turning it off may stop. The person confirms this first.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub caution: Option<&'static str>,
}

struct Item {
    enabled: bool,
    caution: bool,
    entry: system::Entry,
}

#[derive(Default)]
pub(crate) struct LoginItems(Mutex<HashMap<String, Item>>);

/// Security, backup and sync tools need an extra confirmation. A name that only looks like
/// one costs a click, so the list is broad.
fn caution(names: &[&str]) -> Option<&'static str> {
    const PROTECT: &[&str] = &[
        "1password",
        "anyconnect",
        "authy",
        "avast",
        "bitdefender",
        "bitwarden",
        "blockblock",
        "carbonblack",
        "ciscosecure",
        "clamav",
        "clamxav",
        "crowdstrike",
        "cylance",
        "dashlane",
        "defender",
        "enpass",
        "expressvpn",
        "falcon",
        "firewall",
        "forticlient",
        "globalprotect",
        "intego",
        "intune",
        "jamf",
        "kandji",
        "kaspersky",
        "keepass",
        "keychain",
        "keyring",
        "lastpass",
        "littlesnitch",
        "lulu",
        "malware",
        "mcafee",
        "mosyle",
        "mullvad",
        "netskope",
        "nordpass",
        "norton",
        "objectivesee",
        "okta",
        "opensnitch",
        "openvpn",
        "polkit",
        "protonpass",
        "security",
        "sentinel",
        "sophos",
        "symantec",
        "tailscale",
        "trendmicro",
        "tunnelblick",
        "antivirus",
        "viscosity",
        "vpn",
        "webroot",
        "wireguard",
        "yubi",
        "zscaler",
    ];
    const PROTECT_WORDS: &[&str] = &["avg", "duo", "eset", "gpg", "santa", "ssh", "warp"];
    const COPY: &[&str] = &[
        "acronis",
        "backblaze",
        "backup",
        "carbonite",
        "carboncopy",
        "chronosync",
        "crashplan",
        "dejadup",
        "drivefs",
        "dropbox",
        "duplicati",
        "googledrive",
        "icloud",
        "idrive",
        "insync",
        "megasync",
        "nextcloud",
        "onedrive",
        "owncloud",
        "pcloud",
        "protondrive",
        "resilio",
        "restic",
        "seafile",
        "spideroak",
        "superduper",
        "sync",
        "synology",
        "timemachine",
        "timeshift",
        "tresorit",
        "veeam",
        "vorta",
    ];
    const COPY_WORDS: &[&str] = &["arq", "borg", "box", "mega"];
    let found = |parts: &[&str], words: &[&str]| {
        names.iter().any(|name| {
            let lower = name.to_ascii_lowercase();
            let compact: String = lower.chars().filter(char::is_ascii_alphanumeric).collect();
            parts.iter().any(|p| compact.contains(p))
                || lower
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .any(|word| words.contains(&word))
        })
    };
    if found(PROTECT, PROTECT_WORDS) {
        Some("This may be a security or password tool. Turning it off can leave this computer less protected.")
    } else if found(COPY, COPY_WORDS) {
        Some("This may be a backup or sync tool. Turning it off can stop your backups or file sync.")
    } else {
        None
    }
}

impl LoginItems {
    pub(crate) fn list(&self) -> Vec<CareLoginItem> {
        let mut map = HashMap::new();
        let mut items: Vec<_> = system::read()
            .into_iter()
            .take(MOST)
            .map(|found| {
                let caution = caution(&[&found.name, &found.file]);
                let token = ff_jobs::id();
                map.insert(
                    token.clone(),
                    Item {
                        enabled: found.enabled,
                        caution: caution.is_some(),
                        entry: found.entry,
                    },
                );
                CareLoginItem {
                    token,
                    name: label(found.name.as_ref()),
                    source: found.source,
                    enabled: found.enabled,
                    caution,
                }
            })
            .collect();
        items.sort_by(|a, b| a.name.cmp(&b.name));
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = map;
        items
    }

    pub(crate) fn set(&self, token: &str, enabled: bool, confirmed: bool) -> Result<bool> {
        let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let item = map.get_mut(token).ok_or_else(unavailable)?;
        if !enabled && item.caution && !confirmed {
            return Err(FfError::invalid("confirm the warning for this login item first"));
        }
        if item.enabled != enabled {
            item.entry.set(enabled)?;
            item.enabled = enabled;
        }
        Ok(enabled)
    }
}

struct Found {
    name: String,
    /// The name on disk or in the registry, which can say more than the shown one.
    file: String,
    source: &'static str,
    enabled: bool,
    entry: system::Entry,
}

/// Files that the person owns directly inside `dir`.
#[cfg(unix)]
fn own_files(dir: &std::path::Path) -> Vec<(String, std::path::PathBuf, ff_export::Identity)> {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: geteuid takes no arguments.
    let uid = unsafe { libc::geteuid() };
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .take(1024)
        .filter_map(|entry| {
            let (name, path) = (entry.file_name().into_string().ok()?, entry.path());
            let meta = std::fs::symlink_metadata(&path).ok()?;
            let id = ff_export::Identity::of(&path).ok()?;
            (super::ordinary(&meta) && meta.is_file() && meta.uid() == uid).then_some((name, path, id))
        })
        .collect()
}

#[cfg(target_os = "macos")]
mod system {
    use super::*;
    use ff_export::Identity;
    use std::{
        ffi::CString,
        os::unix::ffi::OsStrExt,
        path::{Path, PathBuf},
    };

    const OFF: &str = ".disabled";

    pub(super) struct Entry {
        path: PathBuf,
        seen: Identity,
    }

    pub(super) fn read() -> Vec<Found> {
        std::env::home_dir().map_or_else(Vec::new, |home| read_from(&home.join("Library/LaunchAgents")))
    }

    pub(super) fn read_from(dir: &Path) -> Vec<Found> {
        own_files(dir)
            .into_iter()
            .filter_map(|(file, path, seen)| {
                let name = file.strip_suffix(OFF).unwrap_or(&file).strip_suffix(".plist")?;
                Some(Found {
                    name: name.to_owned(),
                    enabled: !file.ends_with(OFF),
                    source: "Launch agent",
                    entry: Entry { path, seen },
                    file,
                })
            })
            .collect()
    }

    impl Entry {
        /// macOS starts files that end in `.plist`. The file itself is never written.
        pub(super) fn set(&mut self, enabled: bool) -> Result<()> {
            self.seen.check(&self.path)?;
            let name = self.path.to_str().ok_or_else(unavailable)?;
            let next = if enabled {
                name.strip_suffix(OFF).unwrap_or(name).to_owned()
            } else {
                format!("{name}{OFF}")
            };
            let wide = |p: &Path| CString::new(p.as_os_str().as_bytes()).map_err(|_| unavailable());
            let (from, to) = (wide(&self.path)?, wide(Path::new(&next))?);
            // SAFETY: both names are terminated and live for the call. An existing file is never replaced.
            if unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) } != 0 {
                return Err(FfError::DestinationExists);
            }
            self.path = next.into();
            Ok(())
        }
    }
}

#[cfg(any(target_os = "linux", test))]
mod desktop {
    /// Lines of the main section, each with its number and without its ending.
    fn main(text: &str) -> impl Iterator<Item = (usize, &str)> {
        let mut inside = false;
        text.lines().enumerate().filter(move |(_, line)| {
            let line = line.trim();
            if line.starts_with('[') {
                inside = line == "[Desktop Entry]";
                return false;
            }
            inside
        })
    }

    pub(super) fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
        main(text).find_map(|(_, line)| {
            let (name, value) = line.split_once('=')?;
            (name.trim() == key).then(|| value.trim())
        })
    }

    pub(super) fn hidden(text: &str) -> bool {
        value(text, "Hidden").is_some_and(|v| v.eq_ignore_ascii_case("true"))
    }

    /// Set `Hidden` in the main section only. Every other byte stays as it was.
    pub(super) fn set_hidden(text: &str, hidden: bool) -> Option<String> {
        let at = main(text)
            .find(|(_, line)| line.split_once('=').is_some_and(|(name, _)| name.trim() == "Hidden"))
            .map(|(n, _)| n);
        let header = text.lines().position(|line| line.trim() == "[Desktop Entry]")?;
        let mut out = String::with_capacity(text.len() + 16);
        for (n, line) in text.split_inclusive('\n').enumerate() {
            let ending = &line[line.trim_end_matches(['\r', '\n']).len()..];
            if Some(n) == at {
                out.push_str(if hidden { "Hidden=true" } else { "Hidden=false" });
                out.push_str(ending);
                continue;
            }
            out.push_str(line);
            if n == header && at.is_none() {
                let ending = if ending.is_empty() { "\n" } else { ending };
                if !out.ends_with('\n') {
                    out.push_str(ending);
                }
                out.push_str(if hidden { "Hidden=true" } else { "Hidden=false" });
                out.push_str(ending);
            }
        }
        Some(out)
    }
}

#[cfg(target_os = "linux")]
mod system {
    use super::*;
    use ff_export::Identity;
    use std::{fs, io::Write, path::PathBuf};

    pub(super) struct Entry {
        path: PathBuf,
        seen: Identity,
        /// The file as it was before it was turned off here, for an exact undo.
        before: Option<Vec<u8>>,
    }

    pub(super) fn read() -> Vec<Found> {
        let Some(home) = std::env::home_dir() else {
            return Vec::new();
        };
        own_files(&home.join(".config/autostart"))
            .into_iter()
            .filter_map(|(file, path, seen)| {
                let stem = file.strip_suffix(".desktop")?;
                if seen.len > 64 * 1024 {
                    return None;
                }
                let text = fs::read_to_string(&path).ok()?;
                // An entry that the desktop's own settings turned off is changed there.
                if desktop::value(&text, "X-GNOME-Autostart-enabled").is_some_and(|v| v.eq_ignore_ascii_case("false")) {
                    return None;
                }
                Some(Found {
                    name: desktop::value(&text, "Name").unwrap_or(stem).to_owned(),
                    enabled: !desktop::hidden(&text),
                    source: "Autostart",
                    entry: Entry {
                        path,
                        seen,
                        before: None,
                    },
                    file,
                })
            })
            .collect()
    }

    impl Entry {
        pub(super) fn set(&mut self, enabled: bool) -> Result<()> {
            self.seen.check(&self.path)?;
            let now = fs::read(&self.path)?;
            let next = match self.before.take().filter(|_| enabled) {
                Some(before) => before,
                None => {
                    let text = std::str::from_utf8(&now).map_err(|_| unavailable())?;
                    desktop::set_hidden(text, !enabled)
                        .ok_or_else(unavailable)?
                        .into_bytes()
                }
            };
            let mode = fs::metadata(&self.path)?.permissions();
            crate::settings::write_with(&self.path, |f| {
                f.write_all(&next)?;
                f.set_permissions(mode)?;
                Ok(())
            })?;
            self.seen = Identity::of(&self.path)?;
            if !enabled {
                self.before = Some(now);
            }
            Ok(())
        }
    }
}

#[cfg(windows)]
mod system {
    use super::*;
    use std::{
        path::PathBuf,
        ptr::{null, null_mut},
    };
    use windows_sys::Win32::{Foundation::ERROR_SUCCESS, System::Registry::*};

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\";

    /// Task Manager keeps its switch beside the entry. The entry itself is never changed.
    pub(super) struct Entry {
        list: &'static str,
        value: String,
        /// The switch before it was turned off here: absent, or its bytes.
        before: Option<Option<Vec<u8>>>,
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    struct Key(HKEY);
    impl Drop for Key {
        fn drop(&mut self) {
            // SAFETY: only a successful open creates this value, and it is closed once.
            unsafe { RegCloseKey(self.0) };
        }
    }

    fn open(path: &str) -> Option<Key> {
        let (path, mut key) = (wide(path), null_mut());
        // SAFETY: the name is terminated and `key` receives the handle.
        let status = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_READ, &raw mut key) };
        (status == ERROR_SUCCESS).then_some(Key(key))
    }

    fn switch(list: &str, value: &str) -> Option<Vec<u8>> {
        let key = open(&format!("{APPROVED}{list}"))?;
        let (name, mut data) = (wide(value), [0u8; 64]);
        let mut len = data.len() as u32;
        // SAFETY: the name is terminated and `len` is the size of the buffer.
        let status = unsafe {
            RegQueryValueExW(
                key.0,
                name.as_ptr(),
                null(),
                null_mut(),
                data.as_mut_ptr(),
                &raw mut len,
            )
        };
        (status == ERROR_SUCCESS && len > 0).then(|| data[..len as usize].to_vec())
    }

    fn found(list: &'static str, source: &'static str, value: String, name: String) -> Found {
        // An odd first byte means that Task Manager or this switch turned the entry off.
        let enabled = switch(list, &value).is_none_or(|data| data[0] % 2 == 0);
        Found {
            name,
            file: value.clone(),
            source,
            enabled,
            entry: Entry {
                list,
                value,
                before: None,
            },
        }
    }

    pub(super) fn read() -> Vec<Found> {
        let mut out = Vec::new();
        if let Some(key) = open(RUN) {
            for index in 0..MOST as u32 {
                let mut name = [0u16; 512];
                let mut len = name.len() as u32;
                // SAFETY: `len` is the size of the buffer. The command itself is not read.
                let status = unsafe {
                    RegEnumValueW(
                        key.0,
                        index,
                        name.as_mut_ptr(),
                        &raw mut len,
                        null_mut(),
                        null_mut(),
                        null_mut(),
                        null_mut(),
                    )
                };
                if status != ERROR_SUCCESS {
                    break;
                }
                if let Ok(value) = String::from_utf16(&name[..len as usize]) {
                    if !value.is_empty() {
                        out.push(found("Run", "Startup entry", value.clone(), value));
                    }
                }
            }
        }
        let folder = std::env::var_os("APPDATA")
            .map(|p| PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs\Startup"));
        for entry in folder
            .and_then(|dir| std::fs::read_dir(dir).ok())
            .into_iter()
            .flatten()
            .flatten()
            .take(MOST)
        {
            let Ok(file) = entry.file_name().into_string() else {
                continue;
            };
            if file.eq_ignore_ascii_case("desktop.ini") || !entry.metadata().is_ok_and(|m| m.is_file()) {
                continue;
            }
            let name = file.rsplit_once('.').map_or(file.as_str(), |(stem, _)| stem).to_owned();
            out.push(found("StartupFolder", "Startup folder", file, name));
        }
        out
    }

    impl Entry {
        pub(super) fn set(&mut self, enabled: bool) -> Result<()> {
            let next = match self.before.take().filter(|_| enabled) {
                Some(before) => before,
                None => {
                    let mut data = vec![0u8; 12];
                    data[0] = if enabled { 2 } else { 3 };
                    Some(data)
                }
            };
            let now = switch(self.list, &self.value);
            let (path, mut key) = (wide(&format!("{APPROVED}{}", self.list)), null_mut());
            // SAFETY: the name is terminated and `key` receives a handle to the person's own switches.
            let status = unsafe {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    path.as_ptr(),
                    0,
                    null(),
                    0,
                    KEY_SET_VALUE,
                    null(),
                    &raw mut key,
                    null_mut(),
                )
            };
            if status != ERROR_SUCCESS {
                return Err(unavailable());
            }
            let (key, name) = (Key(key), wide(&self.value));
            let status = match &next {
                // SAFETY: the name is terminated and the data is live with its exact length.
                Some(data) => unsafe {
                    RegSetValueExW(key.0, name.as_ptr(), 0, REG_BINARY, data.as_ptr(), data.len() as u32)
                },
                // SAFETY: the name is terminated.
                None => unsafe { RegDeleteValueW(key.0, name.as_ptr()) },
            };
            if status != ERROR_SUCCESS {
                return Err(unavailable());
            }
            if !enabled {
                self.before = Some(now);
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn security_backup_and_sync_tools_are_recognised_in_either_name() {
        for name in [
            "com.dropbox.DropboxMacUpdate",
            "Little Snitch Agent",
            "ESET Service",
            "Norton Update",
            "Avast",
            "Sophos Home",
            "Google Drive",
            "com.box.desktop",
            "Arq Agent",
        ] {
            assert!(caution(&[name]).is_some(), "{name}");
        }
        assert!(caution(&["Agent", "com.backblaze.bzbmenu.plist"]).is_some());
        assert!(caution(&["com.example.WidgetHelper", "Toolbox"]).is_none());
    }

    const ENTRY: &str = "# note\r\n[Desktop Entry]\r\nName=Example\r\nExec=example\r\n\r\n[Desktop Action New]\r\nName=New\r\nHidden=false\r\n";

    #[test]
    fn an_autostart_entry_is_hidden_in_its_main_section_only() {
        let off = desktop::set_hidden(ENTRY, true).unwrap();
        assert!(desktop::hidden(&off) && !desktop::hidden(ENTRY));
        assert!(off.contains("[Desktop Entry]\r\nHidden=true\r\nName=Example"));
        assert!(off.ends_with("Hidden=false\r\n"), "an action keeps its own keys");
        assert_eq!(off.replacen("Hidden=true\r\n", "", 1), ENTRY);
        let on = desktop::set_hidden(&off, false).unwrap();
        assert!(!desktop::hidden(&on));
        assert_eq!(
            desktop::set_hidden("[Desktop Entry]\nHidden=true", false).unwrap(),
            "[Desktop Entry]\nHidden=false"
        );
        assert_eq!(
            desktop::set_hidden("[Desktop Entry]", true).unwrap(),
            "[Desktop Entry]\nHidden=true\n"
        );
        assert!(desktop::set_hidden("Name=Example", true).is_none());
        assert_eq!(desktop::value(ENTRY, "Name"), Some("Example"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_launch_agent_is_renamed_back_exactly_and_a_warning_must_be_confirmed() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().canonicalize().unwrap();
        let plist = dir.join("com.example.sync.plist");
        std::fs::write(&plist, b"<plist/>").unwrap();
        std::fs::write(dir.join("notes.txt"), b"").unwrap();
        let mut found = system::read_from(&dir);
        assert_eq!(found.len(), 1);
        let item = found.remove(0);
        assert!(item.enabled && item.name == "com.example.sync");
        let items = LoginItems::default();
        items.0.lock().unwrap().insert(
            "token".into(),
            Item {
                enabled: true,
                caution: caution(&[&item.name, &item.file]).is_some(),
                entry: item.entry,
            },
        );
        assert!(items.set("token", false, false).is_err());
        assert!(plist.exists());
        assert!(!items.set("token", false, true).unwrap());
        assert!(!plist.exists());
        assert!(!system::read_from(&dir)[0].enabled);
        // Another file took the name in the meantime. It must not be replaced.
        std::fs::write(&plist, b"other").unwrap();
        assert!(items.set("token", true, false).is_err());
        assert_eq!(std::fs::read(&plist).unwrap(), b"other");
        std::fs::remove_file(&plist).unwrap();
        assert!(items.set("token", true, false).unwrap());
        assert_eq!(std::fs::read(&plist).unwrap(), b"<plist/>");
        assert!(items.set("unknown", true, true).is_err());
    }
}
