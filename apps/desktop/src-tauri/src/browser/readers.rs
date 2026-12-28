//! A tab owns its view and back/forward stack. Only an explicit confirmation
//! in trusted controls can turn a restored address into a network request.
use super::{library, resources, Page, Tabs};
use std::time::Instant;
use tauri::Url;

pub(super) struct Tab<V> {
    pub id: u64,
    pub private: bool,
    pinned: bool,
    keep: bool,
    inactive_since: Option<Instant>,
    pub zoom: i32,
    pub view: Option<V>,
    pub project: Option<super::project::Project>,
    pub document: u64,
    pub history: Vec<Url>,
    pub index: usize,
}

impl<V> Tab<V> {
    fn blank(id: u64, private: bool) -> Self {
        Self {
            id,
            private,
            pinned: false,
            keep: false,
            inactive_since: None,
            zoom: 100,
            view: None,
            project: None,
            document: 0,
            history: Vec::new(),
            index: 0,
        }
    }
    pub fn loaded(&self) -> bool {
        self.project.is_some() || self.view.is_some()
    }
    pub fn url(&self) -> Option<&Url> {
        self.history.get(self.index)
    }
    fn restorable(&self) -> Option<Url> {
        if self.private || self.project.is_some() {
            return None;
        }
        let url = self.url()?;
        library::clean(url).filter(|clean| clean == url)
    }
    fn eligible(&self, current: bool) -> bool {
        !current && !self.keep && self.view.is_some() && self.restorable().is_some()
    }
    pub(super) fn unload(&mut self) {
        self.view = None;
        self.inactive_since = None;
    }
    pub fn commit(&mut self, view: V, document: u64, url: Url, index: Option<usize>) {
        if let Some(i) = index {
            self.index = i;
        } else {
            self.history.truncate(self.index + 1);
            self.history.push(url);
            self.index = self.history.len() - 1;
        }
        self.document = document;
        self.inactive_since = None;
        self.view = Some(view);
    }
}

pub(super) struct Readers<V> {
    pub slots: Vec<Tab<V>>,
    active: u64,
    last: u64,
    closed: Vec<Url>,
    pub(super) scheduler: resources::Scheduler,
}

impl<V> Default for Readers<V> {
    fn default() -> Self {
        Self {
            slots: vec![Tab::blank(1, false)],
            active: 1,
            last: 1,
            closed: vec![],
            scheduler: resources::Scheduler::default(),
        }
    }
}

impl<V> Readers<V> {
    // A close always selects a neighbour or creates a new blank tab before
    // returning. No other operation removes slots or recycles their IDs.
    pub fn active(&self) -> &Tab<V> {
        self.slots.iter().find(|t| t.id == self.active).expect("live reader")
    }
    pub fn active_mut(&mut self) -> &mut Tab<V> {
        self.slots
            .iter_mut()
            .find(|t| t.id == self.active)
            .expect("live reader")
    }
    pub fn add(&mut self, private: bool) {
        self.last += 1;
        self.active = self.last;
        self.slots.push(Tab::blank(self.last, private));
    }
    pub fn can_reopen(&self) -> bool {
        !self.closed.is_empty()
    }
    pub fn forget(&mut self) {
        self.closed.clear()
    }
    // Derive eligibility from native state, including on the timer event.
    // Pinning only changes position, while Keep active protects the view.
    pub(super) fn background(&mut self, focused: bool, now: Instant) -> (usize, Option<(usize, Instant)>) {
        let mut loaded = 0;
        let mut oldest = None;
        for (index, tab) in self.slots.iter_mut().enumerate() {
            loaded += usize::from(tab.loaded());
            if tab.eligible(focused && self.active == tab.id) {
                let since = *tab.inactive_since.get_or_insert(now);
                if oldest.is_none_or(|(_, t)| since < t) {
                    oldest = Some((index, since));
                }
            } else {
                tab.inactive_since = None;
            }
        }
        (loaded, oldest)
    }
    pub fn describe(&self, focused: bool) -> Vec<serde_json::Value> {
        let private = self.active().private;
        self.slots
            .iter()
            .map(|t| {
                let current = focused && self.active == t.id;
                let origin = t.project.as_ref().map(|p| p.origin());
                let live = t.project.as_ref().is_some_and(|p| p.live());
                let muted = t.project.as_ref().is_some_and(|p| p.muted());
                let download = if (private || t.private) && !current {
                    None
                } else {
                    t.project.as_ref().map(|p| p.download())
                };
                let title = if live {
                    origin.clone().unwrap_or_else(|| "Website".into())
                } else if origin.is_some() {
                    format!("Session {}", t.id)
                } else {
                    t.url().and_then(Url::host_str).unwrap_or("New tab").to_owned()
                };
                serde_json::json!({"id":t.id.to_string(),"title":title,"local":origin.is_some()&&!live,"origin":origin,
                "live":live,"muted":muted,"download":download,
                "current":current,"private":t.private,"pinned":t.pinned,"keep":t.keep,
                "loaded":t.loaded(),"blank":!t.loaded()&&t.url().is_none(),"eligible":t.eligible(current)})
            })
            .collect()
    }
}

