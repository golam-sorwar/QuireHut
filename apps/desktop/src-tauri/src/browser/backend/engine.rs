//! Websites on macOS and Windows: one session for the engine of either system.
use super::{
    public_destination, BackendError, NativeSession, NativeSessionBackend, ProbeResult, SessionMode, SessionSpec,
    UnsupportedReason,
};
use crate::browser::{
    download_item::{source, suggested, Phase, Status as Item, INCOMPLETE, WRITE_ERROR},
    profiles,
    project::{Movement, Status},
    Action, Host,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    rc::{Rc, Weak},
};
use tao::event_loop::EventLoopProxy;
use tauri::Url;
use web_engine::{
    Answer, Bounds, DownloadState, Engine, EngineView, Event, Failure, OpenSpec, PageAction, Support, ViewId,
};

const NO_FOLDER: &str = "Your Downloads folder is not available. Nothing was saved.";

thread_local! {
    static ENGINE: RefCell<Option<Rc<dyn Engine>>> = const { RefCell::new(None) };
    /// The engine names a view by its number. Its session ends with the tab.
    static OPEN: RefCell<HashMap<u64, Weak<Page>>> = RefCell::default();
    /// WebKit takes the guard of a kept profile only once, so that guard stays until the Browser closes.
    static KEPT: RefCell<Vec<Rc<profiles::Session>>> = const { RefCell::new(Vec::new()) };
}

/// Starts the engine, once for each Browser. `data` is where it keeps the data of profiles, if it does not choose itself.
pub(in crate::browser) fn prepare(data: &Path) {
    #[cfg(target_os = "macos")]
    let engine = {
        let _ = data;
        web_engine::mac::MacEngine::new()
            .ok()
            .map(|engine| Rc::new(engine) as Rc<dyn Engine>)
    };
    #[cfg(windows)]
    let engine = Some(Rc::new(web_engine::win::WinEngine::new(data.to_owned())) as Rc<dyn Engine>);
    ENGINE.set(engine);
}

fn engine() -> Option<Rc<dyn Engine>> {
    ENGINE.with_borrow(Clone::clone)
}

pub(super) struct EngineBackend;

impl NativeSessionBackend for EngineBackend {
    fn probe(&self, url: &Url) -> ProbeResult {
        let support = engine().map_or(
            Support::Unavailable("The web engine of this computer could not start."),
            |engine| engine.support(),
        );
        match support {
            _ if env!("QUIREHUT_BROWSER_MODE") != "live" => {
                ProbeResult::Unsupported(UnsupportedReason::Engine("Interactive browsing is off"))
            }
            Support::Unavailable(why) => ProbeResult::Unsupported(UnsupportedReason::Engine(why)),
            Support::Live if public_destination(url) => ProbeResult::Supported,
            Support::Live => ProbeResult::Unsupported(UnsupportedReason::UrlNotPermitted),
        }
    }

    fn open(
        &self,
        host: &Host,
        spec: SessionSpec,
        proxy: EventLoopProxy<Action>,
    ) -> Result<Box<dyn NativeSession>, BackendError> {
        spec.validate()?;
        if let ProbeResult::Unsupported(UnsupportedReason::Engine(why)) = self.probe(&spec.url) {
            return Err(why.into());
        }
        let (Some(engine), Some(profile), SessionMode::PublicBrowse) = (engine(), spec.profile, spec.mode) else {
            return Err("Interactive browsing is unavailable.".into());
        };
        if matches!(profile.profile, web_engine::Profile::Kept(_)) {
            KEPT.with_borrow_mut(|kept| {
                if !kept.iter().any(|one| Rc::ptr_eq(one, &profile)) {
                    kept.push(profile.clone());
                }
            });
        }
        let channel = proxy.clone();
        let open = OpenSpec {
            view: ViewId(spec.tab_id),
            profile: profile.profile,
            guard: profile.proxy.guard(),
            url: spec.url.clone(),
            // The window gives the real place before it draws the page.
            bounds: Bounds::default(),
            data: spec.data,
        };
        let view = engine
            .open(&host.window, open, Rc::new(move |event| hear(&channel, event)))
            .map_err(|error| BackendError(error.0))?;
        Ok(Page::new(spec.tab_id, view, proxy, profile, spec.url, true))
    }

