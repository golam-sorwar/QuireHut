//! Per-site Browser preferences (remembered external-browser hosts and opt-in
//! Darken page hosts) plus known system-browser-only host detection.
//! Stored atomically with symlink/reparse-point refusal.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    io::{ErrorKind, Read, Seek, Write},
    path::{Path, PathBuf},
};
use tauri::Url;

const FILE: &str = "site-prefs.json";
const MAX_BYTES: usize = 32 * 1024;
const MAX_HOSTS: usize = 256;

const UNAVAILABLE: &str = "Site preferences could not be saved. Check permissions and try again.";

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StoredPrefs {
    #[serde(default)]
    always_external: Vec<String>,
    #[serde(default)]
    darkened: Vec<String>,
}

/// Detect hosts/paths that require the user's default system browser (never spoof UA).
pub(super) fn handoff_reason(url: &Url) -> Option<&'static str> {
    let host = normalized_host(url)?;
    if host == "accounts.google.com" {
        return Some("Google sign-in requires your default browser.");
    }
    if host == "mail.google.com" {
        return Some("Gmail sign-in and full mail features require your default browser.");
    }
    if host == "meet.google.com" {
        return Some("Google Meet calls and screen sharing require your default browser.");
    }
    if host == "netflix.com"
        || host.ends_with(".netflix.com")
        || host == "open.spotify.com"
        || host == "tv.apple.com"
        || host == "primevideo.com"
        || host.ends_with(".primevideo.com")
    {
        return Some("Protected media playback (DRM) requires your default browser.");
    }
    let path = url.path().to_ascii_lowercase();
    if path.contains("/oauth2/auth")
        || path.contains("/o/oauth2/")
        || path.contains("/webauthn")
        || path.contains("/passkey")
    {
        return Some("Sign-in or security keys require your default browser.");
    }
    None
}

/// Canvas-heavy web apps where Darken page is disabled by default.
pub(super) fn is_canvas_app(host: &str) -> bool {
    matches!(
        host,
        "figma.com"
            | "www.figma.com"
            | "docs.google.com"
            | "sheets.google.com"
            | "slides.google.com"
            | "miro.com"
            | "canva.com"
            | "www.canva.com"
    )
}

pub(super) fn normalized_host(url: &Url) -> Option<String> {
    let host = url.host_str()?.trim().to_ascii_lowercase();
    if valid_host(&host) {
        Some(host)
    } else {
        None
    }
}

pub(super) fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-'))
        && !host.starts_with('.')
        && !host.ends_with('.')
        && !host.contains("..")
}

fn linked(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    metadata.is_symlink()
}

fn check_dir(dir: &Path, create: bool) -> Result<(), &'static str> {
    let parent = dir.parent().ok_or(UNAVAILABLE)?;
    if create {
        fs::create_dir_all(parent).map_err(|_| UNAVAILABLE)?;
    }
    let base = fs::symlink_metadata(parent).map_err(|_| UNAVAILABLE)?;
    if !base.is_dir() || linked(&base) {
        return Err(UNAVAILABLE);
    }
    match fs::symlink_metadata(dir) {
        Ok(meta) if meta.is_dir() && !linked(&meta) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound && create => {
            fs::create_dir(dir).map_err(|_| UNAVAILABLE)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
            }
            Ok(())
        }
        _ => Err(UNAVAILABLE),
    }
}

pub(super) struct SitePrefs {
    root: Option<PathBuf>,
    always_external: Vec<String>,
    darkened: Vec<String>,
}

impl SitePrefs {
    pub(super) fn new(dir: Option<PathBuf>) -> Self {
        let mut prefs = Self {
            root: dir.clone(),
            always_external: Vec::new(),
            darkened: Vec::new(),
        };
        if let Some(dir) = dir {
            if let Ok(stored) = Self::load(&dir) {
                prefs.always_external = stored
                    .always_external
                    .into_iter()
                    .map(|h| h.to_ascii_lowercase())
                    .filter(|h| valid_host(h))
                    .take(MAX_HOSTS)
                    .collect();
                prefs.darkened = stored
                    .darkened
                    .into_iter()
                    .map(|h| h.to_ascii_lowercase())
                    .filter(|h| valid_host(h))
                    .take(MAX_HOSTS)
                    .collect();
            }
        }
        prefs
    }

