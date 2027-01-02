//! Optional list of open tabs for the next start. Nothing is written until the
//! person asks for it. Only cleaned public HTTPS addresses from non-private
//! tabs are stored. Private tabs, queries, fragments, internal schemes and
//! opaque paths are never persisted. A page with such an address is kept as
//! the start page of its site. Restored tabs start suspended so restoring a session
//! makes zero network requests until the user activates a tab.
use super::{library, profile_id::Id, project, Tabs};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use tauri::Url;

const FILE: &str = "session-v1.json";
const MAX_BYTES: usize = 32 * 1024;
const MAX_TABS: usize = 32;
const MAX_TITLE_CHARS: usize = 80;
const UNREADABLE: &str = "The saved tabs could not be read. Check the Browser data folder and reopen Browser.";
const PARTIAL: &str = "Only part of the saved session could be read. The original list will stay unchanged.";
const CHANGED: &str = "The saved tabs changed elsewhere. Reopen Browser before saving.";
const UNSAVED: &str = "Open tabs could not be saved for next time. Check the Browser data folder.";
const NOT_REMOVED: &str = "The saved tabs could not be removed. Check the Browser data folder and reopen Browser.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SavedTab {
    pub url: String,
    pub title: String,
    pub pinned: bool,
    pub suspended: bool,
    #[serde(default, with = "profile", skip_serializing_if = "Option::is_none")]
    pub profile: Option<Id>,
}

