//! Interactive session facade owning a UI-thread-bound `Box<dyn NativeSession>`.
//! Platform-specific engine logic lives behind `browser::backend`.
#[cfg(feature = "project-preview")]
use super::profiles;
use super::{
    address,
    backend::{self, NativeSession, SessionMode, SessionSpec},
    library,
    profile_id::Id,
    Action, Host,
};
#[cfg(feature = "project-preview")]
use std::rc::Rc;
use tao::event_loop::EventLoopProxy;
use tauri::Url;
use web_engine::Failure;

#[derive(Default)]
pub(super) struct Status {
    pub url: Option<Url>,
    pub loading: bool,
    pub back: bool,
    pub forward: bool,
    pub failure: Option<Failure>,
    /// The site that did not open. An older page can still be in view.
    pub missed: Option<String>,
    pub blocked: bool,
    pub title: String,
    /// From 0 to 1.
    pub progress: f64,
    pub playing: bool,
}

/// Whose sign-ins a website gets.
#[cfg(feature = "project-preview")]
pub(super) enum Membership {
    /// A profile that stays on this computer. Without a name it is the first one.
    Kept(Option<Id>),
    /// The session of the other private tabs, when there is one.
    Private(Option<Shared>),
}
#[cfg(not(feature = "project-preview"))]
pub(super) type Membership = ();

#[cfg(feature = "project-preview")]
pub(super) type Shared = Rc<profiles::Session>;

pub(super) enum Movement {
    Back,
    Forward,
    Reload,
    /// Without the cache.
    ReloadFresh,
    Stop,
    Print,
    /// Saves the page as a file, which then stands in the list of downloads.
    #[cfg(feature = "project-preview")]
    Export(web_engine::Export),
}

pub(super) struct Project {
    /// The site where a tab began. A pop-up has none: any page that knows it can fill it while it is empty.
    start: Option<Url>,
    session: Box<dyn NativeSession>,
    last_site: std::cell::RefCell<Option<Url>>,
    /// Where a tab goes that has not shown a page yet. It may never arrive.
    asked: std::cell::RefCell<Option<Url>>,
    #[cfg(feature = "project-preview")]
    profile: Option<Shared>,
}

// A sign-in endpoint isn't the site the person was visiting. Never take a
// return address from the provider, including one in its query or fragment.
pub(super) fn sign_in(url: &Url) -> bool {
    let marker = |word: &str| {
        matches!(
            word,
            "accounts"
                | "auth"
                | "auth0"
                | "authenticate"
                | "authentication"
                | "authorize"
                | "authorization"
                | "callback"
                | "identity"
                | "idp"
                | "login"
                | "logon"
                | "oauth"
                | "oauth2"
                | "oidc"
                | "openid"
                | "passkey"
                | "passkeys"
                | "saml"
                | "saml2"
                | "samlrequest"
                | "samlresponse"
                | "signin"
                | "sso"
                | "webauthn"
        ) || super::address::sign_in_credential(word)
    };
    let endpoint = |part: &str, route: bool| {
        let lower = part.to_ascii_lowercase().replace('-', "_");
        lower.split(|c: char| !c.is_ascii_alphanumeric()).any(marker)
            || lower.split('/').any(|part| matches!(part.trim(), "sign in" | "log in"))
            || lower.contains("access_token")
            || lower.contains("id_token")
            || lower.contains("refresh_token")
            || lower.contains("client_secret")
            || lower.contains("/passkey")
            || lower.contains("/webauthn")
            || ["sign_in", "log_in"].into_iter().any(|s| {
                // A page name such as blog-index can span the same letters.
                lower.match_indices(s).any(|(i, _)| {
                    !route
                        || (!lower[..i].ends_with(|c: char| c.is_ascii_alphanumeric())
                            && !lower[i + s.len()..].starts_with(|c: char| c.is_ascii_alphanumeric()))
                })
            })
    };
    let callback = |key: &str, value: &str| {
        endpoint(key, false)
            || match key.to_ascii_lowercase().replace(['-', '_'], "").as_str() {
                "clientid" | "redirecturi" | "responsetype" | "code" | "state" | "relaystate" => true,
                // A route can name the sign-in endpoint instead of the path.
                // Search words about signing in are not a sign-in transition.
                "action" | "mode" | "route" | "path" | "page" | "view" | "screen" | "controller" | "module"
                | "method" | "operation" | "op" | "do" | "task" | "command" | "cmd" | "flow" | "step" | "intent"
                | "prompt" | "type" | "next" | "target" | "redirect" | "redirectto" | "redirecturl" | "return"
                | "returnto" | "returnurl" | "continue" | "destination" => endpoint(value, true),
                _ => false,
            }
    };
    // Check escaped path markers and fragment parameters with the same URL
    // decoder as query keys. Never follow an embedded return address.
    let encoded = |part: &str| {
        let mut parsed = url.clone();
        parsed.set_query(Some(part));
        parsed
            .query_pairs()
            .any(|(key, value)| callback(&key, &value) || endpoint(&value, false))
    };
    // A bare topic in a public collection is not a security-key action.
    // Keep provider hosts, extra path steps and any supplied parameters out.
    let article = url.query().is_none()
        && url.fragment().is_none()
        && matches!(
            url.path().rsplit_once('/'),
            Some((
                "/articles" | "/blog" | "/guides" | "/papers" | "/topics",
                "passkey" | "passkeys" | "webauthn"
            ))
        )
        && address::allowed(url);
    url.domain().is_some_and(|host| endpoint(host, false))
        || (!article && endpoint(url.path(), false))
        || (url.path().contains('%') && encoded(url.path()))
        || url.fragment().is_some_and(|part| {
            endpoint(part, false) || encoded(part) || part.split_once('?').is_some_and(|(_, query)| encoded(query))
        })
        || url.query_pairs().any(|(key, value)| callback(&key, &value))
}

