//! Optional list of open tabs for the next start. Nothing is written until the
//! person asks for it. Only cleaned public HTTPS addresses from non-private
//! tabs are stored. Private tabs, queries, fragments, internal schemes and
//! opaque paths are never persisted. Restored tabs start suspended so restoring a session
//! makes zero network requests until the user activates a tab.
use super::{library, Tabs};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Seek, Write};
use std::path::{Path, PathBuf};
use tauri::Url;

const FILE: &str = "session-v1.json";
const MAX_BYTES: u64 = 32 * 1024;
const MAX_TABS: usize = 32;
const MAX_TITLE_CHARS: usize = 80;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SavedTab {
    pub url: String,
    pub title: String,
    pub pinned: bool,
    pub suspended: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SavedSession {
    pub tabs: Vec<SavedTab>,
    pub active: usize,
    #[serde(default)]
    pub split: Option<(usize, usize)>,
}

fn sanitize_title(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(
                    c,
                    '\u{061c}'
                        | '\u{200b}'
                        | '\u{200e}'
                        | '\u{200f}'
                        | '\u{2028}'..='\u{202e}'
                        | '\u{2066}'..='\u{206f}'
                        | '\u{feff}'
                )
        })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        fallback.chars().take(MAX_TITLE_CHARS).collect()
    } else {
        trimmed.chars().take(MAX_TITLE_CHARS).collect()
    }
}

/// Validates and normalizes a loaded session, dropping any URL that fails
/// `library::clean` (private/internal/opaque/query/fragment) and fixing indices.
fn validate(raw: SavedSession) -> Option<SavedSession> {
    let mut index_map: Vec<Option<usize>> = Vec::with_capacity(raw.tabs.len());
    let mut tabs = Vec::new();
    for entry in raw.tabs {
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
        let host = clean.host_str().unwrap_or("Page");
        let title = sanitize_title(&entry.title, host);
        index_map.push(Some(tabs.len()));
        tabs.push(SavedTab {
            url: clean.to_string(),
            title,
            pinned: entry.pinned,
            suspended: entry.suspended,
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
        (left != right).then_some((left, right))
    });
    Some(SavedSession { tabs, active, split })
}

fn read_file(dir: &Path) -> Result<Option<SavedSession>, ()> {
    if !library::directory(dir, false).map_err(|_| ())? {
        return Ok(None);
    }
    let path = dir.join(FILE);
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() && !library::linked(&meta) && meta.len() <= MAX_BYTES => (),
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        _ => return Err(()),
    }
    let mut options = File::options();
    options.read(true);
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let mut bytes = Vec::new();
    options
        .open(path)
        .and_then(|f| f.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|_| ())?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(());
    }
    let parsed: SavedSession = serde_json::from_slice(&bytes).map_err(|_| ())?;
    Ok(validate(parsed))
}

#[derive(Default)]
pub(super) struct SessionStore {
    root: Option<PathBuf>,
    enabled: bool,
    previous: Option<SavedSession>,
    /// What this window last wrote, so an unchanged list costs no disk write.
    written: Option<SavedSession>,
    failed: bool,
    restored: bool,
    notice: Option<String>,
}

impl SessionStore {
    pub(super) fn new(root: Option<PathBuf>, enabled: bool) -> Self {
        let previous = root.as_deref().filter(|_| enabled).and_then(|dir| read_file(dir).ok());
        Self {
            root,
            enabled,
            previous: previous.flatten(),
            ..Self::default()
        }
    }

