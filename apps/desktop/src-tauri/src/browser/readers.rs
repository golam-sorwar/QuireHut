//! The tabs of the window. An open website belongs to its tab and ends with it.
//! A tab without a page only remembers an address, and loads it when it is shown.
use super::{
    choices::Choice,
    groups::{self, Group},
    library,
    profile_id::{spell, Id},
    project::{Membership, Project},
    resources,
    studio::Sent,
    Page, Tabs,
};
use std::time::Instant;
use tauri::Url;

pub(super) struct Tab {
    pub id: u64,
    /// The tab that a pop-up returns to when it closes.
    opener: Option<u64>,
    pub private: bool,
    /// Whose sign-ins its websites get. Without one it is the first profile.
    pub profile: Option<Id>,
    label: String,
    pub pinned: bool,
    /// The number of its group. Only the group commands change it.
    pub group: Option<u64>,
    pub suspended: bool,
    /// It went to sleep by itself.
    slept: bool,
    /// Since when its page waits to go to sleep, because nobody sees it.
    waits: Option<Instant>,
    /// What the page called itself before it went to sleep.
    title: String,
    /// Whether the page that wakes up is silent.
    pub muted: bool,
    pub zoom: i32,
    /// The site that the zoom belongs to.
    #[cfg(feature = "project-preview")]
    site: Option<String>,
    pub project: Option<Project>,
    /// Where a tab without a page goes when it is shown.
    address: Option<Url>,
    /// How that page was when it went to sleep. Only in memory, because it can hold what a person typed.
    place: Option<web_engine::Place>,
    /// The page that is shown, by number, and its address. Another page gets another number.
    pub document: u64,
    #[cfg(any(test, feature = "project-preview"))]
    seen: Option<Url>,
    pub sent: Option<Sent>,
}

impl Tab {
    fn blank(id: u64, private: bool, profile: Option<Id>) -> Self {
        Self {
            id,
            opener: None,
            private,
            profile: profile.filter(|_| !private),
            label: String::new(),
            pinned: false,
            group: None,
            suspended: false,
            slept: false,
            waits: None,
            title: String::new(),
            muted: false,
            zoom: 100,
            #[cfg(feature = "project-preview")]
            site: None,
            project: None,
            address: None,
            place: None,
            document: 0,
            #[cfg(any(test, feature = "project-preview"))]
            seen: None,
            sent: None,
        }
    }
    pub fn loaded(&self) -> bool {
        self.project.is_some()
    }
    pub fn local_project(&self) -> bool {
        self.project.as_ref().is_some_and(|p| !p.live())
    }
    /// The website of this tab, whether it is open or asleep.
    pub fn url(&self) -> Option<Url> {
        match &self.project {
            Some(project) => project.url().filter(|_| project.live()),
            None => self.address.clone(),
        }
    }
    /// The address for opening the website again while the Browser runs. A sign-in only works once.
    fn again(&self) -> Option<Url> {
        self.url().filter(|url| !super::project::sign_in(url))
    }
    /// The address, when it may be kept on the disk as it is.
    fn restorable(&self) -> Option<Url> {
        let url = self.url().filter(|_| !self.private)?;
        library::clean(&url).filter(|clean| *clean == url)
    }
    pub(super) fn can_sleep(&self, active: u64, split: Option<u64>) -> bool {
        self.id != active
            && split != Some(self.id)
            && !self.pinned
            && !self.unfinished_page()
            && self
                .project
                .as_ref()
                .is_some_and(|p| p.live() && !p.occupied() && !p.downloading() && !p.status().playing)
            && !self.private
            && self.again().is_some()
    }
    /// Ends the page and remembers its address. What a person typed into it is gone.
    fn sleep(&mut self, address: Option<Url>) {
        if let Some(project) = self.project.take() {
            self.title = project.status().title;
            self.muted = project.muted();
        }
        self.address = address;
        self.place = None;
        self.suspended = true;
        self.slept = false;
        self.waits = None;
    }
    /// Ends the page, and lets it wake up as it was as far as its engine can do that.
    fn rest(&mut self) {
        let place = self.project.as_ref().and_then(Project::place);
        self.sleep(self.url());
        self.place = place;
    }
    /// The place of the page that slept, when this is its address.
    pub fn place_of(&self, url: &Url) -> Option<web_engine::Place> {
        self.place.clone().filter(|_| self.address.as_ref() == Some(url))
    }
    /// A tab that shows nothing and remembers nothing.
    pub fn empty(&self) -> bool {
        !self.private
            && !self.pinned
            && self.group.is_none()
            && !self.loaded()
            && self.address.is_none()
            && !self.unfinished_page()
    }
    #[cfg(feature = "project-preview")]
    fn belongs_to(&self, profile: Id, first: bool) -> bool {
        !self.private && (self.profile == Some(profile) || first && self.profile.is_none())
    }
    pub fn show(&mut self, project: Project) {
        // A local project has a session of its own. The tab stays in its profile for the next website.
        if project.live() {
            self.profile = project.kept();
        }
        self.project = Some(project);
        self.address = None;
        self.place = None;
        self.title.clear();
        self.muted = false;
        self.suspended = false;
    }
    pub fn set_zoom(&mut self, percent: i32) {
        if self.zoom == percent {
            return;
        }
        if let Some(project) = &self.project {
            project.zoom(f64::from(percent) / 100.);
        }
        self.zoom = percent;
    }
    /// Shows another site at its own zoom. Pages of the same site keep the one they have.
    #[cfg(feature = "project-preview")]
    pub fn arrive(&mut self, site: String, zoom: i32) {
        if self.site.as_ref() != Some(&site) {
            self.set_zoom(zoom);
            self.site = Some(site);
        }
    }
    /// Whether the saved zoom of this site applies here. Private tabs and local projects keep their own.
    #[cfg(feature = "project-preview")]
    pub fn zooms_with(&self, site: &str) -> bool {
        !self.private && !self.local_project() && self.site.as_deref() == Some(site)
    }
    #[cfg(test)]
    pub fn visit(&mut self, url: Url) {
        match &self.project {
            Some(project) => project.visit(&url),
            None => self.show(Project::made_up(url)),
        }
    }
}

/// A tab that was closed a moment ago.
struct Closed {
    number: u64,
    url: Url,
    profile: Option<Id>,
}

pub(super) struct Readers {
    pub slots: Vec<Tab>,
    pub groups: Vec<Group>,
    /// Numbers groups and closed tabs, so that an old command never reaches another one.
    pub serial: u64,
    /// The profile of tabs that name none.
    pub first: Option<Id>,
    active: u64,
    pub split: Option<u64>,
    /// The current tab is the right pane of the split.
    flipped: bool,
    last: u64,
    #[cfg(any(test, feature = "project-preview"))]
    documents: u64,
    closed: Vec<Closed>,
    pub(super) scheduler: resources::Scheduler,
}