// Only a sign-in can be skipped. An ordinary page replaces the previous
// site even when its origin is unsafe and no handoff can be offered.
enum Visit {
    SignIn,
    Page(Option<Url>),
}

fn visit(url: &Url) -> Visit {
    let Ok(origin) = url.join("/") else {
        return Visit::Page(None);
    };
    if url.as_str().len() > 4096 || !address::allowed(&origin) {
        return Visit::Page(None);
    }
    // A provider host is itself a sign-in. A callback path or query on
    // another host must not let us skip an unsafe origin.
    if sign_in(&origin) {
        return Visit::SignIn;
    }
    let site = library::clean(&origin);
    if site.is_some() && sign_in(url) {
        return Visit::SignIn;
    }
    Visit::Page(site)
}

/// The start page of the site, when the page is no sign-in and the site may be kept.
pub(super) fn site(url: &Url) -> Option<Url> {
    match visit(url) {
        Visit::Page(site) => site,
        Visit::SignIn => None,
    }
}

/// The address that the usual browser may get. For a sign-in that is the last ordinary site of the tab, or nothing.
pub(super) fn handoff(url: &Url, source: &super::readers::Tab) -> Option<Url> {
    match visit(url) {
        Visit::Page(Some(origin)) => library::clean(url).or(Some(origin)),
        Visit::Page(None) => None,
        Visit::SignIn => source.project.as_ref()?.last_site.borrow().clone(),
    }
}

#[cfg(any(test, feature = "project-preview"))]
fn remember_site(last: &mut Option<Url>, status: &Status) {
    if status.failure.is_none() && !status.loading {
        match status.url.as_ref().map(visit) {
            Some(Visit::SignIn) => (),
            Some(Visit::Page(site)) => *last = site,
            None => *last = None,
        }
    }
}

// A new session of a local project proposes only a safe route from the committed document.
// Keep session-bearing queries, fragments and opaque paths in the source.
fn route(start: &Url, current: &Url) -> Option<Url> {
    // Removing the callback parameters first could make a return site look ordinary.
    if sign_in(current) || current.origin() != start.origin() {
        return None;
    }
    let mut address = current.clone();
    address.set_query(None);
    address.set_fragment(None);
    if address.path_segments()?.any(library::opaque) {
        address.set_path("/");
    }
    #[cfg(all(target_os = "linux", feature = "project-preview"))]
    if super::local_proxy::permitted(&address) {
        return Some(address);
    }
    None
}

impl Project {
    pub fn duplicate_url(&self) -> Option<Url> {
        route(self.start.as_ref()?, &self.status().url?)
    }

    pub fn browse(&self, url: &Url) -> bool {
        let goes = self.live() && self.session.navigate(url);
        // The page that opened a pop-up could stop this and stay there under the name of the new site.
        if goes && self.start.is_some() {
            self.asked.replace(Some(url.clone()));
        }
        goes
    }

