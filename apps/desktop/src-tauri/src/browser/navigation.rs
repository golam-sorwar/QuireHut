//! Navigation is initiated only by trusted controls. The reading view has no
//! IPC, scripts or direct networking. A link can propose, never approve, a URL.
use super::{
    address::{classify, Intent},
    library::Library,
    project::Movement,
    reader,
    readers::Command,
    Action, Page, Tabs,
};
use tao::event_loop::EventLoopProxy;
use tauri::Url;
use wry::WebView;

pub enum Request {
    Submit(String, String),
    Follow(u64, String),
    #[cfg(feature = "project-preview")]
    Link(u64, u64, Url),
    Confirm(u64, bool),
    Local(u64),
    Browse(u64),
    Fresh(u64),
    Finished(u64, Result<String, &'static str>),
    External,
    Back,
    Forward,
    Cancel,
}

pub fn parse(input: &str) -> Option<Request> {
    if input.len() > 8192 {
        return None;
    }
    match input {
        "cancel" => Some(Request::Cancel),
        "external" => Some(Request::External),
        "back" => Some(Request::Back),
        "forward" => Some(Request::Forward),
        _ => {
            let (action, body) = input.split_once(':')?;
            match action {
                "fresh" => Some(Request::Fresh(body.parse().ok()?)),
                "browse" => Some(Request::Browse(body.parse().ok()?)),
                "local" => Some(Request::Local(body.parse().ok()?)),
                "visit" => {
                    let (engine, query) = body.split_once(':')?;
                    Some(Request::Submit(query.into(), engine.into()))
                }
                "read" | "outside" => Some(Request::Confirm(body.parse().ok()?, action == "outside")),
                _ => None,
            }
        }
    }
}

fn linked(input: &str) -> Option<Url> {
    if input.len() > 16384 || !input.starts_with("qh-reader://open/?url=") {
        return None;
    }
    let inner = Url::parse(input).ok()?;
    let (_, value) = inner.query_pairs().next()?;
    match classify(&value, "") {
        Intent::Read(url) if reader::allowed(&url) => Some(url),
        _ => None,
    }
}

struct Review {
    url: Url,
    external: bool,
    remembered: bool,
    index: Option<usize>,
    session: Option<u64>,
    new_tab_from: Option<u64>,
}

impl Review {
    fn outside(&self) -> bool {
        self.external || self.remembered
    }
}

#[derive(Default)]
pub struct Navigation {
    serial: u64,
    pending: Option<Review>,
    task: Option<tokio::task::JoinHandle<()>>,
    message: &'static str,
}

impl Navigation {
    pub fn stale<V>(&self, req: &Request, tabs: &Tabs<V>) -> bool {
        match req {
            Request::Finished(id, _) => *id != self.serial || self.task.is_none(),
            Request::Confirm(id, _) | Request::Local(id) | Request::Browse(id) | Request::Fresh(id) => {
                *id != self.serial
                    || self.task.is_some()
                    || self.pending.is_none()
                    || self.pending.as_ref().and_then(|p| p.new_tab_from).is_some_and(|id| {
                        tabs.readers.active().id != id || tabs.selected.is_some() || tabs.resources || tabs.library_open
                    })
                    || (self.session().is_some() && !self.can_resume(tabs))
                    || (matches!(req, Request::Fresh(_)) && !self.can_resume(tabs))
            }
            #[cfg(feature = "project-preview")]
            Request::Link(id, revision, _) => {
                let tab = tabs.readers.active();
                tabs.selected != Some(Page::Web)
                    || tabs.resources
                    || tabs.library_open
                    || tabs.dialog
                    || *id != tab.id
                    || self.reviewing()
                    || !tab.project.as_ref().is_some_and(|p| p.link_revision_current(*revision))
            }
            Request::Follow(doc, _) => {
                tabs.selected != Some(Page::Web)
                    || tabs.resources
                    || tabs.library_open
                    || ![Some(tabs.readers.active()), tabs.readers.split_tab()]
                        .into_iter()
                        .flatten()
                        .any(|tab| tab.document == *doc)
            }
            _ => false,
        }
    }