    fn adopt(&self, view: u64) -> Option<Box<dyn NativeSession>> {
        let (opener, view) = OPEN.with_borrow(|all| {
            let opener = all
                .values()
                .filter_map(Weak::upgrade)
                .find(|page| page.popup.get() == view)?;
            Some((opener, view))
        })?;
        opener.popup.set(0);
        let made = engine()?.adopt(ViewId(view))?;
        let (channel, profile) = (opener.channel.clone(), opener.profile.clone());
        let page = Page::new(view, made, channel, profile, opener.start.clone(), false);
        page.0.notify();
        Some(page)
    }
}

/// The engine never calls this from inside a call of ours, so a view may be used at once.
fn hear(channel: &EventLoopProxy<Action>, event: Event) {
    let page = |view: ViewId| OPEN.with_borrow(|all| all.get(&view.0).and_then(Weak::upgrade));
    match event {
        Event::Changed(view) => {
            if let Some(page) = page(view) {
                page.settle();
                page.notify();
            }
        }
        Event::Failed { view, url, reason } => {
            if let Some(page) = page(view) {
                // The guard knows why it refused an address. The engine only sees that it did.
                let known = url.filter(|_| matches!(reason, Failure::Other | Failure::NoSecureConnection));
                let known = known.and_then(|url| page.profile.proxy.failure(&url));
                page.failed.set(Some(known.unwrap_or(reason)));
                page.notify();
            }
        }
        Event::Stopped(view) => {
            if let Some(page) = page(view) {
                page.failed.set(Some(Failure::Stopped));
                page.notify();
            }
        }
        Event::Popup {
            opener,
            view,
            by_click,
            background,
        } => {
            let Some(page) = page(opener) else { return };
            // Nobody takes over a window that came by itself, and the engine ends it.
            if !by_click || !page.shown.get() {
                return page.refuse();
            }
            page.popup.set(view.0);
            let _ = channel.send_event(Action::Engine(Event::Popup {
                opener,
                view,
                by_click,
                background,
            }));
        }
        Event::Outside { view, .. } => {
            if let Some(page) = page(view) {
                page.refuse();
            }
        }
        Event::Question { view, id, site, ask } => {
            let Some(page) = page(view) else { return };
            if !page.shown.get() {
                return page.view.answer(id, Answer::No);
            }
            let _ = channel.send_event(Action::Engine(Event::Question { view, id, site, ask }));
        }
        Event::Download { view, id, state } => {
            if let Some(page) = page(view) {
                page.download(id, state);
            }
        }
        Event::Found { view, count } => {
            let _ = channel.send_event(Action::Matches(view.0, count));
        }
        #[cfg(windows)]
        Event::Key { view, key } => {
            let _ = channel.send_event(Action::Shortcut(view.0, key.key, key.shift));
        }
        // The menu bar of macOS gets these itself.
        #[cfg(target_os = "macos")]
        Event::Key { .. } => {}
        Event::Close(view) => {
            if let Some(page) = page(view) {
                page.closed.set(true);
                let _ = channel.send_event(Action::Engine(event));
            }
        }
        Event::PdfSaved { .. } => {}
    }
}

/// A file that a page gives. It has an unfinished name until it is complete.
struct Save {
    id: u64,
    item: Item,
    part: PathBuf,
}

impl Save {
    fn busy(&self) -> bool {
        matches!(self.item.phase, Phase::Choosing | Phase::Receiving | Phase::Verifying)
    }
}

struct Page {
    id: u64,
    start: Url,
    view: Box<dyn EngineView>,
    channel: EventLoopProxy<Action>,
    profile: Rc<profiles::Session>,
    shown: Cell<bool>,
    closed: Cell<bool>,
    failed: Cell<Option<Failure>>,
    blocked: Cell<bool>,
    loading: Cell<bool>,
    /// The address as it was last reported.
    last: RefCell<Option<Url>>,
    /// A page arrived since the last look.
    visited: Cell<bool>,
    pending: Cell<bool>,
    saves: RefCell<Vec<Save>>,
    saves_pending: Cell<bool>,
    /// The number of the window that this page opened and that no tab has taken yet.
    popup: Cell<u64>,
}

struct Session(Rc<Page>);

