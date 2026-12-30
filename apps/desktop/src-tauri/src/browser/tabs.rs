//! Tab selection, draft prompts and the state shown in the toolbar.
use super::{readers, Action, Result};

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
    pub readers: readers::Readers<V>,
    pub library_open: bool,
    pub dirty: [bool; 2],
    pub dialog: bool,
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
            library_open: false,
            dirty: [false; 2],
            dialog: false,
            selected: None,
            resources: false,
            keep_guide: false,
            unloaded: false,
        }
    }
}

impl<V> Tabs<V> {
    // A queued toolbar click refers only to the actual article the person saw.
    pub fn studio_source(&self) -> Option<(u64, u64)> {
        let tab = self.readers.active();
        (self.selected == Some(Page::Web)
            && !self.dialog
            && !self.resources
            && !self.library_open
            && !tab.private
            && tab.view.is_some()
            && tab.project.is_none()
            && tab.markdown.is_some())
        .then_some((tab.id, tab.document))
    }

    pub fn send_article(&mut self, id: u64, document: u64) -> std::result::Result<String, &'static str> {
        if self.studio_source() != Some((id, document)) {
            return Err("The article changed. Choose Send to Studio again.");
        }
        let tab = self.readers.active_mut();
        if tab.transfer.is_none() {
            tab.transfer = Some(crate::browser_process::transfer_id()?);
        }
        let source = tab.url().and_then(super::library::clean);
        let markdown = tab.markdown.as_deref().unwrap_or_default();
        let title = source
            .as_ref()
            .and_then(tauri::Url::host_str)
            .map(|host| super::reader::studio_title(markdown, host))
            .unwrap_or_else(|| "Reader article".into());
        crate::browser_process::encode_studio_handoff(
            &title,
            markdown,
            tab.transfer.as_deref().ok_or("Try sending again.")?,
            document,
        )
    }

    pub fn prompt(&self, action: &Action) -> Option<&'static str> {
        match action {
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
                if self.readers.slots.iter().any(|t| t.id == *id && t.project.is_some()) =>
            {
                Some(
                    if self
                        .readers
                        .slots
                        .iter()
                        .any(|t| t.id == *id && t.project.as_ref().is_some_and(|p| p.live()))
                    {
                        "site"
                    } else {
                        "project"
                    },
                )
            }
            Action::Reload if self.selected == Some(Page::Web) && self.readers.active().project.is_some() => {
                Some("reload-site")
            }
            Action::Exit
                if self
                    .readers
                    .slots
                    .iter()
                    .any(|t| t.project.as_ref().is_some_and(|p| p.live())) =>
            {
                Some("sites")
            }
            Action::Exit if self.readers.slots.iter().any(|t| t.project.is_some()) => Some("projects"),
            Action::Exit => Some(if self.dirty.contains(&true) { "all" } else { "window" }),
            Action::Close(page) if self.dirty.get(*page as usize) == Some(&true) => Some("tab"),
            Action::Reload if self.selected.and_then(|page| self.dirty.get(page as usize)) == Some(&true) => {
                Some("reload")
            }
            _ => None,
        }
    }

    pub fn view(&self, page: Page) -> Option<&V> {
        if page == Page::Web {
            self.readers.active().view.as_ref()
        } else {
            self.views[page as usize].as_ref()
        }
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

    pub fn title(&self, project_review: bool, link_review: bool) -> String {
        let name = if self.resources {
            "Resources"
        } else if self.library_open {
            "Library"
        } else if link_review {
            if self.private() {
                "Review private link"
            } else {
                "Review link"
            }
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
        let loaded = self.views.iter().flatten().count() + self.readers.slots.iter().filter(|t| t.loaded()).count();
        let unloaded = usize::from(self.unloaded)
            + self
                .readers
                .slots
                .iter()
                .filter(|t| t.view.is_none() && t.url().is_some())
                .count();
        format!("QuireHut Browser · {name} · {loaded} loaded · {unloaded} unloaded")
    }

    pub fn snapshot(&self) -> serde_json::Value {
        serde_json::json!({
            "active": self.selected.map(Page::name),
            "readers": self.readers.describe(self.in_reader()),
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
    fn studio_filenames_leave_out_rejected_sources_and_sensitive_headings() {
        for (input, heading, title) in [
            ("https://123456.example.org/", "", "Reader article.md"),
            ("https://idp.example.org/", "", "Reader article.md"),
            ("https://idp.example.org/", "Account details", "Reader article.md"),
            ("https://example.org/guide?ref=sample", "", "example.org.md"),
            ("https://example.org/", "Recovery code 123456", "example.org.md"),
            ("https://example.org/", "One-time code 1234", "example.org.md"),
            ("https://example.org/", "Reset code AT4Z", "example.org.md"),
            ("https://example.org/", "Guide to maps", "Guide to maps.md"),
        ] {
            let mut tabs = Tabs::default();
            let tab = tabs.readers.active_mut();
            let id = tab.id;
            let url = tauri::Url::parse(input).unwrap();
            let html = format!("<main><h1>{heading}</h1><p>Body</p></main>");
            let markdown = crate::browser::reader::html_to_markdown(&url, &html);
            tab.commit((), 1, url, None);
            tab.markdown = Some(markdown);
            tabs.reveal();
            let frame = tabs.send_article(id, 1).unwrap();
            let article = crate::browser_process::parse_studio_handoff(&frame).unwrap();
            assert_eq!(article.title, title);
            assert!(article.markdown.contains(heading));
            assert!(article.markdown.ends_with("Body"));
        }
    }

    #[test]
    fn only_the_current_public_reader_revision_can_be_sent_to_studio() {
        let mut tabs = Tabs::default();
        let tab = tabs.readers.active_mut();
        let id = tab.id;
        tab.commit((), 8, tauri::Url::parse("https://example.org/guide").unwrap(), None);
        tab.markdown = Some("Reader text".into());
        tabs.reveal();
        assert_eq!(tabs.studio_source(), Some((id, 8)));
        let frame = tabs.send_article(id, 8).unwrap();
        assert_eq!(frame, tabs.send_article(id, 8).unwrap());
        let transfer = |frame: &str| {
            serde_json::to_value(crate::browser_process::parse_studio_handoff(frame).unwrap()).unwrap()["transfer"]
                .clone()
        };
        assert_eq!(transfer(&frame)["revision"], 8);
        tabs.readers
            .active_mut()
            .commit((), 9, tauri::Url::parse("https://example.org/guide").unwrap(), None);
        assert!(tabs.send_article(id, 8).is_err());
        assert_ne!(
            transfer(&frame)["id"],
            transfer(&tabs.send_article(id, 9).unwrap())["id"]
        );
        assert_ne!(tabs.studio_source(), Some((id, 8)));
        tabs.resources = true;
        assert_eq!(tabs.studio_source(), None);
        tabs.resources = false;
        tabs.readers.active_mut().private = true;
        assert_eq!(tabs.studio_source(), None);
        tabs.selected = Some(Page::Guide);
        assert_eq!(tabs.studio_source(), None);
    }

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
            tabs.title(false, false),
            "QuireHut Browser · Resources · 2 loaded · 1 unloaded"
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