    /// The website in view, or the one that was asked for while there never was one.
    pub fn url(&self) -> Option<Url> {
        let waiting = || self.asked.borrow().clone().filter(|_| !self.arrived());
        self.status().url.or_else(waiting)
    }

    pub fn arrived(&self) -> bool {
        self.session.arrived()
    }

    pub fn supported(url: &Url) -> bool {
        backend::active().probe(url).is_supported()
    }

    /// Why this computer cannot show websites. Nothing when it can.
    pub fn live_problem() -> Option<&'static str> {
        let url = Url::parse("https://example.org/").ok()?;
        backend::active().probe(&url).problem()
    }

    pub fn enable_writing(&self, enabled: bool) {
        self.session.set_writing_enabled(enabled);
    }

    pub fn downloading(&self) -> bool {
        self.session.downloading()
    }

    pub fn downloads(&self) -> serde_json::Value {
        self.session.downloads()
    }

    #[cfg(feature = "project-preview")]
    pub fn stop_downloads(&self) {
        self.session.stop_downloads();
    }

    #[cfg(feature = "project-preview")]
    pub fn change_download(&self, id: u64, step: super::download_item::Step) {
        self.session.change_download(id, step);
    }

    #[cfg(feature = "project-preview")]
    pub fn acknowledge_download(&self) {
        self.session.acknowledge_download();
    }

    #[cfg(feature = "project-preview")]
    pub fn find(&self, command: &str) {
        self.session.find(command);
    }

    #[cfg(feature = "project-preview")]
    pub fn changed(&self, status: &Status) -> bool {
        // Same-document navigation can leave a sign-in route without another load. A pop-up keeps the last site of its
        // opener until it has a page.
        if self.live() && self.arrived() {
            remember_site(&mut self.last_site.borrow_mut(), status);
        }
        self.session.changed()
    }

    #[cfg(feature = "project-preview")]
    pub fn focus_content(&self) {
        self.session.focus_content();
    }

    #[cfg(feature = "project-preview")]
    pub fn link_revision_current(&self, revision: u64) -> bool {
        self.session.link_revision_current(revision)
    }

    #[cfg(feature = "project-preview")]
    pub fn read_site_selection(&self, serial: u64, proxy: EventLoopProxy<Action>) {
        self.session.read_site_selection(serial, proxy);
    }

    #[cfg(feature = "project-preview")]
    pub fn finish_site_selection(&self, serial: u64, replacement: Option<String>, proxy: EventLoopProxy<Action>) {
        self.session.finish_site_selection(serial, replacement, proxy);
    }

    pub fn live(&self) -> bool {
        self.session.live()
    }

    /// Whether this page cannot hold anything that a person did.
    pub fn untouched(&self) -> bool {
        self.live() && self.session.untouched()
    }

    /// A page with a pending question or operation cannot be put to sleep even by hand.
    pub fn occupied(&self) -> bool {
        self.session.occupied()
    }

    /// Whether this is a website that is there as a whole.
    pub fn complete(&self) -> bool {
        let status = self.status();
        self.live() && self.arrived() && !status.loading && status.failure.is_none()
    }

    pub fn place(&self) -> Option<web_engine::Place> {
        self.session.place().filter(|_| self.live())
    }

    pub fn status(&self) -> Status {
        self.session.status()
    }

    pub fn navigate(&self, step: Movement) {
        self.session.move_history(step);
    }

    pub fn darken(&self, hosts: &[String]) {
        self.session.set_darkened(hosts);
    }

    pub fn mute(&self, muted: bool) {
        self.session.set_muted(muted);
    }

    pub fn muted(&self) -> bool {
        self.session.muted()
    }

    /// The name of the site in view. A page without an address never gets the name of another one.
    pub fn origin(&self) -> String {
        let began = || self.start.clone().filter(|_| !self.arrived());
        let url = self.url().or_else(began);
        url.map_or_else(|| "about:blank".into(), |url| url.origin().ascii_serialization())
    }

    /// The session that other private tabs can join.
    #[cfg(feature = "project-preview")]
    pub fn profile(&self) -> Option<Shared> {
        self.profile.clone()
    }

    /// The profile that keeps the sign-ins of this page.
    pub fn kept(&self) -> Option<Id> {
        #[cfg(feature = "project-preview")]
        if let Some(web_engine::Profile::Kept(id)) = self.profile.as_ref().map(|session| session.profile) {
            return Some(id);
        }
        None
    }

    /// The page as it is now, for Markdown Studio.
    pub fn source(&self, done: Box<dyn FnOnce(Option<String>)>) {
        self.session.source(done);
    }

    /// Answers every question of this page with no until it loads another one.
    #[cfg(feature = "project-preview")]
    pub fn quiet(&self) {
        self.session.quiet();
    }

    /// The tab of a pop-up. It belongs to the page that opened it, so both share their sign-ins.
    #[cfg(feature = "project-preview")]
    pub fn adopt(&self, view: u64) -> Option<Self> {
        Some(Self {
            start: None,
            session: backend::active().adopt(view)?,
            last_site: self.last_site.clone(),
            asked: Default::default(),
            profile: self.profile.clone(),
        })
    }

    #[cfg(feature = "project-preview")]
    pub fn close(&self) -> web_engine::Closing {
        self.session.close()
    }

    #[cfg(feature = "project-preview")]
    pub fn stay(&self) {
        self.session.stay();
    }

    #[cfg(feature = "project-preview")]
    pub fn answer(&self, question: u64, answer: web_engine::Answer) {
        self.session.answer(question, answer);
    }

    pub fn open(
        host: &Host,
        url: &Url,
        proxy: EventLoopProxy<Action>,
        id: u64,
        member: Membership,
        place: Option<web_engine::Place>,
    ) -> super::Result<Self> {
        #[cfg(not(feature = "project-preview"))]
        let _ = (id, place);
        let mode = if url.scheme() == "https" {
            SessionMode::PublicBrowse
        } else {
            SessionMode::LocalProject
        };
        #[cfg(not(feature = "project-preview"))]
        let _ = member;
        #[cfg(feature = "project-preview")]
        let profile = match mode {
            SessionMode::LocalProject => None,
            SessionMode::PublicBrowse => Some(host.join(member)?),
        };
        let spec = SessionSpec {
            #[cfg(feature = "project-preview")]
            tab_id: id,
            url: url.clone(),
            #[cfg(feature = "project-preview")]
            place,
            mode,
            #[cfg(feature = "project-preview")]
            profile: profile.clone(),
            #[cfg(feature = "project-preview")]
            data: host.data.clone(),
        };
        let session = backend::active().open(host, spec, proxy)?;
        Ok(Self {
            start: Some(url.join("/")?),
            session,
            last_site: Default::default(),
            asked: Some(url.clone()).into(),
            #[cfg(feature = "project-preview")]
            profile,
        })
    }

    /// A page for tests, which goes wherever it is told and never connects.
    #[cfg(test)]
    pub fn made_up(url: Url) -> Self {
        Self::pretend(url, fake::Pretend::default())
    }

    #[cfg(test)]
    pub fn pretend(url: Url, state: fake::Pretend) -> Self {
        let project = Self {
            start: Some(url.clone()),
            session: Box::new(fake::Page(url.clone().into(), state)),
            last_site: Default::default(),
            asked: Default::default(),
            #[cfg(feature = "project-preview")]
            profile: None,
        };
        project.visit(&url);
        project
    }

    #[cfg(test)]
    pub fn visit(&self, url: &Url) {
        self.session.navigate(url);
        remember_site(&mut self.last_site.borrow_mut(), &self.status());
    }

    pub fn show(&self, visible: bool) {
        self.session.show(visible);
    }

    #[cfg(not(target_os = "linux"))]
    pub fn set_bounds(&self, rect: wry::Rect) -> super::Result<()> {
        self.session.set_bounds(rect).map_err(Into::into)
    }

    #[cfg(target_os = "linux")]
    pub fn reorder_in(&self, container: &gtk::Box, position: i32) {
        self.session.reorder_in(container, position);
    }

    pub fn zoom(&self, level: f64) {
        self.session.set_zoom(level);
    }
}