/// The identifier of a profile, as the list of profiles writes it.
mod profile {
    use super::super::profile_id::{identifier, spell, Id};
    use serde::{de::Error, Deserialize, Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(id: &Option<Id>, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&id.map(spell).unwrap_or_default())
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Id>, D::Error> {
        let text = String::deserialize(from)?;
        identifier(&text)
            .map(Some)
            .ok_or_else(|| D::Error::custom("not an identifier"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SavedSession {
    pub tabs: Vec<SavedTab>,
    pub active: usize,
    #[serde(default)]
    pub split: Option<(usize, usize)>,
}

// Titles from older sessions can contain private words even on a public page.
fn site_title(clean: &Url) -> String {
    clean
        .host_str()
        .unwrap_or("Page")
        .chars()
        .take(MAX_TITLE_CHARS)
        .collect()
}

/// Validates and normalizes a loaded session, dropping any URL that fails
/// `library::clean` (private/internal/opaque/query/fragment) and fixing indices.
fn validate(raw: &SavedSession) -> Option<SavedSession> {
    let mut index_map: Vec<Option<usize>> = Vec::with_capacity(raw.tabs.len());
    let mut tabs = Vec::new();
    for entry in &raw.tabs {
        if tabs.len() >= MAX_TABS {
            index_map.push(None);
            continue;
        }
        let Ok(parsed) = Url::parse(&entry.url) else {
            index_map.push(None);
            continue;
        };
        let Some(clean) = library::clean(&parsed) else {
            index_map.push(None);
            continue;
        };
        if clean != parsed {
            index_map.push(None);
            continue;
        }
        index_map.push(Some(tabs.len()));
        tabs.push(SavedTab {
            url: clean.to_string(),
            title: site_title(&clean),
            pinned: entry.pinned,
            suspended: entry.suspended,
            profile: entry.profile,
        });
    }
    if tabs.is_empty() {
        return None;
    }
    let active = index_map
        .get(raw.active)
        .copied()
        .flatten()
        .unwrap_or(0)
        .min(tabs.len() - 1);
    let split = raw.split.and_then(|(a, b)| {
        let left = index_map.get(a).copied().flatten()?;
        let right = index_map.get(b).copied().flatten()?;
        (left != right && (left == active || right == active)).then_some((left, right))
    });
    Some(SavedSession { tabs, active, split })
}

#[derive(Default)]
pub(super) struct SessionStore {
    root: Option<PathBuf>,
    enabled: bool,
    // Compare the actual file, not a cleaned-up representation of it.
    original: Option<Vec<u8>>,
    protected: bool,
    previous: Option<SavedSession>,
    restoring: bool,
    /// What this window last wrote, so an unchanged list costs no disk write.
    written: Option<SavedSession>,
    restored: bool,
    notice: Option<String>,
}

impl SessionStore {
    pub(super) fn new(root: Option<PathBuf>, enabled: bool) -> Self {
        let mut store = Self {
            root,
            ..Self::default()
        };
        store.enable(enabled);
        store
    }

    fn load(&mut self) -> Result<(), &'static str> {
        let dir = self.root.as_deref().ok_or(UNREADABLE)?;
        let Some(bytes) = library::read(dir, FILE, MAX_BYTES).map_err(|_| UNREADABLE)? else {
            return Ok(());
        };
        let raw: SavedSession = serde_json::from_slice(&bytes).map_err(|_| UNREADABLE)?;
        // Struct decoding also accepts positional arrays. Check the object shapes
        // separately; decoding only from Value would hide duplicate fields.
        let shape: Value = serde_json::from_slice(&bytes).map_err(|_| UNREADABLE)?;
        let tabs = shape["tabs"].as_array().ok_or(UNREADABLE)?;
        if !tabs.iter().all(Value::is_object) {
            return Err(UNREADABLE);
        }
        let saved = validate(&raw).ok_or(UNREADABLE)?;
        let complete = saved == raw;
        self.previous = Some(saved);
        self.original = Some(bytes);
        if !complete {
            return Err(PARTIAL);
        }
        Ok(())
    }

    /// Ordinary toolbar actions repeat the current setting. Only a transition
    /// to off is a request to remove the list.
    pub(super) fn enable(&mut self, enabled: bool) {
        if self.enabled == enabled {
            return;
        }
        self.enabled = enabled;
        if enabled {
            if self.protected {
                self.notice = Some(UNREADABLE.into());
                return;
            }
            if let Err(message) = self.load() {
                self.protected = true;
                self.notice = Some(message.into());
            }
        } else {
            self.forget();
            self.previous = None;
            self.original = None;
            self.written = None;
        }
    }

    /// Drops the saved list. Tabs that are still open are saved again by the
    /// next change while the choice is on.
    pub(super) fn forget(&mut self) {
        self.restoring = false;
        self.restored = false;
        if self.remove().is_err() {
            self.protected = true;
            self.notice = Some(NOT_REMOVED.into());
            return;
        }
        self.previous = None;
        self.original = None;
        self.written = None;
    }

    fn remove(&self) -> Result<(), ()> {
        if self.protected {
            return Err(());
        }
        let dir = self.root.as_deref().ok_or(())?;
        let current = library::read(dir, FILE, MAX_BYTES).map_err(|_| ())?;
        if current.is_none() {
            return Ok(());
        }
        if current != self.original {
            return Err(());
        }
        fs::remove_file(dir.join(FILE)).map_err(|_| ())
    }

    /// Collects only non-private tabs with clean public HTTPS URLs.
    pub(super) fn collect<V>(tabs: &Tabs<V>) -> Option<SavedSession> {
        let active_id = tabs.readers.active().id;
        let panes = tabs.readers.panes().map(|(left, right)| (left.id, right.id));
        let mut saved_tabs = Vec::new();
        let mut active_idx: Option<usize> = None;
        let mut ids = Vec::new();
        for tab in &tabs.readers.slots {
            // One extra eligible tab lets the writer refuse a partial list.
            if saved_tabs.len() > MAX_TABS {
                break;
            }
            // Strict privacy invariant: never persist private tabs or local sessions.
            if tab.private || tab.local_project() {
                continue;
            }
            let Some(url) = tab.url() else {
                continue;
            };
            let Some(clean) = project::handoff(&url, tab) else {
                continue;
            };
            let idx = saved_tabs.len();
            if tab.id == active_id {
                active_idx = Some(idx);
            }
            ids.push(tab.id);
            saved_tabs.push(SavedTab {
                url: clean.to_string(),
                title: site_title(&clean),
                pinned: tab.pinned,
                suspended: !tab.loaded(),
                profile: tab.profile,
            });
        }
        if saved_tabs.is_empty() {
            return None;
        }
        let active = active_idx.unwrap_or(0).min(saved_tabs.len() - 1);
        let place = |id| ids.iter().position(|&saved| saved == id);
        let split = panes.and_then(|(left, right)| Some((place(left)?, place(right)?)));
        Some(SavedSession {
            tabs: saved_tabs,
            active,
            split,
        })
    }

    pub(super) fn save<V>(&mut self, tabs: &Tabs<V>) {
        if !self.enabled || (self.protected && !self.restoring) {
            return;
        }
        let current = Self::collect(tabs);
        if let Some(previous) = &self.previous {
            if !std::mem::take(&mut self.restoring) {
                if current.is_some() && self.notice.is_none() {
                    self.notice = Some("Restore or dismiss the previous session before saving new tabs.".into());
                }
                return;
            }
            // The bounded save list can omit restored tabs in a full window.
            // Check the window itself, counting duplicate addresses separately.
            let mut remaining: Vec<_> = previous.tabs.iter().collect();
            for tab in &tabs.readers.slots {
                if tab.private || tab.loaded() || !tab.suspended {
                    continue;
                }
                let Some(url) = tab.url() else { continue };
                if let Some(i) = remaining
                    .iter()
                    .position(|t| t.url == url.as_str() && t.pinned == tab.pinned)
                {
                    remaining.swap_remove(i);
                }
            }
            if !remaining.is_empty() {
                self.notice = Some("Not all tabs reopened. The previous session is still available.".into());
                return;
            }
            let count = previous.tabs.len();
            self.previous = None;
            self.restored = !self.protected;
            self.notice = Some(if self.protected {
                PARTIAL.into()
            } else if count == 1 {
                "Restored 1 tab. It loads when you open it.".into()
            } else {
                format!("Restored {count} tabs. Each one loads when you open it.")
            });
        }
        if self.protected {
            return;
        }
        let Some(session) = current else {
            if self.original.is_some() {
                self.forget();
            }
            return;
        };
        if self.written.as_ref() == Some(&session) {
            return;
        }
        match self.write(&session) {
            Ok(()) => self.written = Some(session),
            Err(message) => self.notice = Some(message.into()),
        }
    }

    fn write(&mut self, session: &SavedSession) -> Result<(), &'static str> {
        let dir = self.root.as_deref().ok_or(UNSAVED)?;
        let bytes = serde_json::to_vec(session).map_err(|_| UNSAVED)?;
        if session.tabs.len() > MAX_TABS || bytes.len() > MAX_BYTES {
            return Err("There are too many tabs to save. Close some tabs and try again.");
        }
        let stage = library::stage(dir, &bytes).map_err(|_| UNSAVED)?;
        let current = library::read(dir, FILE, MAX_BYTES).map_err(|_| UNSAVED)?;
        if current.is_some() && current != self.original {
            return Err(CHANGED);
        }
        library::publish(stage, dir.join(FILE), current.is_some()).map_err(|_| UNSAVED)?;
        self.original = Some(bytes);
        Ok(())
    }

    pub(super) fn take_previous(&mut self) -> Option<SavedSession> {
        let session = self.previous.as_ref()?;
        let dir = self.root.as_deref()?;
        if !library::read(dir, FILE, MAX_BYTES).is_ok_and(|current| current == self.original) {
            self.notice = Some(CHANGED.into());
            return None;
        }
        self.restoring = true;
        Some(session.clone())
    }

    pub(super) fn dismiss(&mut self) {
        if self.previous.is_some() {
            self.forget();
            if self.previous.is_none() {
                self.notice = Some("Dismissed previous session.".into());
            }
        }
    }

    pub(super) fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }

    pub(super) fn snapshot(&self, private: bool) -> Value {
        if private {
            return json!({
                "canRestore": false,
                "tabCount": 0,
                "restored": false,
                "enabled": false,
                "available": false,
            });
        }
        let count = self.previous.as_ref().map_or(0, |s| s.tabs.len());
        json!({
            "canRestore": count > 0,
            "tabCount": count,
            "restored": self.restored,
            "enabled": self.enabled,
            "available": self.root.is_some() && !self.protected,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> (tempfile::TempDir, PathBuf) {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().canonicalize().unwrap().join("browser");
        (home, dir)
    }

    fn reading(address: &str) -> Tabs<()> {
        let mut tabs = Tabs::<()>::default();
        tabs.readers.active_mut().visit(Url::parse(address).unwrap());
        tabs
    }

    #[test]
    fn sensitive_addresses_never_reach_saved_files_recents_or_external_review() {
        use super::super::library::Library;

        let (_home, root) = root();
        fs::create_dir(&root).unwrap();
        let mut cases = 0;
        let mut misses = [0; 6];
        for n in 0..10 {
            let id = format!("k{n}RzmBv");
            let site = format!("site{n}.example.org");
            let origin = format!("https://{site}/");
            // A callback without an earlier ordinary site has no safe handoff,
            // not even its own host. Other risky links can at most keep the host.
            for (input, callback) in [
                (format!("https://user:{id}@{site}/"), false),
                (format!("{origin}?access_token={id}"), true),
                (format!("{origin}?%63ode={id}"), true),
                (format!("{origin}?client_id={id}"), true),
                (format!("{origin}#id_token={id}"), true),
                (format!("{origin}?form={id}"), false),
                (format!("{origin}#{id}"), false),
                (format!("{origin}oauth2/authorize/{id}"), true),
                (format!("{origin}Callback/{id}"), true),
                (format!("{origin}saml/acs/{id}"), true),
                (format!("{origin}sign-in/{id}"), true),
                (format!("https://idp.{site}/"), true),
                (format!("{origin}invite/{id}"), false),
                (format!("{origin}%72eset/{id}"), false),
                (format!("{origin}share/{id}"), false),
                (format!("{origin}d/{id}"), false),
                (format!("{origin}join/{id}"), false),
                (format!("{origin}redirect/{id}"), false),
                (format!("{origin}{id}"), false),
                (format!("{origin}{}", id.repeat(4)), false),
            ] {
                cases += 1;
                let dir = root.join(cases.to_string());
                let mut tabs = reading(&input);
                let tab = tabs.readers.active();
                let url = &tab.url().unwrap();
                let safe = |value: &str| !callback && value == origin;
                let mut library = Library::new(Some(dir.clone()));
                library.handle("history-on", None).unwrap();
                library.visit(url);
                let _ = library.handle("bookmark", Some(url));
                let snapshot = library.snapshot(None);
                let leaked = |rows: &Value| {
                    rows.as_array()
                        .unwrap()
                        .iter()
                        .any(|row| !safe(row["url"].as_str().unwrap()))
                };
                misses[0] += usize::from(leaked(&snapshot["history"]));
                let reopened = Library::new(Some(dir.clone())).snapshot(None);
                assert_eq!(reopened["available"], true);
                assert!(reopened["history"].as_array().unwrap().is_empty());
                misses[1] += usize::from(leaked(&reopened["bookmarks"]));
                SessionStore::new(Some(dir.clone()), true).save(&tabs);
                let saved = SessionStore::new(Some(dir.clone()), true).take_previous();
                misses[2] +=
                    usize::from(saved.is_some_and(|s| s.tabs.iter().any(|t| !safe(&t.url) || t.title != site)));
                misses[3] += usize::from(project::handoff(url, tab).is_some_and(|u| !safe(u.as_str())));
                tabs.tab("close-tab", 1);
                misses[4] += usize::from(tabs.reopen(None).is_some_and(|u| !safe(u.as_str())));
                if dir.exists() {
                    misses[5] += usize::from(fs::read_dir(&dir).unwrap().any(|entry| {
                        let bytes = fs::read_to_string(entry.unwrap().path()).unwrap();
                        bytes.contains(&id) || bytes.contains(&input) || callback
                    }));
                }
            }
        }
        assert_eq!(cases, 200);
        assert_eq!(
            misses, [0; 6],
            "history, bookmarks, session, handoff, closed, raw files"
        );
    }

    #[test]
    fn ordinary_links_keep_their_public_paths_but_not_unreviewed_queries() {
        use super::super::library::Library;

        let (_home, dir) = root();
        let mut library = Library::new(Some(dir.clone()));
        let mut store = SessionStore::new(Some(dir.clone()), true);
        let mut tabs = Tabs::<()>::default();
        for (host, path, query) in [
            ("papers", "papers/trees", ""),
            ("video", "watch", "?v=trees"),
            ("shop", "products/boots", ""),
            ("maps", "map", "?place=park"),
            ("forum", "topics/gardening", ""),
            ("docs", "docs/start", ""),
            ("search", "search", "?q=trees"),
        ] {
            let expected = format!("https://{host}.example.org/{path}");
            let url = Url::parse(&format!("{expected}{query}")).unwrap();
            library.handle("bookmark", Some(&url)).unwrap();
            assert!(project::handoff(&url, tabs.readers.active()).is_some_and(|u| u.as_str() == expected));
            tabs.start(false);
            tabs.readers.active_mut().visit(url);
            store.save(&tabs);
            let saved = Library::new(Some(dir.clone())).snapshot(None);
            assert!(saved["bookmarks"][0]["url"] == expected);
        }
        let saved = SessionStore::new(Some(dir), true).take_previous().unwrap();
        // An address with a query is saved without it, so no tab is missing.
        assert_eq!(saved.tabs.len(), 7);
        assert!(saved.tabs.iter().all(|t| !t.url.contains('?')));
    }

    #[test]
    fn a_legacy_title_cannot_expose_private_text_when_reopening() {
        let (_home, dir) = root();
        fs::create_dir(&dir).unwrap();
        let mut session = SessionStore::collect(&reading("https://example.org/guide")).unwrap();
        session.tabs[0].title = "Private correspondence".into();
        let original = serde_json::to_vec(&session).unwrap();
        fs::write(dir.join(FILE), &original).unwrap();
        let mut store = SessionStore::new(Some(dir.clone()), true);
        let saved = store.take_previous().unwrap();
        assert!(saved.tabs[0].title == "example.org");
        assert!(fs::read(dir.join(FILE)).unwrap() == original);
    }

    #[test]
    fn open_tabs_are_written_only_on_request_and_removed_when_turned_off() {
        let (_home, dir) = root();
        let tabs = reading("https://docs.example.org/guide");
        let mut store = SessionStore::new(Some(dir.clone()), false);
        store.save(&tabs);
        assert!(!dir.exists());

        store.enable(true);
        store.save(&tabs);
        assert!(dir.join(FILE).is_file());
        assert_eq!(store.take_notice(), None);

        store.enable(false);
        store.save(&tabs);
        assert!(!dir.join(FILE).exists());
        assert_eq!(SessionStore::new(Some(dir), true).snapshot(false)["canRestore"], false);
    }

    #[test]
    fn a_disabled_store_waits_for_opt_in_before_reading_an_existing_list() {
        let (_home, dir) = root();
        let tabs = reading("https://docs.example.org/guide");
        SessionStore::new(Some(dir.clone()), true).save(&tabs);
        let mut store = SessionStore::new(Some(dir.clone()), false);
        store.enable(false);
        assert!(store.take_previous().is_none());
        assert!(store.take_notice().is_none());
        assert!(dir.join(FILE).exists());
        store.enable(true);
        assert_eq!(store.snapshot(false)["canRestore"], true);
        store.enable(false);
        assert!(store.take_previous().is_none());
        assert!(!dir.join(FILE).exists());
    }

    #[test]
    fn damaged_or_unrecognised_sessions_survive_autosave_forget_and_opt_out() {
        let (_home, dir) = root();
        fs::create_dir(&dir).unwrap();
        let file = dir.join(FILE);
        let tabs = SessionStore::collect(&reading("https://example.org/")).unwrap().tabs;
        for text in [
            "{".to_owned(),
            json!([tabs, 0, null]).to_string(),
            format!(r#"{{"tabs":{},"active":1,"active":0}}"#, json!(tabs)),
            json!({"tabs": [["https://example.org/", "example.org", false, true]], "active": 0}).to_string(),
            json!({"tabs": [], "active": 0}).to_string(),
            json!({"tabs": [], "active": 0, "version": 2}).to_string(),
            json!({"tabs": [{"url": "about:blank", "title": "", "pinned": false, "suspended": true}], "active": 0})
                .to_string(),
            "x".repeat(MAX_BYTES + 1),
        ] {
            fs::write(&file, &text).unwrap();
            let mut store = SessionStore::new(Some(dir.clone()), false);
            assert!(store.take_notice().is_none());
            store.enable(true);
            assert_eq!(store.take_notice().as_deref(), Some(UNREADABLE));
            assert_eq!(store.snapshot(false)["available"], false);
            assert!(store.take_previous().is_none());
            store.save(&Tabs::<()>::default());
            store.save(&reading("https://example.org/new"));
            store.dismiss();
            store.forget();
            assert_eq!(store.take_notice().as_deref(), Some(NOT_REMOVED));
            store.enable(false);
            assert_eq!(store.take_notice().as_deref(), Some(NOT_REMOVED));
            assert_eq!(fs::read_to_string(&file).unwrap(), text);
        }
    }

    #[test]
    fn a_stale_window_cannot_restore_replace_or_forget_a_newer_list() {
        let (_home, dir) = root();
        let mut empty = SessionStore::new(Some(dir.clone()), true);
        let mut writer = SessionStore::new(Some(dir.clone()), true);
        let first = reading("https://example.org/first");
        writer.save(&first);
        let mut stale = SessionStore::new(Some(dir.clone()), true);
        writer.save(&reading("https://example.org/new"));
        let file = dir.join(FILE);
        let newer = fs::read(&file).unwrap();
        empty.save(&first);
        assert_eq!(empty.take_notice().as_deref(), Some(CHANGED));
        assert!(stale.take_previous().is_none());
        assert_eq!(stale.take_notice().as_deref(), Some(CHANGED));
        stale.dismiss();
        assert_eq!(stale.take_notice().as_deref(), Some(NOT_REMOVED));
        stale.forget();
        stale.enable(false);
        stale.enable(true);
        stale.enable(false);
        assert_eq!(fs::read(&file).unwrap(), newer);
        fs::write(&file, b"broken").unwrap();
        writer.save(&first);
        assert!(writer.take_notice().is_some());
        writer.save(&Tabs::<()>::default());
        assert_eq!(writer.take_notice().as_deref(), Some(NOT_REMOVED));
        assert_eq!(fs::read(&file).unwrap(), b"broken");
    }

    #[test]
    fn a_failed_restore_keeps_the_reason_when_current_tabs_are_saved() {
        let (_home, dir) = root();
        let mut writer = SessionStore::new(Some(dir.clone()), true);
        writer.save(&reading("https://example.org/first"));
        let mut stale = SessionStore::new(Some(dir.clone()), true);
        writer.save(&reading("https://example.org/new"));
        let newer = fs::read(dir.join(FILE)).unwrap();

        assert!(stale.take_previous().is_none());
        stale.save(&reading("https://example.org/current"));
        assert_eq!(stale.take_notice().as_deref(), Some(CHANGED));
        assert_eq!(fs::read(dir.join(FILE)).unwrap(), newer);
    }

    #[test]
    fn a_failed_retry_explains_why_the_tabs_are_still_unsaved() {
        let (_home, dir) = root();
        let mut store = SessionStore::new(Some(dir.clone()), true);
        let tabs = reading("https://example.org/current");
        fs::write(&dir, "blocked").unwrap();
        store.save(&tabs);
        assert_eq!(store.take_notice().as_deref(), Some(UNSAVED));
        fs::remove_file(&dir).unwrap();
        SessionStore::new(Some(dir.clone()), true).save(&reading("https://example.org/new"));
        let newer = fs::read(dir.join(FILE)).unwrap();
        store.save(&tabs);
        assert_eq!(store.take_notice().as_deref(), Some(CHANGED));
        assert_eq!(fs::read(dir.join(FILE)).unwrap(), newer);
    }

    #[test]
    fn forgetting_history_drops_addresses_that_are_no_longer_open() {
        let (_home, dir) = root();
        let mut store = SessionStore::new(Some(dir.clone()), true);
        store.save(&reading("https://docs.example.org/closed"));
        let mut store = SessionStore::new(Some(dir.clone()), true);
        assert_eq!(store.snapshot(false)["canRestore"], true);
        store.forget();
        store.save(&Tabs::<()>::default());
        assert_eq!(store.snapshot(false)["canRestore"], false);
        assert!(!dir.join(FILE).exists());
    }

    #[test]
    fn an_unchanged_list_is_not_written_again() {
        let (_home, dir) = root();
        let tabs = reading("https://docs.example.org/guide");
        let mut store = SessionStore::new(Some(dir.clone()), true);
        store.save(&tabs);
        fs::remove_file(dir.join(FILE)).unwrap();
        store.save(&tabs);
        assert!(!dir.join(FILE).exists());
        store.save(&reading("https://docs.example.org/next"));
        assert!(dir.join(FILE).is_file());
    }

    #[test]
    fn saves_and_restores_non_private_tabs_with_active_pinned_and_split() {
        let (_home, dir) = root();
        let mut tabs = Tabs::<()>::default();
        let docs = Url::parse("https://docs.example.org/guide").unwrap();
        let wiki = Url::parse("https://wiki.example.org/home").unwrap();
        tabs.readers.active_mut().visit(docs.clone());
        tabs.tab("pin-tab", 1);
        tabs.start(false);
        tabs.readers.active_mut().visit(wiki.clone());
        assert!(tabs.readers.toggle_split());

        let mut store = SessionStore::new(Some(dir.clone()), true);
        store.save(&tabs);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let meta = fs::metadata(dir.join(FILE)).unwrap();
            assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        }

        let mut reopened = SessionStore::new(Some(dir.clone()), true);
        let snap = reopened.snapshot(false);
        assert_eq!(snap["canRestore"], true);
        assert_eq!(snap["tabCount"], 2);
        // Private tabs never see or restore saved sessions.
        assert_eq!(reopened.snapshot(true)["canRestore"], false);
        assert_eq!(reopened.snapshot(true)["tabCount"], 0);

        let saved = reopened.take_previous().unwrap();
        assert_eq!(saved.tabs.len(), 2);
        assert_eq!(saved.tabs[0].url, docs.as_str());
        assert!(saved.tabs[0].pinned);
        assert_eq!(saved.tabs[1].url, wiki.as_str());
        assert_eq!(saved.active, 1);
        assert_eq!(saved.split, Some((1, 0)));
        assert_eq!(reopened.snapshot(false)["restored"], false);
        let mut restored = reading("https://example.org/current");
        assert_eq!(restored.restore_session(saved), Some(wiki));
        reopened.save(&restored);
        assert_eq!(reopened.snapshot(false)["restored"], true);
        assert_eq!(reopened.snapshot(false)["canRestore"], false);
        assert_eq!(SessionStore::new(Some(dir), true).snapshot(false)["tabCount"], 3);
    }

    #[test]
    fn an_interrupted_or_partial_restore_keeps_every_previous_tab() {
        let (_home, dir) = root();
        let mut previous = reading("https://example.org/guide");
        previous.start(false);
        previous
            .readers
            .active_mut()
            .visit(Url::parse("https://example.org/guide").unwrap());
        SessionStore::new(Some(dir.clone()), true).save(&previous);
        let original = fs::read(dir.join(FILE)).unwrap();
        let mut store = SessionStore::new(Some(dir.clone()), true);
        assert!(store.take_previous().is_some());
        let mut tabs = Tabs::<()>::default();
        store.save(&tabs);
        assert!(store.take_notice().is_some());
        let mut partial = store.take_previous().unwrap();
        partial.tabs.pop();
        assert!(tabs.restore_session(partial).is_some());
        store.save(&tabs);
        assert!(store.take_notice().is_some());
        assert_eq!(store.snapshot(false)["restored"], false);
        assert_eq!(store.snapshot(false)["tabCount"], 2);
        store.save(&reading("https://example.org/other"));
        assert_eq!(fs::read(dir.join(FILE)).unwrap(), original);
        assert_eq!(SessionStore::new(Some(dir), true).snapshot(false)["tabCount"], 2);
    }

    #[test]
    fn restoring_into_a_full_window_warns_about_saving_without_offering_duplicate_tabs() {
        let (_home, dir) = root();
        let mut previous = reading("https://example.org/first");
        previous.start(false);
        previous
            .readers
            .active_mut()
            .visit(Url::parse("https://example.org/second").unwrap());
        SessionStore::new(Some(dir.clone()), true).save(&previous);
        let original = fs::read(dir.join(FILE)).unwrap();
        let mut store = SessionStore::new(Some(dir.clone()), true);
        let mut tabs = Tabs::<()>::default();
        for _ in 0..MAX_TABS {
            tabs.start(false);
            tabs.readers
                .active_mut()
                .visit(Url::parse("https://example.org/current").unwrap());
        }
        assert!(tabs.restore_session(store.take_previous().unwrap()).is_some());
        store.save(&tabs);
        assert!(store.take_notice().unwrap().contains("too many tabs"));
        assert!(store.take_previous().is_none());
        assert_eq!(fs::read(dir.join(FILE)).unwrap(), original);
        tabs.tab("close-tab", 2);
        tabs.tab("close-tab", 3);
        store.save(&tabs);
        let saved = SessionStore::new(Some(dir), true).take_previous().unwrap();
        assert_eq!(saved.tabs.len(), MAX_TABS);
        assert_eq!(saved.tabs[saved.active].url, "https://example.org/second");
    }

    #[test]
    fn exceeding_the_tab_limit_leaves_the_last_complete_list_untouched() {
        let (_home, dir) = root();
        let mut store = SessionStore::new(Some(dir.clone()), true);
        let mut tabs = reading("https://example.org/first");
        for _ in 1..MAX_TABS {
            tabs.start(false);
            tabs.readers
                .active_mut()
                .visit(Url::parse("https://example.org/next").unwrap());
        }
        store.save(&tabs);
        assert!(store.take_notice().is_none());
        let original = fs::read(dir.join(FILE)).unwrap();
        assert_eq!(
            SessionStore::new(Some(dir.clone()), true).snapshot(false)["tabCount"],
            MAX_TABS
        );
        for _ in 0..2 {
            tabs.start(false);
            let extra = tabs.readers.active_mut();
            extra.visit(Url::parse("https://example.org/extra").unwrap());
            let id = extra.id;
            store.save(&tabs);
            assert!(store.take_notice().is_some());
            assert_eq!(fs::read(dir.join(FILE)).unwrap(), original);
            tabs.tab("close-tab", id);
            store.save(&tabs);
        }
    }

    #[test]
    fn never_persists_private_tabs_queries_internal_urls_or_opaque_tokens() {
        let (_home, dir) = root();
        let mut tabs = Tabs::<()>::default();
        // Tab 1: private tab with clean HTTPS URL -> must NEVER persist
        tabs.start(true);
        tabs.readers
            .active_mut()
            .visit(Url::parse("https://secret.example.org/notes").unwrap());
        // Tab 2: a token in the query -> only the site may persist
        tabs.start(false);
        tabs.readers
            .active_mut()
            .visit(Url::parse("https://example.org/page?token=abc123").unwrap());
        // Tab 3: an opaque invite path -> only the site may persist
        tabs.start(false);
        tabs.readers
            .active_mut()
            .visit(Url::parse("https://example.org/invite/abcdef123456").unwrap());
        // Tab 4: non-private HTTP -> must NEVER persist
        tabs.start(false);
        tabs.readers
            .active_mut()
            .visit(Url::parse("http://example.org/plain").unwrap());

        let mut store = SessionStore::new(Some(dir.clone()), true);
        store.save(&tabs);
        let written: Value = serde_json::from_slice(&fs::read(dir.join(FILE)).unwrap()).unwrap();
        let addresses: Vec<_> = written["tabs"].as_array().unwrap().iter().map(|t| &t["url"]).collect();
        assert_eq!(addresses, ["https://example.org/"; 2]);
        store.forget();

        // Even if a tampered file on disk injects about: or query strings, validate() drops them.
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join(FILE),
            serde_json::to_vec(&json!({
                "tabs": [
                    {"url": "about:blank", "title": "Blank", "pinned": false, "suspended": true},
                    {"url": "https://example.org/page?secret=1", "title": "Query", "pinned": false, "suspended": true},
                    {"url": "https://docs.example.org/clean", "title": "Docs\u{202e}", "pinned": true, "suspended": true}
                ],
                "active": 2,
                "split": [2, 0]
            }))
            .unwrap(),
        )
        .unwrap();
        let original = fs::read(dir.join(FILE)).unwrap();
        let mut loaded = SessionStore::new(Some(dir.clone()), true);
        assert_eq!(loaded.take_notice().as_deref(), Some(PARTIAL));
        let saved = loaded.take_previous().unwrap();
        assert_eq!(saved.tabs.len(), 1);
        assert_eq!(saved.tabs[0].url, "https://docs.example.org/clean");
        assert_eq!(saved.tabs[0].title, "docs.example.org");
        assert_eq!(saved.active, 0);
        assert_eq!(saved.split, None);
        assert!(tabs.restore_session(saved).is_some());
        loaded.save(&tabs);
        assert_eq!(loaded.take_notice().as_deref(), Some(PARTIAL));
        loaded.enable(false);
        assert_eq!(fs::read(dir.join(FILE)).unwrap(), original);
    }

    #[cfg(unix)]
    #[test]
    fn forgetting_tabs_refuses_a_redirected_parent_even_with_identical_bytes() {
        let (_home, dir) = root();
        let mut store = SessionStore::new(Some(dir.clone()), true);
        store.save(&reading("https://example.org/guide"));
        let outside = dir.with_file_name("outside");
        fs::rename(&dir, &outside).unwrap();
        std::os::unix::fs::symlink(&outside, &dir).unwrap();
        store.forget();
        assert_eq!(store.take_notice().as_deref(), Some(NOT_REMOVED));
        assert!(outside.join(FILE).exists());
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlinked_session_file() {
        use std::os::unix::fs::symlink;
        let (_home, dir) = root();
        fs::create_dir_all(&dir).unwrap();
        let outside = dir.with_file_name("outside");
        fs::write(&outside, b"untouched").unwrap();
        symlink(&outside, dir.join(FILE)).unwrap();

        let mut tabs = Tabs::<()>::default();
        tabs.readers
            .active_mut()
            .visit(Url::parse("https://example.org/guide").unwrap());
        let mut store = SessionStore::new(Some(dir.clone()), true);
        store.save(&tabs);
        assert!(store.take_notice().is_some());
        assert_eq!(fs::read(&outside).unwrap(), b"untouched");
    }

    #[test]
    fn blank_and_new_tabs_preserve_the_previous_session_until_dismissed() {
        let (_home, dir) = root();
        let mut prev_tabs = Tabs::<()>::default();
        prev_tabs
            .readers
            .active_mut()
            .visit(Url::parse("https://docs.example.org/guide").unwrap());
        let mut writer = SessionStore::new(Some(dir.clone()), true);
        writer.save(&prev_tabs);
        let session_file = dir.join(FILE);
        assert!(session_file.exists());

        // Simulate fresh startup with a single blank tab and a save.
        let mut startup = SessionStore::new(Some(dir.clone()), true);
        let blank_tabs = Tabs::<()>::default();
        startup.save(&blank_tabs);
        assert!(session_file.exists());
        assert_eq!(startup.snapshot(false)["canRestore"], true);
        assert_eq!(startup.snapshot(false)["tabCount"], 1);

        // Quitting without restoring still leaves the saved session intact for the next launch.
        let mut next_launch = SessionStore::new(Some(dir.clone()), true);
        assert_eq!(next_launch.snapshot(false)["canRestore"], true);

        // Explicitly dismissing removes session-v1.json from disk.
        next_launch.dismiss();
        assert!(!session_file.exists());
        assert_eq!(next_launch.snapshot(false)["canRestore"], false);

        // An ordinary page load is not a decision to discard the previous session.
        SessionStore::new(Some(dir.clone()), true).save(&prev_tabs);
        let original = fs::read(&session_file).unwrap();
        let mut replacing = SessionStore::new(Some(dir.clone()), true);
        assert_eq!(replacing.snapshot(false)["canRestore"], true);
        let mut live_tabs = Tabs::<()>::default();
        live_tabs
            .readers
            .active_mut()
            .visit(Url::parse("https://wiki.example.org/new").unwrap());
        replacing.save(&live_tabs);
        assert_eq!(replacing.snapshot(false)["canRestore"], true);
        assert!(replacing.take_notice().is_some());
        assert_eq!(fs::read(&session_file).unwrap(), original);
        replacing.dismiss();
        replacing.save(&live_tabs);
        assert_eq!(replacing.snapshot(false)["canRestore"], false);
        let mut after_replace = SessionStore::new(Some(dir.clone()), true);
        let saved = after_replace.take_previous().unwrap();
        assert_eq!(saved.tabs[0].url, "https://wiki.example.org/new");
    }
}