impl Default for Readers {
    fn default() -> Self {
        Self {
            slots: vec![Tab::blank(1, false, None)],
            groups: vec![],
            serial: 0,
            first: None,
            active: 1,
            split: None,
            flipped: false,
            last: 1,
            #[cfg(any(test, feature = "project-preview"))]
            documents: 0,
            closed: vec![],
            scheduler: resources::Scheduler::default(),
        }
    }
}

impl Readers {
    // A close always selects a neighbour or creates a new blank tab before
    // returning. No other operation removes slots or recycles their IDs.
    pub fn active(&self) -> &Tab {
        self.slots.iter().find(|t| t.id == self.active).expect("live reader")
    }
    pub fn active_mut(&mut self) -> &mut Tab {
        self.slots
            .iter_mut()
            .find(|t| t.id == self.active)
            .expect("live reader")
    }
    pub fn add(&mut self, private: bool) {
        // A new tab continues in the profile of the one in front.
        let profile = self.active().profile;
        self.last += 1;
        self.active = self.last;
        self.slots.push(Tab::blank(self.last, private, profile));
        self.sanitize_split();
    }
    pub fn split_tab(&self) -> Option<&Tab> {
        let id = self.split?;
        self.slots.iter().find(|t| t.id == id && t.id != self.active)
    }
    /// The two visible tabs, left one first.
    pub fn panes(&self) -> Option<(&Tab, &Tab)> {
        let (current, other) = (self.active(), self.split_tab()?);
        Some(if self.flipped {
            (other, current)
        } else {
            (current, other)
        })
    }
    /// Makes a tab current. A pane that is already visible stays on its side.
    fn focus(&mut self, id: u64) {
        if self.split == Some(id) {
            self.split = Some(self.active);
            self.flipped = !self.flipped;
        }
        self.active = id;
        self.sanitize_split();
    }
    /// Whether the tab shows another page than at the last look. It then gets a number of its own.
    #[cfg(any(test, feature = "project-preview"))]
    pub fn turn(&mut self, id: u64, visited: bool) {
        let next = self.documents + 1;
        let Some(tab) = self.slots.iter_mut().find(|t| t.id == id) else {
            return;
        };
        let now = tab.url();
        if visited || now != tab.seen {
            self.documents = next;
            tab.document = next;
            tab.seen = now;
            // The new page has not been out of view for long.
            tab.waits = tab.waits.map(|_| Instant::now());
        }
    }
    fn sanitize_split(&mut self) {
        let Some(split_id) = self.split else {
            return;
        };
        let active_private = self.active().private;
        let valid = split_id != self.active
            && self
                .slots
                .iter()
                .any(|t| t.id == split_id && t.private == active_private);
        if !valid {
            self.split = None;
        }
    }
    pub fn toggle_split(&mut self) -> bool {
        if self.split.is_some() {
            self.split = None;
            return false;
        }
        let active_id = self.active;
        let active_private = self.active().private;
        // Prefer another loaded tab with matching privacy; fall back to one that can be woken.
        let candidate = self
            .slots
            .iter()
            .find(|t| t.id != active_id && t.private == active_private && t.loaded())
            .or_else(|| {
                self.slots
                    .iter()
                    .find(|t| t.id != active_id && t.private == active_private && t.address.is_some())
            })
            .map(|t| t.id);
        self.split = candidate;
        self.flipped = false;
        self.split.is_some()
    }
    pub fn set_split(&mut self, id: u64) -> bool {
        if id == self.active {
            return false;
        }
        let active_private = self.active().private;
        if self.slots.iter().any(|t| t.id == id && t.private == active_private) {
            self.flipped &= self.split.is_some();
            self.split = Some(id);
            true
        } else {
            false
        }
    }
    /// Puts a tab to the right of the page that opened it, which stays in front. A tab that was there stays open.
    pub fn beside(&mut self, opener: u64, id: u64) {
        self.focus(opener);
        if self.set_split(id) {
            self.flipped = false;
            if let Some(tab) = self.slots.iter_mut().find(|t| t.id == id) {
                tab.opener = Some(opener);
            }
        }
    }
    pub fn swap_split(&mut self) -> bool {
        self.sanitize_split();
        let Some(secondary) = self.split else {
            return false;
        };
        let primary = self.active;
        self.active = secondary;
        self.split = Some(primary);
        true
    }
    pub fn close_split(&mut self) {
        self.split = None;
    }
    // Give the replacement a fresh identity before dropping the view. Queued
    // callbacks from the old session must never target its replacement.
    fn replace_with_blank(&mut self, index: usize) {
        let old = &self.slots[index];
        self.last += 1;
        if self.active == old.id {
            self.active = self.last;
        }
        self.slots[index] = Tab {
            pinned: old.pinned,
            zoom: old.zoom,
            ..Tab::blank(self.last, old.private, old.profile)
        };
    }
    pub fn can_reopen(&self) -> bool {
        !self.closed.is_empty()
    }
    pub fn forget(&mut self) {
        self.closed.clear()
    }
    /// The closed tabs of a profile go with its data.
    #[cfg(feature = "project-preview")]
    pub fn forget_profile(&mut self, profile: Id) {
        let first = self.first;
        self.closed.retain(|tab| tab.profile.or(first) != Some(profile));
    }
    /// The last closed tabs of the current profile, newest first.
    pub fn describe_closed(&self) -> serde_json::Value {
        let profile = self.active().profile.or(self.first);
        let describe = |tab: &Closed| {
            let label = tab.url.as_str().trim_start_matches("https://").trim_end_matches('/');
            serde_json::json!({"n": tab.number, "label": label})
        };
        self.closed
            .iter()
            .rev()
            .filter(|tab| tab.profile.or(self.first) == profile)
            .take(6)
            .map(describe)
            .collect()
    }
    /// Adds a tab that loads its address when it is shown.
    pub fn add_asleep(&mut self, url: Url, profile: Option<Id>) -> u64 {
        self.last += 1;
        let mut tab = Tab::blank(self.last, false, profile);
        tab.suspended = true;
        tab.address = Some(url);
        self.slots.push(tab);
        self.last
    }
    pub fn stop_waiting(&mut self) {
        for tab in &mut self.slots {
            tab.waits = None;
        }
    }
    pub fn mute_all(&mut self) {
        for project in self.slots.iter().filter_map(|t| t.project.as_ref()) {
            if project.live() && project.status().playing {
                project.mute(true);
            }
        }
    }
    pub fn describe(&self, focused: bool) -> Vec<serde_json::Value> {
        let private = self.active().private;
        self.slots
            .iter()
            .map(|t| {
                let current = focused && self.active == t.id;
                let hidden = t.private && !current;
                let shared = current || (!private && !t.private);
                let label = if shared { t.label.as_str() } else { "" };
                // Both panes need a trusted site name. Only the focused private tab shares its page title.
                let split_member = self.split == Some(t.id);
                let origin = t.project.as_ref().filter(|_| !hidden || focused && split_member).map(|p| p.origin());
                let live = t.project.as_ref().is_some_and(|p| p.live());
                let muted = t.project.as_ref().is_some_and(|p| p.muted());
                let status = t.project.as_ref().filter(|_| live && !hidden).map(|p| p.status());
                let downloads = t.project.as_ref().filter(|_| shared).map(|p| p.downloads());
                let title = if hidden {
                    "Private tab".to_owned()
                } else if live {
                    origin.clone().unwrap_or_else(|| "Website".into())
                } else if origin.is_some() {
                    format!("Session {}", t.id)
                } else {
                    t.address.as_ref().and_then(Url::host_str).unwrap_or("New tab").to_owned()
                };
                let slept = (!t.loaded() && !hidden).then_some(t.title.as_str());
                let suspended = t.suspended || t.address.is_some() && !t.loaded();
                let profile = t.profile.filter(|_| t.loaded() || !t.private).map(spell);
                serde_json::json!({"id":t.id.to_string(),"title":title,"label":label,"local":origin.is_some()&&!live,"origin":origin,
                "live":live,"muted":muted,
                "pageTitle":status.as_ref().map(|s| s.title.as_str()).or(slept).filter(|s| !s.trim().is_empty()),
                "group":t.group.map(|group| group.to_string()),"slept":t.slept&&!t.loaded(),
                "audible":status.as_ref().is_some_and(|s| s.playing),
                "failed":status.as_ref().is_some_and(|s| s.failure.is_some()),
                "downloads":downloads,
                "current":current,"split":split_member,"private":t.private,"pinned":t.pinned,"profile":profile,
                "loaded":t.loaded(),"suspended":suspended,"canSuspend":t.can_sleep(self.active, self.split),
                "blank":!t.loaded()&&t.address.is_none()})
            })
            .collect()
    }
}

