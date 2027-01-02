//! Commands from the trusted toolbar and the owning desktop process.
#[cfg(feature = "project-preview")]
use super::{
    download_item::Step,
    profile_id::{identifier, Id},
    profiles::Colour,
};
use super::{
    draft::Receipt,
    editor, navigation,
    project::Movement,
    readers, studio,
    window::{Panel, MAX_CHROME, MIN_CHROME, SIDE_MAX, SIDE_RAIL},
    Page, Request,
};
use std::io::{BufRead, Read};
use tao::event_loop::EventLoopProxy;

fn parse_chrome_height(s: &str) -> Option<u32> {
    let digits = s.strip_prefix("chrome-height:")?;
    if digits.is_empty() || digits.len() > 4 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(digits.parse::<u32>().ok()?.clamp(MIN_CHROME, MAX_CHROME))
}

/// The room at the left of the page that the tabs take, or none.
fn side(s: &str) -> Option<u32> {
    let width = s.strip_prefix("chrome-side:")?.parse().ok()?;
    (width == 0 || (SIDE_RAIL..=SIDE_MAX).contains(&width)).then_some(width)
}

/// How much of the window the left page of a split view gets, in percent.
fn ratio(s: &str) -> Option<u32> {
    let part = s.strip_prefix("split-ratio:")?.parse().ok()?;
    (25..=75).contains(&part).then_some(part)
}

fn panel(s: &str) -> Option<Panel> {
    let (kind, place) = s.strip_prefix("overlay-at:")?.split_once(':')?;
    let mut numbers = place
        .split(':')
        .map(|part| part.parse::<u32>().ok().filter(|n| *n <= 16384));
    let mut next = || numbers.next()?;
    let panel = Panel {
        x: next()?,
        y: next()?,
        width: next()?,
        height: next()?,
        dialog: match kind {
            "dialog" => true,
            "menu" => false,
            _ => return None,
        },
    };
    numbers.next().is_none().then_some(panel)
}