    fn load(dir: &Path) -> Result<StoredPrefs, &'static str> {
        check_dir(dir, false)?;
        let path = dir.join(FILE);
        let meta = fs::symlink_metadata(&path).map_err(|_| UNAVAILABLE)?;
        if !meta.is_file() || linked(&meta) || meta.len() > MAX_BYTES as u64 {
            return Err(UNAVAILABLE);
        }
        let mut bytes = Vec::new();
        File::open(&path)
            .and_then(|f| f.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes))
            .map_err(|_| UNAVAILABLE)?;
        if bytes.len() > MAX_BYTES {
            return Err(UNAVAILABLE);
        }
        serde_json::from_slice(&bytes).map_err(|_| UNAVAILABLE)
    }

    fn save(&self) -> Result<(), &'static str> {
        let Some(dir) = self.root.as_deref() else {
            return Ok(());
        };
        check_dir(dir, true)?;
        let path = dir.join(FILE);
        match fs::symlink_metadata(&path) {
            Ok(meta) if linked(&meta) || !meta.is_file() => return Err(UNAVAILABLE),
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(_) => return Err(UNAVAILABLE),
        }
        let stored = StoredPrefs {
            always_external: self.always_external.clone(),
            darkened: self.darkened.clone(),
        };
        let bytes = serde_json::to_vec(&stored).map_err(|_| UNAVAILABLE)?;
        if bytes.len() > MAX_BYTES {
            return Err(UNAVAILABLE);
        }
        let mut stage = tempfile::NamedTempFile::new_in(dir).map_err(|_| UNAVAILABLE)?;
        let mut check = Vec::with_capacity(bytes.len());
        stage
            .write_all(&bytes)
            .and_then(|()| stage.as_file().sync_all())
            .and_then(|()| stage.rewind())
            .and_then(|()| stage.as_file().take(bytes.len() as u64 + 1).read_to_end(&mut check))
            .map_err(|_| UNAVAILABLE)?;
        if check != bytes {
            return Err(UNAVAILABLE);
        }
        stage.persist(path).map_err(|_| UNAVAILABLE)?;
        Ok(())
    }

    pub(super) fn is_always_external(&self, url: &Url) -> bool {
        normalized_host(url).is_some_and(|h| self.always_external.contains(&h))
    }

    pub(super) fn set_always_external(&mut self, host: &str, enabled: bool) -> Result<(), &'static str> {
        let host = host.trim().to_ascii_lowercase();
        if !valid_host(&host) {
            return Err(UNAVAILABLE);
        }
        let prev = self.always_external.clone();
        self.always_external.retain(|h| h != &host);
        if enabled {
            if self.always_external.len() >= MAX_HOSTS {
                self.always_external = prev;
                return Err(UNAVAILABLE);
            }
            self.always_external.insert(0, host);
        }
        if let Err(err) = self.save() {
            self.always_external = prev;
            return Err(err);
        }
        Ok(())
    }

    pub(super) fn darkened_hosts(&self) -> &[String] {
        &self.darkened
    }

    pub(super) fn is_darkened(&self, url: &Url) -> bool {
        normalized_host(url).is_some_and(|h| self.darkened.contains(&h))
    }

    pub(super) fn set_darkened(&mut self, host: &str, enabled: bool) -> Result<(), &'static str> {
        let host = host.trim().to_ascii_lowercase();
        if !valid_host(&host) {
            return Err(UNAVAILABLE);
        }
        if enabled && is_canvas_app(&host) {
            return Ok(());
        }
        let prev = self.darkened.clone();
        self.darkened.retain(|h| h != &host);
        if enabled {
            if self.darkened.len() >= MAX_HOSTS {
                self.darkened = prev;
                return Err(UNAVAILABLE);
            }
            self.darkened.insert(0, host);
        }
        if let Err(err) = self.save() {
            self.darkened = prev;
            return Err(err);
        }
        Ok(())
    }

    pub(super) fn clear_host(&mut self, host: &str) -> Result<(), &'static str> {
        let host = host.trim().to_ascii_lowercase();
        if !valid_host(&host) {
            return Err(UNAVAILABLE);
        }
        let prev_ext = self.always_external.clone();
        let prev_dark = self.darkened.clone();
        self.always_external.retain(|h| h != &host);
        self.darkened.retain(|h| h != &host);
        if self.always_external == prev_ext && self.darkened == prev_dark {
            return Ok(());
        }
        if let Err(err) = self.save() {
            self.always_external = prev_ext;
            self.darkened = prev_dark;
            return Err(err);
        }
        Ok(())
    }

    pub(super) fn clear_all(&mut self) -> Result<(), &'static str> {
        if self.always_external.is_empty() && self.darkened.is_empty() {
            return Ok(());
        }
        let prev_ext = self.always_external.clone();
        let prev_dark = self.darkened.clone();
        self.always_external.clear();
        self.darkened.clear();
        if let Err(err) = self.save() {
            self.always_external = prev_ext;
            self.darkened = prev_dark;
            return Err(err);
        }
        Ok(())
    }

    fn site_summaries(&self) -> Vec<Value> {
        let mut hosts = std::collections::BTreeSet::new();
        for h in &self.always_external {
            hosts.insert(h.as_str());
        }
        for h in &self.darkened {
            hosts.insert(h.as_str());
        }
        hosts
            .into_iter()
            .map(|h| {
                json!({
                    "host": h,
                    "alwaysExternal": self.always_external.iter().any(|x| x == h),
                    "darkened": self.darkened.iter().any(|x| x == h),
                })
            })
            .collect()
    }

    pub(super) fn toggle_darkened(&mut self, host: &str) -> Result<bool, &'static str> {
        let host = host.trim().to_ascii_lowercase();
        if !valid_host(&host) {
            return Err(UNAVAILABLE);
        }
        let prev = self.darkened.clone();
        let enabled = if let Some(idx) = self.darkened.iter().position(|h| h == &host) {
            self.darkened.remove(idx);
            false
        } else {
            if is_canvas_app(&host) {
                return Ok(false);
            }
            if self.darkened.len() >= MAX_HOSTS {
                return Err(UNAVAILABLE);
            }
            self.darkened.insert(0, host);
            true
        };
        if let Err(err) = self.save() {
            self.darkened = prev;
            return Err(err);
        }
        Ok(enabled)
    }

    pub(super) fn snapshot(&self, current: Option<&Url>) -> Value {
        let host = current.and_then(normalized_host);
        let remembered = host
            .as_deref()
            .is_some_and(|h| self.always_external.iter().any(|x| x == h));
        let reason = current
            .and_then(handoff_reason)
            .or_else(|| remembered.then_some("You chose to always open this site in your default browser."));
        let darkened = host.as_deref().is_some_and(|h| self.darkened.iter().any(|x| x == h));
        let canvas = host.as_deref().is_some_and(is_canvas_app);
        json!({
            "alwaysExternal": self.always_external,
            "darkened": self.darkened,
            "sites": self.site_summaries(),
            "permissions": {
                "camera": "denied",
                "microphone": "denied",
                "location": "denied",
                "notifications": "denied",
                "clipboard": "denied",
            },
            "currentHost": host,
            "currentAlwaysExternal": remembered,
            "currentDarkened": darkened,
            "currentCanvas": canvas,
            "handoffReason": reason,
            "available": self.root.is_some(),
        })
    }

    /// Private tabs never apply saved per-site preferences: remembered
    /// external hosts and darken choices stay inactive there. Built-in
    /// default-browser-only sites still explain why they need handoff.
    pub(super) fn snapshot_for(&self, current: Option<&Url>, private: bool) -> Value {
        let mut snapshot = self.snapshot(current);
        if private {
            let builtin = current.and_then(handoff_reason);
            snapshot["currentAlwaysExternal"] = false.into();
            snapshot["currentDarkened"] = false.into();
            snapshot["handoffReason"] = builtin.into();
            snapshot["alwaysExternal"] = json!([]);
            snapshot["darkened"] = json!([]);
            snapshot["sites"] = json!([]);
        }
        snapshot
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_known_system_browser_only_hosts_and_paths() {
        for url in [
            "https://accounts.google.com/v3/signin",
            "https://mail.google.com/mail/u/0/",
            "https://meet.google.com/abc-defg-hij",
            "https://www.netflix.com/watch/123",
            "https://open.spotify.com/track/1",
            "https://example.org/oauth2/auth?client_id=1",
            "https://github.com/settings/passkeys",
        ] {
            let parsed = Url::parse(url).unwrap();
            assert!(handoff_reason(&parsed).is_some(), "expected handoff for {url}");
        }
        assert!(handoff_reason(&Url::parse("https://example.org/docs").unwrap()).is_none());
    }

    #[test]
    fn persists_remembered_external_hosts_and_darken_toggles_atomically() {
        let home = tempfile::tempdir().unwrap();
        let mut prefs = SitePrefs::new(Some(home.path().to_owned()));
        let gmail = Url::parse("https://mail.google.com/").unwrap();
        let docs = Url::parse("https://example.org/docs").unwrap();

        prefs.set_always_external("mail.google.com", true).unwrap();
        assert!(home.path().join(FILE).is_file());
        assert!(prefs.is_always_external(&gmail));
        assert!(prefs.toggle_darkened("example.org").unwrap());
        assert!(prefs.is_darkened(&docs));

        let reloaded = SitePrefs::new(Some(home.path().to_owned()));
        assert!(reloaded.is_always_external(&gmail));
        assert!(reloaded.is_darkened(&docs));

        let mut prefs2 = reloaded;
        prefs2.set_always_external("mail.google.com", false).unwrap();
        assert!(!prefs2.toggle_darkened("example.org").unwrap());
        let final_reload = SitePrefs::new(Some(home.path().to_owned()));
        assert!(!final_reload.is_always_external(&gmail));
        assert!(!final_reload.is_darkened(&docs));
    }

    #[test]
    fn private_tabs_do_not_apply_saved_site_preferences() {
        let home = tempfile::tempdir().unwrap();
        let mut prefs = SitePrefs::new(Some(home.path().to_owned()));
        prefs.set_always_external("example.org", true).unwrap();
        prefs.toggle_darkened("example.org").unwrap();
        let docs = Url::parse("https://example.org/docs").unwrap();

        let normal = prefs.snapshot_for(Some(&docs), false);
        assert_eq!(normal["currentAlwaysExternal"], true);
        assert_eq!(normal["currentDarkened"], true);
        assert_eq!(
            normal["handoffReason"],
            "You chose to always open this site in your default browser."
        );

        let private = prefs.snapshot_for(Some(&docs), true);
        assert_eq!(private["currentAlwaysExternal"], false);
        assert_eq!(private["currentDarkened"], false);
        assert!(private["handoffReason"].is_null());
        assert_eq!(private["alwaysExternal"], json!([]));
        assert_eq!(private["darkened"], json!([]));
        assert_eq!(private["sites"], json!([]));
        assert_eq!(private["permissions"]["camera"], "denied");

        // Built-in default-browser-only sites still explain the handoff.
        let signin = Url::parse("https://accounts.google.com/signin").unwrap();
        assert_eq!(
            prefs.snapshot_for(Some(&signin), true)["handoffReason"],
            "Google sign-in requires your default browser."
        );
    }

    #[test]
    fn site_summaries_and_reset_clear_all_persist_cleanly() {
        let home = tempfile::tempdir().unwrap();
        let mut prefs = SitePrefs::new(Some(home.path().to_owned()));
        prefs.set_always_external("mail.example.org", true).unwrap();
        prefs.set_darkened("mail.example.org", true).unwrap();
        prefs.set_darkened("docs.example.org", true).unwrap();

        let snap = prefs.snapshot_for(None, false);
        let sites = snap["sites"].as_array().unwrap();
        assert_eq!(sites.len(), 2);
        assert_eq!(sites[0]["host"], "docs.example.org");
        assert_eq!(sites[0]["alwaysExternal"], false);
        assert_eq!(sites[0]["darkened"], true);
        assert_eq!(sites[1]["host"], "mail.example.org");
        assert_eq!(sites[1]["alwaysExternal"], true);
        assert_eq!(sites[1]["darkened"], true);

        prefs.clear_host("mail.example.org").unwrap();
        assert_eq!(prefs.snapshot_for(None, false)["sites"].as_array().unwrap().len(), 1);

        prefs.clear_all().unwrap();
        let reloaded = SitePrefs::new(Some(home.path().to_owned()));
        assert!(reloaded.snapshot_for(None, false)["sites"]
            .as_array()
            .unwrap()
            .is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlinked_site_prefs_file() {
        use std::os::unix::fs::symlink;
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("browser");
        fs::create_dir_all(&dir).unwrap();
        let target = home.path().join("outside");
        fs::write(&target, b"untouched").unwrap();
        symlink(&target, dir.join(FILE)).unwrap();

        let mut prefs = SitePrefs::new(Some(dir));
        assert!(prefs.set_always_external("accounts.google.com", true).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"untouched");
    }
}
