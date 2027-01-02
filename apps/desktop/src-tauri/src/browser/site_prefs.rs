//! Per-site Browser preferences (remembered external-browser hosts, opt-in
//! Darken page hosts and zoom) plus known system-browser-only host detection.
//! Stored atomically with symlink/reparse-point refusal.
use super::library;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use tauri::Url;

const FILE: &str = "site-prefs.json";
const MAX_BYTES: usize = 32 * 1024;
pub(super) const MAX_HOSTS: usize = 256;

const UNAVAILABLE: &str = "Site preferences could not be saved. Check permissions and try again.";
const UNREADABLE: &str = "Site preferences could not be read. Check the Browser data folder and reopen Browser.";
const CHANGED: &str = "Site preferences changed elsewhere. Reopen Browser before saving.";

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StoredPrefs {
    always_external: Vec<String>,
    darkened: Vec<String>,
    /// Percent, only for sites that are not shown at 100. Left out when empty, so an older version can read the file.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    zoom: BTreeMap<String, i32>,
}

/// A site that has just refused a sign-in says so in its own address. Every other site is simply tried.
fn refusal(url: &Url) -> Option<&'static str> {
    let refused = url.host_str() == Some("accounts.google.com") && url.path().ends_with("/signin/rejected");
    refused.then_some("This site doesn’t allow sign-in here. Open it in your default browser.")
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
    host.len() <= 253
        && host.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

/// Whether the name of this site may be written down.
pub(super) fn can_remember(host: &str) -> bool {
    valid_host(host)
        && Url::parse(&format!("https://{host}/"))
            .ok()
            .and_then(|url| library::clean(&url))
            .is_some()
}

#[derive(Default)]
pub(super) struct SitePrefs {
    root: Option<PathBuf>,
    original: Option<Vec<u8>>,
    stored: StoredPrefs,
    notice: Option<&'static str>,
}

impl SitePrefs {
    pub(super) fn new(dir: Option<PathBuf>) -> Self {
        let Some(dir) = dir else {
            return Self::default();
        };
        Self::load(dir).unwrap_or_else(|| Self {
            notice: Some(UNREADABLE),
            ..Self::default()
        })
    }

    fn load(dir: PathBuf) -> Option<Self> {
        let original = library::read(&dir, FILE, MAX_BYTES).ok()?;
        let mut stored: StoredPrefs = match &original {
            // A positional array can decode as a struct but is not our file format.
            Some(bytes) if bytes.trim_ascii_start().starts_with(b"{") => serde_json::from_slice(bytes).ok()?,
            Some(_) => return None,
            None => StoredPrefs::default(),
        };
        // A filtered or truncated list is not safe to write back, even on reset.
        for hosts in [&mut stored.always_external, &mut stored.darkened] {
            if hosts.len() > MAX_HOSTS {
                return None;
            }
            let mut seen = std::collections::HashSet::new();
            for host in hosts {
                host.make_ascii_lowercase();
                if !valid_host(host) || !seen.insert(host.as_str()) {
                    return None;
                }
            }
        }
        let level = |(host, percent): (&String, &i32)| valid_host(host) && (50..=300).contains(percent);
        if stored.zoom.len() > MAX_HOSTS || !stored.zoom.iter().all(level) {
            return None;
        }
        Some(Self {
            root: Some(dir),
            original,
            stored,
            notice: None,
        })
    }

    fn change(&mut self, edit: impl FnOnce(&mut StoredPrefs) -> Result<(), &'static str>) -> Result<(), &'static str> {
        let mut next = self.stored.clone();
        let result = edit(&mut next).and_then(|()| self.save(next));
        self.notice = result.err();
        result
    }

    fn save(&mut self, next: StoredPrefs) -> Result<(), &'static str> {
        let dir = self.root.as_deref().ok_or(UNAVAILABLE)?;
        let pending = if self.stored == next {
            None
        } else {
            let bytes = serde_json::to_vec(&next).map_err(|_| UNAVAILABLE)?;
            if bytes.len() > MAX_BYTES {
                return Err(UNAVAILABLE);
            }
            Some((library::stage(dir, &bytes).map_err(|_| UNAVAILABLE)?, bytes))
        };
        if library::read(dir, FILE, MAX_BYTES).map_err(|_| UNAVAILABLE)? != self.original {
            return Err(CHANGED);
        }
        if let Some((stage, bytes)) = pending {
            library::publish(stage, dir.join(FILE), self.original.is_some()).map_err(|_| UNAVAILABLE)?;
            self.original = Some(bytes);
            self.stored = next;
        }
        Ok(())
    }