#[cfg(test)]
pub(super) mod fake {
    use super::*;

    /// What a made-up page is doing.
    #[derive(Clone, Default)]
    pub struct Pretend {
        pub touched: bool,
        pub occupied: bool,
        pub loading: bool,
        pub failed: bool,
        pub playing: bool,
        pub downloading: bool,
        /// A finished file is in its list.
        pub listed: bool,
    }

    pub(super) struct Page(pub std::cell::RefCell<Url>, pub Pretend);

    impl NativeSession for Page {
        fn mode(&self) -> SessionMode {
            match self.0.borrow().scheme() {
                "https" => SessionMode::PublicBrowse,
                _ => SessionMode::LocalProject,
            }
        }
        fn status(&self) -> Status {
            Status {
                url: Some(self.0.borrow().clone()).filter(Url::has_host),
                title: "A page".into(),
                loading: self.1.loading,
                failure: self.1.failed.then_some(Failure::Other),
                playing: self.1.playing,
                ..Status::default()
            }
        }
        fn arrived(&self) -> bool {
            true
        }
        fn navigate(&self, url: &Url) -> bool {
            self.0.replace(url.clone());
            true
        }
        fn downloads(&self) -> serde_json::Value {
            let files: &[&str] = if self.1.listed { &["a file"] } else { &[] };
            serde_json::json!(files)
        }
        fn downloading(&self) -> bool {
            self.1.downloading
        }
        fn untouched(&self) -> bool {
            !self.1.touched
        }
        fn occupied(&self) -> bool {
            self.1.occupied
        }
        fn place(&self) -> Option<web_engine::Place> {
            Some(std::rc::Rc::new(self.0.borrow().clone()))
        }
        fn muted(&self) -> bool {
            false
        }
        fn move_history(&self, _step: Movement) {}
        fn show(&self, _visible: bool) {}
        #[cfg(not(target_os = "linux"))]
        fn set_bounds(&self, _rect: wry::Rect) -> Result<(), backend::BackendError> {
            Ok(())
        }
        fn set_zoom(&self, _level: f64) {}
        fn set_darkened(&self, _hosts: &[String]) {}
        fn set_muted(&self, _muted: bool) {}
        fn set_writing_enabled(&self, _enabled: bool) {}
        fn source(&self, done: Box<dyn FnOnce(Option<String>)>) {
            done(None);
        }
        #[cfg(feature = "project-preview")]
        fn quiet(&self) {}
        #[cfg(feature = "project-preview")]
        fn change_download(&self, _id: u64, _step: crate::browser::download_item::Step) {}
        #[cfg(feature = "project-preview")]
        fn stop_downloads(&self) {}
        #[cfg(feature = "project-preview")]
        fn acknowledge_download(&self) {}
        #[cfg(feature = "project-preview")]
        fn find(&self, _command: &str) {}
        #[cfg(feature = "project-preview")]
        fn changed(&self) -> bool {
            false
        }
        #[cfg(feature = "project-preview")]
        fn focus_content(&self) {}
        #[cfg(feature = "project-preview")]
        fn link_revision_current(&self, _revision: u64) -> bool {
            false
        }
        #[cfg(feature = "project-preview")]
        fn close(&self) -> web_engine::Closing {
            web_engine::Closing::Free
        }
        #[cfg(feature = "project-preview")]
        fn stay(&self) {}
        #[cfg(feature = "project-preview")]
        fn answer(&self, _question: u64, _answer: web_engine::Answer) {}
        #[cfg(feature = "project-preview")]
        fn read_site_selection(&self, _serial: u64, _proxy: EventLoopProxy<Action>) {}
        #[cfg(feature = "project-preview")]
        fn finish_site_selection(&self, _serial: u64, _text: Option<String>, _proxy: EventLoopProxy<Action>) {}
        #[cfg(target_os = "linux")]
        fn reorder_in(&self, _container: &gtk::Box, _position: i32) {}
    }
}