    /// Turning this off removes the list at once.
    pub(super) fn enable(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.forget();
        }
    }

    /// Drops the saved list. Tabs that are still open are saved again by the
    /// next change while the choice is on.
    pub(super) fn forget(&mut self) {
        self.previous = None;
        self.written = None;
        if let Some(dir) = self.root.as_deref() {
            let path = dir.join(FILE);
            if fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file() && !library::linked(&meta))
                && fs::remove_file(&path).is_err()
            {
                self.notice =
                    Some("The saved list of open tabs could not be removed. Check the Browser data folder.".into());
            }
        }
    }

    /// Collects only non-private tabs with clean public HTTPS URLs.
    pub(super) fn collect<V>(tabs: &Tabs<V>) -> Option<SavedSession> {
        let active_id = tabs.readers.active().id;
        let panes = tabs.readers.panes().map(|(left, right)| (left.id, right.id));
        let mut saved_tabs = Vec::new();
        let mut active_idx: Option<usize> = None;
        let mut ids = Vec::new();
        for tab in &tabs.readers.slots {
            if saved_tabs.len() >= MAX_TABS {
                break;
            }
            // Strict privacy invariant: never persist private tabs or local sessions.
            if tab.private || tab.project.is_some() {
                continue;
            }
            let Some(url) = tab.url() else {
                continue;
            };
            let Some(clean) = library::clean(url) else {
                continue;
            };
            if clean != *url {
                continue;
            }
            let idx = saved_tabs.len();
            if tab.id == active_id {
                active_idx = Some(idx);
            }
            ids.push(tab.id);
            let host = clean.host_str().unwrap_or("Page");
            saved_tabs.push(SavedTab {
                url: clean.to_string(),
                title: sanitize_title(host, host),
                pinned: tab.pinned,
                suspended: !tab.loaded(),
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
        if !self.enabled {
            return;
        }
        let Some(session) = Self::collect(tabs) else {
            // Keep a list that still waits for a choice to reopen or dismiss it.
            if self.previous.is_none() {
                self.forget();
            }
            return;
        };
        // Open tabs supersede a list that nobody reopened.
        self.previous = None;
        if self.written.as_ref() == Some(&session) {
            return;
        }
        if self.write(&session).is_ok() {
            self.written = Some(session);
            self.failed = false;
        } else if !std::mem::replace(&mut self.failed, true) {
            self.notice = Some("Open tabs could not be saved for next time. Check the Browser data folder.".into());
        }
    }

    fn write(&self, session: &SavedSession) -> Result<(), ()> {
        let dir = self.root.as_deref().ok_or(())?;
        let path = dir.join(FILE);
        library::directory(dir, true).map_err(|_| ())?;
        match fs::symlink_metadata(&path) {
            Ok(meta) if !meta.is_file() || library::linked(&meta) => return Err(()),
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(_) => return Err(()),
        }
        let bytes = serde_json::to_vec(session).map_err(|_| ())?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(());
        }
        let mut stage = tempfile::NamedTempFile::new_in(dir).map_err(|_| ())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            stage
                .as_file()
                .set_permissions(fs::Permissions::from_mode(0o600))
                .map_err(|_| ())?;
        }
        let mut check = Vec::with_capacity(bytes.len());
        stage
            .write_all(&bytes)
            .and_then(|()| stage.as_file().sync_all())
            .and_then(|()| stage.rewind())
            .and_then(|()| stage.as_file().take(bytes.len() as u64 + 1).read_to_end(&mut check))
            .map_err(|_| ())?;
        if check != bytes {
            return Err(());
        }
        stage.persist(path).map_err(|_| ())?;
        Ok(())
    }

    pub(super) fn take_previous(&mut self) -> Option<SavedSession> {
        let session = self.previous.take()?;
        let count = session.tabs.len();
        self.restored = true;
        self.notice = Some(if count == 1 {
            "Restored 1 tab. It loads when you open it.".into()
        } else {
            format!("Restored {count} tabs. Each one loads when you open it.")
        });
        Some(session)
    }

    pub(super) fn dismiss(&mut self) {
        self.notice = Some("Dismissed previous session.".into());
        self.forget();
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
            "available": self.root.is_some(),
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
        let mut tabs = Tabs::default();
        tabs.readers
            .active_mut()
            .commit((), 1, Url::parse(address).unwrap(), None);
        tabs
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
        tabs.readers.active_mut().commit((), 1, docs.clone(), None);
        tabs.tab("pin-tab", 1);
        tabs.start(false);
        tabs.readers.active_mut().commit((), 2, wiki.clone(), None);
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
    }

    #[test]
    fn never_persists_private_tabs_queries_internal_urls_or_opaque_tokens() {
        let (_home, dir) = root();
        let mut tabs = Tabs::<()>::default();
        // Tab 1: private tab with clean HTTPS URL -> must NEVER persist
        tabs.start(true);
        tabs.readers
            .active_mut()
            .commit((), 1, Url::parse("https://secret.example.org/notes").unwrap(), None);
        // Tab 2: non-private with query string token -> must NEVER persist
        tabs.start(false);
        tabs.readers.active_mut().commit(
            (),
            2,
            Url::parse("https://example.org/page?token=abc123").unwrap(),
            None,
        );
        // Tab 3: non-private with opaque invite path -> must NEVER persist
        tabs.start(false);
        tabs.readers.active_mut().commit(
            (),
            3,
            Url::parse("https://example.org/invite/abcdef123456").unwrap(),
            None,
        );
        // Tab 4: non-private HTTP -> must NEVER persist
        tabs.start(false);
        tabs.readers
            .active_mut()
            .commit((), 4, Url::parse("http://example.org/plain").unwrap(), None);

        let mut store = SessionStore::new(Some(dir.clone()), true);
        store.save(&tabs);
        assert!(!dir.join(FILE).exists());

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
        let mut loaded = SessionStore::new(Some(dir.clone()), true);
        let saved = loaded.take_previous().unwrap();
        assert_eq!(saved.tabs.len(), 1);
        assert_eq!(saved.tabs[0].url, "https://docs.example.org/clean");
        assert_eq!(saved.tabs[0].title, "Docs");
        assert_eq!(saved.active, 0);
        assert_eq!(saved.split, None);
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
            .commit((), 1, Url::parse("https://example.org/guide").unwrap(), None);
        let mut store = SessionStore::new(Some(dir.clone()), true);
        store.save(&tabs);
        assert!(store.take_notice().is_some());
        assert_eq!(fs::read(&outside).unwrap(), b"untouched");
    }

    #[test]
    fn startup_with_blank_tab_preserves_saved_session_until_dismissed_or_replaced() {
        let (_home, dir) = root();
        let mut prev_tabs = Tabs::<()>::default();
        prev_tabs
            .readers
            .active_mut()
            .commit((), 1, Url::parse("https://docs.example.org/guide").unwrap(), None);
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

        // Opening a real non-private tab replaces a pending previous session cleanly.
        SessionStore::new(Some(dir.clone()), true).save(&prev_tabs);
        let mut replacing = SessionStore::new(Some(dir.clone()), true);
        assert_eq!(replacing.snapshot(false)["canRestore"], true);
        let mut live_tabs = Tabs::<()>::default();
        live_tabs
            .readers
            .active_mut()
            .commit((), 2, Url::parse("https://wiki.example.org/new").unwrap(), None);
        replacing.save(&live_tabs);
        assert_eq!(replacing.snapshot(false)["canRestore"], false);
        let mut after_replace = SessionStore::new(Some(dir.clone()), true);
        let saved = after_replace.take_previous().unwrap();
        assert_eq!(saved.tabs[0].url, "https://wiki.example.org/new");
    }
}
