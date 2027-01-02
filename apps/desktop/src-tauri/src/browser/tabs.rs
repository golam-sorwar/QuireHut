//! Tab selection, draft prompts and the state shown in the toolbar.
use super::{
    choices::{Choice, Choices},
    groups, readers,
    studio::Sent,
    Action, Result,
};
use std::time::Instant;
use tao::event_loop::ControlFlow;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Page {
    Admin,
    Student,
    Guide,
    Web,
}
pub(super) const PAGES: [Page; 3] = [Page::Admin, Page::Student, Page::Guide];

impl Page {
    pub fn name(self) -> &'static str {
        match self {
            Self::Admin => "Admin",
            Self::Student => "Student",
            Self::Guide => "Guide",
            Self::Web => "Web",
        }
    }
}

pub(super) struct Tabs<V> {
    pub views: [Option<V>; 3],
    pub readers: readers::Readers,
    pub choices: Choices,
    /// The tabs of a group that still have to close. The last one is next.
    pub leaving: Vec<(u64, u64)>,
    /// The one of them that is asked to close, and since when. The next one waits until it is gone.
    parting: Option<(u64, Instant)>,
    pub library_open: bool,
    pub dirty: [bool; 2],
    pub dialog: bool,
    /// The next time to look after the pages that are asked whether the Browser may close.
    pub remind: Option<Instant>,
    /// A page did not say whether the Browser may close.
    pub silent: bool,
    pub selected: Option<Page>,
    pub resources: bool,
    pub keep_guide: bool,
    unloaded: bool,
}

impl<V> Default for Tabs<V> {
    fn default() -> Self {
        Self {
            views: [None, None, None],
            readers: Default::default(),
            choices: Default::default(),
            leaving: vec![],
            parting: None,
            library_open: false,
            dirty: [false; 2],
            dialog: false,
            remind: None,
            silent: false,
            selected: None,
            resources: false,
            keep_guide: false,
            unloaded: false,
        }
    }
}

impl<V> Tabs<V> {
    /// The nearest time at which something has to happen without the person.
    pub fn wait_flow(&self) -> ControlFlow {
        if let Some(at) = self.remind {
            return ControlFlow::WaitUntil(at);
        }
        if self.dialog {
            return ControlFlow::Wait;
        }
        // Studio may never answer. Nothing may wait for it forever.
        let sent = self.readers.slots.iter().filter_map(|t| t.sent.as_ref());
        let others = self.next_sleep().into_iter().chain(self.next_parting());
        let nearest = sent.filter_map(Sent::deadline).chain(others).min();
        nearest.map_or(ControlFlow::Wait, ControlFlow::WaitUntil)
    }

    /// A page that still has not answered is asked again, which tells the person that it may hang.
    fn next_parting(&self) -> Option<Instant> {
        let open = |(id, _): &(u64, Instant)| self.readers.slots.iter().any(|t| t.id == *id);
        match self.parting.filter(open) {
            Some((_, since)) => Some(since + web_engine::SILENT_AFTER),
            None => (!self.leaving.is_empty()).then(Instant::now),
        }
    }

    /// The tab of a group that has to close now.
    pub fn next_to_close(&mut self, now: Instant) -> Option<u64> {
        if self.dialog {
            return None;
        }
        let open = |id: &u64| self.readers.slots.iter().any(|t| t.id == *id);
        let id = match self.parting.filter(|(id, _)| open(id)) {
            Some((_, since)) if now < since + web_engine::SILENT_AFTER => return None,
            Some((id, _)) => Some(id),
            None => {
                // The person may take a tab out of the group while another one asks.
                let slots = &self.readers.slots;
                self.leaving
                    .retain(|(id, group)| slots.iter().any(|t| t.id == *id && t.group == Some(*group)));
                self.leaving.pop().map(|(id, _)| id)
            }
        };
        self.parting = id.map(|id| (id, now));
        id
    }

    /// Staying in one tab of a group keeps the rest of it too.
    pub fn stop_closing(&mut self) {
        self.leaving.clear();
        self.parting = None;
    }