#[cfg(test)]
mod route_tests {
    use super::*;

    #[test]
    fn a_sign_in_cannot_supply_its_own_return_site() {
        let mut tabs = crate::browser::Tabs::<()>::default();
        tabs.start(true);
        let tab = tabs.readers.active_mut();
        for input in [
            "https://login.example.org/",
            "https://example.org/sign-in",
            "https://example.org/oidc/callback?code=sample",
            "https://example.org/start?redirect_uri=https://other.example.org/",
            "https://example.org/#access_token=sample",
            "https://example.org/%63allback",
            "https://example.org/#%73tate=sample",
            "https://example.org/?%69d_token=sample",
            "https://example.org/?RelayState=sample",
        ] {
            let url = Url::parse(input).unwrap();
            assert!(matches!(visit(&url), Visit::SignIn));
            assert!(handoff(&url, tab).is_none());
        }
        let previous = Url::parse("https://class.example.org/lesson?view=sample").unwrap();
        let provider = Url::parse("https://example.org/oauth2/authorize").unwrap();
        tab.visit(previous);
        tab.visit(provider.clone());
        tab.visit(Url::parse("https://later.example.org/").unwrap());
        assert_eq!(handoff(&provider, tab).unwrap().as_str(), "https://later.example.org/");
    }

    #[test]
    fn a_query_routed_sign_in_retains_only_the_previous_ordinary_site() {
        let portal = Url::parse("https://second.example.org/portal").unwrap();
        let first = Url::parse("https://first.example.org/guide").unwrap();
        let provider = Url::parse("https://accounts.example.org/").unwrap();
        for query in [
            "?action=login",
            "?lang=en&M%6Fde=SIGN%2Din",
            "?route=%2Foauth2%2Fauthorize",
            "?route=%2Fsign%20in",
            "?view=profile&view=LoG%49N",
            "?page=sign_in",
            "?screen=log+in",
            "?prompt=login",
            "?accessToken=sample",
            "?lang=en&%69dToken=sample",
            "?refreshToken=sample",
            "?clientSecret=sample",
            "?client_secret=sample",
            "?clientId=sample",
            "?redirectUri=sample",
            "?responseType=sample",
            "?returnTo=%2Flogin",
            "?redirectUrl=%2Fsign-in",
            "?route=%2Frefresh-token%2Fsample",
            "#accessToken=sample",
            "#/finish?code=sample",
            "/%69dToken/sample",
        ] {
            let url = portal.join(query).unwrap();
            assert!(library::clean(&url).is_none(), "{query}");
            for previous in [None, Some(first.clone())] {
                let mut tabs = crate::browser::Tabs::<()>::default();
                let tab = tabs.readers.active_mut();
                let mut last = previous.as_ref().map(|site| site.join("/").unwrap());
                let expected = last.clone();
                if let Some(site) = previous {
                    tab.visit(site);
                }
                tab.visit(url.clone());
                let status = Status {
                    url: Some(url.clone()),
                    ..Status::default()
                };
                remember_site(&mut last, &status);
                assert_eq!(handoff(&url, tab), expected, "{query}");
                assert_eq!(handoff(&provider, tab), expected, "{query}");
                assert_eq!(last, expected, "{query}");
            }
            let mut tabs = crate::browser::Tabs::<()>::default();
            tabs.readers.active_mut().visit(url);
            tabs.reveal();
            assert!(tabs.tab("duplicate-tab", 1).is_none(), "{query}");
        }
        let tabs = crate::browser::Tabs::<()>::default();
        for query in [
            "?q=login",
            "?action=search&query=sign-in",
            "?mode=search&term=oauth2",
            "?q=accessToken",
            "?returnTo=articles",
            "?view=validTokens",
            "?page=blog-index",
            "?view=design-introduction",
        ] {
            let search = portal.join(query).unwrap();
            assert_eq!(handoff(&search, tabs.readers.active()).as_ref(), Some(&portal));
        }
    }

