//! Where the tab in front goes. Only the controls and the links that a person opens start something here.
use super::{
    address::Intent,
    library::Library,
    project::{Movement, Project},
    readers::{Command, Tab},
    Action, Page, Tabs,
};
use tao::event_loop::EventLoopProxy;
use tauri::Url;
use web_engine::Failure;
use wry::WebView;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Current,
    Background,
    Split,
}

pub enum Request {
    Submit(String, String),
    #[cfg(feature = "project-preview")]
    Link(u64, u64, Url, Target),
    ReviewSearch(u64),
    Outside(u64),
    Local(u64),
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
                "local" => Some(Request::Local(body.parse().ok()?)),
                "visit" => {
                    let (engine, query) = body.split_once(':')?;
                    Some(Request::Submit(query.into(), engine.into()))
                }
                "outside" => Some(Request::Outside(body.parse().ok()?)),
                _ => None,
            }
        }
    }
}

/// The Browser itself turned the address down. Nothing went wrong on the way.
pub(super) fn refused(reason: Failure) -> bool {
    matches!(reason, Failure::OwnNetwork | Failure::Numbers | Failure::Unsupported)
}

/// Why a page did not load and what the person can do.
fn trouble(reason: Failure) -> &'static str {
    match reason {
        Failure::Offline => "You seem to be offline. Check your connection and reload.",
        Failure::NotFound => "No site has this name. Check the address for typing mistakes.",
        Failure::Certificate => "This site can’t prove who it is, because its certificate is not valid.",
        Failure::OwnNetwork => "This address leads to your own computer or network, which websites here can’t reach.",
        Failure::Numbers => "Addresses made of numbers don’t open here. Use the name of the site.",
        Failure::Unsupported => "This kind of address doesn’t open here.",
        Failure::NoSecureConnection => "This site has no secure connection.",
        Failure::TooManyRedirects => "This site keeps sending the page on. Try again later.",
        Failure::Stopped => "This page stopped working. Reload it to continue.",
        Failure::Other => "The page couldn’t load. Check the address or try again later.",
    }
}

struct Review {
    source: u64,
    url: Url,
    target: Target,
    handoff: Option<Url>,
    sensitive_search: bool,
    external: bool,
    remembered: bool,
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
    target: Target,
}