pub(super) enum Action {
    /// What a website view tells the Browser.
    #[cfg(feature = "project-preview")]
    Engine(web_engine::Event),
    /// The answer of the person to a question of a page: the tab, the question and the answer.
    #[cfg(feature = "project-preview")]
    Answer(u64, u64, web_engine::Answer),
    #[cfg(feature = "project-preview")]
    PageChanged(u64),
    #[cfg(all(target_os = "linux", feature = "project-preview"))]
    Fullscreen(u64, bool),
    #[cfg(feature = "project-preview")]
    DownloadChanged(u64),
    #[cfg(feature = "project-preview")]
    Transfer(u64, u64, Step),
    #[cfg(all(any(target_os = "linux", windows), feature = "project-preview"))]
    Shortcut(u64, String, bool),
    #[cfg(all(target_os = "linux", feature = "project-preview"))]
    Pane(u64),
    /// The person is asked whether this tab may close, or has decided to stay.
    #[cfg(all(target_os = "linux", feature = "project-preview"))]
    Parting(u64, bool),
    #[cfg(target_os = "macos")]
    Menu(&'static str, bool),
    #[cfg(feature = "project-preview")]
    Find(String),
    /// How often the words occur. Without a number the engine only knows that they do.
    #[cfg(feature = "project-preview")]
    Matches(u64, Option<u32>),
    Memory(Option<u64>),
    ResourceTick,
    Writing(editor::Event),
    Navigate(Request),
    Open(Page),
    Close(Page),
    Ready,
    Reader(readers::Command),
    Reload,
    /// For a website in front: print it, or load it without the cache.
    Move(Movement),
    /// This tab asks no more questions.
    #[cfg(feature = "project-preview")]
    Quiet(u64),
    #[cfg(feature = "project-preview")]
    NewIn(Id),
    #[cfg(feature = "project-preview")]
    AddProfile(String, Colour),
    #[cfg(feature = "project-preview")]
    SiteData(Id),
    #[cfg(feature = "project-preview")]
    SiteFound(Id, String, Option<String>),
    #[cfg(feature = "project-preview")]
    EraseProfile(Id, web_engine::Erase),
    #[cfg(feature = "project-preview")]
    Erased(Id, bool),
    Resources,
    Protect,
    Unload,
    Focus,
    ReturnToApp,
    Overlay(bool),
    /// Where the menu or dialog of the toolbar is while it lies over a page.
    Panel(Panel),
    FocusPage,
    Appearance((ff_broker::Theme, ff_broker::Motion)),
    AlwaysExternal(String, bool),
    ForgetDarken(String),
    ResetSitePrefs(String),
    ClearSitePrefs,
    ToggleDarken,
    /// The tab, its page, and whether Studio already has it and only comes to the front.
    SendPage(u64, u64, bool),
    PageText(u64, u64, studio::Text),
    SendDraft(u64, String),
    ShowDraft(u64),
    SaveDraft(u64, String),
    MatchDraft(u64, String),
    Acknowledge(u64),
    RecoveryOn,
    RecoveryOff(u64),
    Receipt(String, u64, Receipt),
    Prepare(u64),
    ReviewClose(u64),
    Commit(u64),
    CancelClose(u64),
    Disconnected,
    ChromeHeight(u32),
    ChromeSide(u32),
    SplitRatio(u32),
    Edited(Page, bool),
    AskingDraft(u64),
    KeepDraft(u64),
    DiscardDraft(u64, u64),
    Exit,
}

impl Action {
    /// A background page can navigate while the person is reading the question.
    pub fn sleep_target<V>(&self, tabs: &super::Tabs<V>) -> Option<(u64, tauri::Url)> {
        let Self::Reader(readers::Command::Tab("suspend-tab", id)) = self else {
            return None;
        };
        let tab = tabs.readers.slots.iter().find(|t| t.id == *id)?;
        if !tab.can_sleep(tabs.readers.active().id, tabs.readers.split) {
            return None;
        }
        Some((tab.document, tab.url()?))
    }
}

#[cfg(feature = "project-preview")]
fn profile(op: &str, body: &str) -> Option<Action> {
    #[derive(serde::Deserialize)]
    struct New {
        name: String,
        colour: Colour,
    }
    match op {
        "new-in-profile" => Some(Action::NewIn(identifier(body)?)),
        "site-data" => Some(Action::SiteData(identifier(body)?)),
        "erase-profile" if body.len() <= 1024 => {
            use web_engine::{Erase, EraseKind};
            let mut fields = body.split(':');
            let id = identifier(fields.next()?)?;
            let kind = match fields.next()? {
                "all" => EraseKind::All,
                "cookies" => EraseKind::Cookies,
                "cache" => EraseKind::Cache,
                _ => return None,
            };
            let hours = match fields.next()? {
                "hour" => Some(1),
                "day" => Some(24),
                "always" => None,
                _ => return None,
            };
            let site = match fields.next()? {
                "*" => None,
                host if hours.is_none() && kind == EraseKind::All => Some(web_engine::site_policy::site_record(
                    host,
                    std::iter::once(host.to_owned()),
                )?),
                _ => return None,
            };
            fields
                .next()
                .is_none()
                .then_some(Action::EraseProfile(id, Erase { site, hours, kind }))
        }
        "add-profile" if body.len() <= 1024 => {
            let New { name, colour } = serde_json::from_str(body).ok()?;
            Some(Action::AddProfile(name, colour))
        }
        "mute-questions" => Some(Action::Quiet(body.parse().ok()?)),
        _ => None,
    }
}

#[cfg(feature = "project-preview")]
fn answer(s: &str) -> Option<Action> {
    use web_engine::Answer;
    let mut parts = s.splitn(4, ':');
    let (tab, question) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    let answer = match (parts.next()?, parts.next()) {
        ("no", None) => Answer::No,
        ("yes", None) => Answer::Yes,
        ("text", Some(text)) => Answer::Text(text.into()),
        ("password", Some(pair)) => {
            let (user, password) = serde_json::from_str(pair).ok()?;
            Answer::Password { user, password }
        }
        _ => return None,
    };
    Some(Action::Answer(tab, question, answer))
}

pub(super) fn command(s: &str) -> Option<Action> {
    #[cfg(feature = "project-preview")]
    if let Some(reply) = s.strip_prefix("answer:") {
        return answer(reply);
    }
    #[cfg(feature = "project-preview")]
    if let Some((op, target)) = s.split_once(':') {
        let step = match op {
            "cancel-download" => Some(Step::Cancel),
            "dismiss-download" => Some(Step::Dismiss),
            "show-download" => Some(Step::Show),
            "open-download" => Some(Step::Open),
            _ => None,
        };
        if let Some(step) = step {
            let (tab, id) = target.split_once(':')?;
            return Some(Action::Transfer(tab.parse().ok()?, id.parse().ok()?, step));
        }
        if let Some(action) = profile(op, target) {
            return Some(action);
        }
    }
    Some(match s {
        #[cfg(feature = "project-preview")]
        "find-next" | "find-prev" | "find-close" => Action::Find(s.into()),
        #[cfg(feature = "project-preview")]
        _ if s.starts_with("find:")
            && (6..=4101).contains(&s.len())
            && s[5..].encode_utf16().count() <= 1024
            && !s.contains(char::is_control) =>
        {
            Action::Find(s.into())
        }
        "ready" => Action::Ready,
        "focus-page" => Action::FocusPage,
        "return-to-app" => Action::ReturnToApp,
        "overlay-open" => Action::Overlay(true),
        "overlay-close" => Action::Overlay(false),
        _ if s.starts_with("overlay-at:") => Action::Panel(panel(s)?),
        _ if s.starts_with("ack-draft:") => Action::Acknowledge(s.strip_prefix("ack-draft:")?.parse().ok()?),
        _ if s.starts_with("asking-draft:") => Action::AskingDraft(s.strip_prefix("asking-draft:")?.parse().ok()?),
        _ if s.starts_with("keep-draft:") => Action::KeepDraft(s.strip_prefix("keep-draft:")?.parse().ok()?),
        _ if s.starts_with("discard-draft:") => {
            let (prompt, revision) = s.strip_prefix("discard-draft:")?.split_once(':')?;
            Action::DiscardDraft(prompt.parse().ok()?, revision.parse().ok()?)
        }
        "reload" => Action::Reload,
        "reload-fresh" => Action::Move(Movement::ReloadFresh),
        "print" => Action::Move(Movement::Print),
        #[cfg(feature = "project-preview")]
        "save-pdf" => Action::Move(Movement::Export(web_engine::Export::Pdf)),
        #[cfg(feature = "project-preview")]
        "capture-view" => Action::Move(Movement::Export(web_engine::Export::View)),
        #[cfg(all(feature = "project-preview", target_os = "macos"))]
        "capture-page" => Action::Move(Movement::Export(web_engine::Export::Page)),
        "resources" => Action::Resources,
        "protect" if cfg!(feature = "browser-fixtures") => Action::Protect,
        "unload" if cfg!(feature = "browser-fixtures") => Action::Unload,
        "toggle-darken" => Action::ToggleDarken,
        "clear-site-prefs" => Action::ClearSitePrefs,
        _ if s.starts_with("chrome-side:") => Action::ChromeSide(side(s)?),
        _ if s.starts_with("split-ratio:") => Action::SplitRatio(ratio(s)?),
        _ if s.starts_with("chrome-height:") => Action::ChromeHeight(parse_chrome_height(s)?),
        "Admin" if cfg!(feature = "browser-fixtures") => Action::Open(Page::Admin),
        "Student" if cfg!(feature = "browser-fixtures") => Action::Open(Page::Student),
        "Guide" if cfg!(feature = "browser-fixtures") => Action::Open(Page::Guide),
        "close-Admin" if cfg!(feature = "browser-fixtures") => Action::Close(Page::Admin),
        "close-Student" if cfg!(feature = "browser-fixtures") => Action::Close(Page::Student),
        "close-Guide" if cfg!(feature = "browser-fixtures") => Action::Close(Page::Guide),
        _ => {
            if let Some(host) = s.strip_prefix("always-external-on:") {
                return Some(Action::AlwaysExternal(host.to_owned(), true));
            }
            if let Some(host) = s
                .strip_prefix("always-external-off:")
                .or_else(|| s.strip_prefix("forget-external:"))
            {
                return Some(Action::AlwaysExternal(host.to_owned(), false));
            }
            if let Some(host) = s.strip_prefix("forget-darken:") {
                return Some(Action::ForgetDarken(host.to_owned()));
            }
            if let Some(host) = s.strip_prefix("reset-site-prefs:") {
                return Some(Action::ResetSitePrefs(host.to_owned()));
            }
            if let Some(revision) = s.strip_prefix("show-draft:") {
                return Some(Action::ShowDraft(revision.parse().ok()?));
            }
            if let Some((op @ ("send-studio" | "show-studio"), source)) = s.split_once(':') {
                let (tab, document) = source.split_once(':')?;
                let show = op == "show-studio";
                return Some(Action::SendPage(tab.parse().ok()?, document.parse().ok()?, show));
            }
            if let Some((op @ ("save-draft" | "send-draft-studio" | "match-draft"), body)) = s.split_once(':') {
                let (revision, text) = body.split_once(':')?;
                let revision = revision.parse::<u64>().ok()?;
                if !(1..=9_007_199_254_740_991).contains(&revision) {
                    return None;
                }
                return Some(match op {
                    "save-draft" => Action::SaveDraft(revision, text.into()),
                    "send-draft-studio" => Action::SendDraft(revision, text.into()),
                    _ if text.len() == 32 && text.bytes().all(|b| b.is_ascii_hexdigit()) => {
                        Action::MatchDraft(revision, text.into())
                    }
                    _ => return None,
                });
            }
            return editor::command(s)
                .map(Action::Writing)
                .or_else(|| navigation::parse(s).map(Action::Navigate))
                .or_else(|| readers::parse(s).map(Action::Reader));
        }
    })
}

pub(super) fn listen(proxy: EventLoopProxy<Action>) -> std::io::Result<()> {
    std::thread::Builder::new().name("owner".into()).spawn(move || {
        let mut input = std::io::stdin().lock();
        let mut line = String::new();
        loop {
            line.clear();
            if !matches!(input.by_ref().take(128).read_line(&mut line), Ok(1..)) || !line.ends_with('\n') {
                let _ = proxy.send_event(Action::Disconnected);
                return;
            }
            let action = match line.as_str() {
                "close\n" => Action::Exit,
                "recovery-on\n" => Action::RecoveryOn,
                "focus\n" => Action::Focus,
                "writing-on\n" => Action::Writing(editor::Event::Enable(true, None)),
                "writing-off\n" => Action::Writing(editor::Event::Enable(false, None)),
                s if s.starts_with("appearance:") => {
                    let Ok(pair) = serde_json::from_str(&s["appearance:".len()..]) else {
                        continue;
                    };
                    Action::Appearance(pair)
                }
                _ => {
                    let Some((name, arg)) = line.trim_end().split_once(':') else {
                        continue;
                    };
                    if let Some((id, revision)) = arg.split_once(':') {
                        let Ok(revision) = revision.parse() else { continue };
                        if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
                            continue;
                        }
                        let outcome = match name {
                            "durable" => Receipt::Durable,
                            "opened" => Receipt::Opened,
                            "refused" => Receipt::Unconfirmed,
                            "closed" => Receipt::Closed,
                            _ => continue,
                        };
                        Action::Receipt(id.to_owned(), revision, outcome)
                    } else {
                        let Ok(id) = arg.parse() else { continue };
                        match name {
                            "recovery-off" => Action::RecoveryOff(id),
                            "writing-on" | "writing-off" => {
                                Action::Writing(editor::Event::Enable(name == "writing-on", Some(id)))
                            }
                            "prepare" => Action::Prepare(id),
                            "commit" => Action::Commit(id),
                            "cancel" => Action::CancelClose(id),
                            _ => continue,
                        }
                    }
                }
            };
            if proxy.send_event(action).is_err() {
                return;
            }
        }
    })?;
    Ok(())
}