    #[test]
    fn a_public_security_article_is_not_a_passkey_prompt() {
        let mut tabs = crate::browser::Tabs::<()>::default();
        let tab = tabs.readers.active_mut();
        let first = Url::parse("https://first.example.org/").unwrap();
        tab.visit(first.clone());
        for path in ["/articles/passkeys", "/blog/passkey", "/guides/webauthn"] {
            let article = Url::parse(&format!("https://news.example.org{path}")).unwrap();
            assert_eq!(handoff(&article, tab).as_ref(), Some(&article));
        }
        for input in [
            "https://news.example.org/settings/passkeys",
            "https://news.example.org/articles/passkeys/register",
            "https://news.example.org/articles/passkeys?action=login",
            "https://news.example.org/articles/passkeys#idToken=sample",
            "https://accounts.example.org/articles/passkeys",
        ] {
            let url = Url::parse(input).unwrap();
            assert!(library::clean(&url).is_none());
            assert_eq!(handoff(&url, tab).as_ref(), Some(&first));
        }
        let private = Url::parse("https://user:pass@news.example.org/articles/passkeys").unwrap();
        assert!(sign_in(&private));
        assert!(handoff(&private, tab).is_none());
    }

    #[test]
    fn reader_and_preview_stop_at_the_latest_site_even_when_the_page_cannot_be_saved() {
        let first = Url::parse("https://first.example.org/").unwrap();
        let provider = Url::parse("https://accounts.example.org/sign-in?next=elsewhere").unwrap();
        let callback = Url::parse("https://example.org/%63allback#state=sample").unwrap();
        for (input, expected) in [
            (
                "https://second.example.org/getting-started",
                Some("https://second.example.org/"),
            ),
            (
                "https://second.example.org/share/abc?view=mine#private",
                Some("https://second.example.org/"),
            ),
            ("https://123456.example.org/getting-started", None),
            ("https://123456.example.org/sign-in", None),
            ("https://token.example.org/", None),
            ("https://user:pass@example.org/", None),
            ("http://localhost:8089/", None),
        ] {
            let second = Url::parse(input).unwrap();
            assert!(library::clean(&second).is_none());
            let mut tabs = crate::browser::Tabs::<()>::default();
            let tab = tabs.readers.active_mut();
            let mut last = None;
            for url in [&first, &second, &provider, &callback] {
                tab.visit(url.clone());
                remember_site(
                    &mut last,
                    &Status {
                        url: Some(url.clone()),
                        ..Status::default()
                    },
                );
            }
            assert_eq!(handoff(&callback, tab).as_ref().map(Url::as_str), expected, "{input}");
            assert_eq!(last.as_ref().map(Url::as_str), expected, "{input}");
        }
    }