impl Page {
    #[allow(clippy::new_ret_no_self)]
    fn new(
        id: u64,
        view: Box<dyn EngineView>,
        channel: EventLoopProxy<Action>,
        profile: Rc<profiles::Session>,
        start: Url,
        shown: bool,
    ) -> Box<Session> {
        let page = Rc::new(Self {
            id,
            start,
            view,
            channel,
            profile,
            shown: Cell::new(shown),
            closed: Cell::default(),
            failed: Cell::default(),
            blocked: Cell::default(),
            loading: Cell::new(true),
            last: RefCell::default(),
            visited: Cell::default(),
            pending: Cell::default(),
            saves: RefCell::default(),
            saves_pending: Cell::default(),
            popup: Cell::default(),
        });
        OPEN.with_borrow_mut(|all| all.insert(id, Rc::downgrade(&page)));
        Box::new(Session(page))
    }

    /// Another page takes the message about the last one away.
    fn settle(&self) {
        let now = self.view.state();
        let before = self.loading.replace(now.loading);
        let moved = *self.last.borrow() != now.url;
        if moved || (now.loading && !before) {
            self.failed.set(None);
            self.blocked.set(false);
        }
        if (moved || before) && !now.loading && self.failed.get().is_none() {
            self.visited.set(true);
        }
        self.last.replace(now.url);
    }

    fn notify(&self) {
        if !self.pending.replace(true) {
            let _ = self.channel.send_event(Action::PageChanged(self.id));
        }
    }

    /// Says that a link or a window did not open, but never where it wanted to go.
    fn refuse(&self) {
        if self.shown.get() && !self.blocked.replace(true) {
            self.notify();
        }
    }

    fn download(&self, id: u64, state: DownloadState) {
        if let DownloadState::Named { name, url, total } = state {
            self.receive(id, &name, &url, total);
        } else {
            let mut saves = self.saves.borrow_mut();
            let Some(save) = saves.iter_mut().find(|save| save.id == id && save.busy()) else {
                return;
            };
            match state {
                DownloadState::Running { received, total } => {
                    save.item.bytes = received;
                    save.item.total = total.or(save.item.total);
                }
                DownloadState::Finished => match keep(&save.part, &save.item.name) {
                    Ok(name) => {
                        save.item.name = name;
                        save.item.phase = Phase::Done;
                    }
                    Err(_) => {
                        let _ = fs::remove_file(&save.part);
                        save.item.phase = Phase::Failed;
                        save.item.message = WRITE_ERROR;
                    }
                },
                DownloadState::Cancelled => save.item.phase = Phase::Cancelled,
                DownloadState::Failed => {
                    save.item.phase = Phase::Failed;
                    save.item.message = INCOMPLETE;
                }
                DownloadState::Named { .. } => {}
            }
        }
        if !self.saves_pending.replace(true) {
            let _ = self.channel.send_event(Action::DownloadChanged(self.id));
        }
    }

    fn receive(&self, id: u64, name: &str, url: &Url, total: Option<u64>) {
        let page = self.view.state().url.map(String::from).unwrap_or_default();
        let origin = source(url.as_str(), &page);
        let folder = std::env::home_dir()
            .map(|home| home.join("Downloads"))
            .filter(|folder| folder.is_dir());
        let part = folder
            .unwrap_or_default()
            .join(format!("Unfinished download {}-{id}.part", std::process::id()));
        let ready = origin.is_some() && part.is_absolute();
        let mut saves = self.saves.borrow_mut();
        saves.retain(Save::busy);
        saves.push(Save {
            id,
            item: Item {
                phase: if ready { Phase::Receiving } else { Phase::Failed },
                origin: origin.unwrap_or_default(),
                name: suggested(name),
                bytes: 0,
                total,
                message: if ready { "" } else { NO_FOLDER },
            },
            part: part.clone(),
        });
        drop(saves);
        self.view.save_download(id, ready.then_some(part));
    }

    fn status(&self) -> Status {
        let page = self.view.state();
        Status {
            loading: page.loading,
            back: page.back,
            forward: page.forward,
            failure: self.failed.get(),
            blocked: self.blocked.get(),
            title: page.title.chars().take(200).collect(),
            progress: page.progress,
            playing: page.playing,
            url: page.url.filter(|url| matches!(url.scheme(), "https" | "http")),
        }
    }
}