    pub fn choose(&mut self, choice: &Choice) {
        self.choices.change(choice, self.private());
        if matches!(choice, Choice::Sleep(_)) {
            self.readers.stop_waiting();
        }
    }

    /// Every page that was asked whether it may go stays.
    #[cfg(feature = "project-preview")]
    pub fn stay(&mut self) {
        self.remind = None;
        self.silent = false;
        for project in self.readers.slots.iter().filter_map(|tab| tab.project.as_ref()) {
            project.stay();
        }
    }

    /// The page of the tab that this would close.
    #[cfg(feature = "project-preview")]
    pub fn closes(&self, action: &Action) -> Option<&super::project::Project> {
        let Action::Reader(readers::Command::Tab("close-tab", id)) = action else {
            return None;
        };
        self.readers.slots.iter().find(|t| t.id == *id)?.project.as_ref()
    }

    /// Only a website in front that has loaded can be saved as a file.
    #[cfg(feature = "project-preview")]
    pub fn can_export(&self) -> bool {
        let front = self.selected == Some(Page::Web) && !self.dialog && !self.resources && !self.library_open;
        front
            && self
                .readers
                .active()
                .project
                .as_ref()
                .is_some_and(|page| page.complete())
    }

    /// This warning can accompany another one, such as stopping a download.
    pub fn discards_page(&self, action: &Action) -> bool {
        match action {
            Action::Exit => self.readers.slots.iter().any(readers::Tab::unfinished_page),
            Action::Reader(readers::Command::Tab("close-tab", id)) => {
                self.readers.slots.iter().any(|t| t.id == *id && t.unfinished_page())
            }
            _ => false,
        }
    }

    /// Only after the person agreed and the website has finished asking whether to stay.
    pub fn discard_page(&mut self, confirmed: &Action) {
        if let Action::Reader(readers::Command::Tab("close-tab", id)) = confirmed {
            if let Some(tab) = self.readers.slots.iter_mut().find(|t| t.id == *id) {
                tab.sent = None;
            }
        }
    }