pub(super) enum Command {
    New(bool),
    /// The tab that was closed last, or the one with this number.
    Reopen(Option<u64>),
    MuteAll,
    Choice(Choice),
    Group(groups::Command),
    Library,
    Saved(String),
    Resources(resources::Setting),
    Zoom(i32),
    Tab(&'static str, u64),
    Label(u64, String),
    SplitToggle,
    SplitSwap,
    SplitClose,
    RestoreSession,
    DismissSession,
}

pub(super) fn identifier(value: &str) -> Option<u64> {
    let n = value.parse::<u64>().ok()?;
    (n != 0 && n.to_string() == value).then_some(n)
}

pub(super) fn session_label(value: &str) -> Option<&str> {
    if value.chars().any(|c| {
        c.is_control()
            || matches!(c, '\u{061c}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{206f}' | '\u{feff}')
    }) {
        return None;
    }
    let label = value.trim();
    (label.chars().count() <= 40).then_some(label)
}

pub(super) fn parse(text: &str) -> Option<Command> {
    if let Some((op @ ("add-bookmark" | "edit-bookmark" | "move-bookmark"), input)) = text.split_once(':') {
        if input.len() > 8192 || input.contains(char::is_control) {
            return None;
        }
        let value = if op == "add-bookmark" {
            input
        } else {
            let (id, value) = input.split_once(':')?;
            identifier(id)?;
            value
        };
        if op == "move-bookmark" {
            identifier(value)?;
        } else if !value.starts_with("https://") {
            return None;
        }
        return Some(Command::Saved(text.into()));
    }
    if let Some(input) = text.strip_prefix("label-tab:") {
        // A decimal u64, separator and up to 40 four-byte characters.
        if input.len() > 20 + 1 + 40 * 4 {
            return None;
        }
        let (id, value) = input.split_once(':')?;
        return Some(Command::Label(identifier(id)?, session_label(value)?.to_owned()));
    }
    if let Some(command) = groups::parse(text) {
        return Some(Command::Group(command));
    }
    if let Some(choice) = Choice::parse(text) {
        return Some(Command::Choice(choice));
    }
    if text.len() > 48 {
        return None;
    }
    if let Some(setting) = resources::Setting::parse(text) {
        return Some(Command::Resources(setting));
    }
    Some(match text {
        "new" => Command::New(false),
        "new-private" => Command::New(true),
        "reopen" => Command::Reopen(None),
        "mute-all" => Command::MuteAll,
        "library" => Command::Library,
        "bookmark" | "clear-history" | "clear-history-hour" | "clear-history-day" | "history-on" | "history-keep"
        | "history-off" => Command::Saved(text.into()),
        "zoom-in" => Command::Zoom(10),
        "zoom-out" => Command::Zoom(-10),
        "zoom-reset" => Command::Zoom(0),
        "split-toggle" => Command::SplitToggle,
        "split-swap" => Command::SplitSwap,
        "split-close" => Command::SplitClose,
        "restore-session" => Command::RestoreSession,
        "dismiss-session" => Command::DismissSession,
        _ => {
            let (action, id) = text.split_once(':')?;
            let n = identifier(id)?;
            if action == "reopen-closed" {
                return Some(Command::Reopen(Some(n)));
            }
            if matches!(
                action,
                "visit-bookmark" | "visit-history" | "forget-bookmark" | "forget-history" | "forget-site"
            ) {
                return Some(Command::Saved(text.into()));
            }
            let op = [
                "reset-tab",
                "pin-tab",
                "mute-tab",
                "select-tab",
                "close-tab",
                "duplicate-tab",
                "left-tab",
                "right-tab",
                "suspend-tab",
                "wake-tab",
                "split-tab",
            ]
            .into_iter()
            .find(|s| *s == action)?;
            Command::Tab(op, n)
        }
    })
}

impl<V> Tabs<V> {
    /// Lets each page that went out of view wait for its sleep, and stops that for every other one. A page that holds
    /// what a person did never waits.
    pub fn settle(&mut self, now: Instant) {
        let on = self.choices.sleep_after().is_some();
        let (active, split) = (self.readers.active, self.readers.split);
        for tab in &mut self.readers.slots {
            let hidden = tab.id != active && split != Some(tab.id);
            let asks = !tab.private && !tab.pinned && tab.opener.is_none() && !tab.unfinished_page();
            let page = tab.project.as_ref();
            let waits = on && hidden && asks && page.is_some_and(|p| p.untouched() && !p.downloading());
            tab.waits = tab.waits.or(Some(now)).filter(|_| waits);
        }
    }
    pub fn next_sleep(&self) -> Option<Instant> {
        let after = self.choices.sleep_after()?;
        self.readers
            .slots
            .iter()
            .filter_map(|t| t.waits)
            .min()
            .map(|since| since + after)
    }
    /// Whether this tab may go to sleep by itself right now.
    fn may_rest(&self, tab: &Tab) -> bool {
        let Readers {
            slots, active, split, ..
        } = &self.readers;
        // Pages that opened each other can still talk to each other.
        let alone = tab.opener.is_none() && !slots.iter().any(|other| other.opener == Some(tab.id));
        // The list of downloads only names the files of pages that are there.
        let lists = |page: &Project| page.downloads().as_array().is_some_and(|files| !files.is_empty());
        let settled = tab
            .project
            .as_ref()
            .is_some_and(|page| page.untouched() && page.complete() && !lists(page));
        alone && settled && tab.can_sleep(*active, *split) && tab.url().is_some_and(|url| !self.choices.awake(&url))
    }
    /// Puts every tab to sleep that waited long enough. One that may not sleep now waits for the whole time again.
    pub fn rest(&mut self, now: Instant) {
        let Some(after) = self
            .choices
            .sleep_after()
            .filter(|_| !self.dialog && self.remind.is_none())
        else {
            return;
        };
        for at in 0..self.readers.slots.len() {
            let tab = &self.readers.slots[at];
            if tab.waits.is_none_or(|since| now < since + after) {
                continue;
            }
            let may = self.may_rest(tab);
            let tab = &mut self.readers.slots[at];
            if may {
                tab.rest();
                tab.slept = true;
            } else {
                tab.waits = Some(now);
            }
        }
    }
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
    /// Whose sign-ins a website gets in the current tab. All private tabs are one session.
    #[cfg(feature = "project-preview")]
    pub fn membership(&self) -> Membership {
        let tab = self.readers.active();
        if !tab.private {
            return Membership::Kept(tab.profile);
        }
        let mut others = self.readers.slots.iter().filter(|t| t.private);
        Membership::Private(others.find_map(|t| t.project.as_ref()?.profile()))
    }
    #[cfg(not(feature = "project-preview"))]
    pub fn membership(&self) -> Membership {}
    /// Whether a page of this tab can be seen right now.
    #[cfg(feature = "project-preview")]
    pub fn in_view(&self, id: u64) -> bool {
        let readers = &self.readers;
        self.selected == Some(Page::Web)
            && !self.resources
            && !self.library_open
            && (readers.active == id || readers.split == Some(id))
    }
    /// Whether a file still arrives in a tab of this profile.
    #[cfg(feature = "project-preview")]
    pub fn downloads_into(&self, profile: Id, first: bool) -> bool {
        self.readers
            .slots
            .iter()
            .any(|tab| tab.belongs_to(profile, first) && tab.project.as_ref().is_some_and(Project::downloading))
    }
    #[cfg(feature = "project-preview")]
    pub fn sending_from(&self, profile: Id, first: bool) -> bool {
        self.readers
            .slots
            .iter()
            .any(|tab| tab.belongs_to(profile, first) && tab.unfinished_page())
    }
    /// Ends the pages of a profile before its data goes, because an open page could write it again.
    #[cfg(feature = "project-preview")]
    pub fn sleep_profile(&mut self, profile: Id, first: bool) {
        if self.sending_from(profile, first) {
            return;
        }
        let member = |tab: &Tab| tab.belongs_to(profile, first) && !tab.local_project();
        // A split wakes its sleeping pane as soon as the page beside it is in view.
        if self
            .readers
            .panes()
            .is_some_and(|(left, right)| member(left) || member(right))
        {
            self.readers.close_split();
        }
        for tab in self.readers.slots.iter_mut().filter(|t| member(t)) {
            // The place of a tab that sleeps already is data of this profile too.
            tab.place = None;
            if tab.loaded() {
                let address = tab.again();
                tab.sleep(address);
            }
        }
        if self.selected == Some(Page::Web) && !self.readers.active().loaded() {
            self.selected = None;
        }
    }
    /// Gives a pop-up a tab. Its page stays connected to the one that opened it.
    #[cfg(feature = "project-preview")]
    pub fn adopt(&mut self, opener: u64, view: u64, background: bool) -> bool {
        let Some(source) = self.readers.slots.iter().find(|t| t.id == opener) else {
            return false;
        };
        let Some(project) = source.project.as_ref().and_then(|p| p.adopt(view)) else {
            return false;
        };
        let mut tab = Tab::blank(view, source.private, source.profile);
        tab.opener = Some(opener);
        tab.project = Some(project);
        self.readers.slots.push(tab);
        if !background {
            self.readers.focus(view);
            self.reveal();
        }
        true
    }
    pub fn reopen(&mut self, number: Option<u64>) -> Option<Url> {
        if self.private() {
            return None;
        }
        let first = self.readers.first;
        let current = self.readers.active().profile.or(first);
        let closed = &mut self.readers.closed;
        let at = match number {
            Some(number) => closed
                .iter()
                .position(|tab| tab.number == number && tab.profile.or(first) == current)?,
            None => closed.len().checked_sub(1)?,
        };
        let Closed { url, profile, .. } = closed.remove(at);
        self.start(false);
        self.readers.active_mut().profile = profile;
        Some(url)
    }
    fn session_index(&self, id: u64) -> Option<usize> {
        if !self.resources || self.dialog || self.library_open {
            return None;
        }
        let active = self.readers.active();
        self.readers.slots.iter().position(|tab| {
            tab.id == id
                && tab.project.is_some()
                && ((!active.private && !tab.private) || (self.in_reader() && active.id == id))
        })
    }
    pub fn label(&mut self, id: u64, label: String) {
        if let Some(index) = self.session_index(id) {
            self.readers.slots[index].label = label;
        }
    }
    fn reset_index(&self, id: u64) -> Option<usize> {
        let index = self.session_index(id)?;
        // The cookies of a website belong to its profile, which other tabs may use too.
        let tab = &self.readers.slots[index];
        (tab.local_project() && !tab.unfinished_page() && !tab.project.as_ref()?.downloading()).then_some(index)
    }
    pub fn can_reset_session(&self, id: u64) -> bool {
        self.reset_index(id).is_some()
    }
    // Called only on confirmation. Recheck the target and transfer state
    // before discarding the entire temporary store, including navigation.
    pub fn reset_session(&mut self, id: u64) {
        let Some(index) = self.reset_index(id) else { return };
        let current = self.in_reader() && self.readers.active == id;
        self.readers.replace_with_blank(index);
        if current {
            self.reveal();
        }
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
                self.readers.tidy();
            }
            "mute-tab" => {
                if let Some(project) = t.project.as_mut().filter(|p| p.live()) {
                    project.mute(!project.muted());
                }
            }
            "suspend-tab" if t.can_sleep(self.readers.active, self.readers.split) => t.rest(),
            "select-tab" | "wake-tab" => {
                t.suspended = false;
                self.readers.focus(id);
                self.reveal();
            }
            "split-tab" => {
                self.readers.set_split(id);
            }
            "left-tab" | "right-tab" => {
                self.readers.step(index, op == "left-tab");
                self.readers.tidy();
            }
            "duplicate-tab" if current || !t.private => {
                let url = match &t.project {
                    Some(project) if !project.live() => project.duplicate_url()?,
                    _ => t.again()?,
                };
                let (private, profile) = (t.private, t.profile);
                self.start(private);
                self.readers.active_mut().profile = profile;
                return Some(url);
            }
            "close-tab" if t.unfinished_page() => return None,
            "close-tab" => {
                if let Some(url) = t.restorable() {
                    let closed = &mut self.readers.closed;
                    if closed.len() == 20 {
                        closed.remove(0);
                    }
                    self.readers.serial += 1;
                    closed.push(Closed {
                        number: self.readers.serial,
                        url,
                        profile: t.profile,
                    });
                }
                let closing_split = self.readers.split == Some(id);
                let (opener, profile) = (t.opener, t.profile);
                if slots.remove(index).private && !slots.iter().any(|tab| tab.private) {
                    self.readers.scheduler.end_private_session();
                }
                let left = |group: &Group| slots.iter().any(|t| t.group == Some(group.id));
                self.readers.groups.retain(left);
                if closing_split {
                    self.readers.split = None;
                }
                if self.readers.active != id {
                    self.readers.sanitize_split();
                    return None;
                }
                self.readers.split = None;
                if slots.is_empty() {
                    self.readers.last += 1;
                    self.readers.active = self.readers.last;
                    self.readers.slots.push(Tab::blank(self.readers.last, false, profile));
                } else {
                    let back = opener.filter(|id| slots.iter().any(|t| t.id == *id));
                    self.readers.active = back.unwrap_or(slots[index.min(slots.len() - 1)].id);
                }
                if !current {
                    return None;
                }
                self.reveal();
            }
            _ => {}
        }
        if matches!(op, "select-tab" | "wake-tab" | "close-tab") && self.selected.is_none() {
            return self.readers.active().url();
        }
        None
    }

    /// Restores a previously saved non-private session as suspended tabs so
    /// zero WebView surfaces or network requests are created until activation.
    pub fn restore_session(&mut self, saved: super::session::SavedSession) -> Option<Url> {
        if self.private() || saved.tabs.is_empty() {
            return None;
        }
        let replace_blank = self.readers.slots.len() == 1
            && !self.readers.slots[0].private
            && !self.readers.slots[0].loaded()
            && self.readers.slots[0].address.is_none();
        if replace_blank {
            self.readers.slots.clear();
        }
        let mut created_ids = Vec::with_capacity(saved.tabs.len());
        for entry in saved.tabs {
            let Ok(url) = Url::parse(&entry.url) else {
                continue;
            };
            let Some(clean) = library::clean(&url).filter(|c| c == &url) else {
                continue;
            };
            created_ids.push(self.readers.add_asleep(clean, entry.profile));
            if let Some(tab) = self.readers.slots.last_mut() {
                tab.pinned = entry.pinned;
            }
        }
        if created_ids.is_empty() {
            if self.readers.slots.is_empty() {
                self.readers.last += 1;
                self.readers.active = self.readers.last;
                self.readers.slots.push(Tab::blank(self.readers.last, false, None));
            }
            return None;
        }
        let active_id = created_ids[saved.active.min(created_ids.len() - 1)];
        self.readers.active = active_id;
        self.readers.flipped = false;
        self.readers.split = saved.split.and_then(|(a, b)| {
            let left = *created_ids.get(a)?;
            let right = *created_ids.get(b)?;
            if left == active_id && right != active_id {
                Some(right)
            } else if right == active_id && left != active_id {
                self.readers.flipped = true;
                Some(left)
            } else {
                None
            }
        });
        self.readers.tidy();
        self.readers.sanitize_split();
        self.reveal();
        self.readers.active().url()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{choices::Sleep, project::fake::Pretend};
    use super::*;
    use std::time::Duration;

    #[test]
    fn session_commands_accept_one_canonical_tab_and_a_short_plain_label() {
        assert!(matches!(parse("reset-tab:3"), Some(Command::Tab("reset-tab", 3))));
        assert!(matches!(parse("label-tab:9:  দল: 🪴  "), Some(Command::Label(9, text)) if text == "দল: 🪴"));
        assert!(matches!(parse("label-tab:9:"), Some(Command::Label(9, text)) if text.is_empty()));
        let maximum = "🪴".repeat(40);
        let full = format!("label-tab:{}:{maximum}", u64::MAX);
        assert!(matches!(parse(&full), Some(Command::Label(u64::MAX, text)) if text == maximum));
        for bad in [
            "reset-tab:01",
            "reset-tab:3:4",
            "label-tab:0:x",
            "label-tab:+1:x",
            "label-tab:01:x",
            "label-tab:1",
            "label-tab:1:\n",
            "label-tab:1:a\u{202e}b",
            "label-tab:1:a\u{061c}b",
            "label-tab:1:a\u{2066}b",
            &format!("label-tab:1:{}", "a".repeat(41)),
        ] {
            assert!(parse(bad).is_none());
        }
    }

    #[test]
    fn inactive_private_tabs_never_report_or_duplicate_their_site_or_name() {
        let mut tabs = Tabs::<()>::default();
        tabs.readers.active_mut().label = "Work".into();
        tabs.start(true);
        let url = Url::parse("https://private.example.org/path").unwrap();
        let private = tabs.readers.active_mut();
        private.label = "Personal".into();
        private.visit(url);
        tabs.reveal();
        let visible = tabs.readers.describe(true);
        assert_eq!(visible[0]["label"], "");
        assert_eq!(visible[1]["label"], "Personal");
        assert_eq!(visible[1]["title"], "https://private.example.org");
        assert_eq!(tabs.readers.describe(false)[1]["label"], "");
        tabs.tab("select-tab", 1);
        let hidden = tabs.readers.describe(true);
        assert_eq!(hidden[0]["label"], "Work");
        assert_eq!(hidden[1]["label"], "");
        assert_eq!(hidden[1]["title"], "Private tab");
        assert!(hidden[1]["origin"].is_null());
        assert!(tabs.tab("duplicate-tab", 2).is_none());
        assert_eq!(tabs.readers.slots.len(), 2);
    }

    #[test]
    fn reset_is_never_an_alternate_way_to_close_a_sleeping_tab() {
        let mut tabs = Tabs::<()>::default();
        let url = Url::parse("https://example.org/help").unwrap();
        tabs.readers.active_mut().sleep(Some(url.clone()));
        tabs.reveal();
        tabs.resources = true;
        assert!(!tabs.can_reset_session(1));
        tabs.reset_session(1);
        tabs.label(1, "test".into());
        assert_eq!(tabs.readers.active().id, 1);
        assert!(tabs.readers.active().label.is_empty());
        assert_eq!(tabs.readers.active().url(), Some(url));
    }

    #[test]
    fn a_reset_tab_keeps_only_its_place_and_gets_another_number() {
        let mut tabs = Tabs::<()>::default();
        tabs.start(true);
        tabs.tab("pin-tab", 2);
        let old = tabs.readers.active_mut();
        old.zoom = 140;
        old.label = "Temporary".into();
        old.visit(Url::parse("https://example.org").unwrap());
        tabs.readers.replace_with_blank(0);
        let new = tabs.readers.active();
        assert_eq!(new.id, 3);
        assert!(new.private && new.pinned);
        assert_eq!(new.zoom, 140);
        assert!(new.label.is_empty() && new.url().is_none() && !new.loaded());
        assert!(!tabs.readers.can_reopen());
        tabs.tab("close-tab", 2);
        assert_eq!(tabs.readers.slots.len(), 2);
        tabs.readers.replace_with_blank(1);
        assert_eq!(tabs.readers.active().id, 3);
        assert_eq!(tabs.readers.slots[1].id, 4);
    }

    #[test]
    fn a_closed_website_reopens_in_its_own_profile() {
        let mut tabs = Tabs::<()>::default();
        let url = Url::parse("https://example.org/help").unwrap();
        tabs.readers.active_mut().visit(url.clone());
        tabs.readers.active_mut().profile = Some([7; 16]);
        // A new tab goes on in the profile in front, a private one in none.
        tabs.start(false);
        assert_eq!(tabs.readers.active().profile, Some([7; 16]));
        tabs.readers.active_mut().profile = Some([9; 16]);
        tabs.tab("close-tab", 1);
        // The global shortcut returns to the original profile. Search and the new tab page stay in this one.
        assert_eq!(tabs.readers.describe_closed(), serde_json::json!([]));
        assert_eq!(tabs.reopen(Some(tabs.readers.serial)), None);
        assert_eq!(tabs.reopen(None), Some(url));
        assert_eq!(tabs.readers.active().profile, Some([7; 16]));
        tabs.start(true);
        assert_eq!(tabs.readers.active().profile, None);
    }

    #[test]
    fn another_page_in_a_tab_gets_another_number() {
        let mut tabs = Tabs::<()>::default();
        let mut number = |address: &str, loaded: bool| {
            tabs.readers.active_mut().visit(Url::parse(address).unwrap());
            tabs.readers.turn(1, loaded);
            tabs.readers.active().document
        };
        let first = number("https://example.org/a", true);
        assert_eq!(number("https://example.org/a", false), first);
        // A page can change its address without loading.
        let second = number("https://example.org/b", false);
        assert_ne!(second, first);
        assert_ne!(number("https://example.org/b", true), second);
    }

    #[test]
    fn reorder_pin_and_duplicate_keep_every_tab_on_its_own_page() {
        let mut tabs = Tabs::<()>::default();
        let a = Url::parse("https://example.org/a").unwrap();
        let b = Url::parse("https://example.org/b").unwrap();
        tabs.readers.active_mut().visit(a);
        tabs.readers.active_mut().visit(b.clone());
        tabs.start(false);
        tabs.tab("pin-tab", 2);
        tabs.tab("right-tab", 2);
        assert_eq!(tabs.readers.slots[0].id, 2);
        assert_eq!(tabs.tab("duplicate-tab", 1), Some(b.clone()));
        assert!(tabs.readers.active().url().is_none());
        tabs.tab("select-tab", 1);
        assert_eq!(tabs.readers.active().url(), Some(b));
        tabs.tab("close-tab", 1);
        assert!(tabs.readers.can_reopen());
        tabs.readers.forget();
        assert!(tabs.reopen(None).is_none());
    }

    #[test]
    fn private_and_query_tabs_are_never_restored() {
        let mut tabs = Tabs::<()>::default();
        for (private, url) in [(true, "https://example.org/"), (false, "https://example.org/?q=user")] {
            tabs.start(private);
            let id = tabs.readers.active;
            tabs.readers.active_mut().visit(Url::parse(url).unwrap());
            tabs.tab("select-tab", 1);
            tabs.tab("suspend-tab", id);
            // A sleeping tab keeps its address in memory only. Closing it forgets this one.
            assert_eq!(tabs.readers.slots.last().unwrap().loaded(), private);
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

    #[test]
    fn manual_suspend_and_wake_preserve_metadata_and_never_suspend_active_or_private() {
        let mut tabs = Tabs::<()>::default();
        let a = Url::parse("https://docs.example.org/wiki/Ink?page=2").unwrap();
        let b = Url::parse("https://wiki.example.org/b").unwrap();
        tabs.readers.active_mut().visit(a.clone());
        tabs.readers.active_mut().zoom = 120;
        tabs.reveal();

        // Active tab cannot be manually suspended.
        tabs.tab("suspend-tab", 1);
        assert!(tabs.readers.slots[0].loaded());
        assert!(!tabs.readers.slots[0].suspended);

        // The tab strip must recheck a pin applied after the control was drawn.
        tabs.start(false);
        tabs.readers.active_mut().visit(b);
        tabs.reveal();
        assert!(!tabs.resources);
        tabs.tab("pin-tab", 1);
        tabs.tab("suspend-tab", 1);
        assert!(tabs.readers.slots[0].pinned && tabs.readers.slots[0].loaded());
        tabs.tab("pin-tab", 1);
        let action = super::super::Action::Reader(Command::Tab("suspend-tab", 1));
        assert_eq!(tabs.prompt(&action), Some("sleep"));
        tabs.tab("suspend-tab", 1);
        assert!(!tabs.readers.slots[0].loaded());
        assert!(tabs.readers.slots[0].suspended);
        assert_eq!(tabs.readers.slots[0].zoom, 120);
        assert_eq!(tabs.readers.slots[0].url(), Some(a.clone()));

        // Private tabs are never suspended even when in the background.
        tabs.start(true);
        let priv_id = tabs.readers.active().id;
        tabs.readers
            .active_mut()
            .visit(Url::parse("https://private.example.org/p").unwrap());
        tabs.tab("select-tab", 2);
        tabs.tab("suspend-tab", priv_id);
        let priv_tab = tabs.readers.slots.iter().find(|t| t.id == priv_id).unwrap();
        assert!(priv_tab.loaded());
        assert!(!priv_tab.suspended);

        // Waking tab 1 activates it, clears suspended, and returns its restorable URL.
        let woke = tabs.tab("wake-tab", 1);
        assert_eq!(woke, Some(a));
        assert_eq!(tabs.readers.active().id, 1);
        assert!(!tabs.readers.active().suspended);
    }

    /// Tab 2 is in front. Tab 1 is the one that may sleep.
    fn hidden(state: Pretend) -> Tabs<()> {
        let url = Url::parse("https://docs.example.org/a?page=2").unwrap();
        let mut tabs = Tabs::<()>::default();
        tabs.choose(&Choice::Sleep(Sleep::Half));
        tabs.readers.active_mut().show(Project::pretend(url, state));
        tabs.start(false);
        tabs
    }

    #[test]
    fn a_tab_never_sleeps_by_itself_while_that_could_lose_something() {
        let page = Pretend::default;
        let now = Instant::now();
        let later = now + Duration::from_secs(3600);
        let sleeps = |mut tabs: Tabs<()>| {
            tabs.settle(now);
            // Whatever began the wait, the last look decides.
            tabs.readers.slots[0].waits = Some(now);
            tabs.rest(later);
            !tabs.readers.slots[0].loaded()
        };
        assert!(sleeps(hidden(page())));

        for (why, state) in [
            (
                "typed text",
                Pretend {
                    touched: true,
                    ..page()
                },
            ),
            (
                "a question",
                Pretend {
                    occupied: true,
                    ..page()
                },
            ),
            (
                "loading",
                Pretend {
                    loading: true,
                    ..page()
                },
            ),
            ("a failed page", Pretend { failed: true, ..page() }),
            (
                "sound",
                Pretend {
                    playing: true,
                    ..page()
                },
            ),
            (
                "a download",
                Pretend {
                    downloading: true,
                    ..page()
                },
            ),
            ("a finished file", Pretend { listed: true, ..page() }),
        ] {
            assert!(!sleeps(hidden(state)), "{why}");
        }
        type Change = fn(&mut Tabs<()>);
        let changes: [(&str, Change); 9] = [
            ("in front", |tabs| tabs.readers.active = 1),
            ("the other half of a split view", |tabs| tabs.readers.split = Some(1)),
            ("pinned", |tabs| tabs.readers.slots[0].pinned = true),
            ("private", |tabs| tabs.readers.slots[0].private = true),
            ("opened by a tab", |tabs| tabs.readers.slots[0].opener = Some(9)),
            ("opened a tab", |tabs| tabs.readers.slots[1].opener = Some(1)),
            ("a sign-in", |tabs| {
                tabs.readers.slots[0].visit(Url::parse("https://example.org/login").unwrap())
            }),
            ("a local project", |tabs| {
                tabs.readers.slots[0].visit(Url::parse("http://localhost:3000/").unwrap())
            }),
            ("a site that stays awake", |tabs| {
                tabs.choose(&Choice::Awake("docs.example.org".into(), true))
            }),
        ];
        for (why, change) in changes {
            let mut tabs = hidden(page());
            change(&mut tabs);
            assert!(!sleeps(tabs), "{why}");
        }
    }

    #[test]
    fn the_wait_for_sleep_ends_with_everything_that_makes_it_wrong() {
        let now = Instant::now();
        let mut tabs = hidden(Pretend::default());
        tabs.settle(now);
        let after = tabs.choices.sleep_after().unwrap();
        let until = Some(now + after);
        assert_eq!(tabs.next_sleep(), until);
        assert!(matches!(tabs.wait_flow(), tao::event_loop::ControlFlow::WaitUntil(at) if Some(at) == until));
        // A glance at the tab begins the wait anew.
        tabs.tab("select-tab", 1);
        tabs.settle(now);
        assert_eq!(tabs.next_sleep(), None);
        tabs.tab("select-tab", 2);
        tabs.settle(now + after / 2);
        tabs.rest(now + after);
        assert!(tabs.readers.slots[0].loaded());
        // So does another page, and another choice.
        tabs.readers.turn(1, true);
        assert!(tabs.readers.slots[0].waits.is_some_and(|since| since < now + after / 2));
        tabs.choose(&Choice::Sleep(Sleep::Off));
        tabs.settle(now);
        assert_eq!(tabs.next_sleep(), None);
        tabs.choose(&Choice::Sleep(Sleep::Half));
        tabs.settle(now);
        assert_eq!(tabs.next_sleep(), until);

        // A tab that may not sleep at the end of its wait is left alone for the same time again.
        tabs.choose(&Choice::Awake("docs.example.org".into(), true));
        tabs.rest(now + after);
        assert_eq!(tabs.next_sleep(), Some(now + after * 2));
        // What a person typed never waits. The next page in the same tab does.
        for (touched, waits) in [(true, false), (false, true)] {
            let url = Url::parse("https://docs.example.org/b").unwrap();
            let state = Pretend {
                touched,
                ..Pretend::default()
            };
            tabs.readers.slots[0].show(Project::pretend(url, state));
            tabs.settle(now);
            assert_eq!(tabs.next_sleep().is_some(), waits);
        }
    }

    #[test]
    fn a_tab_wakes_at_its_place_until_the_data_of_its_profile_is_erased() {
        let now = Instant::now();
        let asleep = || {
            let mut tabs = hidden(Pretend::default());
            tabs.settle(now);
            tabs.rest(now + Duration::from_secs(3600));
            tabs
        };
        let mut tabs = asleep();
        let seen = tabs.readers.describe(true);
        assert_eq!(
            (&seen[0]["slept"], &seen[0]["pageTitle"]),
            (&true.into(), &"A page".into())
        );
        let url = tabs.tab("wake-tab", 1).unwrap();
        let tab = tabs.readers.active();
        assert_eq!(url.as_str(), "https://docs.example.org/a?page=2");
        assert!(tab.place_of(&url).is_some());
        // The place belongs to this address only. A wake that fails can be tried again.
        assert!(tab.place_of(&url.join("/other").unwrap()).is_none());
        assert_eq!(tab.url(), Some(url.clone()));

        #[cfg(feature = "project-preview")]
        {
            let mut tabs = asleep();
            tabs.sleep_profile([7; 16], true);
            assert_eq!(tabs.readers.slots[0].url(), Some(url.clone()));
            assert!(tabs.readers.slots[0].place_of(&url).is_none());
        }
    }

    #[cfg(feature = "project-preview")]
    #[test]
    fn erasing_a_profile_detaches_its_pane_without_closing_either_tab() {
        let work = [7; 16];
        let url = Url::parse("https://work.example.org/").unwrap();
        for erase_first in [false, true] {
            let mut tabs = Tabs::<()>::default();
            tabs.readers.active_mut().visit(url.clone());
            tabs.readers.active_mut().profile = Some(work);
            tabs.start(false);
            tabs.readers
                .active_mut()
                .visit(Url::parse("https://personal.example.org/").unwrap());
            tabs.reveal();
            assert!(tabs.readers.set_split(1));
            tabs.sleep_profile([9; 16], false);
            assert_eq!(tabs.readers.split, Some(1));

            // A sleeping second pane would wake again on the very same turn of the event loop.
            tabs.sleep_profile(if erase_first { [8; 16] } else { work }, erase_first);
            assert_eq!(tabs.readers.split, None);
            assert_eq!(tabs.readers.active, 2);
            assert_eq!(tabs.readers.slots.len(), 2);
            assert_eq!(tabs.readers.slots[0].loaded(), erase_first);
            assert_eq!(tabs.readers.slots[0].url(), Some(url.clone()));
            assert_eq!(tabs.readers.active().loaded(), !erase_first);
        }
    }

    #[test]
    fn split_view_enforces_privacy_boundary_protects_both_panes_and_tears_down_on_close() {
        let mut tabs = Tabs::<()>::default();
        let a = Url::parse("https://docs.example.org/a").unwrap();
        let b = Url::parse("https://wiki.example.org/b").unwrap();
        tabs.readers.active_mut().visit(a);
        tabs.start(false);
        tabs.readers.active_mut().visit(b);
        tabs.reveal();

        assert!(tabs.readers.toggle_split());
        assert_eq!(tabs.readers.active().id, 2);
        assert_eq!(tabs.readers.split, Some(1));
        tabs.tab("suspend-tab", 1);
        assert!(tabs.readers.slots[0].loaded());

        // Changing focus to the guide does not break the pair or its protection.
        tabs.select(Page::Guide, || Ok(())).unwrap();
        tabs.resources = true;
        for id in [1, 2] {
            tabs.tab("suspend-tab", id);
        }
        assert!(tabs.readers.slots.iter().all(|t| t.loaded()));
        tabs.reveal();

        // Swap primary and secondary.
        assert!(tabs.readers.swap_split());
        assert_eq!(tabs.readers.active().id, 1);
        assert_eq!(tabs.readers.split, Some(2));

        // Private tab cannot be paired with a non-private tab.
        tabs.start(true);
        let priv_id = tabs.readers.active().id;
        assert_eq!(tabs.readers.split, None);
        assert!(!tabs.readers.set_split(1));
        assert_eq!(tabs.readers.split, None);
        tabs.readers
            .active_mut()
            .visit(Url::parse("https://example.org/private").unwrap());
        tabs.start(true);
        tabs.readers
            .active_mut()
            .visit(Url::parse("https://example.net/").unwrap());
        tabs.reveal();
        assert!(tabs.readers.set_split(priv_id));
        let pane = &tabs.readers.describe(true)[2];
        assert_eq!(pane["origin"], "https://example.org");
        assert!(pane["pageTitle"].is_null());
        tabs.readers.close_split();
        assert!(tabs.readers.describe(true)[2]["origin"].is_null());

        // Re-enter split on normal tabs and verify closing secondary exits split cleanly.
        tabs.tab("select-tab", 1);
        assert!(tabs.readers.set_split(2));
        tabs.tab("close-tab", 2);
        assert_eq!(tabs.readers.split, None);
        assert_eq!(tabs.readers.active().id, 1);
    }

    #[test]
    fn choosing_a_visible_pane_never_moves_it() {
        let mut tabs = Tabs::<()>::default();
        tabs.readers
            .active_mut()
            .visit(Url::parse("https://docs.example.org/a").unwrap());
        tabs.start(false);
        tabs.readers
            .active_mut()
            .visit(Url::parse("https://wiki.example.org/b").unwrap());
        tabs.reveal();
        let sides = |tabs: &Tabs<()>| tabs.readers.panes().map(|(left, right)| (left.id, right.id));
        assert_eq!(sides(&tabs), None);
        tabs.readers.toggle_split();
        assert_eq!(sides(&tabs), Some((2, 1)));

        tabs.tab("select-tab", 1);
        assert_eq!(tabs.readers.active().id, 1);
        assert_eq!(sides(&tabs), Some((2, 1)));
        tabs.tab("select-tab", 2);
        assert_eq!(sides(&tabs), Some((2, 1)));

        // Swapping is the one action that moves them.
        tabs.readers.swap_split();
        assert_eq!(sides(&tabs), Some((1, 2)));

        // A split that is opened again starts with the current tab on the left.
        tabs.tab("select-tab", 2);
        assert_eq!(sides(&tabs), Some((1, 2)));
        tabs.readers.close_split();
        tabs.readers.toggle_split();
        assert_eq!(sides(&tabs), Some((2, 1)));
    }

    #[test]
    fn a_link_beside_its_page_takes_the_right_half_and_closes_nothing() {
        let sides = |tabs: &Tabs<()>| tabs.readers.panes().map(|(left, right)| (left.id, right.id));
        let mut tabs = Tabs::<()>::default();
        tabs.start(false);
        tabs.start(false);
        tabs.tab("select-tab", 1);
        tabs.readers.beside(1, 2);
        assert_eq!((sides(&tabs), tabs.readers.active), (Some((1, 2)), 1));
        // From the other half, which a person can click without choosing it first.
        tabs.readers.beside(2, 3);
        assert_eq!((sides(&tabs), tabs.readers.active), (Some((2, 3)), 2));
        assert_eq!(tabs.readers.slots.len(), 3);
        // A private page never stands beside an ordinary one.
        tabs.start(true);
        tabs.tab("select-tab", 1);
        tabs.readers.beside(1, 4);
        assert_eq!(sides(&tabs), None);
    }

    #[test]
    fn restore_session_creates_suspended_tabs_with_split_pairing() {
        let mut tabs = Tabs::<()>::default();
        let saved = super::super::session::SavedSession {
            tabs: vec![
                super::super::session::SavedTab {
                    url: "https://docs.example.org/one".into(),
                    title: "docs.example.org".into(),
                    pinned: true,
                    suspended: false,
                    profile: None,
                },
                super::super::session::SavedTab {
                    url: "https://wiki.example.org/two".into(),
                    title: "wiki.example.org".into(),
                    pinned: false,
                    suspended: true,
                    profile: None,
                },
            ],
            active: 1,
            split: Some((1, 0)),
        };
        let active_url = tabs.restore_session(saved);
        assert_eq!(active_url, Some(Url::parse("https://wiki.example.org/two").unwrap()));
        assert_eq!(tabs.readers.slots.len(), 2);
        assert!(tabs.readers.slots.iter().all(|t| !t.loaded() && t.suspended));
        assert!(tabs.readers.slots[0].pinned);
        assert!(tabs.readers.split.is_some());
    }
}