#[cfg(test)]
mod slice3_command_tests {
    use super::*;

    #[test]
    fn permission_to_sleep_does_not_follow_a_tab_to_another_page() {
        let mut tabs = super::super::Tabs::<()>::default();
        tabs.readers
            .active_mut()
            .visit(tauri::Url::parse("https://example.org/").unwrap());
        tabs.start(false);
        let action = command("suspend-tab:1").unwrap();
        let first = action.sleep_target(&tabs).unwrap();
        tabs.readers.slots[0].visit(tauri::Url::parse("https://example.org/next").unwrap());
        let next = action.sleep_target(&tabs).unwrap();
        assert_ne!(first, next);
        tabs.readers.turn(1, true);
        assert_ne!(next, action.sleep_target(&tabs).unwrap());
    }

    #[test]
    fn draft_replies_identify_the_record_or_prompt_they_answer() {
        let id = "0123456789abcdef0123456789abcdef";
        assert!(
            matches!(command(&format!("match-draft:5:{id}")), Some(Action::MatchDraft(5, transfer)) if transfer == id)
        );
        assert!(matches!(command("asking-draft:12"), Some(Action::AskingDraft(12))));
        assert!(matches!(command("keep-draft:12"), Some(Action::KeepDraft(12))));
        assert!(matches!(
            command("discard-draft:12:5"),
            Some(Action::DiscardDraft(12, 5))
        ));
        for malformed in [
            "match-draft:5:bad",
            "keep-draft",
            "discard-draft",
            "discard-draft:12",
            "asking-draft:1:2",
        ] {
            assert!(command(malformed).is_none());
        }
    }

