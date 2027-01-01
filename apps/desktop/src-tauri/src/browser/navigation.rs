//! Navigation is initiated only by trusted controls. The reading view has no
//! IPC, scripts or direct networking. A link can propose, never approve, a URL.
use super::{
    address::{classify, Intent},
    library::Library,
    project::Movement,
    reader,
    readers::{Command, Tab},
    Action, Page, Tabs,
};
use tao::event_loop::EventLoopProxy;
use tauri::Url;
use web_engine::Failure;
use wry::WebView;

pub enum Request {
    Submit(String, String),
    Follow(u64, String),
    #[cfg(feature = "project-preview")]
    #[cfg_attr(
        not(target_os = "linux"),
        expect(dead_code, reason = "The other engines open the new tab themselves")
    )]
    Link(u64, u64, Url),
    ReviewSearch(u64),
    Confirm(u64, bool),
    Local(u64),
    Browse(u64),
    Fresh(u64),
    Finished(u64, Result<String, &'static str>),
    External(u64),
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
        "back" => Some(Request::Back),
        "forward" => Some(Request::Forward),
        _ => {
            let (action, body) = input.split_once(':')?;
            match action {
                "external" => Some(Request::External(body.parse().ok()?)),
                "search-review" => Some(Request::ReviewSearch(body.parse().ok()?)),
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

/// Why a page did not load and what the person can do.
fn trouble(reason: Failure) -> &'static str {
    match reason {
        Failure::Offline => "You seem to be offline. Check your connection and reload.",
        Failure::NotFound => "No site has this name. Check the address for typing mistakes.",
        Failure::Certificate => {
            "This site can’t prove who it is, so its page did not open. Its certificate is not valid."
        }
        Failure::OwnNetwork => "This address leads to your own computer or network, which websites here can’t reach.",
        Failure::Numbers => "Addresses made of numbers don’t open here. Use the name of the site.",
        Failure::Unsupported => "This kind of address doesn’t open here.",
        Failure::NoSecureConnection => "This site has no secure connection, so its page did not open.",
        Failure::TooManyRedirects => "This site keeps sending the page on. Try again later.",
        Failure::Stopped => "This page stopped working. Reload it to continue.",
        Failure::Other => "The page couldn’t load. Check the address or try again later.",
    }
}

struct Review {
    source: u64,
    url: Url,
    handoff: Option<Url>,
    sensitive_search: bool,
    external: bool,
    remembered: bool,
    index: Option<usize>,
    session: Option<u64>,
    new_tab: bool,
}

impl Review {
    fn outside(&self) -> bool {
        !self.sensitive_search && (self.external || self.remembered)
    }

    fn destination(&self) -> Option<&Url> {
        if self.outside() {
            self.handoff.as_ref()
        } else {
            Some(&self.url)
        }
    }
}

/// A website that opens as soon as the current command is done.
struct Next {
    url: Url,
    /// A link that the person opened beside the page, which stays in front.
    beside: bool,
}

#[derive(Default)]
pub struct Navigation {
    /// Whether websites open here. Otherwise the person is asked first, because this system can only read pages.
    live: bool,
    next: Option<Next>,
    serial: u64,
    pending: Option<Review>,
    task: Option<tokio::task::JoinHandle<()>>,
    message: &'static str,
}

impl Navigation {
    pub fn new(live: bool) -> Self {
        Self {
            live,
            ..Self::default()
        }
    }

    pub fn stale<V>(&self, req: &Request, tabs: &Tabs<V>) -> bool {
        match req {
            Request::Finished(id, _) => *id != self.serial || self.task.is_none(),
            Request::ReviewSearch(id)
            | Request::Confirm(id, _)
            | Request::Local(id)
            | Request::Browse(id)
            | Request::Fresh(id) => {
                *id != self.serial
                    || self
                        .pending
                        .as_ref()
                        .is_some_and(|p| p.sensitive_search != matches!(req, Request::ReviewSearch(_)))
                    || self.task.is_some()
                    || tabs.selected.is_some()
                    || tabs.dialog
                    || tabs.resources
                    || tabs.library_open
                    || self
                        .pending
                        .as_ref()
                        .is_none_or(|p| p.source != tabs.readers.active().id)
                    || (self.session().is_some() && !self.can_resume(tabs))
                    || (matches!(req, Request::Fresh(_)) && !self.can_resume(tabs))
            }
            Request::External(id) => {
                tabs.selected != Some(Page::Web)
                    || tabs.dialog
                    || tabs.resources
                    || tabs.library_open
                    || *id != tabs.readers.active().id
                    || self.pending.is_some()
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
                        .any(|tab| tab.view.is_some() && tab.document == *doc)
            }
            _ => false,
        }
    }

    pub fn reload(&mut self, tabs: &mut Tabs<WebView>) {
        let t = tabs.readers.active_mut();
        if let Some(project) = &t.project {
            project.navigate(Movement::Reload);
            return;
        }
        if t.url().is_some() {
            self.review_history(t.index, t);
            tabs.selected = None;
        }
    }

    fn review_history<V>(&mut self, target: usize, tab: &mut Tab<V>) {
        if let Some(url) = tab.history.get(target).cloned() {
            // Resolve sign-in against the history at that entry, not a later
            // page. Only a completed read may move the tab's current position.
            let current = std::mem::replace(&mut tab.index, target);
            self.go(url, Some(target), tab);
            tab.index = current;
        }
    }

    pub fn controls(
        &mut self,
        cmd: Command,
        tabs: &mut Tabs<WebView>,
        library: &mut Library,
    ) -> Result<(), &'static str> {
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
                    return Ok(());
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
            _ if tabs.private() => return Ok(()),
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
                library.handle(&key, current)?
            }
        };
        if let Some(url) = url {
            self.revisit(url, tabs);
        }
        Ok(())
    }

    /// Reviews an address that is already known. The tab that holds it keeps
    /// its place in Back and Forward.
    pub fn revisit<V>(&mut self, url: Url, tabs: &mut Tabs<V>) {
        if !tabs.in_reader() || tabs.readers.active().project.is_some() {
            tabs.start(false);
        }
        let t = tabs.readers.active();
        let index = (t.url() == Some(&url)).then_some(t.index);
        if url.scheme() == "http" {
            self.review(Intent::External(url), index, t);
        } else {
            self.go(url, index, t);
        }
        tabs.resources = false;
        tabs.library_open = false;
        tabs.selected = None;
    }
    fn go<V>(&mut self, url: Url, index: Option<usize>, source: &Tab<V>) {
        if self.live {
            self.cancel();
            self.next = Some(Next { url, beside: false });
        } else {
            self.review(Intent::Read(url), index, source);
        }
    }

    /// Opens the website that the last command asked for. A site that the person always opens elsewhere is
    /// reviewed instead. Says whether the page in front is a new one, which then gets the keyboard.
    pub fn open_next(
        &mut self,
        tabs: &mut Tabs<WebView>,
        host: &super::Host,
        proxy: &EventLoopProxy<Action>,
        elsewhere: impl FnOnce(&Url) -> bool,
    ) -> bool {
        let Some(Next { url, beside }) = self.next.take() else {
            return false;
        };
        if elsewhere(&url) {
            self.review(Intent::External(url), None, tabs.readers.active());
            tabs.show_controls();
            return false;
        }
        if !beside && tabs.readers.active().project.as_ref().is_some_and(|p| p.browse(&url)) {
            tabs.reveal();
            return true;
        }
        let source = tabs.readers.active().id;
        if beside || tabs.readers.active().loaded() {
            tabs.start(tabs.private());
        }
        let member = tabs.membership(source);
        let tab = tabs.readers.active_mut();
        match super::project::Project::open(host, &url, proxy.clone(), tab.id, member) {
            Ok(project) => {
                if tab.zoom != 100 {
                    project.zoom(f64::from(tab.zoom) / 100.);
                }
                tab.project = Some(project);
                tab.suspended = false;
                tabs.reveal();
                if beside {
                    tabs.tab("select-tab", source);
                }
                !beside
            }
            Err(_) => {
                self.message = "Websites can’t open here because the system web engine or its protection is missing.";
                tabs.show_controls();
                false
            }
        }
    }

    pub fn link_review(&self) -> bool {
        self.pending.as_ref().is_some_and(|p| p.new_tab)
    }
    /// Applies the saved choice for the site under review, whichever way the
    /// review began. Taking the choice back offers the other ways again.
    pub fn remember(&mut self, always_external: bool) {
        if let Some(pending) = self.pending.as_mut().filter(|_| self.task.is_none()) {
            if pending.remembered != always_external {
                self.serial = self.serial.wrapping_add(1);
            }
            pending.remembered = always_external;
        }
    }
    pub fn pending_url(&self) -> Option<&Url> {
        self.pending.as_ref().map(|p| &p.url)
    }
    pub fn studio_review(&self, tab: u64) -> Option<&Url> {
        let review = self.pending.as_ref()?;
        (review.source == tab && !review.sensitive_search && review.destination() == Some(&review.url))
            .then_some(&review.url)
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
        let pending = self.pending.as_ref().filter(|p| p.source == t.id);
        let local = self.local_allowed(tabs);
        let destination = pending.and_then(|p| if local { Some(&p.url) } else { p.destination() });
        let handoff = pending.is_some_and(Review::outside) && !local && destination.is_some();
        let sign_in = pending.is_some_and(|p| super::project::sign_in(&p.url));
        let message = if sign_in && destination.is_none() {
            "The site before sign-in is unknown. Enter its address in your default browser."
        } else if pending.is_some() && destination.is_none() {
            "No safe public HTTPS address is available. Enter the site address in your default browser."
        } else if status.blocked {
            "Link or pop-up blocked. You can review the current site for your default browser."
        } else if let Some(reason) = status.failure {
            trouble(reason)
        } else {
            self.message
        };
        serde_json::json!({
            "current": project.map(|p| status.url.as_ref().filter(|_| p.live()).map_or_else(|| p.origin(), Url::to_string)).or_else(||(tabs.selected == Some(Page::Web)).then(|| t.url()).flatten().map(ToString::to_string)),
            "interactive": self.interactive_allowed(tabs),
            "reuse": self.can_resume(tabs),
            "newTab":self.link_review(),
            "serial":self.serial,
            "loading":self.task.is_some() || status.loading,
            "progress":status.progress,
            "blocked":status.blocked,
            "message":message,
            "review":destination.map(Url::as_str),
            "sensitiveSearch":pending.is_some_and(|p| p.sensitive_search),
            "local":local,
            "external":pending.is_some_and(Review::outside),
            "canHandoff":pending.is_some_and(|p|p.handoff.is_some()),
            "handoff":handoff,
            "signIn":sign_in,
            "shortened":handoff && pending.is_some_and(|p|Some(&p.url) != destination),
            "remembered":pending.is_some_and(|p|p.remembered),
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
                .is_some_and(|p| p.external && p.url.scheme() == "http" && super::project::Project::supported(&p.url))
    }

    fn review<V>(&mut self, intent: Intent, index: Option<usize>, source: &Tab<V>) {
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
        // A restored address isn't a visit in this session. Keep a direct
        // sign-in separate so it can't inherit that address even after loading.
        let new_tab =
            index.is_none() && source.document == 0 && source.url().is_some() && super::project::sign_in(&url);
        let handoff = if new_tab {
            None
        } else {
            super::project::handoff(&url, source)
        };
        self.pending = Some(Review {
            source: source.id,
            handoff,
            // Reload and history also arrive here as ordinary reads.
            sensitive_search: !external && super::address::search_needs_confirmation(&url),
            url,
            external,
            remembered: false,
            index,
            session: None,
            new_tab,
        });
    }

    // The first click from an internal review only requests a separate review.
    // Consume the exact displayed destination before invoking the system opener.
    fn take_handoff<V>(&mut self, id: u64, tabs: &Tabs<V>) -> Option<Url> {
        if self.stale(&Request::Confirm(id, true), tabs) {
            return None;
        }
        let pending = self.pending.as_mut()?;
        if !pending.outside() {
            pending.external = true;
            self.message = "";
            self.serial = self.serial.wrapping_add(1);
            return None;
        }
        let destination = pending.destination()?.clone();
        self.cancel();
        Some(destination)
    }

    fn finish_read<V>(
        &mut self,
        tabs: &mut Tabs<V>,
        id: u64,
        result: Result<String, &'static str>,
        view: impl FnOnce(String, u64, u64) -> super::Result<V>,
    ) -> bool {
        let source = tabs.readers.active();
        let Some(review) = self.pending.as_ref().filter(|r| r.source == source.id) else {
            return false;
        };
        let html = match result {
            Ok(html) => html,
            Err(error) => {
                self.message = error;
                return false;
            }
        };
        let markdown = (!source.private).then(|| reader::html_to_markdown(&review.url, &html));
        // A retry or a receipt can arrive during the fetch. Check now, before
        // binding the view's callbacks to the tab that will own the page.
        let separate = source.unconfirmed_article();
        let suspended = source.suspended;
        if separate {
            tabs.start(source.private);
        }
        let target = tabs.readers.active().id;
        let Ok(webview) = view(html, id, target) else {
            if separate {
                tabs.tab("select-tab", review.source);
                tabs.tab("close-tab", target);
                tabs.readers.active_mut().suspended = suspended;
                tabs.selected = None;
            }
            self.message = "Reading view could not start.";
            return false;
        };
        let Some(review) = self.pending.take() else {
            return false;
        };
        let tab = tabs.readers.active_mut();
        // A history position belongs only to the original tab.
        tab.commit(webview, id, review.url, if separate { None } else { review.index });
        tab.markdown = markdown;
        tabs.reveal();
        self.cancel();
        true
    }

    pub fn handle(
        &mut self,
        req: Request,
        tabs: &mut Tabs<WebView>,
        library: &mut Library,
        host: &super::Host,
        proxy: &EventLoopProxy<Action>,
        view: impl FnOnce(String, u64, u64) -> super::Result<WebView>,
    ) {
        match req {
            Request::ReviewSearch(id) => {
                if !self.stale(&Request::ReviewSearch(id), tabs) {
                    if let Some(p) = self.pending.as_mut() {
                        p.sensitive_search = false;
                        self.serial = self.serial.wrapping_add(1);
                        let url = p.url.clone();
                        if self.live {
                            self.go(url, None, tabs.readers.active());
                        }
                    }
                }
            }
            Request::Submit(input, engine) => {
                let intent = if self.live {
                    match super::address::browse(&input, &engine) {
                        Intent::Read(url) => return self.go(url, None, tabs.readers.active()),
                        other => other,
                    }
                } else {
                    super::address::submitted(&input, &engine)
                };
                let current = tabs.readers.active();
                // Only an explicit submit from a public engine tab may reuse its store.
                // Keep the original view alive until the user chooses the destination.
                let reuse = tabs.in_reader()
                    && current.project.as_ref().is_some_and(|p| p.live())
                    && matches!(intent, Intent::Read(_) | Intent::Search(_));
                if !tabs.in_reader() || (current.project.is_some() && !reuse) {
                    tabs.start(tabs.private());
                }
                // `browse` names a search only when its words look private.
                let asks = matches!(intent, Intent::Search(_)) && self.live;
                self.review(intent, None, tabs.readers.active());
                if let Some(review) = self.pending.as_mut().filter(|_| asks) {
                    review.sensitive_search = true;
                }
                if let Some(review) = self.pending.as_mut().filter(|_| reuse) {
                    review.session = Some(tabs.readers.active().id);
                }
            }
            #[cfg(feature = "project-preview")]
            Request::Link(_, _, url) => {
                self.cancel();
                self.next = Some(Next { url, beside: true });
            }
            Request::Follow(document, link) => {
                tabs.readers.focus_document(document);
                if let Some(url) = linked(&link) {
                    self.review(Intent::Read(url), None, tabs.readers.active())
                } else {
                    self.message = "This link is unavailable in reading view.";
                }
            }
            Request::External(_) => {
                let t = tabs.readers.active();
                let current = match &t.project {
                    Some(project) if project.live() => project.status().url,
                    Some(_) => None,
                    None => t.url().cloned(),
                };
                if let Some(url) = current {
                    self.review(Intent::External(url), None, t);
                } else {
                    self.message = "No safe address is available. Enter the site address in your default browser.";
                }
            }
            Request::Back | Request::Forward => {
                if !tabs.in_reader() {
                    return;
                }
                let t = tabs.readers.active_mut();
                let back = matches!(req, Request::Back);
                if let Some(project) = &t.project {
                    project.navigate(if back { Movement::Back } else { Movement::Forward });
                    return;
                }
                let target = if back { t.index.saturating_sub(1) } else { t.index + 1 };
                self.review_history(target, t);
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
                let member = tabs.membership(review.source);
                let id = tabs.readers.active().id;
                let Ok(project) = super::project::Project::open(host, &review.url, proxy.clone(), id, member) else {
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
            Request::Confirm(id, true) => {
                let Some(destination) = self.take_handoff(id, tabs) else {
                    return;
                };
                tabs.reveal();
                if tauri_plugin_opener::open_url(destination.as_str(), None::<&str>).is_err() {
                    self.message = "The default browser could not open this address.";
                }
            }
            Request::Confirm(id, false) => {
                if id != self.serial || self.task.is_some() {
                    return;
                }
                let Some(review) = self.pending.as_mut() else { return };
                if review.outside() {
                    return;
                }
                let url = review.url.clone();
                // Reader Mode owns a separate inert view, never the web session.
                if review.new_tab || tabs.readers.active().project.is_some() {
                    tabs.start(tabs.private());
                    review.source = tabs.readers.active().id;
                    review.handoff = super::project::handoff(&url, tabs.readers.active());
                    review.session = None;
                    review.new_tab = false;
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
                if !self.finish_read(tabs, id, result, view) {
                    return;
                }
                let t = tabs.readers.active_mut();
                if t.zoom != 100
                    && t.view
                        .as_ref()
                        .is_some_and(|v| v.zoom(f64::from(t.zoom) / 100.).is_err())
                {
                    t.zoom = 100;
                }
                if let Some(url) = t.url().filter(|_| !t.private) {
                    library.visit(url);
                }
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
        if self.reviewing() {
            tabs.show_controls();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_refused_bookmark_keeps_the_page_or_library_open() {
        let mut nav = Navigation::default();
        let mut tabs = Tabs::default();
        let mut library = Library::new(None);
        tabs.selected = Some(Page::Web);
        for open in [false, true] {
            tabs.library_open = open;
            let cmd = Command::Saved("bookmark".into());
            assert!(nav.controls(cmd, &mut tabs, &mut library).is_err());
            assert_eq!(tabs.selected, Some(Page::Web));
            assert_eq!(tabs.library_open, open);
            assert!(!nav.reviewing());
        }
    }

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
        assert!(parse("external").is_none());
        assert!(parse("external:https://example.org").is_none());
        assert!(matches!(parse("external:13"), Some(Request::External(13))));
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
        nav.review(classify("www.rust-lang.org", ""), None, tabs.readers.active());
        let id = nav.serial;
        nav.cancel();
        assert!(nav.stale(&Request::Finished(id, Ok("old".into())), &tabs));
        assert!(nav.stale(&Request::Confirm(id, true), &tabs));
        assert!(nav.stale(&Request::Browse(id), &tabs));
    }

    #[test]
    fn an_unloaded_pane_cannot_propose_a_link_after_rejoining_a_split() {
        let mut tabs = Tabs::default();
        let nav = Navigation::default();
        let url = Url::parse("https://example.org/help").unwrap();
        tabs.readers.active_mut().commit((), 5, url.clone(), None);
        tabs.start(false);
        tabs.readers.active_mut().commit((), 6, url, None);
        tabs.reveal();
        tabs.tab("suspend-tab", 1);
        assert!(tabs.readers.toggle_split());
        assert!(!tabs.readers.split_tab().unwrap().loaded());
        let link = "qh-reader://open/?url=https%3A%2F%2Fexample.org";
        assert!(nav.stale(&Request::Follow(5, link.into()), &tabs));
        assert!(!nav.stale(&Request::Follow(6, link.into()), &tabs));
    }

    #[test]
    fn a_reviewed_address_is_not_permission_to_keep_its_host_in_an_article() {
        let tabs = Tabs::<()>::default();
        let mut nav = Navigation::default();
        for input in [
            "https://123456.example.org/",
            "https://idp.example.org/",
            "https://example.org/?client_id=sample",
        ] {
            nav.review(classify(input, ""), None, tabs.readers.active());
            let url = nav.pending_url().unwrap();
            assert_eq!(url.as_str(), input);
            let markdown = reader::html_to_markdown(url, "<main><p>Body</p></main>");
            assert_eq!(markdown, "# Reader article\n\nBody");
        }
    }

    #[test]
    fn only_one_approval_of_the_cleaned_review_can_reach_the_opener() {
        let tabs = Tabs::<()>::default();
        let mut nav = Navigation::default();
        for (path, expected) in [
            ("/guide", "https://example.org/guide"),
            ("/guide?topic=sample#section", "https://example.org/guide"),
            ("/invite/short", "https://example.org/"),
            ("/reset/ticket", "https://example.org/"),
            ("/%72eset/demo", "https://example.org/"),
            ("/4c7bf192ac58", "https://example.org/"),
        ] {
            let url = Url::parse(&format!("https://example.org{path}")).unwrap();
            nav.review(Intent::Read(url.clone()), None, tabs.readers.active());
            let first = nav.serial;
            assert_eq!(nav.snapshot(&tabs)["review"], url.as_str());
            assert!(nav.take_handoff(first, &tabs).is_none());
            assert!(nav.take_handoff(first, &tabs).is_none());
            let review = nav.snapshot(&tabs);
            assert_eq!(review["handoff"], true);
            assert_eq!(review["review"], expected);
            assert_eq!(review["shortened"], url.as_str() != expected);
            assert_eq!(
                nav.studio_review(tabs.readers.active().id),
                (url.as_str() == expected).then_some(&url)
            );
            let approval = nav.serial;
            assert_eq!(nav.take_handoff(approval, &tabs).unwrap().as_str(), review["review"]);
            assert!(nav.take_handoff(approval, &tabs).is_none());
        }
    }

    #[test]
    fn an_unavailable_handoff_never_falls_back_to_the_original_address() {
        let tabs = Tabs::<()>::default();
        let mut nav = Navigation::default();
        for input in [
            "http://example.org/",
            "https://localhost/",
            "https://example.org:8443/",
            "https://user:password@example.org/",
            "https://accounts.example.org/",
            "https://example.org/oauth2/authorize?redirect_uri=https://other.example.org/",
        ] {
            nav.review(
                Intent::External(Url::parse(input).unwrap()),
                None,
                tabs.readers.active(),
            );
            let snapshot = nav.snapshot(&tabs);
            assert!(snapshot["review"].is_null(), "{input}");
            assert_ne!(snapshot["message"], "");
            assert_eq!(snapshot["canHandoff"], false);
            assert!(nav.take_handoff(nav.serial, &tabs).is_none());
        }
    }

    #[test]
    fn going_back_to_sign_in_never_offers_a_later_site() {
        for previous in [None, Some("https://first.example.org/guide?topic=trees")] {
            let mut tabs = Tabs::default();
            let mut nav = Navigation::default();
            let tab = tabs.readers.active_mut();
            if let Some(site) = previous {
                tab.commit((), 1, Url::parse(site).unwrap(), None);
            }
            let sign_in = Url::parse("https://accounts.example.org/signin").unwrap();
            tab.commit((), 2, sign_in, None);
            let target = tab.index;
            let later = Url::parse("https://later.example.org/home").unwrap();
            tab.commit((), 3, later.clone(), None);
            nav.review_history(target, tab);
            let first = nav.serial;
            assert!(nav.take_handoff(first, &tabs).is_none());
            let expected = previous.map(|_| "https://first.example.org/");
            assert_eq!(nav.snapshot(&tabs)["review"].as_str(), expected);
            assert!(nav.take_handoff(first, &tabs).is_none());
            let approval = nav.serial;
            assert_eq!(nav.take_handoff(approval, &tabs).as_ref().map(Url::as_str), expected);
            assert!(nav.take_handoff(approval, &tabs).is_none());
            assert_eq!(tabs.readers.active().url(), Some(&later));
        }
    }

    #[test]
    fn a_restored_address_is_not_a_visit_before_sign_in() {
        let mut tabs = Tabs::<()>::default();
        let mut nav = Navigation::default();
        let site = tabs
            .restore_session(crate::browser::session::SavedSession {
                tabs: vec![crate::browser::session::SavedTab {
                    url: "https://first.example.org/help".into(),
                    title: "first.example.org".into(),
                    pinned: false,
                    suspended: true,
                }],
                active: 0,
                split: None,
            })
            .unwrap();
        nav.revisit(site.clone(), &mut tabs);
        nav.cancel();
        let sign_in = Url::parse("https://accounts.example.org/signin").unwrap();
        nav.review(Intent::Read(sign_in.clone()), None, tabs.readers.active());
        assert!(nav.link_review());
        nav.remember(true);
        assert!(nav.snapshot(&tabs)["review"].is_null());
        assert!(nav.take_handoff(nav.serial, &tabs).is_none());
        nav.cancel();
        assert_eq!(tabs.readers.active().url(), Some(&site));
        tabs.readers.active_mut().commit((), 4, site, Some(0));
        nav.review(Intent::External(sign_in), None, tabs.readers.active());
        assert_eq!(nav.snapshot(&tabs)["review"], "https://first.example.org/");
    }

    #[test]
    fn sign_in_uses_only_the_originating_panes_last_ordinary_site() {
        let mut tabs = Tabs::default();
        let mut nav = Navigation::default();
        let first = tabs.readers.active().id;
        let site = Url::parse("https://first.example.org/class?view=mine").unwrap();
        let provider = Url::parse("https://accounts.example.org/signin?next=elsewhere").unwrap();
        tabs.readers.active_mut().commit((), 1, site, None);
        tabs.readers.active_mut().commit((), 2, provider.clone(), None);
        tabs.start(false);
        let other = Url::parse("https://other.example.org/").unwrap();
        tabs.readers.active_mut().commit((), 3, other, None);
        tabs.reveal();
        assert!(tabs.readers.toggle_split());
        assert!(nav.stale(&Request::External(first), &tabs));
        tabs.readers.focus_document(2);
        assert!(!nav.stale(&Request::External(first), &tabs));
        nav.review(Intent::External(provider.clone()), None, tabs.readers.active());
        tabs.selected = None;
        let review = nav.snapshot(&tabs);
        assert_eq!(review["review"], "https://first.example.org/");
        assert_eq!(review["signIn"], true);
        assert_eq!(review["shortened"], true);
        assert!(!review.to_string().contains("elsewhere"));
        assert!(tabs.readers.swap_split());
        assert!(nav.take_handoff(nav.serial, &tabs).is_none());
        tabs.start(true);
        nav.review(Intent::External(provider), None, tabs.readers.active());
        assert!(nav.snapshot(&tabs)["review"].is_null());
        assert!(nav.take_handoff(nav.serial, &tabs).is_none());
    }

    #[test]
    fn approvals_cannot_move_a_browsing_session_to_another_tab() {
        let mut tabs = Tabs::<()>::default();
        let mut nav = Navigation::default();
        nav.review(classify("https://example.org/inbox", ""), None, tabs.readers.active());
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
        nav.review(classify("https://example.org/page", ""), None, tabs.readers.active());
        nav.pending.as_mut().unwrap().new_tab = true;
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
        nav.review(classify("127.0.0.1:8000/class", ""), None, tabs.readers.active());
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
            nav.review(classify(address, ""), None, tabs.readers.active());
            assert!(!nav.local_allowed(&tabs));
        }
    }
    #[test]
    fn normalized_and_revisited_searches_need_the_same_explicit_warning() {
        let mut nav = Navigation::default();
        let tabs = Tabs::<()>::default();
        let url = Url::parse("https://www.google.com/search?q=backup+codes").unwrap();
        for intent in [
            classify("https://WWW.GOOGLE.COM/search?q=backup+codes", ""),
            classify("www.google.com/search?q=backup+codes", ""),
            classify("https://www.google.com:443/search?q=backup+codes", ""),
            Intent::Read(url.clone()),
        ] {
            nav.review(intent, None, tabs.readers.active());
            assert_eq!(nav.snapshot(&tabs)["review"], url.as_str());
            assert!(nav.stale(&Request::Browse(nav.serial), &tabs));
            assert!(nav.stale(&Request::Confirm(nav.serial, false), &tabs));
            assert!(!nav.stale(&Request::ReviewSearch(nav.serial), &tabs));
        }
    }

    #[test]
    fn a_saved_preference_cannot_hide_the_search_under_review() {
        let mut nav = Navigation::default();
        let tabs = Tabs::<()>::default();
        let url = Url::parse("https://www.google.com/search?q=passcode+123456").unwrap();
        nav.review(Intent::Search(url.clone()), None, tabs.readers.active());
        nav.remember(true);
        let snapshot = nav.snapshot(&tabs);
        assert_eq!(snapshot["sensitiveSearch"], true);
        assert_eq!(snapshot["review"], url.as_str());
        assert_eq!(snapshot["external"], false);
        assert!(nav.take_handoff(nav.serial, &tabs).is_none());
    }
    #[test]
    fn remembered_site_reviews_serialize_their_reason_in_the_snapshot() {
        let mut nav = Navigation::default();
        let tabs = Tabs::<()>::default();
        assert_eq!(nav.snapshot(&tabs)["remembered"], false);
        nav.review(
            classify("https://mail.google.com/?view=sample", ""),
            None,
            tabs.readers.active(),
        );
        assert_eq!(nav.snapshot(&tabs)["remembered"], false);
        let old = nav.serial;
        nav.remember(true);
        let snapshot = nav.snapshot(&tabs);
        assert!(nav.take_handoff(old, &tabs).is_none());
        assert_eq!(snapshot["review"], "https://mail.google.com/");
        assert_eq!(snapshot["shortened"], true);
        assert_eq!(snapshot["external"], true);
        assert_eq!(snapshot["remembered"], true);
        nav.remember(false);
        assert_eq!(nav.snapshot(&tabs)["external"], false);
        nav.review(
            Intent::External(Url::parse("https://example.org/").unwrap()),
            None,
            tabs.readers.active(),
        );
        nav.remember(false);
        assert_eq!(nav.snapshot(&tabs)["external"], true);
        nav.cancel();
        assert_eq!(nav.snapshot(&tabs)["remembered"], false);
    }

    #[test]
    fn a_history_read_keeps_the_unconfirmed_article_in_its_own_tab() {
        use super::super::readers::{ArticleState, ArticleTransfer};
        for (target, state) in [(0, ArticleState::Retry), (2, ArticleState::Opened)] {
            let mut tabs = Tabs::default();
            let mut nav = Navigation::default();
            let tab = tabs.readers.active_mut();
            for (i, page) in [(5, "before"), (6, "current"), (7, "after")] {
                let url = Url::parse(&format!("https://example.org/{page}")).unwrap();
                tab.commit((i, tab.id), i, url, None);
            }
            tab.commit((8, tab.id), 8, tab.history[1].clone(), Some(1));
            tab.markdown = Some("Original".into());
            tab.transfer = Some(ArticleTransfer {
                id: "sent".into(),
                state,
            });
            let history = tab.history.clone();
            nav.review_history(target, tab);
            assert_eq!(tabs.readers.slots.len(), 1);
            let id = nav.serial;
            let result = Ok("<main>Replacement</main>".into());
            assert!(nav.finish_read(&mut tabs, id, result, |_, doc, tab| Ok((doc, tab))));
            assert_eq!(tabs.readers.slots.len(), 2);
            let original = &tabs.readers.slots[0];
            assert_eq!(original.document, 8);
            assert_eq!(original.markdown.as_deref(), Some("Original"));
            assert_eq!(original.transfer.as_ref().unwrap().id, "sent");
            assert_eq!(original.index, 1);
            assert_eq!(original.history, history);
            let active = tabs.readers.active();
            assert_eq!(active.view, Some((id, active.id)));
            assert_eq!(active.index, 0);
            assert_eq!(active.history, [history[target].clone()]);
            assert!(active.transfer.is_none());
            assert!(active.markdown.as_ref().unwrap().contains("Replacement"));
            assert!(nav.stale(&Request::Confirm(id, false), &tabs));
        }
    }

    #[test]
    fn a_wake_read_rechecks_the_transfer_after_failures_and_late_receipts() {
        use super::super::draft::Receipt;
        use super::super::readers::{ArticleState, ArticleTransfer};
        for (receipt, count) in [
            (Receipt::Opened, 2),
            (Receipt::Unconfirmed, 2),
            (Receipt::Durable, 1),
            (Receipt::Closed, 1),
        ] {
            let mut tabs = Tabs::default();
            let mut nav = Navigation::default();
            let tab = tabs.readers.active_mut();
            let url = Url::parse("https://example.org/current").unwrap();
            tab.commit((), 8, url.clone(), None);
            tab.markdown = Some("Original".into());
            tab.transfer = Some(ArticleTransfer {
                id: "sent".into(),
                state: ArticleState::Retry,
            });
            tab.unload();
            nav.revisit(url.clone(), &mut tabs);
            let id = nav.serial;
            assert!(!nav.finish_read(&mut tabs, id, Err("offline"), |_, _, _| unreachable!()));
            assert!(!nav.finish_read(&mut tabs, id, Ok(String::new()), |_, _, _| Err("view".into())));
            assert_eq!(tabs.readers.slots.len(), 1);
            assert_eq!(tabs.readers.active().document, 8);
            assert!(tabs.readers.active().suspended);
            assert_eq!(nav.studio_review(tabs.readers.active().id), Some(&url));
            // A retry can start while the approved read is in flight.
            tabs.send_article(1, 8, nav.studio_review(1)).unwrap();
            assert!(tabs.readers.active().article_deadline().is_some());
            assert_eq!(tabs.article_receipt("sent", 8, receipt), Some(1));
            assert!(nav.finish_read(&mut tabs, id, Ok("<main>New</main>".into()), |_, _, _| Ok(())));
            assert_eq!(tabs.readers.slots.len(), count);
            if count == 2 {
                let source = &tabs.readers.slots[0];
                assert_eq!(source.document, 8);
                assert_eq!(source.markdown.as_deref(), Some("Original"));
                assert!(source.view.is_none());
            }
            assert_eq!(tabs.readers.active().history, [url]);
        }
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
    fn an_address_opens_at_once_only_where_websites_open() {
        for live in [false, true] {
            let mut tabs = Tabs::<()>::default();
            let mut nav = Navigation::new(live);
            let url = Url::parse("https://example.org/login?state=sample#part").unwrap();
            nav.revisit(url.clone(), &mut tabs);
            assert_eq!(nav.next.as_ref().map(|next| &next.url), live.then_some(&url));
            assert_eq!(nav.pending_url(), (!live).then_some(&url));
        }
    }

    #[test]
    fn cancelled_reviews_have_no_remaining_authority() {
        let mut nav = Navigation::default();
        let tabs = Tabs::<()>::default();
        nav.review(classify("www.rust-lang.org", ""), None, tabs.readers.active());
        assert!(nav.pending.is_some());
        assert!(nav.task.is_none());
        let id = nav.serial;
        nav.cancel();
        assert_ne!(nav.serial, id);
        assert!(nav.pending.is_none());
    }
}
