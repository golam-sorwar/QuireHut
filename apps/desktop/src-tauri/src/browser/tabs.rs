//! Tab selection, draft prompts and the state shown in the toolbar.
use super::readers::{ArticleState, ArticleTransfer};
use super::{draft::Receipt, readers, Action, Result};
use std::time::{Duration, Instant};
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
    // On wake, retry the exact article only while reviewing its original
    // address. A replacement page must never inherit the transfer.
    pub fn studio_source(&self, review: Option<&tauri::Url>) -> Option<(u64, u64)> {
        let tab = self.readers.active();
        let visible = self.selected == Some(Page::Web) && tab.view.is_some();
        let retry = self.selected.is_none()
            && !tab.loaded()
            && tab.transfer.is_some()
            && review.is_some()
            && tab.url() == review;
        ((visible || retry)
            && !self.dialog
            && !self.resources
            && !self.library_open
            && !tab.private
            && tab.project.is_none()
            && tab.markdown.is_some())
        .then_some((tab.id, tab.document))
    }

    pub fn studio_snapshot(&self, snapshot: &mut serde_json::Value, review: Option<&tauri::Url>) {
        let source = self.studio_source(review);
        snapshot["studioSource"] = source.map(|(id, document)| format!("{id}:{document}")).into();
        snapshot["studioState"] = source
            .and_then(|_| self.readers.active().transfer.as_ref())
            .map(|sent| match sent.state {
                ArticleState::Pending(_) => "pending",
                ArticleState::Retry => "retry",
                ArticleState::Opened => "opened",
                ArticleState::Durable => "durable",
                ArticleState::Closed => "closed",
            })
            .or_else(|| (review.is_some() && self.readers.active().article_deadline().is_some()).then_some("pending"))
            .into();
    }

    pub fn send_article(
        &mut self,
        id: u64,
        document: u64,
        review: Option<&tauri::Url>,
    ) -> std::result::Result<String, &'static str> {
        if self.studio_source(review) != Some((id, document)) {
            return Err("The article changed. Choose Send to Studio again.");
        }
        // Reserve space before the first send. A later opt-out can revoke
        // every recovery receipt, so even open articles count toward the cap.
        let retained: usize = self
            .readers
            .slots
            .iter()
            .filter(|t| t.id == id || t.transfer.is_some())
            .filter_map(|t| t.markdown.as_ref())
            .map(String::len)
            .sum();
        if retained > crate::browser_process::MAX_STUDIO_HANDOFF_BYTES {
            return Err("Save sent articles in Studio and close their Browser tabs before sending more.");
        }
        let tab = self.readers.active_mut();
        let id = match &tab.transfer {
            Some(transfer) if matches!(transfer.state, ArticleState::Closed) => {
                return Err("Reload the article to send a fresh copy.")
            }
            Some(transfer) => transfer.id.clone(),
            None => crate::browser_process::transfer_id()?,
        };
        let source = tab.url().and_then(super::library::clean);
        let markdown = tab.markdown.as_deref().unwrap_or_default();
        let title = source
            .as_ref()
            .and_then(tauri::Url::host_str)
            .map(|host| super::reader::studio_title(markdown, host))
            .unwrap_or_else(|| "Reader article".into());
        let frame = crate::browser_process::encode_studio_handoff(&title, markdown, &id, document)?;
        tab.transfer = Some(ArticleTransfer {
            id,
            state: ArticleState::Pending(Instant::now() + Duration::from_secs(30)),
        });
        Ok(frame)
    }

    pub fn article_recovery_off(&mut self) {
        for sent in self.readers.slots.iter_mut().filter_map(|t| t.transfer.as_mut()) {
            if matches!(sent.state, ArticleState::Durable) {
                sent.state = ArticleState::Opened;
            }
        }
    }

    pub fn article_receipt(&mut self, id: &str, revision: u64, outcome: Receipt) -> Option<u64> {
        let tab = self
            .readers
            .slots
            .iter_mut()
            .find(|t| t.document == revision && t.transfer.as_ref().is_some_and(|sent| sent.id == id))?;
        let transfer = tab.transfer.as_mut()?;
        transfer.state = match (transfer.state, outcome) {
            (ArticleState::Closed, _) => return None,
            (_, Receipt::Closed) => ArticleState::Closed,
            (ArticleState::Durable, _) | (ArticleState::Opened, Receipt::Unconfirmed) => return None,
            (_, Receipt::Durable) => ArticleState::Durable,
            (_, Receipt::Opened) => ArticleState::Opened,
            (_, Receipt::Unconfirmed) => ArticleState::Retry,
        };
        Some(tab.id)
    }

    // A dropped receipt must not pin a view forever, even with automatic
    // unloading turned off. Share the existing event loop timer.
    pub fn wait_flow(&self) -> ControlFlow {
        let flow = self.resource_flow();
        if self.dialog {
            return flow;
        }
        let Some(deadline) = self
            .readers
            .slots
            .iter()
            .filter_map(readers::Tab::article_deadline)
            .min()
        else {
            return flow;
        };
        match flow {
            ControlFlow::WaitUntil(resource) => ControlFlow::WaitUntil(resource.min(deadline)),
            _ => ControlFlow::WaitUntil(deadline),
        }
    }

    pub fn prompt(&self, action: &Action) -> Option<&'static str> {
        match action {
            Action::Reader(readers::Command::Tab("close-tab", id))
                if self
                    .readers
                    .slots
                    .iter()
                    .any(|t| t.id == *id && t.unconfirmed_article()) =>
            {
                Some("article")
            }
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
            let frame = tabs.send_article(id, 1, None).unwrap();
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
        assert_eq!(tabs.studio_source(None), Some((id, 8)));
        let frame = tabs.send_article(id, 8, None).unwrap();
        assert_eq!(frame, tabs.send_article(id, 8, None).unwrap());
        let transfer = |frame: &str| {
            serde_json::to_value(crate::browser_process::parse_studio_handoff(frame).unwrap()).unwrap()["transfer"]
                .clone()
        };
        assert_eq!(transfer(&frame)["revision"], 8);
        tabs.readers
            .active_mut()
            .commit((), 9, tauri::Url::parse("https://example.org/guide").unwrap(), None);
        assert!(tabs.send_article(id, 8, None).is_err());
        assert_ne!(
            transfer(&frame)["id"],
            transfer(&tabs.send_article(id, 9, None).unwrap())["id"]
        );
        assert_ne!(tabs.studio_source(None), Some((id, 8)));
        tabs.resources = true;
        assert_eq!(tabs.studio_source(None), None);
        tabs.resources = false;
        tabs.readers.active_mut().private = true;
        assert_eq!(tabs.studio_source(None), None);
        tabs.selected = Some(Page::Guide);
        assert_eq!(tabs.studio_source(None), None);
    }

    fn sending() -> (Tabs<()>, String, String) {
        let mut tabs = Tabs::default();
        let tab = tabs.readers.active_mut();
        tab.commit((), 8, tauri::Url::parse("https://example.org/guide").unwrap(), None);
        tab.markdown = Some("বাংলা\n\n| أ | ب |\n| --- | --- |\n| 一 | 二 |".into());
        tabs.reveal();
        let frame = tabs.send_article(1, 8, None).unwrap();
        let id = tabs.readers.active().transfer.as_ref().unwrap().id.clone();
        (tabs, frame, id)
    }

    #[test]
    fn a_pending_article_blocks_both_unload_controls_and_pressure_but_not_explicit_close() {
        let (mut tabs, _, id) = sending();
        let close = Action::Reader(readers::Command::Tab("close-tab", 1));
        assert_eq!(tabs.prompt(&close), Some("article"));
        tabs.selected = None;
        let next = tauri::Url::parse("https://example.org/next").unwrap();
        let mut snapshot = tabs.snapshot();
        tabs.studio_snapshot(&mut snapshot, Some(&next));
        assert!(snapshot["studioSource"].is_null());
        assert_eq!(snapshot["studioState"], "pending");
        tabs.start(false);
        tabs.studio_snapshot(&mut snapshot, None);
        assert!(snapshot["studioState"].is_null());
        tabs.resources = true;
        assert_eq!(tabs.article_receipt("wrong", 8, Receipt::Durable), None);
        assert_eq!(tabs.article_receipt(&id, 9, Receipt::Durable), None);
        assert_eq!(tabs.readers.background(Instant::now()), (1, None));
        let state = tabs.readers.describe(true);
        assert_eq!(state[0]["canSuspend"], false);
        assert_eq!(state[0]["eligible"], false);
        tabs.tab("suspend-tab", 1);
        tabs.tab("unload-tab", 1);
        assert!(tabs.readers.slots[0].loaded());
        tabs.tab("close-tab", 1);
        assert_eq!(tabs.readers.slots.len(), 1);
        assert_eq!(tabs.article_receipt(&id, 8, Receipt::Durable), None);
    }

    #[test]
    fn a_missing_or_negative_receipt_allows_unload_and_exact_retry_without_refetching() {
        for outcome in [None, Some(Receipt::Unconfirmed), Some(Receipt::Opened)] {
            let (mut tabs, frame, id) = sending();
            let due = tabs.readers.active().article_deadline().unwrap();
            tabs.start(false);
            assert!(matches!(tabs.wait_flow(), ControlFlow::WaitUntil(t) if t == due));
            if let Some(reply) = outcome {
                assert_eq!(tabs.article_receipt(&id, 8, reply), Some(1));
            } else {
                assert_eq!(tabs.readers.background(due), (1, Some((0, due))));
            }
            assert!(matches!(tabs.wait_flow(), ControlFlow::Wait));
            tabs.tab("suspend-tab", 1);
            assert!(!tabs.readers.slots[0].loaded());
            let url = tabs.tab("wake-tab", 1).unwrap();
            assert!(tabs.send_article(1, 8, None).is_err());
            assert!(tabs.send_article(1, 8, Some(&url.join("/other").unwrap())).is_err());
            let mut snapshot = tabs.snapshot();
            tabs.studio_snapshot(&mut snapshot, Some(&url));
            assert_eq!(snapshot["studioSource"], "1:8");
            assert_eq!(
                snapshot["studioState"],
                if outcome == Some(Receipt::Opened) {
                    "opened"
                } else {
                    "retry"
                }
            );
            assert!(!snapshot.to_string().contains(&id));
            assert_eq!(tabs.send_article(1, 8, Some(&url)).unwrap(), frame);
            assert!(tabs.readers.active().article_deadline().is_some());
            tabs.dialog = true;
            assert_eq!(tabs.article_receipt(&id, 8, Receipt::Durable), Some(1));
            tabs.dialog = false;
            tabs.readers.background(Instant::now());
            tabs.studio_snapshot(&mut snapshot, Some(&url));
            assert_eq!(snapshot["studioState"], "durable");
            tabs.start(false);
            tabs.readers.background(Instant::now());
            assert!(tabs.readers.slots[0].markdown.is_none());
        }
    }

    #[test]
    fn a_revoked_receipt_keeps_the_article_until_a_new_confirmation_arrives() {
        let (mut tabs, _, id) = sending();
        tabs.article_receipt(&id, 8, Receipt::Durable);
        let close = Action::Reader(readers::Command::Tab("close-tab", 1));
        assert_eq!(tabs.prompt(&close), None);
        tabs.article_recovery_off();
        tabs.start(false);
        assert_eq!(tabs.prompt(&close), Some("article"));
        tabs.tab("suspend-tab", 1);
        let tab = &tabs.readers.slots[0];
        assert!(!tab.loaded() && tab.markdown.is_some());
        assert_eq!(tabs.article_receipt(&id, 8, Receipt::Durable), Some(1));
        tabs.readers.background(Instant::now());
        let tab = &tabs.readers.slots[0];
        assert!(tab.markdown.is_none() && tab.transfer.is_none());
    }

    #[test]
    fn a_full_retry_budget_refuses_new_articles_without_evicting_existing_text() {
        let (mut tabs, _, _) = sending();
        let limit = crate::browser_process::MAX_STUDIO_HANDOFF_BYTES;
        tabs.readers.active_mut().markdown = Some("a".repeat(limit - 1));
        tabs.start(false);
        let tab = tabs.readers.active_mut();
        let id = tab.id;
        tab.commit((), 9, tauri::Url::parse("https://example.org/next").unwrap(), None);
        tab.markdown = Some("ab".into());
        tabs.reveal();
        assert!(tabs.send_article(id, 9, None).is_err());
        assert!(tabs.readers.active().transfer.is_none());
        assert_eq!(tabs.readers.slots[0].markdown.as_ref().unwrap().len(), limit - 1);
        tabs.readers.active_mut().markdown = Some("a".into());
        assert!(tabs.send_article(id, 9, None).is_ok());
    }

    #[test]
    fn only_a_matching_durable_receipt_releases_the_retry_copy_on_unload() {
        let (mut tabs, _, id) = sending();
        tabs.start(false);
        assert_eq!(tabs.article_receipt(&id, 8, Receipt::Opened), Some(1));
        assert_eq!(tabs.article_receipt(&id, 8, Receipt::Durable), Some(1));
        assert_eq!(tabs.article_receipt(&id, 8, Receipt::Unconfirmed), None);
        tabs.tab("suspend-tab", 1);
        let tab = &tabs.readers.slots[0];
        assert!(!tab.loaded() && tab.markdown.is_none() && tab.transfer.is_none());
    }

    #[test]
    fn a_closed_article_cannot_be_reopened_by_a_late_receipt() {
        let (mut tabs, _, id) = sending();
        tabs.article_receipt(&id, 8, Receipt::Durable);
        assert_eq!(tabs.article_receipt(&id, 8, Receipt::Closed), Some(1));
        assert_eq!(tabs.article_receipt(&id, 8, Receipt::Durable), None);
        assert!(tabs.send_article(1, 8, None).is_err());
        let mut snapshot = tabs.snapshot();
        tabs.studio_snapshot(&mut snapshot, None);
        assert_eq!(snapshot["studioState"], "closed");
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