    pub fn prompt(&self, action: &Action) -> Option<&'static str> {
        match action {
            // A site need not tell us about text in a form. Keeping a group saves only its addresses.
            Action::Reader(readers::Command::Group(groups::Command::Keep(_))) => Some("keep-group"),
            Action::Reader(readers::Command::Group(groups::Command::Close(_))) => Some("close-group"),
            Action::Reader(readers::Command::Tab("suspend-tab", _)) => Some("sleep"),
            Action::Reader(readers::Command::Tab("reset-tab", id)) if self.can_reset_session(*id) => {
                Some("reset-session")
            }
            Action::Exit
                if self
                    .readers
                    .slots
                    .iter()
                    .any(|t| t.project.as_ref().is_some_and(|p| p.downloading())) =>
            {
                Some("downloads")
            }
            Action::Reader(readers::Command::Tab("close-tab", id))
                if self
                    .readers
                    .slots
                    .iter()
                    .any(|t| t.id == *id && t.project.as_ref().is_some_and(|p| p.downloading())) =>
            {
                Some("download")
            }
            Action::Reader(readers::Command::Tab("close-tab", id))
                if self.readers.slots.iter().any(|t| t.id == *id && t.local_project()) =>
            {
                Some("project")
            }
            Action::Reader(readers::Command::Tab("close-tab", _)) if self.discards_page(action) => Some("studio"),
            Action::Reload if self.selected == Some(Page::Web) && self.readers.active().local_project() => {
                Some("reload-site")
            }
            Action::Exit if self.readers.slots.iter().any(readers::Tab::local_project) => Some("projects"),
            Action::Exit if self.silent => Some("sites"),
            Action::Exit => Some(if self.dirty.contains(&true) { "all" } else { "window" }),
            Action::Close(page) if self.dirty.get(*page as usize) == Some(&true) => Some("tab"),
            Action::Reload if self.selected.and_then(|page| self.dirty.get(page as usize)) == Some(&true) => {
                Some("reload")
            }
            _ => None,
        }
    }

    /// The view of a practice page. A website has one of its own.
    pub fn view(&self, page: Page) -> Option<&V> {
        self.views.get(page as usize)?.as_ref()
    }

    pub fn select(&mut self, page: Page, create: impl FnOnce() -> Result<V>) -> Result<()> {
        let view = &mut self.views[page as usize];
        if view.is_none() {
            *view = Some(create()?);
        }
        if page == Page::Guide {
            self.unloaded = false;
        }
        self.library_open = false;
        self.selected = Some(page);
        self.resources = false;
        Ok(())
    }

    /// Shows the controls alone, for a question or a message.
    pub fn show_controls(&mut self) {
        self.selected = None;
        self.resources = false;
        self.library_open = false;
    }

    pub fn close(&mut self, page: Page) {
        if let Some(flag) = self.dirty.get_mut(page as usize) {
            *flag = false;
        }
        self.views[page as usize] = None;
        if self.selected == Some(page) {
            self.reveal();
        }
        if page == Page::Guide {
            self.keep_guide = false;
            self.unloaded = false;
        }
    }

    // Only the static guide is safe to recreate. Opening Resources never makes
    // the selected tab eligible, even if its native view is temporarily hidden.
    fn can_unload(&self) -> bool {
        self.views[Page::Guide as usize].is_some() && self.selected != Some(Page::Guide) && !self.keep_guide
    }

    pub fn unload(&mut self) {
        if self.resources && self.can_unload() {
            self.views[Page::Guide as usize] = None;
            self.unloaded = true;
        }
    }

    /// The page in front, by the name it gives itself. A private one is never named.
    fn page_name(&self) -> Option<String> {
        let tab = self.readers.active();
        let project = tab.project.as_ref().filter(|_| !tab.private)?;
        let mut name = project.status().title;
        name.retain(|c| !c.is_control() && !matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'));
        if name.trim().is_empty() {
            name = project.origin().trim_start_matches("https://").to_owned();
        }
        Some(name)
    }

    /// The title of the window. Builds for measurements also count the pages in it.
    pub fn title(&self, project_review: bool) -> String {
        let name = if self.resources {
            "Resources"
        } else if self.library_open {
            "Library"
        } else if project_review {
            "Review project"
        } else if self.selected == Some(Page::Web) && self.readers.active().project.is_some() {
            if self.readers.active().project.as_ref().is_some_and(|p| p.live()) {
                "Website"
            } else {
                "Project session"
            }
        } else {
            self.selected
                .map(Page::name)
                .unwrap_or(if self.private() { "Private tab" } else { "New tab" })
        };
        if !cfg!(feature = "browser-fixtures") {
            let page = Some(name)
                .filter(|name| *name == "Website")
                .and_then(|_| self.page_name());
            let name = page.as_deref().unwrap_or(match name {
                "Website" => "Private tab",
                other => other,
            });
            return format!("{name} · QuireHut Browser");
        }
        let loaded = self.views.iter().flatten().count() + self.readers.slots.iter().filter(|t| t.loaded()).count();
        let unloaded = usize::from(self.unloaded)
            + self
                .readers
                .slots
                .iter()
                .filter(|t| !t.loaded() && t.url().is_some())
                .count();
        format!("QuireHut Browser · {name} · {loaded} loaded · {unloaded} unloaded")
    }

    pub fn snapshot(&self) -> serde_json::Value {
        serde_json::json!({
            "active": self.selected.map(Page::name),
            "readers": self.readers.describe(self.in_reader()),
            "groups": self.readers.describe_groups(),
            "closed": if self.private() { serde_json::json!([]) } else { self.readers.describe_closed() },
            "canReopen": self.readers.can_reopen()&&!self.private(),
            "libraryOpen":self.library_open,
            "zoom":self.readers.active().zoom,
            "resources": self.resources,
            "loaded": PAGES.iter().filter(|&&p| self.views[p as usize].is_some()).map(|p| p.name()).collect::<Vec<_>>(),
            "unloaded": self.unloaded,
            "protected": self.keep_guide,
            "eligible": self.can_unload()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    #[test]
    fn closing_or_reloading_checks_the_right_draft() {
        let mut tabs = Tabs::default();
        tabs.select(Page::Admin, || Ok(())).unwrap();
        tabs.dirty[0] = true;
        assert_eq!(tabs.prompt(&Action::Reload), Some("reload"));
        tabs.select(Page::Student, || Ok(())).unwrap();
        assert_eq!(tabs.prompt(&Action::Reload), None);
        assert_eq!(tabs.prompt(&Action::Close(Page::Student)), None);
        assert_eq!(tabs.prompt(&Action::Close(Page::Admin)), Some("tab"));
        assert_eq!(tabs.prompt(&Action::Exit), Some("all"));
        tabs.close(Page::Admin);
        assert_eq!(tabs.prompt(&Action::Exit), Some("window"));
        for (command, warning) in [("group-keep:1", "keep-group"), ("group-close:1", "close-group")] {
            let action = super::super::actions::command(command).unwrap();
            assert_eq!(tabs.prompt(&action), Some(warning));
        }
    }

    #[cfg(feature = "project-preview")]
    #[test]
    fn only_a_website_in_front_that_has_loaded_is_saved_as_a_file() {
        use crate::browser::{
            actions::command,
            project::{fake::Pretend, Movement, Project},
        };
        use web_engine::Export;
        for (text, what) in [
            ("save-pdf", Export::Pdf),
            ("capture-view", Export::View),
            #[cfg(target_os = "macos")]
            ("capture-page", Export::Page),
        ] {
            assert!(matches!(command(text), Some(Action::Move(Movement::Export(found))) if found == what));
        }
        #[cfg(not(target_os = "macos"))]
        assert!(command("capture-page").is_none());
        let can = |address: &str, loading, failed| {
            let mut tabs = Tabs::<()>::default();
            let state = Pretend {
                loading,
                failed,
                ..Pretend::default()
            };
            let page = Project::pretend(tauri::Url::parse(address).unwrap(), state);
            tabs.readers.active_mut().show(page);
            tabs.reveal();
            let can = tabs.can_export();
            tabs.library_open = true;
            assert!(!tabs.can_export());
            can
        };
        assert!(can("https://example.org/", false, false));
        assert!(!can("https://example.org/", true, false));
        assert!(!can("https://example.org/", false, true));
        assert!(!can("http://localhost:3000/", false, false));
        assert!(!Tabs::<()>::default().can_export());
    }

    #[test]
    fn only_a_background_guide_can_be_released_and_its_view_is_recreated_on_demand() {
        let mut tabs = Tabs::default();
        for p in [Page::Admin, Page::Student, Page::Guide] {
            tabs.select(p, || Ok(Rc::new(p))).unwrap();
        }
        let guide = Rc::downgrade(tabs.views[2].as_ref().unwrap());
        tabs.resources = true;
        tabs.unload();
        assert!(guide.upgrade().is_some());
        tabs.select(Page::Student, || panic!("existing view")).unwrap();
        tabs.unload();
        assert!(guide.upgrade().is_some());
        tabs.keep_guide = true;
        tabs.resources = true;
        tabs.unload();
        assert!(guide.upgrade().is_some());
        tabs.keep_guide = false;
        tabs.unload();
        assert!(guide.upgrade().is_none());
        assert_eq!(tabs.snapshot()["loaded"], serde_json::json!(["Admin", "Student"]));
        assert!(tabs.unloaded);
        assert_eq!(
            tabs.title(false),
            if cfg!(feature = "browser-fixtures") {
                "QuireHut Browser · Resources · 2 loaded · 1 unloaded"
            } else {
                "Resources · QuireHut Browser"
            }
        );
        assert!(tabs.select(Page::Guide, || Err("engine unavailable".into())).is_err());
        assert!(tabs.unloaded);
        assert_eq!(tabs.selected, Some(Page::Student));
        tabs.select(Page::Guide, || Ok(Rc::new(Page::Guide))).unwrap();
        assert!(!tabs.unloaded);
        assert!(!tabs.resources);
        tabs.close(Page::Guide);
        assert_eq!(tabs.selected, None);
        assert!(!tabs.can_unload());
    }
}