    pub fn reload(&mut self, tabs: &mut Tabs<WebView>) {
        let t = tabs.readers.active();
        if let Some(project) = &t.project {
            project.navigate(Movement::Reload);
            return;
        }
        if let Some(url) = t.url().cloned() {
            self.review(Intent::Read(url), Some(t.index));
            tabs.selected = None;
        }
    }

    pub fn controls(&mut self, cmd: Command, tabs: &mut Tabs<WebView>, library: &mut Library) {
        let url = match cmd {
            Command::New(private) => {
                tabs.start(private);
                None
            }
            Command::Label(id, name) => {
                tabs.label(id, name);
                None
            }
            Command::Reopen => tabs.reopen(),
            Command::Tab("duplicate-tab", id) => {
                let route = tabs.tab("duplicate-tab", id);
                if route.is_none() {
                    self.message = "No safe address is available to copy. Wait for the page to load or enter the address manually.";
                    tabs.selected = None;
                    tabs.resources = false;
                    tabs.library_open = false;
                }
                route
            }
            Command::Tab(op, id) => tabs.tab(op, id),
            Command::Zoom(delta) => {
                if tabs.selected != Some(Page::Web) {
                    return;
                }
                let t = tabs.readers.active_mut();
                let zoom = if delta == 0 {
                    100
                } else {
                    (t.zoom + delta).clamp(50, 300)
                };
                if let Some(project) = &t.project {
                    project.zoom(f64::from(zoom) / 100.);
                    t.zoom = zoom;
                }
                if let Some(view) = &t.view {
                    if view.zoom(f64::from(zoom) / 100.).is_ok() {
                        t.zoom = zoom;
                    } else {
                        self.message = "Zoom is unavailable on this device.";
                        tabs.selected = None;
                    }
                }
                None
            }
            Command::Resources(setting) => {
                tabs.configure_resources(setting);
                None
            }
            Command::SplitToggle => {
                tabs.readers.toggle_split();
                None
            }
            Command::SplitSwap => {
                tabs.readers.swap_split();
                None
            }
            Command::SplitClose => {
                tabs.readers.close_split();
                None
            }
            Command::RestoreSession | Command::DismissSession => None,
            _ if tabs.private() => return,
            Command::Library => {
                tabs.resources = false;
                tabs.library_open = !tabs.library_open;
                None
            }
            Command::Saved(key) => {
                if matches!(key.as_str(), "history-off" | "clear-history") {
                    tabs.readers.forget();
                }
                let native = tabs.readers.active().project.as_ref().and_then(|p| p.status().url);
                let current = if tabs.selected == Some(Page::Web) {
                    native.as_ref().or_else(|| tabs.readers.active().url())
                } else {
                    None
                };
                match library.handle(&key, current) {
                    Ok(url) => url,
                    Err(message) => {
                        self.message = message;
                        tabs.resources = false;
                        tabs.library_open = false;
                        tabs.selected = None;
                        None
                    }
                }
            }
        };
        if let Some(url) = url {
            self.revisit(url, tabs);
        }
    }

