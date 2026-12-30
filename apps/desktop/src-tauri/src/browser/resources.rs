//! One optional deadline on the Browser event loop. There is no timer thread,
//! no speculative reload and no per-tab background sampler.
use super::{library, Action, Tabs};
use ff_broker::Theme;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tao::event_loop::{ControlFlow, EventLoopProxy};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Policy {
    Balanced,
    Save,
    Keep,
}

impl Policy {
    // The native engines do not confirm suspension. Only inert Reader pages
    // can be released, and only after the full inactivity interval.
    fn limits(self) -> Option<(usize, Duration)> {
        match self {
            Self::Balanced => Some((5, Duration::from_secs(15 * 60))),
            Self::Save => Some((2, Duration::from_secs(3 * 60))),
            Self::Keep => None,
        }
    }
}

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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum ReaderSpacing {
    #[default]
    Normal,
    Tight,
    Loose,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum ReaderWidth {
    #[default]
    Normal,
    Narrow,
    Wide,
}

pub(super) enum Setting {
    Policy(Policy),
    Budget(u32),
    IdleMinutes(u16),
    Favorites(bool),
    Recent(bool),
    Reopen(bool),
    Appearance(Appearance),
    Engine(SearchEngine),
    Blank(bool),
    Shelf(bool),
    PinWriting(bool),
    ReaderSpacing(ReaderSpacing),
    ReaderWidth(ReaderWidth),
}

impl Setting {
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "policy:balanced" => Self::Policy(Policy::Balanced),
            "policy:save" => Self::Policy(Policy::Save),
            "policy:keep" => Self::Policy(Policy::Keep),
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
            "reader-spacing:normal" => Self::ReaderSpacing(ReaderSpacing::Normal),
            "reader-spacing:tight" => Self::ReaderSpacing(ReaderSpacing::Tight),
            "reader-spacing:loose" => Self::ReaderSpacing(ReaderSpacing::Loose),
            "reader-width:normal" => Self::ReaderWidth(ReaderWidth::Normal),
            "reader-width:narrow" => Self::ReaderWidth(ReaderWidth::Narrow),
            "reader-width:wide" => Self::ReaderWidth(ReaderWidth::Wide),
            _ => {
                if let Some(digits) = text.strip_prefix("idle:") {
                    let n = digits.parse::<u16>().ok()?;
                    if n.to_string() != digits || n > 240 {
                        return None;
                    }
                    return Some(Self::IdleMinutes(n));
                }
                let digits = text.strip_prefix("budget:")?;
                let n = digits.parse::<u32>().ok()?;
                if n.to_string() != digits {
                    return None;
                }
                Self::Budget(n)
            }
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Preferences {
    policy: Policy,
    budget: u32,
    #[serde(default)]
    idle_minutes: u16,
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
    #[serde(default)]
    reader_spacing: ReaderSpacing,
    #[serde(default)]
    reader_width: ReaderWidth,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            policy: Policy::Balanced,
            budget: 0,
            idle_minutes: 0,
            favorites: true,
            recent: false,
            reopen: false,
            theme: Appearance::default(),
            engine: SearchEngine::default(),
            blank: false,
            shelf: false,
            pin_writing: false,
            reader_spacing: ReaderSpacing::default(),
            reader_width: ReaderWidth::default(),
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
    wake: Option<Instant>,
    released: Option<Instant>,
    measured: Option<(Instant, Option<u64>)>,
    pending: bool,
    panel: bool,
}

enum Review {
    Wait,
    Sample,
    Release(usize),
}

impl Scheduler {
    pub(super) fn end_private_session(&mut self) {
        self.private = None;
    }

    fn record(&mut self, now: Instant, value: Option<u64>) {
        self.pending = false;
        self.measured = Some((now, value));
    }

    fn cooling(&self, now: Instant) -> bool {
        self.released.is_some_and(|t| now < t + BACKOFF)
    }

    // Only arm a memory review if there is actually something we could
    // release. Do not retry immediately if a kernel statistic is unavailable.
    fn decide(&mut self, now: Instant, loaded: usize, oldest: Option<(usize, Instant)>) -> Review {
        self.wake = None;
        let (Some((preferred, policy_idle)), Some((index, since))) = (self.prefs.policy.limits(), oldest) else {
            return Review::Wait;
        };
        let idle = if self.prefs.idle_minutes > 0 {
            Duration::from_secs(u64::from(self.prefs.idle_minutes) * 60)
        } else {
            policy_idle
        };
        let over_count = loaded > preferred;
        if !over_count && (!cfg!(target_os = "linux") || self.prefs.budget == 0) {
            return Review::Wait;
        }
        let mut deadline = since + idle;
        if let Some(last) = self.released {
            deadline = deadline.max(last + BACKOFF);
        }
        if now < deadline {
            self.wake = Some(deadline);
            return Review::Wait;
        }
        if over_count {
            return Review::Release(index);
        }
        if let Some((measured, reading)) = self.measured {
            if measured >= deadline && now < measured + REVIEW {
                if reading.is_some_and(|mib| mib > u64::from(self.prefs.budget)) {
                    return Review::Release(index);
                }
                self.wake = Some(measured + REVIEW);
                return Review::Wait;
            }
        }
        // update_resources starts one measurement. Its completion wakes the loop.
        Review::Sample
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
        let temporary = self.private()
            && matches!(
                change,
                Setting::Appearance(_) | Setting::Engine(_) | Setting::ReaderSpacing(_) | Setting::ReaderWidth(_)
            );
        let s = &mut self.readers.scheduler;
        let prefs = if temporary {
            s.private.get_or_insert(s.prefs)
        } else {
            &mut s.prefs
        };
        match change {
            Setting::Policy(policy) => prefs.policy = policy,
            Setting::Budget(budget) => prefs.budget = budget,
            Setting::IdleMinutes(mins) => prefs.idle_minutes = mins,
            Setting::Favorites(on) => prefs.favorites = on,
            Setting::Recent(on) => prefs.recent = on,
            Setting::Reopen(on) => prefs.reopen = on,
            Setting::Appearance(theme) => prefs.theme = theme,
            Setting::Engine(engine) => prefs.engine = engine,
            Setting::Blank(on) => prefs.blank = on,
            Setting::Shelf(on) => prefs.shelf = on,
            Setting::PinWriting(on) => prefs.pin_writing = on,
            Setting::ReaderSpacing(spacing) => prefs.reader_spacing = spacing,
            Setting::ReaderWidth(width) => prefs.reader_width = width,
        }
        if !temporary {
            s.store.notice = if s.store.save(s.prefs).is_ok() { "" } else { TEMPORARY };
        }
    }

    fn reading_preferences(&self) -> &Preferences {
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
        match self.reading_preferences().theme {
            Appearance::App => app,
            Appearance::System => Theme::System,
            Appearance::Light => Theme::Light,
            Appearance::Dark => Theme::Dark,
        }
    }

    pub fn reading_layout(&self) -> (u8, u8) {
        let prefs = self.reading_preferences();
        let line_height = match prefs.reader_spacing {
            ReaderSpacing::Normal => 165,
            ReaderSpacing::Tight => 150,
            ReaderSpacing::Loose => 190,
        };
        let width = match prefs.reader_width {
            ReaderWidth::Normal => 70,
            ReaderWidth::Narrow => 56,
            ReaderWidth::Wide => 84,
        };
        (line_height, width)
    }

    pub fn resource_flow(&self) -> ControlFlow {
        match self.readers.scheduler.wake {
            Some(when) if !self.dialog => ControlFlow::WaitUntil(when),
            _ => ControlFlow::Wait,
        }
    }

    pub fn accept_memory(&mut self, value: Option<u64>) {
        self.readers.scheduler.record(Instant::now(), value);
    }

    pub fn resource_snapshot(&self, snapshot: &mut serde_json::Value) {
        let s = &self.readers.scheduler;
        let now = Instant::now();
        let memory = s.measured.filter(|(t, _)| now < *t + REVIEW).and_then(|(_, n)| n);
        snapshot["policy"] = serde_json::json!(s.prefs.policy);
        snapshot["budget"] = s.prefs.budget.into();
        snapshot["idleMinutes"] = s.prefs.idle_minutes.into();
        snapshot["showFavorites"] = s.prefs.favorites.into();
        snapshot["showRecent"] = s.prefs.recent.into();
        let reading = self.reading_preferences();
        snapshot["browserTheme"] = serde_json::json!(reading.theme);
        snapshot["searchEngine"] = serde_json::json!(reading.engine);
        snapshot["blankStart"] = s.prefs.blank.into();
        snapshot["bookmarksBar"] = s.prefs.shelf.into();
        snapshot["pinWriting"] = s.prefs.pin_writing.into();
        snapshot["readerSpacing"] = serde_json::json!(reading.reader_spacing);
        snapshot["readerWidth"] = serde_json::json!(reading.reader_width);
        snapshot["budgetSupported"] = cfg!(target_os = "linux").into();
        snapshot["memory"] = serde_json::json!(memory);
        snapshot["cooldown"] = s.cooling(now).into();
        snapshot["resourceNotice"] = s.store.notice.into();
    }

    fn review_at(&mut self, now: Instant) -> bool {
        if self.dialog {
            return false;
        }
        let (loaded, oldest) = self.readers.background(now);
        let s = &mut self.readers.scheduler;
        let opening = self.resources && !s.panel;
        s.panel = self.resources;
        let decision = s.decide(now, loaded, oldest);
        if let Review::Release(index) = decision {
            self.readers.slots[index].unload();
            s.released = Some(now);
            s.measured = None;
            // Recompute the next deadline, including the mandatory pause
            // before another release. Stop waking if only protected tabs remain.
            let (remaining, next) = self.readers.background(now);
            self.readers.scheduler.decide(now, remaining, next);
        }
        let s = &mut self.readers.scheduler;
        let pressure = matches!(decision, Review::Sample);
        let refresh = opening && s.measured.is_none_or(|(t, _)| now >= t + BACKOFF);
        if cfg!(target_os = "linux") && !s.pending && (pressure || refresh) {
            s.pending = true;
            return true;
        }
        false
    }

    pub fn update_resources(&mut self, proxy: &EventLoopProxy<Action>) {
        if self.review_at(Instant::now()) {
            let channel = proxy.clone();
            if std::thread::Builder::new()
                .name("browser-sample".into())
                .spawn(move || {
                    let _ = channel.send_event(Action::Memory(tree_mib()));
                })
                .is_err()
            {
                self.accept_memory(None);
                self.review_at(Instant::now());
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
        tabs.readers.active_mut().commit((), 1, Url::parse(url).unwrap(), None);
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
        let mut tabs = Tabs::default();
        tabs.load_resources(Some(&dir));
        let mut snapshot = serde_json::json!({});
        tabs.resource_snapshot(&mut snapshot);
        assert_eq!(snapshot["policy"], "balanced");
        assert_eq!(snapshot["budget"], 0);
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
            "policy:auto",
            "budget:01",
            "budget:+1",
            "budget: 1",
            "budget:-1",
            "budget:4294967296",
            "recent-on:1",
            "appearance:contrast",
            "engine:https://example.org",
            "engine:google ",
            "blank-on:1",
            "shelf-true",
            "pin-writing-once",
            "reader-spacing:165",
            "reader-width:70ch",
            "mute-tab:0",
        ] {
            assert!(parse(command).is_none());
        }
        assert!(matches!(parse("mute-tab:1"), Some(Command::Tab("mute-tab", 1))));
        load(&mut tabs, "https://example.org/private");
        for command in ["policy:save", "budget:0", "budget:256", "favorites-off", "recent-on"] {
            setting(&mut tabs, command);
        }
        let mut reopened = Tabs::<()>::default();
        reopened.load_resources(Some(&dir));
        reopened.resource_snapshot(&mut snapshot);
        assert_eq!(snapshot["policy"], "save");
        assert_eq!(snapshot["budget"], 256);
        assert_eq!(snapshot["showFavorites"], false);
        assert_eq!(snapshot["showRecent"], true);
        assert_eq!(snapshot["resourceNotice"], "");
        let path = dir.join(FILE);
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("example.org"));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);

        // A second instance must not silently overwrite a more recent choice.
        setting(&mut reopened, "policy:keep");
        setting(&mut tabs, "favorites-on");
        tabs.resource_snapshot(&mut snapshot);
        assert_eq!(snapshot["resourceNotice"], TEMPORARY);
        assert_eq!(snapshot["showFavorites"], true);
        assert_eq!(read(&dir).unwrap().unwrap().policy, Policy::Keep);
        fs::write(&path, "broken").unwrap();
        let mut damaged = Tabs::default();
        damaged.load_resources(Some(&dir));
        setting(&mut damaged, "recent-off");
        assert_eq!(fs::read_to_string(&path).unwrap(), "broken");
    }

    #[test]
    fn browser_choices_survive_reopening_and_can_return_to_defaults() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().canonicalize().unwrap();
        let mut tabs = Tabs::default();
        tabs.load_resources(Some(&dir));
        let mut snapshot = serde_json::json!({});
        for command in [
            "appearance:dark",
            "engine:google",
            "blank-on",
            "shelf-on",
            "pin-writing-on",
            "reader-spacing:tight",
            "reader-width:wide",
        ] {
            setting(&mut tabs, command);
        }
        let mut reopened = Tabs::default();
        reopened.load_resources(Some(&dir));
        reopened.resource_snapshot(&mut snapshot);
        assert_eq!(snapshot["browserTheme"], "dark");
        assert_eq!(snapshot["searchEngine"], "google");
        assert_eq!(snapshot["blankStart"], true);
        assert_eq!(snapshot["bookmarksBar"], true);
        assert_eq!(snapshot["pinWriting"], true);
        assert_eq!(snapshot["readerSpacing"], "tight");
        assert_eq!(snapshot["readerWidth"], "wide");
        assert_eq!(reopened.browser_theme(Theme::Light), Theme::Dark);
        assert_eq!(reopened.browser_theme(Theme::Contrast), Theme::Contrast);
        assert_eq!(reopened.reading_layout(), (150, 84));

        setting(&mut reopened, "appearance:system");
        assert_eq!(reopened.browser_theme(Theme::Dark), Theme::System);
        setting(&mut reopened, "appearance:light");
        assert_eq!(reopened.browser_theme(Theme::Dark), Theme::Light);
        setting(&mut reopened, "engine:bing");
        reopened.resource_snapshot(&mut snapshot);
        assert_eq!(snapshot["searchEngine"], "bing");
        setting(&mut reopened, "reader-spacing:loose");
        setting(&mut reopened, "reader-width:narrow");
        assert_eq!(reopened.reading_layout(), (190, 56));
        for command in [
            "appearance:app",
            "engine:duckduckgo",
            "blank-off",
            "shelf-off",
            "pin-writing-off",
            "reader-spacing:normal",
            "reader-width:normal",
        ] {
            setting(&mut reopened, command);
        }
        assert_eq!(read(&dir).unwrap(), Some(Preferences::default()));
        assert_eq!(reopened.browser_theme(Theme::Dark), Theme::Dark);
        assert_eq!(reopened.reading_layout(), (165, 70));
    }

    #[test]
    fn private_reading_and_search_choices_end_with_the_last_private_tab() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().canonicalize().unwrap();
        let mut tabs = Tabs::default();
        tabs.load_resources(Some(&dir));
        setting(&mut tabs, "reader-width:narrow");
        let original = fs::read(dir.join(FILE)).unwrap();
        tabs.start(true);
        for command in [
            "reader-spacing:loose",
            "reader-width:wide",
            "appearance:dark",
            "engine:bing",
        ] {
            setting(&mut tabs, command);
        }
        assert_eq!(tabs.reading_layout(), (190, 84));
        assert_eq!(tabs.browser_theme(Theme::Light), Theme::Dark);
        assert_eq!(fs::read(dir.join(FILE)).unwrap(), original);
        tabs.start(true);
        tabs.tab("close-tab", 2);
        let mut snapshot = serde_json::json!({});
        tabs.resource_snapshot(&mut snapshot);
        assert_eq!(snapshot["searchEngine"], "bing");
        tabs.tab("select-tab", 1);
        assert_eq!(tabs.reading_layout(), (165, 56));
        assert_eq!(tabs.browser_theme(Theme::Light), Theme::Light);
        setting(&mut tabs, "shelf-on");
        assert_eq!(read(&dir).unwrap().unwrap().engine, SearchEngine::DuckDuckGo);
        tabs.tab("close-tab", 3);
        tabs.start(true);
        tabs.resource_snapshot(&mut snapshot);
        assert_eq!(snapshot["searchEngine"], "duckduckgo");
        assert_eq!(tabs.reading_layout(), (165, 56));
    }

    #[test]
    fn an_unknown_saved_engine_uses_defaults_without_overwriting_the_file() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().canonicalize().unwrap();
        let old = r#"{"policy":"keep","budget":0,"favorites":true,"recent":false,"engine":"https://example.org"}"#;
        fs::write(dir.join(FILE), old).unwrap();
        let mut tabs = Tabs::default();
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
            budget: u32::MAX,
            idle_minutes: 240,
            favorites: false,
            theme: Appearance::System,
            ..Preferences::default()
        };
        assert!(serde_json::to_vec(&prefs).unwrap().len() as u64 <= MAX_BYTES);
    }

    #[test]
    fn custom_idle_threshold_persists_and_overrides_policy_interval() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().canonicalize().unwrap().join("idle-test");
        let mut tabs = Tabs::<()>::default();
        tabs.load_resources(Some(&dir));
        assert!(parse("idle:01").is_none());
        assert!(parse("idle:241").is_none());
        assert!(parse("idle:-1").is_none());
        setting(&mut tabs, "policy:save");
        setting(&mut tabs, "idle:1");
        let mut snap = serde_json::json!({});
        tabs.resource_snapshot(&mut snap);
        assert_eq!(snap["idleMinutes"], 1);

        // With Save policy (2 preferred tabs) and custom 1m idle threshold,
        // the oldest of 3 loaded tabs suspends after 60s instead of 180s.
        let t0 = Instant::now();
        load(&mut tabs, "https://example.org/one");
        tabs.start(false);
        load(&mut tabs, "https://example.org/two");
        tabs.start(false);
        load(&mut tabs, "https://example.org/three");
        tabs.review_at(t0);
        assert!(tabs.readers.slots[0].loaded());
        tabs.review_at(t0 + Duration::from_secs(60));
        assert!(!tabs.readers.slots[0].loaded());
        assert!(tabs.readers.slots[0].suspended);
        // Active tab is never auto-suspended.
        assert!(tabs.readers.active().loaded());

        let mut reopened = Tabs::<()>::default();
        reopened.load_resources(Some(&dir));
        reopened.resource_snapshot(&mut snap);
        assert_eq!(snap["idleMinutes"], 1);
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
        let old = r#"{"policy":"keep","budget":900,"favorites":false,"recent":true}"#;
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
        assert_eq!(snapshot["readerSpacing"], "normal");
        assert_eq!(snapshot["readerWidth"], "normal");
        setting(&mut tabs, "reopen-on");
        let saved = read(&dir).unwrap().unwrap();
        assert_eq!((saved.policy, saved.budget), (Policy::Keep, 900));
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
        let mut tabs = Tabs::default();
        tabs.load_resources(Some(&dir));
        setting(&mut tabs, "policy:keep");
        assert_eq!(tabs.readers.scheduler.store.notice, TEMPORARY);
        assert!(dir.join(FILE).is_symlink());
        assert_eq!(fs::read_to_string(&foreign).unwrap(), "user data");
    }

    #[test]
    fn save_memory_releases_least_recent_first_and_stops_at_target() {
        let mut tabs = Tabs::default();
        let start = Instant::now();
        setting(&mut tabs, "policy:save");
        for i in 0..4 {
            if i != 0 {
                tabs.start(false);
            }
            load(&mut tabs, "https://example.org/guide");
            tabs.review_at(start + Duration::from_secs(i));
        }
        tabs.tab("pin-tab", 2);
        // The oldest reader is pinned, so tab three sets the deadline.
        tabs.tab("select-tab", 1);
        tabs.review_at(start + Duration::from_secs(4));
        let due = start + Duration::from_secs(183);
        assert!(matches!(tabs.resource_flow(), ControlFlow::WaitUntil(t) if t == due));
        tabs.review_at(due - Duration::from_millis(1));
        assert!(tabs.readers.slots.iter().all(|t| t.loaded()));
        tabs.review_at(due);
        assert_eq!(
            tabs.readers
                .slots
                .iter()
                .filter(|t| !t.loaded())
                .map(|t| t.id)
                .collect::<Vec<_>>(),
            vec![3]
        );
        assert!(matches!(tabs.resource_flow(), ControlFlow::WaitUntil(t) if t == due + BACKOFF));
        // Unpinning starts a new idle interval. At the target count the timer stops anyway.
        tabs.tab("pin-tab", 2);
        tabs.review_at(due + BACKOFF);
        assert_eq!(
            tabs.readers
                .slots
                .iter()
                .filter(|t| !t.loaded())
                .map(|t| t.id)
                .collect::<Vec<_>>(),
            vec![3, 4]
        );
        assert!(matches!(tabs.resource_flow(), ControlFlow::Wait));
        assert_eq!(tabs.tab("select-tab", 3).unwrap().as_str(), "https://example.org/guide");
        assert!(!tabs.readers.active().loaded());
    }

    #[test]
    fn keep_private_query_visible_and_pending_confirmation_prevent_release() {
        let mut tabs = Tabs::default();
        let start = Instant::now();
        setting(&mut tabs, "budget:1");
        load(&mut tabs, "https://example.org/guide");
        tabs.tab("keep-tab", 1);
        for (private, url) in [
            (true, "https://example.org/guide"),
            (false, "https://example.org/?q=user"),
            (false, "https://example.org/help#section"),
            (false, "https://example.org/final"),
            (false, "https://example.org/current"),
        ] {
            tabs.start(private);
            load(&mut tabs, url);
        }
        tabs.tab("keep-tab", 5);
        assert!(!tabs.review_at(start));
        assert!(matches!(tabs.resource_flow(), ControlFlow::Wait));
        tabs.tab("keep-tab", 5);
        tabs.review_at(start);
        let due = start + Duration::from_secs(900);
        assert!(matches!(tabs.resource_flow(), ControlFlow::WaitUntil(t) if t == due));
        tabs.dialog = true;
        assert!(matches!(tabs.resource_flow(), ControlFlow::Wait));
        tabs.review_at(due);
        assert!(tabs.readers.slots.iter().all(|t| t.loaded()));
        tabs.dialog = false;
        setting(&mut tabs, "policy:keep");
        tabs.review_at(due);
        assert!(matches!(tabs.resource_flow(), ControlFlow::Wait));
        assert!(tabs.readers.slots.iter().all(|t| t.loaded()));
        setting(&mut tabs, "policy:balanced");
        tabs.review_at(due);
        assert!(!tabs.readers.slots[4].loaded());
        assert!(matches!(tabs.resource_flow(), ControlFlow::Wait));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_pending_memory_reading_cannot_override_new_tab_protection() {
        for protect in ["pin-tab", "keep-tab", "split-tab"] {
            let mut tabs = Tabs::default();
            setting(&mut tabs, "budget:256");
            load(&mut tabs, "https://example.org/guide");
            tabs.start(false);
            load(&mut tabs, "https://example.org/current");
            let start = Instant::now();
            tabs.review_at(start);
            let due = start + Duration::from_secs(900);
            assert!(tabs.review_at(due));

            tabs.tab(protect, 1);
            tabs.readers.scheduler.record(due, Some(512));
            assert!(!tabs.review_at(due));
            assert!(tabs.readers.slots.iter().all(|t| t.loaded()), "{protect}");
            assert!(matches!(tabs.resource_flow(), ControlFlow::Wait));
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn budget_measurement_is_single_flight_and_rechecks_after_loading() {
        let mut tabs = Tabs::default();
        let start = Instant::now();
        setting(&mut tabs, "budget:256");
        load(&mut tabs, "https://example.org/guide");
        tabs.start(false);
        tabs.review_at(start);
        let due = start + Duration::from_secs(900);
        assert!(tabs.review_at(due));
        assert!(!tabs.review_at(due));
        assert!(matches!(tabs.resource_flow(), ControlFlow::Wait));
        tabs.readers.scheduler.record(due, None);
        assert!(!tabs.review_at(due));
        assert!(matches!(tabs.resource_flow(), ControlFlow::WaitUntil(t) if t == due + REVIEW));
        let check = due + REVIEW;
        assert!(tabs.review_at(check));
        tabs.readers.scheduler.record(check, Some(256));
        tabs.review_at(check);
        assert!(tabs.readers.slots[0].loaded());
        assert!(tabs.review_at(check + REVIEW));
        tabs.tab("select-tab", 1);
        tabs.readers.scheduler.record(check + REVIEW, Some(512));
        tabs.review_at(check + REVIEW);
        assert!(tabs.readers.active().loaded());
        assert!(matches!(tabs.resource_flow(), ControlFlow::Wait));
        tabs.tab("select-tab", 2);
        tabs.review_at(check + REVIEW);
        let next = check + REVIEW + Duration::from_secs(900);
        assert!(tabs.review_at(next));
        tabs.readers.scheduler.record(next, Some(257));
        tabs.review_at(next);
        assert!(!tabs.readers.slots[0].loaded());
        assert!(matches!(tabs.resource_flow(), ControlFlow::Wait));
    }
}