#[derive(Default)]
pub struct Navigation {
    /// Whether websites open here. Otherwise an address offers the usual browser.
    live: bool,
    next: Option<Next>,
    serial: u64,
    pending: Option<Review>,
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
            Request::ReviewSearch(id) | Request::Outside(id) | Request::Local(id) => {
                let asks = matches!(req, Request::ReviewSearch(_));
                let shown = self
                    .pending
                    .as_ref()
                    .is_some_and(|p| p.source == tabs.readers.active().id && p.sensitive_search == asks);
                *id != self.serial
                    || !shown
                    || tabs.selected.is_some()
                    || tabs.dialog
                    || tabs.resources
                    || tabs.library_open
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
            Request::Link(id, revision, _, target) => {
                !tabs.in_view(*id)
                    || tabs.dialog
                    || (*target != Target::Split && *id != tabs.readers.active().id)
                    || self.reviewing()
                    || !tabs
                        .readers
                        .slots
                        .iter()
                        .find(|t| t.id == *id)
                        .and_then(|t| t.project.as_ref())
                        .is_some_and(|p| p.link_revision_current(*revision))
            }
            _ => false,
        }
    }

    pub fn reload(&mut self, tabs: &mut Tabs<WebView>) {
        let tab = tabs.readers.active();
        if let Some(project) = &tab.project {
            project.navigate(Movement::Reload);
        } else if let Some(url) = tab.url() {
            self.revisit(url, tabs);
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
            Command::Reopen(number) => tabs.reopen(number),
            Command::MuteAll => {
                tabs.readers.mute_all();
                None
            }
            Command::Choice(choice) => {
                tabs.choose(&choice);
                None
            }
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
                if t.loaded() {
                    t.set_zoom(zoom);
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
            Command::RestoreSession | Command::DismissSession | Command::Group(_) => None,
            _ if tabs.readers.active().private || tabs.readers.active().local_project() => return Ok(()),
            Command::Library => {
                tabs.resources = false;
                tabs.library_open = !tabs.library_open;
                None
            }
            Command::Saved(key) => {
                let current = tabs.readers.active().url().filter(|_| tabs.selected == Some(Page::Web));
                let destination = library.handle(&key, current.as_ref())?;
                if key == "clear-history" {
                    tabs.readers.forget();
                }
                destination
            }
        };
        if let Some(url) = url {
            self.revisit(url, tabs);
        }
        Ok(())
    }

    /// Opens an address that is already known, such as a bookmark or a tab that was asleep.
    pub fn revisit<V>(&mut self, url: Url, tabs: &mut Tabs<V>) {
        if !tabs.in_reader() || tabs.readers.active().loaded() {
            tabs.start(false);
        }
        if url.scheme() == "http" {
            self.review(Intent::External(url), tabs.readers.active());
        } else {
            self.go(url, tabs.readers.active(), Target::Current);
        }
        tabs.show_controls();
    }
    fn go(&mut self, url: Url, source: &Tab, target: Target) {
        if self.live {
            self.cancel();
            self.next = Some(Next { url, target });
        } else {
            self.review(Intent::External(url), source);
        }
    }

    #[cfg(any(test, feature = "project-preview"))]
    fn link<V>(&mut self, id: u64, url: Url, target: Target, tabs: &mut Tabs<V>) {
        // A native menu can be opened in the other pane without selecting it first.
        if id != tabs.readers.active().id {
            tabs.tab("select-tab", id);
        }
        self.go(url, tabs.readers.active(), target);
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
        match self.route(tabs, elsewhere, |tabs, url| open(tabs, host, url, proxy)) {
            Ok(focus) => focus,
            Err(_) => {
                self.message = "Websites can’t open here because the system web engine or its protection is missing.";
                // The profile says what is wrong with it. The words of an engine are not for people.
                #[cfg(feature = "project-preview")]
                if let Err(problem) = host.join(tabs.membership()) {
                    self.message = problem;
                }
                tabs.show_controls();
                false
            }
        }
    }

    fn route<V>(
        &mut self,
        tabs: &mut Tabs<V>,
        elsewhere: impl FnOnce(&Url) -> bool,
        open: impl FnOnce(&mut Tabs<V>, &Url) -> super::Result<()>,
    ) -> super::Result<bool> {
        let Some(Next { url, target }) = self.next.take() else {
            return Ok(false);
        };
        if elsewhere(&url) {
            self.review(Intent::Open(url), tabs.readers.active());
            if let Some(review) = &mut self.pending {
                review.target = target;
                review.remembered = true;
                // Whoever gets here has already agreed to send these words.
                review.sensitive_search = false;
            }
            tabs.show_controls();
            return Ok(false);
        }
        if target == Target::Current && tabs.readers.active().project.as_ref().is_some_and(|p| p.browse(&url)) {
            tabs.reveal();
            return Ok(true);
        }
        let source = tabs.readers.active().id;
        if target != Target::Current || tabs.readers.active().loaded() {
            tabs.start(tabs.private());
        }
        let id = tabs.readers.active().id;
        if let Err(error) = open(tabs, &url) {
            if target == Target::Split {
                tabs.tab("select-tab", source);
                tabs.tab("close-tab", id);
            }
            return Err(error);
        }
        if target == Target::Split {
            tabs.readers.beside(source, id);
        } else if target == Target::Background {
            tabs.tab("select-tab", source);
        }
        tabs.reveal();
        Ok(target == Target::Current)
    }

    /// Wakes the other half of a split view. The tab in front stays in front. Without a page there is no split view.
    pub fn open_beside(
        &self,
        tabs: &mut Tabs<WebView>,
        host: &super::Host,
        proxy: &EventLoopProxy<Action>,
        elsewhere: impl FnOnce(&Url) -> bool,
    ) {
        let front = tabs.readers.active();
        if !tabs.in_reader() || !front.loaded() {
            return;
        }
        let Some(other) = tabs.readers.split_tab().filter(|tab| !tab.loaded()) else {
            return;
        };
        let (front, other, url) = (front.id, other.id, other.url());
        if let Some(url) = url.filter(|url| self.live && !elsewhere(url)) {
            tabs.tab("select-tab", other);
            let opened = open(tabs, host, &url, proxy).is_ok();
            tabs.tab("select-tab", front);
            if opened {
                return;
            }
        }
        tabs.readers.close_split();
    }

    /// Applies the saved choice for the site under review. Taking the choice back opens the site here.
    pub fn remember(&mut self, always_external: bool, source: &Tab) {
        let Some(pending) = &mut self.pending else { return };
        if pending.source != source.id || pending.remembered == always_external {
            return;
        }
        pending.remembered = always_external;
        self.serial = self.serial.wrapping_add(1);
        if !pending.outside() && !pending.sensitive_search {
            let url = pending.url.clone();
            let target = pending.target;
            self.go(url, source, target);
        }
    }
    pub fn pending_url(&self) -> Option<&Url> {
        self.pending.as_ref().map(|p| &p.url)
    }
    pub fn reviewing(&self) -> bool {
        self.pending.is_some() || !self.message.is_empty()
    }
    pub fn cancel(&mut self) {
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
            "This address doesn’t open here. Type it into your default browser."
        } else if status.blocked {
            "Link or pop-up blocked. You can review the current site for your default browser."
        } else if let Some(reason) = status.failure {
            trouble(reason)
        } else {
            self.message
        };
        serde_json::json!({
            "current": project.map(|p| p.url().filter(|_| p.live()).map_or_else(|| p.origin(), |url| url.to_string())),
            "serial":self.serial,
            "loading":status.loading,
            "complete":project.is_some_and(|p| p.complete()),
            "progress":status.progress,
            "blocked":status.blocked || status.failure.is_some_and(refused),
            "message":message,
            // The page before stays in view when the next one fails.
            "older":project.is_some_and(|p| p.arrived()),
            "failed":status.failure.map(|_| status.missed.as_deref().unwrap_or_default()),
            "review":destination.map(Url::as_str),
            "sensitiveSearch":pending.is_some_and(|p| p.sensitive_search),
            "local":local,
            "external":pending.is_some_and(Review::outside),
            "canHandoff":pending.is_some_and(|p|p.handoff.is_some()),
            "handoff":handoff,
            "signIn":sign_in,
            "shortened":handoff && pending.is_some_and(|p|Some(&p.url) != destination),
            "remembered":pending.is_some_and(|p|p.remembered),
            // Words stay behind when the usual browser opens the search engine.
            "words":pending.filter(|_| handoff).and_then(|p|super::address::searched(&p.url)),
            "back":status.back, "forward":status.forward
        })
    }

    pub fn local_allowed<V>(&self, tabs: &Tabs<V>) -> bool {
        tabs.selected.is_none()
            && !tabs.private()
            && !tabs.resources
            && !tabs.library_open
            && self
                .pending
                .as_ref()
                .is_some_and(|p| p.external && p.url.scheme() == "http" && Project::supported(&p.url))
    }

    fn review(&mut self, intent: Intent, source: &Tab) {
        self.cancel();
        let external = matches!(intent, Intent::External(_));
        let url = match intent {
            Intent::Reject(message) => {
                self.message = message;
                return;
            }
            Intent::Open(url) | Intent::Search(url) | Intent::External(url) => url,
        };
        self.pending = Some(Review {
            source: source.id,
            target: Target::Current,
            handoff: super::project::handoff(&url, source),
            sensitive_search: !external && super::address::search_needs_confirmation(&url),
            url,
            external,
            remembered: false,
        });
    }

    // Consume the exact displayed destination before invoking the system opener.
    fn take_handoff<V>(&mut self, id: u64, tabs: &Tabs<V>) -> Option<Url> {
        if self.stale(&Request::Outside(id), tabs) {
            return None;
        }
        let pending = self.pending.as_ref().filter(|p| p.outside())?;
        let destination = pending.destination()?.clone();
        self.cancel();
        Some(destination)
    }

    pub fn handle(
        &mut self,
        req: Request,
        tabs: &mut Tabs<WebView>,
        host: &super::Host,
        proxy: &EventLoopProxy<Action>,
    ) {
        match req {
            Request::ReviewSearch(id) => {
                if !self.stale(&Request::ReviewSearch(id), tabs) {
                    if let Some(review) = self.pending.take() {
                        self.go(review.url, tabs.readers.active(), Target::Current);
                    }
                }
            }
            Request::Submit(input, engine) => {
                let intent = match super::address::browse(&input, &engine) {
                    Intent::Open(url) => {
                        self.go(url, tabs.readers.active(), Target::Current);
                        if self.reviewing() {
                            tabs.show_controls();
                        }
                        return;
                    }
                    other => other,
                };
                if !tabs.in_reader() || (tabs.readers.active().loaded() && !matches!(intent, Intent::Search(_))) {
                    tabs.start(tabs.private());
                }
                // `browse` names a search only when its words look private.
                let asks = matches!(intent, Intent::Search(_));
                self.review(intent, tabs.readers.active());
                if let Some(review) = &mut self.pending {
                    review.sensitive_search = asks;
                }
            }
            #[cfg(feature = "project-preview")]
            Request::Link(id, _, url, target) => self.link(id, url, target, tabs),
            Request::External(_) => {
                let tab = tabs.readers.active();
                if let Some(url) = tab.url() {
                    self.review(Intent::External(url), tab);
                } else {
                    self.message = "No safe address is available. Enter the site address in your default browser.";
                }
            }
            Request::Back | Request::Forward => {
                if !tabs.in_reader() {
                    return;
                }
                if let Some(project) = &tabs.readers.active().project {
                    project.navigate(if matches!(req, Request::Back) {
                        Movement::Back
                    } else {
                        Movement::Forward
                    });
                }
                return;
            }
            Request::Local(_) => {
                let url = self.pending_url().filter(|_| self.local_allowed(tabs)).cloned();
                let Some(url) = url else { return };
                if tabs.readers.active().loaded() || tabs.readers.active().url().is_some() {
                    tabs.start(tabs.private());
                }
                if open(tabs, host, &url, proxy).is_err() {
                    self.message = "This project needs a sandboxed system web engine. Try your default browser.";
                    return;
                }
                self.cancel();
                tabs.reveal();
            }
            Request::Outside(id) => {
                let Some(destination) = self.take_handoff(id, tabs) else {
                    return;
                };
                tabs.reveal();
                if tauri_plugin_opener::open_url(destination.as_str(), None::<&str>).is_err() {
                    self.message = "The default browser could not open this address.";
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

/// Opens an address in the current tab, which has no page yet.
fn open(tabs: &mut Tabs<WebView>, host: &super::Host, url: &Url, proxy: &EventLoopProxy<Action>) -> super::Result<()> {
    let tab = tabs.readers.active();
    let (id, place) = (tab.id, tab.place_of(url));
    let project = Project::open(host, url, proxy.clone(), id, tabs.membership(), place)?;
    let tab = tabs.readers.active_mut();
    if tab.zoom != 100 {
        project.zoom(f64::from(tab.zoom) / 100.);
    }
    if tab.muted {
        project.mute(true);
    }
    tab.show(project);
    // A local project is never in a group.
    tabs.readers.tidy();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::address::classify;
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
            nav.review(Intent::External(url.clone()), tabs.readers.active());
            assert!(nav.take_handoff(nav.serial.wrapping_sub(1), &tabs).is_none());
            let review = nav.snapshot(&tabs);
            assert_eq!(review["handoff"], true);
            assert_eq!(review["review"], expected);
            assert_eq!(review["shortened"], url.as_str() != expected);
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
            nav.review(Intent::External(Url::parse(input).unwrap()), tabs.readers.active());
            let snapshot = nav.snapshot(&tabs);
            assert!(snapshot["review"].is_null(), "{input}");
            assert_ne!(snapshot["message"], "");
            assert_eq!(snapshot["canHandoff"], false);
            assert!(nav.take_handoff(nav.serial, &tabs).is_none());
        }
    }

    #[test]
    fn sign_in_uses_only_the_originating_panes_last_ordinary_site() {
        let mut tabs = Tabs::<()>::default();
        let mut nav = Navigation::default();
        let first = tabs.readers.active().id;
        let site = Url::parse("https://first.example.org/class?view=mine").unwrap();
        let provider = Url::parse("https://accounts.example.org/signin?next=elsewhere").unwrap();
        tabs.readers.active_mut().visit(site);
        tabs.readers.active_mut().visit(provider.clone());
        tabs.start(false);
        let other = Url::parse("https://other.example.org/").unwrap();
        tabs.readers.active_mut().visit(other);
        tabs.reveal();
        assert!(tabs.readers.toggle_split());
        assert!(nav.stale(&Request::External(first), &tabs));
        tabs.tab("select-tab", first);
        assert!(!nav.stale(&Request::External(first), &tabs));
        nav.review(Intent::External(provider.clone()), tabs.readers.active());
        tabs.selected = None;
        let review = nav.snapshot(&tabs);
        assert_eq!(review["review"], "https://first.example.org/");
        assert_eq!(review["signIn"], true);
        assert_eq!(review["shortened"], true);
        assert!(!review.to_string().contains("elsewhere"));
        assert!(tabs.readers.swap_split());
        assert!(nav.take_handoff(nav.serial, &tabs).is_none());
        tabs.start(true);
        nav.review(Intent::External(provider), tabs.readers.active());
        assert!(nav.snapshot(&tabs)["review"].is_null());
        assert!(nav.take_handoff(nav.serial, &tabs).is_none());
    }

    #[test]
    fn local_projects_need_a_live_nonprivate_review() {
        let mut nav = Navigation::default();
        let mut tabs = Tabs::<()>::default();
        nav.review(classify("127.0.0.1:8000/class", ""), tabs.readers.active());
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
            nav.review(classify(address, ""), tabs.readers.active());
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
            Intent::Open(url.clone()),
        ] {
            nav.review(intent, tabs.readers.active());
            assert_eq!(nav.snapshot(&tabs)["review"], url.as_str());
            assert!(nav.stale(&Request::Outside(nav.serial), &tabs));
            assert!(!nav.stale(&Request::ReviewSearch(nav.serial), &tabs));
        }
    }

    #[test]
    fn a_split_link_reviews_the_saved_choice_before_opening_a_page_in_the_source_profile() {
        let mut tabs = Tabs::<()>::default();
        let mut nav = Navigation::new(true);
        let source = Url::parse("https://first.example.org/class").unwrap();
        tabs.readers.active_mut().visit(source.clone());
        tabs.readers.active_mut().profile = Some([7; 16]);
        tabs.start(false);
        tabs.readers
            .active_mut()
            .visit(Url::parse("https://other.example.org/").unwrap());
        tabs.readers.active_mut().profile = Some([9; 16]);
        tabs.reveal();
        assert!(tabs.readers.toggle_split());
        let sides = |tabs: &Tabs<()>| tabs.readers.panes().map(|(left, right)| (left.id, right.id));
        let home = tempfile::tempdir().unwrap();
        let mut prefs = super::super::site_prefs::SitePrefs::new(Some(home.path().canonicalize().unwrap()));
        let link = Url::parse("https://example.org/signin?next=elsewhere").unwrap();
        prefs.set_always_external("example.org", true).unwrap();
        nav.link(1, link.clone(), Target::Split, &mut tabs);
        nav.route(
            &mut tabs,
            |url| prefs.is_always_external(url),
            |_, _| panic!("a remembered site must not load"),
        )
        .unwrap();
        assert_eq!(nav.snapshot(&tabs)["review"], "https://first.example.org/");
        assert_eq!(nav.snapshot(&tabs)["remembered"], true);
        assert_eq!((sides(&tabs), tabs.readers.slots.len()), (Some((2, 1)), 2));

        prefs.set_always_external("example.org", false).unwrap();
        nav.remember(prefs.is_always_external(&link), tabs.readers.active());
        nav.route(
            &mut tabs,
            |url| prefs.is_always_external(url),
            |tabs, url| {
                assert_eq!(tabs.readers.active().profile, Some([7; 16]));
                assert_eq!(url, &link);
                tabs.readers.active_mut().visit(url.clone());
                Ok(())
            },
        )
        .unwrap();
        assert_eq!((sides(&tabs), tabs.readers.slots.len()), (Some((1, 3)), 3));
        assert_eq!(tabs.readers.active().url(), Some(source));
        assert_eq!(tabs.readers.split_tab().unwrap().url(), Some(link));
    }

    #[test]
    fn a_saved_preference_cannot_hide_the_search_under_review() {
        let mut nav = Navigation::default();
        let tabs = Tabs::<()>::default();
        let url = Url::parse("https://www.google.com/search?q=passcode+123456").unwrap();
        nav.review(Intent::Search(url.clone()), tabs.readers.active());
        nav.remember(true, tabs.readers.active());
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
            tabs.readers.active(),
        );
        assert_eq!(nav.snapshot(&tabs)["remembered"], false);
        let old = nav.serial;
        nav.remember(true, tabs.readers.active());
        let snapshot = nav.snapshot(&tabs);
        assert!(nav.take_handoff(old, &tabs).is_none());
        assert_eq!(snapshot["review"], "https://mail.google.com/");
        assert_eq!(snapshot["shortened"], true);
        assert_eq!(snapshot["external"], true);
        assert_eq!(snapshot["remembered"], true);
        // Taking the choice back opens the site here.
        nav.live = true;
        nav.remember(false, tabs.readers.active());
        assert_eq!(
            nav.next.take().unwrap().url.as_str(),
            "https://mail.google.com/?view=sample"
        );
        assert_eq!(nav.snapshot(&tabs)["external"], false);
        nav.review(
            Intent::External(Url::parse("https://example.org/").unwrap()),
            tabs.readers.active(),
        );
        nav.remember(false, tabs.readers.active());
        assert_eq!(nav.snapshot(&tabs)["external"], true);
        nav.cancel();
        assert_eq!(nav.snapshot(&tabs)["remembered"], false);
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
        nav.review(classify("www.rust-lang.org", ""), tabs.readers.active());
        assert!(nav.pending.is_some());
        let id = nav.serial;
        nav.cancel();
        assert_ne!(nav.serial, id);
        assert!(nav.pending.is_none());
    }
}