    #[test]
    fn parses_slice3_ipc_commands() {
        assert!(matches!(
            command("always-external-on:accounts.google.com"),
            Some(Action::AlwaysExternal(h, true)) if h == "accounts.google.com"
        ));
        assert!(matches!(
            command("always-external-off:accounts.google.com"),
            Some(Action::AlwaysExternal(h, false)) if h == "accounts.google.com"
        ));
        assert!(matches!(
            command("forget-external:mail.google.com"),
            Some(Action::AlwaysExternal(h, false)) if h == "mail.google.com"
        ));
        assert!(matches!(command("toggle-darken"), Some(Action::ToggleDarken)));
        assert!(command("send-studio").is_none());
        assert!(command("send-studio:7:stale").is_none());
        assert!(matches!(
            command("send-studio:7:19"),
            Some(Action::SendPage(7, 19, false))
        ));
        assert!(matches!(
            command("show-studio:7:19"),
            Some(Action::SendPage(7, 19, true))
        ));
        assert!(matches!(command("show-draft:3"), Some(Action::ShowDraft(3))));
        assert!(command("show-draft:3:changed").is_none());
        assert!(matches!(
            command("send-draft-studio:3:hello world"),
            Some(Action::SendDraft(3,t)) if t == "hello world"
        ));
        assert!(command("commit:1").is_none());
        assert!(command("prepare:1").is_none());
        assert!(command("save-draft:0:invalid").is_none());
        assert!(matches!(command("chrome-height:168"), Some(Action::ChromeHeight(168))));
        assert!(matches!(command("chrome-height:20"), Some(Action::ChromeHeight(28))));
        assert!(matches!(command("return-to-app"), Some(Action::ReturnToApp)));
        assert!(matches!(
            command("overlay-at:menu:10:80:294:400"),
            Some(Action::Panel(Panel {
                x: 10,
                y: 80,
                width: 294,
                height: 400,
                dialog: false
            }))
        ));
        for bad in [
            "overlay-at:menu:1:2:3",
            "overlay-at:menu:1:2:3:4:5",
            "overlay-at:other:1:2:3:4",
            "overlay-at:menu:1:2:3:99999",
        ] {
            assert!(command(bad).is_none(), "{bad}");
        }
        assert!(command("return-to-app:address").is_none());
        assert!(matches!(command("chrome-height:9999"), Some(Action::ChromeHeight(480))));
        for bad in [
            "chrome-height:",
            "chrome-height:-1",
            "chrome-height:12.5",
            "chrome-height:12345",
            "chrome-height:1e3",
        ] {
            assert!(command(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn parses_slice4_ipc_commands() {
        assert!(matches!(
            command("suspend-tab:4"),
            Some(Action::Reader(readers::Command::Tab("suspend-tab", 4)))
        ));
        assert!(matches!(
            command("wake-tab:4"),
            Some(Action::Reader(readers::Command::Tab("wake-tab", 4)))
        ));
        assert!(matches!(
            command("split-toggle"),
            Some(Action::Reader(readers::Command::SplitToggle))
        ));
        assert!(matches!(
            command("split-swap"),
            Some(Action::Reader(readers::Command::SplitSwap))
        ));
        assert!(matches!(
            command("split-close"),
            Some(Action::Reader(readers::Command::SplitClose))
        ));
        assert!(matches!(
            command("split-tab:2"),
            Some(Action::Reader(readers::Command::Tab("split-tab", 2)))
        ));
        assert!(matches!(
            command("restore-session"),
            Some(Action::Reader(readers::Command::RestoreSession))
        ));
        assert!(matches!(
            command("dismiss-session"),
            Some(Action::Reader(readers::Command::DismissSession))
        ));
        assert!(
            matches!(command("forget-darken:docs.example.org"), Some(Action::ForgetDarken(h)) if h == "docs.example.org")
        );
        assert!(
            matches!(command("reset-site-prefs:docs.example.org"), Some(Action::ResetSitePrefs(h)) if h == "docs.example.org")
        );
        assert!(matches!(command("clear-site-prefs"), Some(Action::ClearSitePrefs)));
    }
}
