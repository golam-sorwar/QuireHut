//! Interactive session facade owning a UI-thread-bound `Box<dyn NativeSession>`.
//! Platform-specific engine logic lives behind `browser::backend`.
#[cfg(feature = "project-preview")]
use super::profiles;
use super::{
    backend::{self, NativeSession, SessionMode, SessionSpec},
    library, reader, Action, Host,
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
    pub blocked: bool,
    pub title: String,
    /// From 0 to 1.
    pub progress: f64,
    pub playing: bool,
}

/// Which sign-ins a website gets in a new tab.
#[derive(Default)]
pub(super) struct Membership {
    pub private: bool,
    /// The session of a tab beside it, which the new one joins.
    #[cfg(feature = "project-preview")]
    pub session: Option<Rc<profiles::Session>>,
}

pub(super) enum Movement {
    Back,
    Forward,
    Reload,
    Stop,
}

pub(super) struct Project {
    start: Url,
    session: Box<dyn NativeSession>,
    last_site: std::cell::RefCell<Option<Url>>,
    #[cfg(feature = "project-preview")]
    profile: Option<Rc<profiles::Session>>,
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
        && reader::allowed(url);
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
    if url.as_str().len() > 4096 || !reader::allowed(&origin) {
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

pub(super) fn handoff<V>(url: &Url, source: &super::readers::Tab<V>) -> Option<Url> {
    match visit(url) {
        Visit::Page(Some(origin)) => return library::clean(url).or(Some(origin)),
        Visit::Page(None) => return None,
        Visit::SignIn => (),
    }
    if let Some(project) = &source.project {
        return project.last_site.borrow().clone();
    }
    for previous in source.history.get(..=source.index)?.iter().rev() {
        if let Visit::Page(site) = visit(previous) {
            return site;
        }
    }
    None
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

// New sessions propose only a safe route from the committed document.
// Keep session-bearing queries, fragments and opaque paths in the source.
fn route(start: &Url, current: &Url) -> Option<Url> {
    // Removing the callback parameters first could make a return site look ordinary.
    if sign_in(current) {
        return None;
    }
    let mut address = current.clone();
    address.set_query(None);
    address.set_fragment(None);
    if address.path_segments()?.any(library::opaque) {
        address.set_path("/");
    }
    if start.scheme() == "https" {
        return library::clean(&address);
    }
    #[cfg(feature = "project-preview")]
    if address.origin() == start.origin() && super::local_proxy::permitted(&address) {
        return Some(address);
    }
    None
}

impl Project {
    pub fn duplicate_url(&self) -> Option<Url> {
        route(&self.start, &self.status().url?)
    }

    pub fn browse(&self, url: &Url) -> bool {
        if !self.live() || !reader::allowed(url) {
            return false;
        }
        self.session.navigate(url)
    }

    pub fn supported(url: &Url) -> bool {
        backend::active().probe(url).is_supported()
    }

    /// Whether this system can show websites at all.
    pub fn live_possible() -> bool {
        Url::parse("https://example.org/").is_ok_and(|url| Self::supported(&url))
    }

    pub fn enable_writing(&self, enabled: bool) {
        self.session.set_writing_enabled(enabled);
    }

    pub fn downloading(&self) -> bool {
        self.session.downloading()
    }

    pub fn download(&self) -> serde_json::Value {
        self.session.download_snapshot()
    }

    #[cfg(feature = "project-preview")]
    pub fn cancel_download(&self, id: u64) {
        self.session.cancel_download(id);
    }

    #[cfg(feature = "project-preview")]
    pub fn dismiss_download(&self, id: u64) {
        self.session.dismiss_download(id);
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
        // Same-document navigation can leave a sign-in route without another load.
        if self.live() {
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

    pub fn origin(&self) -> String {
        self.session.origin()
    }

    #[cfg(feature = "project-preview")]
    pub fn profile(&self) -> Option<Rc<profiles::Session>> {
        self.profile.clone()
    }

    /// The tab of a pop-up. It belongs to the page that opened it, so both share their sign-ins.
    #[cfg(feature = "project-preview")]
    pub fn adopt(&self, view: u64) -> Option<Self> {
        Some(Self {
            start: self.start.clone(),
            session: backend::active().adopt(view)?,
            last_site: Default::default(),
            profile: self.profile.clone(),
        })
    }

    #[cfg(feature = "project-preview")]
    pub fn close(&self) -> bool {
        self.session.close()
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
    ) -> super::Result<Self> {
        // Only the Linux preview backend tags its native session with the tab id.
        #[cfg(not(all(target_os = "linux", feature = "project-preview")))]
        let _ = id;
        let mode = if url.scheme() == "https" {
            SessionMode::PublicBrowse
        } else {
            SessionMode::LocalProject
        };
        #[cfg(not(feature = "project-preview"))]
        let _ = member.private;
        #[cfg(feature = "project-preview")]
        let profile = match mode {
            SessionMode::LocalProject => None,
            SessionMode::PublicBrowse => Some(match member.session {
                Some(session) => session,
                None => host.join(member.private)?,
            }),
        };
        let spec = SessionSpec {
            #[cfg(all(target_os = "linux", feature = "project-preview"))]
            tab_id: id,
            url: url.clone(),
            mode,
            #[cfg(feature = "project-preview")]
            profile: profile.clone(),
            #[cfg(feature = "project-preview")]
            data: host.data.clone(),
        };
        let session = backend::active().open(host, spec, proxy)?;
        Ok(Self {
            start: url.join("/")?,
            session,
            last_site: Default::default(),
            #[cfg(feature = "project-preview")]
            profile,
        })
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
mod route_tests {
    use super::*;

    #[test]
    fn a_sign_in_cannot_supply_its_own_return_site() {
        let mut tabs = crate::browser::Tabs::default();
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
        tab.commit((), 1, previous, None);
        tab.commit((), 2, provider.clone(), None);
        tab.commit((), 3, Url::parse("https://later.example.org/").unwrap(), None);
        tab.index = 1;
        assert_eq!(handoff(&provider, tab).unwrap().as_str(), "https://class.example.org/");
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
                let mut tabs = crate::browser::Tabs::default();
                let tab = tabs.readers.active_mut();
                let mut last = previous.as_ref().map(|site| site.join("/").unwrap());
                let expected = last.clone();
                if let Some(site) = previous {
                    tab.commit((), 1, site, None);
                }
                tab.commit((), 2, url.clone(), None);
                let status = Status {
                    url: Some(url.clone()),
                    ..Status::default()
                };
                remember_site(&mut last, &status);
                assert_eq!(handoff(&url, tab), expected, "{query}");
                assert_eq!(handoff(&provider, tab), expected, "{query}");
                assert_eq!(last, expected, "{query}");
            }
            assert!(route(&first, &url).is_none(), "{query}");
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
        let mut tabs = crate::browser::Tabs::default();
        let tab = tabs.readers.active_mut();
        let first = Url::parse("https://first.example.org/").unwrap();
        tab.commit((), 1, first.clone(), None);
        for path in ["/articles/passkeys", "/blog/passkey", "/guides/webauthn"] {
            let article = Url::parse(&format!("https://news.example.org{path}")).unwrap();
            assert_eq!(handoff(&article, tab).as_ref(), Some(&article));
            assert!(super::super::site_prefs::handoff_reason(&article).is_none());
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
            assert!(super::super::site_prefs::handoff_reason(&url).is_some());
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
            let mut tabs = crate::browser::Tabs::default();
            let tab = tabs.readers.active_mut();
            let mut last = None;
            for url in [&first, &second, &provider, &callback] {
                tab.commit((), 1, url.clone(), None);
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
        let start = Url::parse("https://example.org/first").unwrap();
        let now = Url::parse("https://other.example.org/inbox?view=mine#message").unwrap();
        assert_eq!(route(&start, &now).unwrap().as_str(), "https://other.example.org/inbox");
        for callback in ["?client_id=sample", "#%73tate=sample", "/%63allback", "/login/short"] {
            assert!(route(&start, &now.join(callback).unwrap()).is_none(), "{callback}");
        }
        let token = now.join("/reset/ticket").unwrap();
        assert_eq!(route(&start, &token).unwrap().as_str(), "https://other.example.org/");
        let local = Url::parse("http://localhost:8089/class").unwrap();
        assert!(route(&start, &local).is_none());
        assert!(route(&local, &now).is_none());
        assert!(route(&local, &Url::parse("http://localhost:8090/").unwrap()).is_none());
        #[cfg(feature = "project-preview")]
        {
            let next = local.join("/two?role=1#x").unwrap();
            assert_eq!(route(&local, &next).unwrap().as_str(), "http://localhost:8089/two");
        }
    }
}