/// Gives a finished file its name. A file that is there already keeps its own, and this one gets a number.
fn keep(part: &Path, name: &str) -> io::Result<String> {
    let (stem, extension) = name.rfind('.').map_or((name, ""), |i| name.split_at(i));
    for n in 1..=1000 {
        let name = if n == 1 {
            name.to_owned()
        } else {
            format!("{stem} ({n}){extension}")
        };
        // A second name for the same file never replaces another file, which renaming could.
        match fs::hard_link(part, part.with_file_name(&name)) {
            Ok(()) => return fs::remove_file(part).map(|()| name),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

impl NativeSession for Session {
    fn mode(&self) -> SessionMode {
        SessionMode::PublicBrowse
    }
    fn status(&self) -> Status {
        self.0.status()
    }
    fn origin(&self) -> String {
        let url = self.0.view.state().url;
        url.as_ref().unwrap_or(&self.0.start).origin().ascii_serialization()
    }
    fn navigate(&self, url: &Url) -> bool {
        let allowed = public_destination(url);
        if allowed {
            self.0.view.load(url);
        }
        allowed
    }
    fn move_history(&self, step: Movement) {
        self.0.view.act(match step {
            Movement::Back => PageAction::Back,
            Movement::Forward => PageAction::Forward,
            Movement::Reload => PageAction::Reload,
            Movement::Stop => PageAction::Stop,
        });
    }
    fn show(&self, visible: bool) {
        if self.0.shown.replace(visible) != visible {
            self.0.view.show(visible);
        }
    }
    fn set_bounds(&self, rect: wry::Rect) -> Result<(), BackendError> {
        // The window gives these in logical pixels, which a scale of one leaves as they are.
        let place = rect.position.to_logical::<f64>(1.0);
        let size = rect.size.to_logical::<f64>(1.0);
        self.0.view.set_bounds(Bounds {
            x: place.x,
            y: place.y,
            width: size.width,
            height: size.height,
        });
        Ok(())
    }
    fn set_zoom(&self, level: f64) {
        self.0.view.zoom(level);
    }
    fn set_darkened(&self, _hosts: &[String]) {}
    fn set_muted(&self, muted: bool) {
        self.0.view.mute(muted);
    }
    fn muted(&self) -> bool {
        self.0.view.state().muted
    }
    fn set_writing_enabled(&self, _enabled: bool) {}
    fn downloading(&self) -> bool {
        self.0.saves.borrow().iter().any(Save::busy)
    }
    fn cancel_download(&self, _id: u64) {
        let busy: Vec<u64> = {
            let saves = self.0.saves.borrow();
            saves.iter().filter(|save| save.busy()).map(|save| save.id).collect()
        };
        for id in busy {
            self.0.view.cancel_download(id);
        }
    }
    fn download_snapshot(&self) -> serde_json::Value {
        let saves = self.0.saves.borrow();
        let shown = saves.iter().find(|save| save.busy()).or(saves.last());
        serde_json::json!(shown.map(|save| &save.item))
    }
    fn dismiss_download(&self, _id: u64) {
        self.0.saves.borrow_mut().retain(Save::busy);
        let _ = self.0.channel.send_event(Action::DownloadChanged(self.0.id));
    }
    fn acknowledge_download(&self) {
        self.0.saves_pending.set(false);
    }
    fn find(&self, command: &str) {
        match command {
            "find-next" => self.0.view.act(PageAction::FindNext),
            "find-prev" => self.0.view.act(PageAction::FindPrevious),
            "find-close" => {
                self.0.view.act(PageAction::FindClose);
                self.focus_content();
            }
            _ => {
                if let Some(text) = command.strip_prefix("find:") {
                    self.0.view.find(text);
                }
            }
        }
    }
    fn changed(&self) -> bool {
        self.0.pending.set(false);
        self.0.visited.take()
    }
    fn focus_content(&self) {
        self.0.view.act(PageAction::Focus);
    }
    fn link_revision_current(&self, _revision: u64) -> bool {
        false
    }
    fn close(&self) -> bool {
        false
    }
    fn answer(&self, question: u64, answer: Answer) {
        self.0.view.answer(question, answer);
    }
    fn read_site_selection(&self, _serial: u64, _proxy: EventLoopProxy<Action>) {}
    fn finish_site_selection(&self, _serial: u64, _replacement: Option<String>, _proxy: EventLoopProxy<Action>) {}
}

impl Drop for Session {
    fn drop(&mut self) {
        self.cancel_download(0);
        OPEN.with_borrow_mut(|all| all.remove(&self.0.id));
    }
}