    /// Reviews an address that is already known. The tab that holds it keeps
    /// its place in Back and Forward.
    pub fn revisit<V>(&mut self, url: Url, tabs: &mut Tabs<V>) {
        if !tabs.in_reader() || tabs.readers.active().project.is_some() {
            tabs.start(false);
        }
        let t = tabs.readers.active();
        let index = (t.url() == Some(&url)).then_some(t.index);
        let intent = if url.scheme() == "http" {
            Intent::External(url)
        } else {
            Intent::Read(url)
        };
        self.review(intent, index);
        tabs.resources = false;
        tabs.library_open = false;
        tabs.selected = None;
    }
    pub fn link_review(&self) -> bool {
        self.pending.as_ref().is_some_and(|p| p.new_tab_from.is_some())
    }
    /// Applies the saved choice for the site under review, whichever way the
    /// review began. Taking the choice back offers the other ways again.
    pub fn remember(&mut self, always_external: bool) {
        if let Some(pending) = self.pending.as_mut() {
            pending.remembered = always_external;
        }
    }
    pub fn pending_url(&self) -> Option<&Url> {
        self.pending.as_ref().map(|p| &p.url)
    }
    pub fn reviewing(&self) -> bool {
        self.pending.is_some() || !self.message.is_empty()
    }
    pub fn cancel(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort()
        }
        self.pending = None;
        self.message = "";
        self.serial = self.serial.wrapping_add(1);
    }
    pub fn snapshot<V>(&self, tabs: &Tabs<V>) -> serde_json::Value {
        let t = tabs.readers.active();
        let project = t.project.as_ref().filter(|_| tabs.selected == Some(Page::Web));
        let status = project.map(|p| p.status()).unwrap_or_default();
        serde_json::json!({
            "current": project.map(|p|p.origin()).or_else(||tabs.in_reader().then(|| t.url()).flatten().map(ToString::to_string)),
            "interactive": self.interactive_allowed(tabs),
            "reuse": self.can_resume(tabs),
            "newTab":self.link_review(),
            "serial":self.serial,
            "loading":self.task.is_some() || status.loading,
            "blocked":status.blocked,
            "message":if status.blocked {"Link or pop-up blocked. You can review the current site for your default browser."} else if status.failed {"Page couldn’t load. Check the site or try Reader Mode."} else {self.message},
            "review":self.pending.as_ref().map(|p|p.url.as_str()),
            "local":self.local_allowed(tabs),
            "external":self.pending.as_ref().is_some_and(Review::outside),
            "remembered":self.pending.as_ref().is_some_and(|p|p.remembered),
            "back":status.back || tabs.in_reader() && t.index>0, "forward":status.forward || tabs.in_reader() && t.index+1<t.history.len()
        })
    }

    fn session(&self) -> Option<u64> {
        self.pending.as_ref()?.session
    }
    fn can_resume<V>(&self, tabs: &Tabs<V>) -> bool {
        let tab = tabs.readers.active();
        self.session() == Some(tab.id) && tab.project.as_ref().is_some_and(|p| p.live())
    }
    fn interactive_allowed<V>(&self, tabs: &Tabs<V>) -> bool {
        tabs.selected.is_none()
            && !tabs.resources
            && !tabs.library_open
            && self
                .pending
                .as_ref()
                .is_some_and(|p| !p.outside() && reader::allowed(&p.url) && super::project::Project::supported(&p.url))
    }
    pub fn local_allowed<V>(&self, tabs: &Tabs<V>) -> bool {
        tabs.selected.is_none()
            && !tabs.private()
            && !tabs.resources
            && !tabs.library_open
            && self
                .pending
                .as_ref()
                .is_some_and(|p| p.external && super::project::Project::supported(&p.url))
    }

    fn review(&mut self, intent: Intent, index: Option<usize>) {
        self.cancel();
        let external = matches!(intent, Intent::External(_));
        let url = match intent {
            Intent::Reject(message) => {
                self.message = message;
                return;
            }
            Intent::Read(url) | Intent::Search(url) if !reader::allowed(&url) => {
                self.message = "This address is unavailable in reading view.";
                return;
            }
            Intent::Read(url) | Intent::Search(url) | Intent::External(url) => url,
        };
        self.pending = Some(Review {
            url,
            external,
            remembered: false,
            index,
            session: None,
            new_tab_from: None,
        });
    }