    #[test]
    fn a_page_without_an_address_gets_no_name_of_another_site() {
        let typed = Url::parse("https://bank.example.org/account").unwrap();
        let project = Project::made_up(typed.clone());
        project.asked.replace(Some(typed.clone()));
        assert_eq!(project.url(), Some(typed.clone()));
        project.visit(&Url::parse("about:blank").unwrap());
        assert_eq!(project.url(), None);
        assert_eq!(project.origin(), "about:blank");

        // Whoever opened a pop-up could stay in it under the name of the address that was typed there.
        let popup = Project {
            start: None,
            ..Project::made_up(typed.clone())
        };
        assert!(popup.browse(&typed));
        assert_eq!(*popup.asked.borrow(), None);
    }

    #[test]
    fn only_a_completed_preview_load_can_replace_the_site_before_sign_in() {
        let first = Url::parse("https://first.example.org/").unwrap();
        let mut last = Some(first.clone());
        let mut status = Status {
            url: Some(Url::parse("https://second.example.org/").unwrap()),
            loading: true,
            ..Status::default()
        };
        remember_site(&mut last, &status);
        assert_eq!(last.as_ref(), Some(&first));
        status.loading = false;
        status.failure = Some(Failure::NotFound);
        remember_site(&mut last, &status);
        assert_eq!(last.as_ref(), Some(&first));
        status.failure = None;
        for route in [
            "https://second.example.org/signin",
            "https://second.example.org/dashboard",
            "https://accounts.example.org/sign-in",
        ] {
            status.url = Some(Url::parse(route).unwrap());
            remember_site(&mut last, &status);
        }
        assert_eq!(last.as_ref().map(Url::as_str), Some("https://second.example.org/"));
        remember_site(&mut last, &Status::default());
        assert!(last.is_none());
    }

    #[test]
    fn new_sessions_use_the_committed_route_without_replaying_secrets() {
        let local = Url::parse("http://localhost:8089/class").unwrap();
        assert!(route(&local, &Url::parse("https://other.example.org/inbox").unwrap()).is_none());
        assert!(route(&local, &Url::parse("http://localhost:8090/").unwrap()).is_none());
        #[cfg(all(target_os = "linux", feature = "project-preview"))]
        {
            let next = local.join("/two?role=1#x").unwrap();
            assert_eq!(route(&local, &next).unwrap().as_str(), "http://localhost:8089/two");
            for callback in ["?client_id=sample", "#%73tate=sample", "/%63allback", "/login/short"] {
                assert!(route(&local, &local.join(callback).unwrap()).is_none(), "{callback}");
            }
            let token = local.join("/reset/ticket").unwrap();
            assert_eq!(route(&local, &token).unwrap().as_str(), "http://localhost:8089/");
        }
    }
}
