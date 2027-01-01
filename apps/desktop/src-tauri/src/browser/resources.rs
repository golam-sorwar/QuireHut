//! What the person chose for the Browser, and how much memory it uses. Pages are never put to sleep by themselves,
//! because what was typed into them would be lost.
use super::{library, Action, Tabs};
use ff_broker::Theme;
use serde::{de::IgnoredAny, Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tao::event_loop::EventLoopProxy;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Appearance {
    #[default]
    App,
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum SearchEngine {
    #[default]
    DuckDuckGo,
    Google,
    Bing,
}

pub(super) enum Setting {
    Favorites(bool),
    Recent(bool),
    Reopen(bool),
    Appearance(Appearance),
    Engine(SearchEngine),
    Blank(bool),
    Shelf(bool),
    PinWriting(bool),
}

impl Setting {
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "favorites-on" => Self::Favorites(true),
            "favorites-off" => Self::Favorites(false),
            "recent-on" => Self::Recent(true),
            "recent-off" => Self::Recent(false),
            "reopen-on" => Self::Reopen(true),
            "reopen-off" => Self::Reopen(false),
            "appearance:app" => Self::Appearance(Appearance::App),
            "appearance:system" => Self::Appearance(Appearance::System),
            "appearance:light" => Self::Appearance(Appearance::Light),
            "appearance:dark" => Self::Appearance(Appearance::Dark),
            "engine:duckduckgo" => Self::Engine(SearchEngine::DuckDuckGo),
            "engine:google" => Self::Engine(SearchEngine::Google),
            "engine:bing" => Self::Engine(SearchEngine::Bing),
            "blank-on" => Self::Blank(true),
            "blank-off" => Self::Blank(false),
            "shelf-on" => Self::Shelf(true),
            "shelf-off" => Self::Shelf(false),
            "pin-writing-on" => Self::PinWriting(true),
            "pin-writing-off" => Self::PinWriting(false),
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Preferences {
    favorites: bool,
    recent: bool,
    // Session history starts off, so a list of open tabs on disk does too.
    #[serde(default)]
    reopen: bool,
    #[serde(default)]
    theme: Appearance,
    #[serde(default)]
    engine: SearchEngine,
    #[serde(default)]
    blank: bool,
    #[serde(default)]
    shelf: bool,
    #[serde(default)]
    pin_writing: bool,
    /// Earlier versions wrote these. They are read, so that the other choices stay, and never written again.
    #[serde(default, skip_serializing, rename = "policy")]
    _policy: IgnoredAny,
    #[serde(default, skip_serializing, rename = "budget")]
    _budget: IgnoredAny,
    #[serde(default, skip_serializing, rename = "idle_minutes")]
    _idle_minutes: IgnoredAny,
    #[serde(default, skip_serializing, rename = "reader_spacing")]
    _reader_spacing: IgnoredAny,
    #[serde(default, skip_serializing, rename = "reader_width")]
    _reader_width: IgnoredAny,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            favorites: true,
            recent: false,
            reopen: false,
            theme: Appearance::default(),
            engine: SearchEngine::default(),
            blank: false,
            shelf: false,
            pin_writing: false,
            _policy: IgnoredAny,
            _budget: IgnoredAny,
            _idle_minutes: IgnoredAny,
            _reader_spacing: IgnoredAny,
            _reader_width: IgnoredAny,
        }
    }
}

const FILE: &str = "resources-v1.json";
const MAX_BYTES: u64 = 256;
const TEMPORARY: &str = "These preferences apply only until Browser closes. Check the Browser data folder.";

fn read(dir: &Path) -> Result<Option<Preferences>, ()> {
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
    // A saved list keeps only the object shape the settings dialog writes.
    // Other shapes never existed in a valid file, so treat them as damage
    // and keep the original bytes instead of guessing their meaning.
    let value = serde_json::from_slice::<serde_json::Value>(&bytes).map_err(|_| ())?;
    if !value.is_object() {
        return Err(());
    }
    serde_json::from_value(value).map(Some).map_err(|_| ())
}

#[derive(Default)]
struct Store {
    root: Option<PathBuf>,
    saved: Option<Preferences>,
    notice: &'static str,
}

impl Store {
    fn save(&mut self, next: Preferences) -> Result<(), ()> {
        let dir = self.root.as_deref().ok_or(())?;
        library::directory(dir, true).map_err(|_| ())?;
        let mut stage = tempfile::NamedTempFile::new_in(dir).map_err(|_| ())?;
        let bytes = serde_json::to_vec(&next).map_err(|_| ())?;
        let mut copy = Vec::new();
        stage
            .write_all(&bytes)
            .and_then(|()| stage.as_file().sync_all())
            .and_then(|()| stage.rewind())
            .and_then(|()| stage.as_file().take(MAX_BYTES + 1).read_to_end(&mut copy))
            .map_err(|_| ())?;
        if copy != bytes || read(dir)? != self.saved {
            return Err(());
        }
        stage.persist(dir.join(FILE)).map_err(|_| ())?;
        self.saved = Some(next);
        Ok(())
    }
}

const BACKOFF: Duration = Duration::from_secs(10);
const REVIEW: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct Scheduler {
    prefs: Preferences,
    private: Option<Preferences>,
    store: Store,
    measured: Option<(Instant, Option<u64>)>,
    pending: bool,
    panel: bool,
}

impl Scheduler {
    pub(super) fn end_private_session(&mut self) {
        self.private = None;
    }

    fn record(&mut self, now: Instant, value: Option<u64>) {
        self.pending = false;
        self.measured = Some((now, value));
    }
}

impl<V> Tabs<V> {
    pub fn load_resources(&mut self, root: Option<&Path>) {
        let s = &mut self.readers.scheduler;
        if let Some(dir) = root {
            if let Ok(saved) = read(dir) {
                s.store.root = Some(dir.to_owned());
                s.store.saved = saved;
                s.prefs = saved.unwrap_or_default();
            } else {
                s.store.notice = "Browser preferences could not be read. Defaults are in use.";
            }
        }
    }

    pub fn configure_resources(&mut self, change: Setting) {
        if self.private()
            && matches!(
                change,
                Setting::Favorites(_) | Setting::Recent(_) | Setting::Reopen(_) | Setting::Blank(_)
            )
        {
            return;
        }
        // Keep private choices out of the record even when another tab saves it later.
        let temporary = self.private() && matches!(change, Setting::Appearance(_) | Setting::Engine(_));
        let s = &mut self.readers.scheduler;
        let prefs = if temporary {
            s.private.get_or_insert(s.prefs)
        } else {
            &mut s.prefs
        };
        match change {
            Setting::Favorites(on) => prefs.favorites = on,
            Setting::Recent(on) => prefs.recent = on,
            Setting::Reopen(on) => prefs.reopen = on,
            Setting::Appearance(theme) => prefs.theme = theme,
            Setting::Engine(engine) => prefs.engine = engine,
            Setting::Blank(on) => prefs.blank = on,
            Setting::Shelf(on) => prefs.shelf = on,
            Setting::PinWriting(on) => prefs.pin_writing = on,
        }
        if !temporary {
            s.store.notice = if s.store.save(s.prefs).is_ok() { "" } else { TEMPORARY };
        }
    }

    fn choices(&self) -> &Preferences {
        let s = &self.readers.scheduler;
        s.private.as_ref().filter(|_| self.private()).unwrap_or(&s.prefs)
    }

    pub fn reopens(&self) -> bool {
        self.readers.scheduler.prefs.reopen
    }

    pub fn browser_theme(&self, app: Theme) -> Theme {
        if app == Theme::Contrast {
            return app;
        }
        match self.choices().theme {
            Appearance::App => app,
            Appearance::System => Theme::System,
            Appearance::Light => Theme::Light,
            Appearance::Dark => Theme::Dark,
        }
    }

    pub fn accept_memory(&mut self, value: Option<u64>) {
        self.readers.scheduler.record(Instant::now(), value);
    }

    pub fn resource_snapshot(&self, snapshot: &mut serde_json::Value) {
        let s = &self.readers.scheduler;
        let now = Instant::now();
        let memory = s.measured.filter(|(t, _)| now < *t + REVIEW).and_then(|(_, n)| n);
        snapshot["showFavorites"] = s.prefs.favorites.into();
        snapshot["showRecent"] = s.prefs.recent.into();
        let choices = self.choices();
        snapshot["browserTheme"] = serde_json::json!(choices.theme);
        snapshot["searchEngine"] = serde_json::json!(choices.engine);
        snapshot["blankStart"] = s.prefs.blank.into();
        snapshot["bookmarksBar"] = s.prefs.shelf.into();
        snapshot["pinWriting"] = s.prefs.pin_writing.into();
        snapshot["memory"] = serde_json::json!(memory);
        snapshot["resourceNotice"] = s.store.notice.into();
    }

    /// Whether the panel just opened and has no recent number to show.
    fn measures(&mut self, now: Instant) -> bool {
        let s = &mut self.readers.scheduler;
        let opening = self.resources && !std::mem::replace(&mut s.panel, self.resources);
        let old = s.measured.is_none_or(|(at, _)| now >= at + BACKOFF);
        let wanted = cfg!(target_os = "linux") && opening && old && !s.pending;
        s.pending |= wanted;
        wanted
    }

    pub fn update_resources(&mut self, proxy: &EventLoopProxy<Action>) {
        if self.measures(Instant::now()) {
            let channel = proxy.clone();
            if std::thread::Builder::new()
                .name("browser-sample".into())
                .spawn(move || {
                    let _ = channel.send_event(Action::Memory(tree_mib()));
                })
                .is_err()
            {
                self.accept_memory(None);
            }
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn tree_mib() -> Option<u64> {
    None
}

// /proc reports Pss in KiB. Only read memory counters for Browser and
// descendants. Child lists are unavailable on some kernels. Use the process
// table's parent IDs, never command lines, environment, URLs or file handles.
#[cfg(target_os = "linux")]
fn tree_mib() -> Option<u64> {
    use std::collections::BTreeMap;

    fn descendants() -> Option<BTreeMap<u32, u64>> {
        let root = std::process::id();
        let mut children = BTreeMap::<u32, Vec<(u32, u64)>>::new();
        let mut todo = Vec::new();
        for entry in fs::read_dir("/proc").ok()? {
            let entry = entry.ok()?;
            let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
                continue;
            };
            let stat = match fs::read(entry.path().join("stat")) {
                Ok(data) => data,
                Err(err) if err.kind() == ErrorKind::NotFound => continue,
                Err(_) => return None,
            };
            // Skip the possibly non-UTF8, parenthesized comm (field 2).
            let mut fields = std::str::from_utf8(stat.rsplit(|c| *c == b')').next()?)
                .ok()?
                .split_whitespace();
            let parent = fields.nth(1)?.parse().ok()?; // field 4
            let start = fields.nth(17)?.parse().ok()?; // field 22
            if pid == root {
                todo.push((pid, start));
            } else {
                children.entry(parent).or_default().push((pid, start));
            }
        }
        let mut tree = BTreeMap::new();
        while let Some((pid, start)) = todo.pop() {
            tree.insert(pid, start);
            if let Some(subtree) = children.remove(&pid) {
                todo.extend(subtree);
            }
        }
        (!tree.is_empty()).then_some(tree)
    }

    let tree = descendants()?;
    let mut kib = 0u64;
    for pid in tree.keys() {
        let rollup = fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).ok()?;
        let pss = rollup.lines().find_map(|s| s.strip_prefix("Pss:"))?;
        kib = kib.checked_add(pss.trim().strip_suffix(" kB")?.trim().parse().ok()?)?;
    }
    // Fail closed on process churn, PID reuse or inaccessible sandbox counters.
    if tree != descendants()? {
        return None;
    }
    Some(kib.checked_add(512)? / 1024)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::readers::{parse, Command};
    use tauri::Url;

    fn load(tabs: &mut Tabs<()>, url: &str) {
        tabs.readers.active_mut().visit(Url::parse(url).unwrap());
        tabs.reveal();
    }

    fn setting(tabs: &mut Tabs<()>, command: &str) {
        let Some(Command::Resources(change)) = parse(command) else {
            panic!("expected resource preference");
        };
        tabs.configure_resources(change);
    }

    #[test]
    fn settings_are_bounded_and_only_written_after_an_explicit_change() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().canonicalize().unwrap().join("Browser বাংলা");
        let mut tabs = Tabs::<()>::default();
        tabs.load_resources(Some(&dir));
        let mut snapshot = serde_json::json!({});
        tabs.resource_snapshot(&mut snapshot);
        assert_eq!(snapshot["showFavorites"], true);
        assert_eq!(snapshot["showRecent"], false);
        assert!(!dir.exists());
        tabs.start(true);
        for command in ["favorites-off", "recent-on", "blank-on", "reopen-on"] {
            setting(&mut tabs, command);
        }
        assert!(!dir.exists());
        assert!(!tabs.reopens());
        tabs.start(false);
        for command in [
            "recent-on:1",
            "appearance:contrast",
            "engine:https://example.org",
            "engine:google ",
            "blank-on:1",
            "shelf-true",
            "pin-writing-once",
            "mute-tab:0",
        ] {
            assert!(parse(command).is_none());
        }
        assert!(matches!(parse("mute-tab:1"), Some(Command::Tab("mute-tab", 1))));
        load(&mut tabs, "https://example.org/private");
        for command in ["favorites-off", "recent-on"] {
            setting(&mut tabs, command);
        }
        let mut reopened = Tabs::<()>::default();
        reopened.load_resources(Some(&dir));
        reopened.resource_snapshot(&mut snapshot);
        assert_eq!(snapshot["showFavorites"], false);
        assert_eq!(snapshot["showRecent"], true);
        assert_eq!(snapshot["resourceNotice"], "");
        let path = dir.join(FILE);
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("example.org"));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);

        // A second instance must not silently overwrite a more recent choice.
        setting(&mut reopened, "shelf-on");
        setting(&mut tabs, "favorites-on");
        tabs.resource_snapshot(&mut snapshot);
        assert_eq!(snapshot["resourceNotice"], TEMPORARY);
        assert_eq!(snapshot["showFavorites"], true);
        assert!(read(&dir).unwrap().unwrap().shelf);
        fs::write(&path, "broken").unwrap();
        let mut damaged = Tabs::<()>::default();
        damaged.load_resources(Some(&dir));
        setting(&mut damaged, "recent-off");
        assert_eq!(fs::read_to_string(&path).unwrap(), "broken");
    }

    #[test]
    fn browser_choices_survive_reopening_and_can_return_to_defaults() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().canonicalize().unwrap();
        let mut tabs = Tabs::<()>::default();
        tabs.load_resources(Some(&dir));
        let mut snapshot = serde_json::json!({});
        for command in [
            "appearance:dark",
            "engine:google",
            "blank-on",
            "shelf-on",
            "pin-writing-on",
        ] {
            setting(&mut tabs, command);
        }
        let mut reopened = Tabs::<()>::default();
        reopened.load_resources(Some(&dir));
        reopened.resource_snapshot(&mut snapshot);
        assert_eq!(snapshot["browserTheme"], "dark");
        assert_eq!(snapshot["searchEngine"], "google");
        assert_eq!(snapshot["blankStart"], true);
        assert_eq!(snapshot["bookmarksBar"], true);
        assert_eq!(snapshot["pinWriting"], true);
        assert_eq!(reopened.browser_theme(Theme::Light), Theme::Dark);
        assert_eq!(reopened.browser_theme(Theme::Contrast), Theme::Contrast);

        setting(&mut reopened, "appearance:system");
        assert_eq!(reopened.browser_theme(Theme::Dark), Theme::System);
        setting(&mut reopened, "appearance:light");
        assert_eq!(reopened.browser_theme(Theme::Dark), Theme::Light);
        setting(&mut reopened, "engine:bing");
        reopened.resource_snapshot(&mut snapshot);
        assert_eq!(snapshot["searchEngine"], "bing");
        for command in [
            "appearance:app",
            "engine:duckduckgo",
            "blank-off",
            "shelf-off",
            "pin-writing-off",
        ] {
            setting(&mut reopened, command);
        }
        assert_eq!(read(&dir).unwrap(), Some(Preferences::default()));
        assert_eq!(reopened.browser_theme(Theme::Dark), Theme::Dark);
    }

    #[test]
    fn private_choices_end_with_the_last_private_tab() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().canonicalize().unwrap();
        let mut tabs = Tabs::<()>::default();
        tabs.load_resources(Some(&dir));
        setting(&mut tabs, "blank-on");
        let original = fs::read(dir.join(FILE)).unwrap();
        tabs.start(true);
        for command in ["appearance:dark", "engine:bing"] {
            setting(&mut tabs, command);
        }
        assert_eq!(tabs.browser_theme(Theme::Light), Theme::Dark);
        assert_eq!(fs::read(dir.join(FILE)).unwrap(), original);
        tabs.start(true);
        tabs.tab("close-tab", 2);
        let mut snapshot = serde_json::json!({});
        tabs.resource_snapshot(&mut snapshot);
        assert_eq!(snapshot["searchEngine"], "bing");
        tabs.tab("select-tab", 1);
        assert_eq!(tabs.browser_theme(Theme::Light), Theme::Light);
        setting(&mut tabs, "shelf-on");
        assert_eq!(read(&dir).unwrap().unwrap().engine, SearchEngine::DuckDuckGo);
        tabs.tab("close-tab", 3);
        tabs.start(true);
        tabs.resource_snapshot(&mut snapshot);
        assert_eq!(snapshot["searchEngine"], "duckduckgo");
    }

    #[test]
    fn an_unknown_saved_engine_uses_defaults_without_overwriting_the_file() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().canonicalize().unwrap();
        let old = r#"{"policy":"keep","budget":0,"favorites":true,"recent":false,"engine":"https://example.org"}"#;
        fs::write(dir.join(FILE), old).unwrap();
        let mut tabs = Tabs::<()>::default();
        tabs.load_resources(Some(&dir));
        let mut snapshot = serde_json::json!({});
        tabs.resource_snapshot(&mut snapshot);
        assert_eq!(snapshot["searchEngine"], "duckduckgo");
        assert_ne!(snapshot["resourceNotice"], "");
        setting(&mut tabs, "engine:bing");
        assert_eq!(fs::read_to_string(dir.join(FILE)).unwrap(), old);
    }

    #[test]
    fn the_longest_preferences_fit_the_storage_limit() {
        let prefs = Preferences {
            favorites: false,
            theme: Appearance::System,
            ..Preferences::default()
        };
        assert!(serde_json::to_vec(&prefs).unwrap().len() as u64 <= MAX_BYTES);
    }

    #[test]
    fn a_positional_file_never_turns_session_reopening_on() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().canonicalize().unwrap();
        let array = r#"["balanced",0,0,true,false,true]"#;
        fs::write(dir.join(FILE), array).unwrap();
        let mut tabs = Tabs::<()>::default();
        tabs.load_resources(Some(&dir));
        assert!(!tabs.reopens());
        // The unrecognised file keeps its bytes instead of being replaced.
        assert_eq!(fs::read_to_string(dir.join(FILE)).unwrap(), array);
    }

    #[test]
    fn preferences_from_before_the_newer_choices_are_kept() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().canonicalize().unwrap();
        let old =
            r#"{"policy":"keep","budget":900,"idle_minutes":5,"favorites":false,"recent":true,"reader_width":"wide"}"#;
        fs::write(dir.join(FILE), old).unwrap();
        let mut tabs = Tabs::<()>::default();
        tabs.load_resources(Some(&dir));
        assert!(!tabs.reopens());
        let mut snapshot = serde_json::json!({});
        tabs.resource_snapshot(&mut snapshot);
        assert_eq!(snapshot["browserTheme"], "app");
        assert_eq!(snapshot["searchEngine"], "duckduckgo");
        assert_eq!(snapshot["blankStart"], false);
        assert_eq!(snapshot["bookmarksBar"], false);
        assert_eq!(snapshot["pinWriting"], false);
        setting(&mut tabs, "reopen-on");
        let saved = read(&dir).unwrap().unwrap();
        assert_eq!((saved.favorites, saved.recent, saved.reopen), (false, true, true));
    }

    #[cfg(unix)]
    #[test]
    fn linked_preferences_are_neither_read_nor_replaced() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().canonicalize().unwrap();
        let foreign = dir.join("other");
        fs::write(&foreign, "user data").unwrap();
        std::os::unix::fs::symlink(&foreign, dir.join(FILE)).unwrap();
        let mut tabs = Tabs::<()>::default();
        tabs.load_resources(Some(&dir));
        setting(&mut tabs, "shelf-on");
        assert_eq!(tabs.readers.scheduler.store.notice, TEMPORARY);
        assert!(dir.join(FILE).is_symlink());
        assert_eq!(fs::read_to_string(&foreign).unwrap(), "user data");
    }
}