pub(super) enum Command {
    New(bool),
    Reopen,
    Library,
    Saved(String),
    Resources(resources::Setting),
    Zoom(i32),
    Tab(&'static str, u64),
}
pub(super) fn parse(text: &str) -> Option<Command> {
    if text.len() > 48 {
        return None;
    }
    if let Some(setting) = resources::Setting::parse(text) {
        return Some(Command::Resources(setting));
    }
    Some(match text {
        "new" => Command::New(false),
        "new-private" => Command::New(true),
        "reopen" => Command::Reopen,
        "library" => Command::Library,
        "bookmark" | "clear-history" | "history-on" | "history-off" => Command::Saved(text.into()),
        "zoom-in" => Command::Zoom(10),
        "zoom-out" => Command::Zoom(-10),
        "zoom-reset" => Command::Zoom(0),
        _ => {
            let (action, id) = text.split_once(':')?;
            let n = id.parse::<u64>().ok()?;
            if n == 0 || n.to_string() != id {
                return None;
            }
            if matches!(action, "visit-bookmark" | "visit-history" | "forget-bookmark") {
                return Some(Command::Saved(text.into()));
            }
            let op = [
                "pin-tab",
                "mute-tab",
                "keep-tab",
                "select-tab",
                "close-tab",
                "duplicate-tab",
                "left-tab",
                "right-tab",
                "unload-tab",
            ]
            .into_iter()
            .find(|s| *s == action)?;
            Command::Tab(op, n)
        }
    })
}

impl<V> Tabs<V> {
    pub fn in_reader(&self) -> bool {
        matches!(self.selected, None | Some(Page::Web))
    }
    pub fn private(&self) -> bool {
        self.in_reader() && self.readers.active().private
    }
    pub fn reveal(&mut self) {
        self.resources = false;
        self.library_open = false;
        self.selected = self.readers.active().loaded().then_some(Page::Web);
    }
    pub fn start(&mut self, private: bool) {
        self.readers.add(private);
        self.reveal();
    }
    pub fn reopen(&mut self) -> Option<Url> {
        if self.private() {
            return None;
        }
        let url = self.readers.closed.pop()?;
        self.start(false);
        Some(url)
    }
    // Return a destination to review on duplicate or when waking an unloaded tab.
    pub fn tab(&mut self, op: &str, id: u64) -> Option<Url> {
        let index = self.readers.slots.iter().position(|t| t.id == id)?;
        let current = self.in_reader() && self.readers.active == id;
        let slots = &mut self.readers.slots;
        let t = &mut slots[index];
        match op {
            "pin-tab" => {
                t.pinned = !t.pinned;
                slots.sort_by_key(|t| !t.pinned);
            }
            "mute-tab" => {
                if let Some(project) = t.project.as_mut().filter(|p| p.live()) {
                    project.mute(!project.muted());
                }
            }
            "keep-tab" => {
                t.keep = !t.keep;
                t.inactive_since = None;
            }
            "unload-tab" if self.resources && t.eligible(current) => {
                t.unload();
            }
            "left-tab" | "right-tab" => {
                let other = if op == "left-tab" {
                    index.checked_sub(1)?
                } else {
                    index + 1
                };
                if slots.get(other)?.pinned == slots[index].pinned {
                    slots.swap(index, other);
                }
            }
            "duplicate-tab" => {
                let url = t.project.as_ref().map(|p| &p.start).or_else(|| t.url())?.clone();
                let private = t.private;
                self.start(private);
                return Some(url);
            }
            "select-tab" => {
                t.inactive_since = None;
                self.readers.active = id;
                self.reveal();
            }
            "close-tab" => {
                if let Some(url) = t.restorable() {
                    let closed = &mut self.readers.closed;
                    if closed.len() == 20 {
                        closed.remove(0);
                    }
                    closed.push(url);
                }
                slots.remove(index);
                if self.readers.active != id {
                    return None;
                }
                if slots.is_empty() {
                    self.readers.add(false)
                } else {
                    self.readers.active = slots[index.min(slots.len() - 1)].id;
                }
                if !current {
                    return None;
                }
                self.reveal();
            }
            _ => {}
        }
        if matches!(op, "select-tab" | "close-tab") && self.selected.is_none() {
            return self.readers.active().restorable();
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;
    #[test]
    fn only_safe_inactive_tabs_release_and_restore_by_review() {
        let mut tabs = Tabs::default();
        let view = Rc::new(1);
        let weak = Rc::downgrade(&view);
        let url = Url::parse("https://example.org/help").unwrap();
        tabs.readers.active_mut().commit(view, 1, url.clone(), None);
        tabs.reveal();
        tabs.resources = true;
        tabs.tab("unload-tab", 1);
        assert!(weak.upgrade().is_some());
        tabs.start(false);
        tabs.resources = true;
        tabs.tab("keep-tab", 1);
        tabs.tab("unload-tab", 1);
        assert!(weak.upgrade().is_some());
        tabs.tab("keep-tab", 1);
        tabs.tab("unload-tab", 1);
        assert!(weak.upgrade().is_none());
        assert_eq!(tabs.tab("select-tab", 1), Some(url.clone()));
        assert!(tabs.readers.active().view.is_none());
        tabs.tab("close-tab", 1);
        assert_eq!(tabs.reopen(), Some(url));
        assert!(tabs.readers.active().url().is_none());
    }
    #[test]
    fn reorder_pin_and_duplicate_keep_per_tab_navigation_independent() {
        let mut tabs = Tabs::default();
        let a = Url::parse("https://example.org/a").unwrap();
        let b = Url::parse("https://example.org/b").unwrap();
        tabs.readers.active_mut().commit((), 1, a.clone(), None);
        tabs.readers.active_mut().commit((), 2, b.clone(), None);
        tabs.start(false);
        tabs.tab("pin-tab", 2);
        tabs.tab("right-tab", 2);
        assert_eq!(tabs.readers.slots[0].id, 2);
        assert_eq!(tabs.tab("duplicate-tab", 1), Some(b));
        assert!(tabs.readers.active().url().is_none());
        tabs.tab("select-tab", 1);
        assert_eq!(tabs.readers.active().index, 1);
        tabs.readers.active_mut().commit((), 3, a, Some(0));
        assert_eq!(tabs.readers.active().history.len(), 2);
        tabs.tab("close-tab", 1);
        assert!(tabs.readers.can_reopen());
        tabs.readers.forget();
        assert!(tabs.reopen().is_none());
    }

    #[test]
    fn private_and_query_tabs_are_never_restored() {
        let mut tabs = Tabs::default();
        for (private, url) in [(true, "https://example.org/"), (false, "https://example.org/?q=user")] {
            tabs.start(private);
            let id = tabs.readers.active;
            tabs.readers.active_mut().commit((), 7, Url::parse(url).unwrap(), None);
            tabs.tab("select-tab", 1);
            tabs.resources = true;
            tabs.tab("unload-tab", id);
            assert!(tabs.readers.slots.last().unwrap().view.is_some());
            tabs.tab("close-tab", id);
            assert!(!tabs.readers.can_reopen());
        }
        tabs.tab("close-tab", 1);
        assert_eq!(tabs.readers.slots.len(), 1);
        assert_ne!(tabs.readers.active, 1);
        for bad in [
            "select-tab:-1",
            "visit-history:2:1",
            "forget-bookmark:0",
            "visit-tab:01",
            "select-tab:+1",
        ] {
            assert!(parse(bad).is_none());
        }
    }
}