    pub(super) fn is_always_external(&self, url: &Url) -> bool {
        normalized_host(url).is_some_and(|h| self.stored.always_external.contains(&h))
    }

    pub(super) fn set_always_external(&mut self, host: &str, enabled: bool) -> Result<(), &'static str> {
        self.change(|next| Self::set(&mut next.always_external, host, enabled))
    }

    fn set(hosts: &mut Vec<String>, host: &str, enabled: bool) -> Result<(), &'static str> {
        let host = host.trim().to_ascii_lowercase();
        if !valid_host(&host) {
            return Err(UNAVAILABLE);
        }
        // An older choice must remain removable even if its host can no longer be saved.
        if enabled && !can_remember(&host) {
            return Err("Browser cannot remember preferences for this site.");
        }
        hosts.retain(|h| h != &host);
        if enabled {
            if hosts.len() >= MAX_HOSTS {
                return Err(UNAVAILABLE);
            }
            hosts.insert(0, host);
        }
        Ok(())
    }

    pub(super) fn darkened_hosts(&self) -> &[String] {
        &self.stored.darkened
    }

    pub(super) fn set_darkened(&mut self, host: &str, enabled: bool) -> Result<(), &'static str> {
        let host = host.trim().to_ascii_lowercase();
        if enabled && is_canvas_app(&host) {
            return Ok(());
        }
        self.change(|next| Self::set(&mut next.darkened, &host, enabled))
    }

    /// The zoom of a site in percent.
    pub(super) fn zoom(&self, host: &str) -> i32 {
        self.stored.zoom.get(host).copied().unwrap_or(100)
    }

    #[cfg(any(test, feature = "project-preview"))]
    /// A site whose name may not be kept is zoomed in its tab only, which needs no message.
    pub(super) fn set_zoom(&mut self, host: &str, percent: i32) -> Result<(), &'static str> {
        if !can_remember(host) {
            return Ok(());
        }
        self.change(|next| {
            next.zoom.remove(host);
            if percent != 100 {
                if next.zoom.len() >= MAX_HOSTS {
                    return Err(UNAVAILABLE);
                }
                next.zoom.insert(host.to_owned(), percent);
            }
            Ok(())
        })
    }

    pub(super) fn clear_host(&mut self, host: &str) -> Result<(), &'static str> {
        self.change(|next| {
            next.zoom.remove(&host.trim().to_ascii_lowercase());
            Self::set(&mut next.always_external, host, false)?;
            Self::set(&mut next.darkened, host, false)
        })
    }

    pub(super) fn clear_all(&mut self) -> Result<(), &'static str> {
        self.change(|next| {
            *next = StoredPrefs::default();
            Ok(())
        })
    }

    fn site_summaries(&self) -> Vec<Value> {
        let mut hosts = std::collections::BTreeSet::new();
        for h in &self.stored.always_external {
            hosts.insert(h.as_str());
        }
        for h in &self.stored.darkened {
            hosts.insert(h.as_str());
        }
        hosts.extend(self.stored.zoom.keys().map(String::as_str));
        hosts
            .into_iter()
            .map(|h| {
                json!({
                    "host": h,
                    "alwaysExternal": self.stored.always_external.iter().any(|x| x == h),
                    "darkened": self.stored.darkened.iter().any(|x| x == h),
                    "zoom": self.zoom(h),
                })
            })
            .collect()
    }

    pub(super) fn toggle_darkened(&mut self, host: &str) -> Result<bool, &'static str> {
        let host = host.trim().to_ascii_lowercase();
        self.set_darkened(&host, !self.stored.darkened.contains(&host))?;
        Ok(self.stored.darkened.contains(&host))
    }

    pub(super) fn snapshot(&self, current: Option<&Url>) -> Value {
        let host = current.and_then(normalized_host);
        let remembered = host
            .as_deref()
            .is_some_and(|h| self.stored.always_external.iter().any(|x| x == h));
        let reason = current
            .and_then(refusal)
            .or_else(|| remembered.then_some("You chose to always open this site in your default browser."));
        let darkened = host
            .as_deref()
            .is_some_and(|h| self.stored.darkened.iter().any(|x| x == h));
        let canvas = host.as_deref().is_some_and(is_canvas_app);
        json!({
            "alwaysExternal": self.stored.always_external,
            "darkened": self.stored.darkened,
            "notice": self.notice,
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
    /// external hosts and darken choices stay inactive there. A
    /// refused sign-in is still explained.
    pub(super) fn snapshot_for(&self, current: Option<&Url>, private: bool) -> Value {
        let mut snapshot = self.snapshot(current);
        if private {
            let refused = current.and_then(refusal);
            snapshot["notice"] = Value::Null;
            snapshot["currentAlwaysExternal"] = false.into();
            snapshot["currentDarkened"] = false.into();
            snapshot["handoffReason"] = refused.into();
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
    use std::fs;

    #[test]
    fn only_a_refused_sign_in_points_to_the_default_browser() {
        let reason = |url: &str| refusal(&Url::parse(url).unwrap());
        assert!(reason("https://accounts.google.com/v3/signin/rejected?continue=x").is_some());
        for url in [
            "https://accounts.google.com/v3/signin/identifier",
            "https://www.netflix.com/watch/123",
            "https://example.org/oauth2/auth?client_id=1",
            "https://example.org/signin/rejected",
        ] {
            assert!(reason(url).is_none(), "{url}");
        }
    }

    #[test]
    fn persists_remembered_external_hosts_and_darken_toggles_atomically() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().canonicalize().unwrap();
        let mut prefs = SitePrefs::new(Some(dir.clone()));
        let gmail = Url::parse("https://mail.google.com/").unwrap();

        prefs.set_always_external("mail.google.com", true).unwrap();
        assert!(home.path().join(FILE).is_file());
        assert!(prefs.is_always_external(&gmail));
        assert!(prefs.toggle_darkened("example.org").unwrap());
        assert!(prefs.darkened_hosts().contains(&"example.org".to_owned()));

        let reloaded = SitePrefs::new(Some(dir.clone()));
        assert!(reloaded.is_always_external(&gmail));
        assert!(reloaded.darkened_hosts().contains(&"example.org".to_owned()));

        let mut prefs2 = reloaded;
        prefs2.set_always_external("mail.google.com", false).unwrap();
        assert!(!prefs2.toggle_darkened("example.org").unwrap());
        let final_reload = SitePrefs::new(Some(dir));
        assert!(!final_reload.is_always_external(&gmail));
        assert!(!final_reload.darkened_hosts().contains(&"example.org".to_owned()));
    }

    #[test]
    fn private_hosts_cannot_be_added_but_an_older_choice_can_be_removed() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().canonicalize().unwrap();
        let file = dir.join(FILE);
        let mut prefs = SitePrefs::new(Some(dir.clone()));
        for host in [
            "123456.example.org",
            "idp.example.org",
            "token.example.org",
            "localhost",
            "127.0.0.1",
        ] {
            assert!(prefs.toggle_darkened(host).is_err());
            assert!(prefs.set_always_external(host, true).is_err());
        }
        assert!(!file.exists());
        let older =
            json!({"alwaysExternal": ["123456.example.org"], "darkened": ["example.org", "123456.example.org"]});
        fs::write(&file, older.to_string()).unwrap();
        let mut prefs = SitePrefs::new(Some(dir));
        prefs.clear_host("123456.example.org").unwrap();
        let saved: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(saved, json!({"alwaysExternal": [], "darkened": ["example.org"]}));
    }

    #[test]
    fn a_site_keeps_its_zoom_until_it_is_reset() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().canonicalize().unwrap();
        let mut prefs = SitePrefs::new(Some(dir.clone()));
        prefs.set_zoom("news.example.org", 130).unwrap();
        prefs.set_zoom("token.example.org", 150).unwrap();
        let mut prefs = SitePrefs::new(Some(dir.clone()));
        assert_eq!(prefs.zoom("news.example.org"), 130);
        assert_eq!(prefs.zoom("example.org"), 100);
        assert_eq!(prefs.zoom("token.example.org"), 100);
        prefs.set_zoom("news.example.org", 100).unwrap();
        // The file is again one that an older version can read.
        let saved: Value = serde_json::from_slice(&fs::read(dir.join(FILE)).unwrap()).unwrap();
        assert_eq!(saved, json!({"alwaysExternal": [], "darkened": []}));
    }

    #[test]
    fn private_tabs_do_not_apply_saved_site_preferences() {
        let home = tempfile::tempdir().unwrap();
        let mut prefs = SitePrefs::new(Some(home.path().canonicalize().unwrap()));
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

        // A refused sign-in is still explained.
        let signin = Url::parse("https://accounts.google.com/v3/signin/rejected").unwrap();
        assert_eq!(
            prefs.snapshot_for(Some(&signin), true)["handoffReason"],
            "This site doesn’t allow sign-in here. Open it in your default browser."
        );
    }

    #[test]
    fn site_summaries_and_reset_clear_all_persist_cleanly() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().canonicalize().unwrap();
        let mut prefs = SitePrefs::new(Some(dir.clone()));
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
        let reloaded = SitePrefs::new(Some(dir));
        assert!(reloaded.snapshot_for(None, false)["sites"]
            .as_array()
            .unwrap()
            .is_empty());
    }

    #[test]
    fn damaged_or_unrecognised_preferences_survive_edits_and_resets() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().canonicalize().unwrap();
        let file = dir.join(FILE);
        let many: Vec<_> = (0..=MAX_HOSTS).map(|i| format!("site{i}.org")).collect();
        for text in [
            "{".to_owned(),
            json!([["example.org"], []]).to_string(),
            json!({"alwaysExternal": [], "darkened": [], "newSetting": true}).to_string(),
            json!({"alwaysExternal": ["example.org", "bad host"], "darkened": []}).to_string(),
            json!({"alwaysExternal": ["-broken.org"], "darkened": []}).to_string(),
            json!({"alwaysExternal": [], "darkened": ["example.org", "Example.org"]}).to_string(),
            json!({"alwaysExternal": many, "darkened": []}).to_string(),
            "x".repeat(MAX_BYTES + 1),
        ] {
            fs::write(&file, &text).unwrap();
            let mut prefs = SitePrefs::new(Some(dir.clone()));
            assert_eq!(prefs.snapshot(None)["available"], false);
            assert_eq!(prefs.snapshot(None)["notice"], UNREADABLE);
            assert!(prefs.clear_host("example.org").is_err());
            assert!(prefs.clear_all().is_err());
            assert!(prefs.toggle_darkened("example.org").is_err());
            assert!(prefs.set_always_external("example.org", true).is_err());
            assert_eq!(prefs.snapshot(None)["sites"], json!([]));
            assert_eq!(fs::read_to_string(&file).unwrap(), text);
        }
    }

    #[test]
    fn a_newer_site_list_survives_reset_and_the_failure_is_visible() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().canonicalize().unwrap().join("browser");
        let mut prefs = SitePrefs::new(Some(dir.clone()));
        prefs.clear_all().unwrap();
        assert!(!dir.exists());
        prefs.set_always_external("example.org", true).unwrap();
        let mut other = SitePrefs::new(Some(dir.clone()));
        other.toggle_darkened("example.org").unwrap();
        let file = dir.join(FILE);
        let newer = fs::read(&file).unwrap();
        assert_eq!(prefs.clear_all(), Err(CHANGED));
        assert_eq!(prefs.clear_host("example.org"), Err(CHANGED));
        assert_eq!(prefs.toggle_darkened("example.org"), Err(CHANGED));
        assert_eq!(prefs.snapshot(None)["alwaysExternal"], json!(["example.org"]));
        assert!(prefs.darkened_hosts().is_empty());
        assert_eq!(prefs.snapshot_for(None, false)["notice"], CHANGED);
        assert!(prefs.snapshot_for(None, true)["notice"].is_null());
        assert_eq!(fs::read(&file).unwrap(), newer);
        fs::remove_file(&file).unwrap();
        assert_eq!(prefs.clear_all(), Err(CHANGED));
        assert!(!file.exists());
    }

    #[test]
    fn a_missing_data_folder_cannot_report_an_unsaved_change_as_saved() {
        let mut prefs = SitePrefs::new(None);
        assert_eq!(prefs.set_darkened("example.org", true), Err(UNAVAILABLE));
        assert_eq!(prefs.snapshot(None)["notice"], UNAVAILABLE);
        assert!(prefs.darkened_hosts().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlinked_site_prefs_file() {
        use std::os::unix::fs::symlink;
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().canonicalize().unwrap().join("browser");
        fs::create_dir_all(&dir).unwrap();
        let target = home.path().join("outside");
        fs::write(&target, b"untouched").unwrap();
        symlink(&target, dir.join(FILE)).unwrap();

        let mut prefs = SitePrefs::new(Some(dir));
        assert!(prefs.set_always_external("accounts.google.com", true).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"untouched");
    }
}