    pub fn handle(
        &mut self,
        req: Request,
        tabs: &mut Tabs<WebView>,
        library: &mut Library,
        host: &super::Host,
        proxy: &EventLoopProxy<Action>,
        view: impl FnOnce(String, u64) -> super::Result<WebView>,
    ) {
        match req {
            Request::Submit(input, engine) => {
                let intent = super::address::submitted(&input, &engine);
                let current = tabs.readers.active();
                // Only an explicit submit from a public engine tab may reuse its store.
                // Keep the original view alive until the user chooses the destination.
                let reuse = tabs.in_reader()
                    && current.project.as_ref().is_some_and(|p| p.live())
                    && matches!(intent, Intent::Read(_) | Intent::Search(_));
                if !tabs.in_reader() || (current.project.is_some() && !reuse) {
                    tabs.start(tabs.private());
                }
                self.review(intent, None);
                if let Some(review) = self.pending.as_mut().filter(|_| reuse) {
                    review.session = Some(tabs.readers.active().id);
                }
            }
            #[cfg(feature = "project-preview")]
            Request::Link(id, _, url) => {
                // Retain the source until confirmation. Browse and Reader both
                // allocate a new tab with the source's private setting.
                self.review(Intent::Read(url), None);
                if let Some(review) = self.pending.as_mut() {
                    review.new_tab_from = Some(id);
                }
            }
            Request::Follow(document, link) => {
                tabs.readers.focus_document(document);
                if let Some(url) = linked(&link) {
                    self.review(Intent::Read(url), None)
                } else {
                    self.message = "This link is unavailable in reading view.";
                }
            }
            Request::External | Request::Back | Request::Forward => {
                if !tabs.in_reader() {
                    return;
                }
                let t = tabs.readers.active();
                if let Some(project) = &t.project {
                    match req {
                        Request::Back => project.navigate(Movement::Back),
                        Request::Forward => project.navigate(Movement::Forward),
                        _ => {
                            if let Some(url) = project.duplicate_url().filter(reader::allowed) {
                                self.review(Intent::External(url), None);
                                tabs.selected = None;
                            } else {
                                self.message =
                                    "No safe address is available. Enter the site address in your default browser.";
                                tabs.selected = None;
                            }
                        }
                    }
                    return;
                }
                let target = match req {
                    Request::Back => t.index.saturating_sub(1),
                    Request::Forward => t.index + 1,
                    _ => t.index,
                };
                if let Some(url) = t.history.get(target).cloned() {
                    let intent = if matches!(req, Request::External) {
                        Intent::External(url)
                    } else {
                        Intent::Read(url)
                    };
                    self.review(intent, Some(target));
                }
            }
            Request::Local(id) | Request::Browse(id) | Request::Fresh(id) => {
                let allowed = if matches!(req, Request::Local(_)) {
                    self.local_allowed(tabs)
                } else {
                    self.interactive_allowed(tabs)
                };
                if id != self.serial || !allowed {
                    return;
                }
                let Some(review) = self.pending.as_ref() else { return };
                if self.can_resume(tabs) && matches!(req, Request::Browse(_)) {
                    if tabs
                        .readers
                        .active()
                        .project
                        .as_ref()
                        .is_some_and(|p| p.browse(&review.url))
                    {
                        self.cancel();
                        tabs.reveal();
                    }
                    return;
                }
                let fresh = tabs.readers.active().loaded() || tabs.readers.active().url().is_some();
                if fresh {
                    tabs.start(tabs.private());
                }
                let Ok(project) =
                    super::project::Project::open(host, &review.url, proxy.clone(), tabs.readers.active().id)
                else {
                    self.message = "This project needs a sandboxed system web engine. Try your default browser.";
                    return;
                };
                self.cancel();

                let tab = tabs.readers.active_mut();
                if tab.zoom != 100 {
                    project.zoom(f64::from(tab.zoom) / 100.);
                }
                tab.project = Some(project);
                tabs.reveal();
            }
            Request::Confirm(id, outside) => {
                if id != self.serial || self.task.is_some() {
                    return;
                }
                let Some(review) = self.pending.as_mut() else { return };
                if outside {
                    let result = tauri_plugin_opener::open_url(review.url.as_str(), None::<&str>);
                    self.cancel();
                    tabs.reveal();
                    if result.is_err() {
                        self.message = "The default browser could not open this address.";
                    }
                    return;
                }
                if review.outside() {
                    return;
                }
                let url = review.url.clone();
                // Reader Mode owns a separate inert view, never the web session.
                if tabs.readers.active().project.is_some() {
                    tabs.start(tabs.private());
                    review.session = None;
                    review.new_tab_from = None;
                }
                let channel = proxy.clone();
                self.message = "";
                // Create the network runtime only on explicit approval.
                // Match the updater's pinned TLS backend. Revisit when both can
                // migrate together without adding another native crypto library.
                #[expect(deprecated, reason = "The existing ring provider lacks post-quantum support")]
                let _ = rustls::crypto::ring::default_provider().install_default();
                self.task = Some(tauri::async_runtime::handle().inner().spawn(async move {
                    let result = reader::read(url).await;
                    let _ = channel.send_event(Action::Navigate(Request::Finished(id, result)));
                }));
            }
            Request::Finished(id, result) => {
                if id != self.serial || self.task.take().is_none() {
                    return;
                }
                let html = match result {
                    Ok(html) => html,
                    Err(error) => {
                        self.message = error;
                        return;
                    }
                };
                let markdown = self
                    .pending
                    .as_ref()
                    .filter(|_| !tabs.readers.active().private)
                    .map(|r| {
                        let title = r.url.host_str().unwrap_or("Reader article");
                        reader::html_to_markdown(title, &r.url, &html)
                    });
                let Ok(webview) = view(html, id) else {
                    self.message = "Reading view could not start.";
                    return;
                };
                let Some(review) = self.pending.take() else { return };
                let t = tabs.readers.active_mut();
                if t.zoom != 100 && webview.zoom(f64::from(t.zoom) / 100.).is_err() {
                    t.zoom = 100;
                }
                if !t.private {
                    library.visit(&review.url);
                }
                t.commit(webview, id, review.url, review.index);
                t.markdown = markdown;
                tabs.reveal();
                self.cancel();
            }
            Request::Cancel => {
                if tabs.selected == Some(Page::Web) {
                    if let Some(project) = &tabs.readers.active().project {
                        project.navigate(Movement::Stop);
                    }
                }
                self.cancel();
                tabs.reveal();
            }
        }
        // Expose the full trusted surface for confirmation or errors. No
        // transient prompt is ever drawn over a live website.
        if self.pending.is_some() || !self.message.is_empty() {
            tabs.selected = None;
            tabs.resources = false;
            tabs.library_open = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn links_can_only_propose_public_https_destinations() {
        let good = "qh-reader://open/?url=https%3A%2F%2Fwww.rust-lang.org%2F";
        assert_eq!(linked(good).unwrap().as_str(), "https://www.rust-lang.org/");
        for bad in [
            "https://example.org",
            "qh-reader://open/?url=file:///tmp/a",
            "qh-reader://open/?url=http://localhost:8000",
            "qh-reader://open/?url=tauri://localhost",
            "qh-reader://open/?url=https://a:b@example.org",
        ] {
            assert!(linked(bad).is_none());
        }
        assert!(parse("outside:https://example.org").is_none());
        assert!(parse("browse:https://example.org").is_none());
        assert!(parse("fresh:https://example.org").is_none());
        assert!(matches!(parse("fresh:45"), Some(Request::Fresh(45))));
        assert!(matches!(parse("browse:12"), Some(Request::Browse(12))));
    }
    #[test]
    fn a_background_view_cannot_propose_links_or_complete_a_cancelled_request() {
        let mut tabs = Tabs::default();
        let mut nav = Navigation::default();
        let url = Url::parse("https://example.org/help").unwrap();
        tabs.readers.active_mut().commit((), 5, url.clone(), None);
        tabs.reveal();
        let follow = Request::Follow(5, "qh-reader://open/?url=https%3A%2F%2Fexample.org".into());
        assert!(!nav.stale(&follow, &tabs));
        tabs.library_open = true;
        assert!(nav.stale(&follow, &tabs));
        // Both panes of a split are in view, so either can propose a link.
        tabs.start(false);
        tabs.readers.active_mut().commit((), 6, url.clone(), None);
        tabs.reveal();
        assert!(nav.stale(&follow, &tabs));
        assert!(tabs.readers.toggle_split());
        assert!(!nav.stale(&follow, &tabs));
        tabs.start(true);
        tabs.readers.active_mut().commit((), 8, url, None);
        tabs.reveal();
        assert!(nav.stale(&follow, &tabs));
        nav.review(classify("www.rust-lang.org", ""), None);
        let id = nav.serial;
        nav.cancel();
        assert!(nav.stale(&Request::Finished(id, Ok("old".into())), &tabs));
        assert!(nav.stale(&Request::Confirm(id, true), &tabs));
        assert!(nav.stale(&Request::Browse(id), &tabs));
    }

    #[test]
    fn approvals_cannot_move_a_browsing_session_to_another_tab() {
        let mut tabs = Tabs::<()>::default();
        let mut nav = Navigation::default();
        nav.review(classify("https://example.org/inbox", ""), None);
        let id = nav.serial;
        assert!(nav.stale(&Request::Fresh(id), &tabs));
        nav.pending.as_mut().unwrap().session = Some(tabs.readers.active().id);
        tabs.start(true);
        assert!(nav.stale(&Request::Browse(id), &tabs));
        assert!(nav.stale(&Request::Fresh(id), &tabs));
        assert!(nav.stale(&Request::Confirm(id, false), &tabs));
        assert!(!nav.snapshot(&tabs)["reuse"].as_bool().unwrap());
    }

    #[test]
    fn native_link_review_is_single_use_and_bound_to_the_original_tab() {
        let mut tabs = Tabs::<()>::default();
        let mut nav = Navigation::default();
        assert!(parse("link:1:https://example.org").is_none());
        nav.review(classify("https://example.org/page", ""), None);
        nav.pending.as_mut().unwrap().new_tab_from = Some(tabs.readers.active().id);
        let id = nav.serial;
        assert_eq!(nav.snapshot(&tabs)["newTab"], true);
        assert_eq!(nav.snapshot(&tabs)["reuse"], false);
        assert!(!nav.stale(&Request::Browse(id), &tabs));
        tabs.resources = true;
        assert!(nav.stale(&Request::Confirm(id, true), &tabs));
        tabs.start(true);
        assert!(nav.stale(&Request::Browse(id), &tabs));
        assert!(nav.stale(&Request::Confirm(id, false), &tabs));
        nav.cancel();
        assert!(nav.stale(&Request::Confirm(id, true), &tabs));
    }

    #[test]
    fn local_projects_need_a_live_nonprivate_review() {
        let mut nav = Navigation::default();
        let mut tabs = Tabs::<()>::default();
        nav.review(classify("127.0.0.1:8000/class", ""), None);
        let request = Request::Local(nav.serial);
        assert!(!nav.stale(&request, &tabs));
        tabs.start(true);
        assert!(!nav.local_allowed(&tabs));
        nav.cancel();
        assert!(nav.stale(&request, &tabs));
        assert!(parse("local:http://localhost:8000").is_none());
        tabs.start(false);
        for address in [
            "localhost:4801",
            "localhost:11434",
            "localhost:8025",
            "https://example.org/",
        ] {
            nav.review(classify(address, ""), None);
            assert!(!nav.local_allowed(&tabs));
        }
    }
    #[test]
    fn remembered_site_reviews_serialize_their_reason_in_the_snapshot() {
        let mut nav = Navigation::default();
        let tabs = Tabs::<()>::default();
        assert_eq!(nav.snapshot(&tabs)["remembered"], false);
        nav.review(classify("https://mail.google.com/", ""), None);
        assert_eq!(nav.snapshot(&tabs)["remembered"], false);
        nav.remember(true);
        let snapshot = nav.snapshot(&tabs);
        assert_eq!(snapshot["external"], true);
        assert_eq!(snapshot["remembered"], true);
        nav.remember(false);
        assert_eq!(nav.snapshot(&tabs)["external"], false);
        nav.review(Intent::External(Url::parse("https://example.org/").unwrap()), None);
        nav.remember(false);
        assert_eq!(nav.snapshot(&tabs)["external"], true);
        nav.cancel();
        assert_eq!(nav.snapshot(&tabs)["remembered"], false);
    }

    #[test]
    fn a_reopened_address_keeps_its_place_in_the_history_of_its_tab() {
        let mut tabs = Tabs::<()>::default();
        let mut nav = Navigation::default();
        let url = tabs
            .restore_session(crate::browser::session::SavedSession {
                tabs: vec![crate::browser::session::SavedTab {
                    url: "https://example.org/help".into(),
                    title: "example.org".into(),
                    pinned: false,
                    suspended: true,
                }],
                active: 0,
                split: None,
            })
            .unwrap();
        nav.revisit(url.clone(), &mut tabs);
        let review = nav.pending.take().unwrap();
        assert_eq!(review.index, Some(0));
        tabs.readers.active_mut().commit((), 4, review.url, review.index);
        assert_eq!(tabs.readers.active().history, [url]);
    }

    #[test]
    fn cancelled_reviews_have_no_remaining_authority() {
        let mut nav = Navigation::default();
        nav.review(classify("www.rust-lang.org", ""), None);
        assert!(nav.pending.is_some());
        assert!(nav.task.is_none());
        let id = nav.serial;
        nav.cancel();
        assert_ne!(nav.serial, id);
        assert!(nav.pending.is_none());
    }
}
