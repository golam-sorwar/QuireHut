//! Websites on macOS and Windows: one session for the engine of either system.
use super::{
    public_destination, BackendError, NativeSession, NativeSessionBackend, ProbeResult, SessionMode, SessionSpec,
    UnsupportedReason,
};
use crate::browser::{
    download_item::{
        folder, numbered, room, source, suggested, Phase, Status as Item, Step, INCOMPLETE, NOT_MADE, NO_FOLDER,
        WRITE_ERROR,
    },
    profiles,
    project::{Movement, Status},
    readers::Command,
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
#[cfg(target_os = "macos")]
use web_engine::mac::MacEngine as SystemEngine;
#[cfg(windows)]
use web_engine::win::WinEngine as SystemEngine;
use web_engine::{
    site_policy::shown, Answer, Bounds, Closing, DownloadState, Engine, EngineView, Event, Failure, OpenSpec,
    PageAction, Question, Support, ViewId,
};

thread_local! {
    static ENGINE: RefCell<Option<Rc<SystemEngine>>> = const { RefCell::new(None) };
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
        SystemEngine::new().ok().map(Rc::new)
    };
    #[cfg(windows)]
    let engine = Some(Rc::new(SystemEngine::new(data.to_owned())));
    ENGINE.set(engine);
}

fn engine() -> Option<Rc<SystemEngine>> {
    ENGINE.with_borrow(Clone::clone)
}

fn keep_guard(profile: &Rc<profiles::Session>) {
    if matches!(profile.profile, web_engine::Profile::Kept(_)) {
        KEPT.with_borrow_mut(|kept| {
            if !kept.iter().any(|one| Rc::ptr_eq(one, profile)) {
                kept.push(profile.clone());
            }
        });
    }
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
                ProbeResult::Unsupported(UnsupportedReason::Engine("Websites are turned off in this version."))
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
        keep_guard(&profile);
        let channel = proxy.clone();
        let open = OpenSpec {
            view: ViewId(spec.tab_id),
            profile: profile.profile,
            guard: profile.proxy.guard(),
            url: spec.url.clone(),
            place: spec.place,
            // The window gives the real place before it draws the page.
            bounds: Bounds::default(),
            data: spec.data,
        };
        let view = engine
            .open(&host.window, open, Rc::new(move |event| hear(&channel, event)))
            .map_err(|error| BackendError(error.0))?;
        Ok(Page::new(spec.tab_id, view, proxy, profile, true))
    }

    fn site_data(
        &self,
        session: Rc<profiles::Session>,
        _data: &Path,
        host: String,
        done: Box<dyn FnOnce(Option<String>)>,
    ) {
        let Some(engine) = engine() else {
            return done(None);
        };
        #[cfg(target_os = "macos")]
        if matches!(session.profile, web_engine::Profile::Kept(_)) {
            if engine.prepare_store(session.profile, &session.proxy.guard()).is_err() {
                return done(None);
            }
            keep_guard(&session);
        }
        engine.site_data(session.profile, host, done);
    }

    fn erase(
        &self,
        session: Rc<profiles::Session>,
        _data: &Path,
        scope: web_engine::Erase,
        done: Box<dyn FnOnce(bool)>,
    ) {
        let Some(engine) = engine() else {
            return done(false);
        };
        #[cfg(target_os = "macos")]
        if !scope.whole_profile() && matches!(session.profile, web_engine::Profile::Kept(_)) {
            if !scope.valid() || engine.prepare_store(session.profile, &session.proxy.guard()).is_err() {
                return done(false);
            }
            keep_guard(&session);
        }
        engine.erase(session.profile, scope, done);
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
        let page = Page::new(view, made, channel, profile, false);
        // A window that the page fills itself is more than the way to a file.
        if !opener.popup_empty.get() {
            page.0.opener.replace(Rc::downgrade(&opener));
        }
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
                let missed = url.as_ref().and_then(|url| url.host_str().map(str::to_owned));
                let known = url.filter(|_| matches!(reason, Failure::Other | Failure::NoSecureConnection));
                let known = known.and_then(|url| page.profile.proxy.failure(&url));
                // The engine may have moved on to the address that failed. That is no new page.
                page.settle();
                page.visited.set(false);
                page.failed.set(Some(known.unwrap_or(reason)));
                page.missed.replace(missed);
                page.notify();
            }
        }
        Event::Stopped(view) => {
            if let Some(page) = page(view) {
                page.failed.set(Some(Failure::Stopped));
                page.missed.take();
                page.notify();
            }
        }
        Event::Popup {
            opener,
            view,
            by_click,
            background,
            split,
            empty,
        } => {
            let Some(page) = page(opener) else { return };
            // Nobody takes over a window that came by itself, and the engine ends it.
            if !by_click || !page.shown.get() {
                return page.refuse();
            }
            page.popup.set(view.0);
            page.popup_empty.set(empty);
            let _ = channel.send_event(Action::Engine(Event::Popup {
                opener,
                view,
                by_click,
                background,
                split,
                empty,
            }));
        }
        Event::Outside { view, .. } => {
            if let Some(page) = page(view) {
                page.refuse();
            }
        }
        Event::Question { view, id, site, ask } => {
            let Some(page) = page(view) else { return };
            let leaving = ask == Question::LeavePage;
            if leaving && page.leaving.replace(false) && !page.shown.get() {
                // The person asked to close this tab, and sees what would be lost.
                let _ = channel.send_event(Action::Reader(Command::Tab("select-tab", view.0)));
            } else if !page.shown.get() || page.quiet.get() && !leaving {
                return page.view.answer(id, Answer::No);
            }
            page.asked.borrow_mut().push(id);
            let _ = channel.send_event(Action::Engine(Event::Question { view, id, site, ask }));
        }
        Event::Download { view, id, state } => {
            let Some(page) = page(view) else { return };
            let heir = page.heir.borrow().upgrade();
            if let Some(heir) = heir {
                return heir.download(id, state);
            }
            let opener = page.opener.borrow().upgrade();
            match (opener, state) {
                // This window opened only for the file. It closes, and the page that opened it has the file.
                (Some(opener), DownloadState::Named { name, url, total }) if !page.arrived() => {
                    page.heir.replace(Rc::downgrade(&opener));
                    opener.receive(id, &name, &url, total, Some(page.clone()));
                    opener.listed();
                    page.closed.set(true);
                    let _ = channel.send_event(Action::Engine(Event::Close(view)));
                }
                (_, state) => page.download(id, state),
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
    }
}

/// A file that a page gives. It has an unfinished name until it is complete.
struct Save {
    item: Item,
    part: PathBuf,
    /// The window that opened for this file. The engine ends the download with it.
    carrier: Option<Rc<Page>>,
}

struct Page {
    id: u64,
    view: Box<dyn EngineView>,
    channel: EventLoopProxy<Action>,
    profile: Rc<profiles::Session>,
    shown: Cell<bool>,
    closed: Cell<bool>,
    /// The person wants to close the tab, and the page was asked.
    leaving: Cell<bool>,
    failed: Cell<Option<Failure>>,
    missed: RefCell<Option<String>>,
    blocked: Cell<bool>,
    /// The person wants no more questions from this page.
    quiet: Cell<bool>,
    asked: RefCell<Vec<u64>>,
    loading: Cell<bool>,
    /// The address as it was last reported.
    last: RefCell<Option<Url>>,
    /// A page arrived since the last look.
    visited: Cell<bool>,
    pending: Cell<bool>,
    darkened: RefCell<Vec<String>>,
    saves: RefCell<Vec<Save>>,
    saves_pending: Cell<bool>,
    /// A page has been in this window.
    ever: Cell<bool>,
    opener: RefCell<Weak<Page>>,
    /// The page that has the file of this window, when it opened only for that.
    heir: RefCell<Weak<Page>>,
    /// Carriers whose download ended. They go when the engine is not calling.
    done: RefCell<Vec<Rc<Page>>>,
    /// The number of the window that this page opened and that no tab has taken yet.
    popup: Cell<u64>,
    popup_empty: Cell<bool>,
}

struct Session(Rc<Page>);

impl Page {
    #[allow(clippy::new_ret_no_self)]
    fn new(
        id: u64,
        view: Box<dyn EngineView>,
        channel: EventLoopProxy<Action>,
        profile: Rc<profiles::Session>,
        shown: bool,
    ) -> Box<Session> {
        let page = Rc::new(Self {
            id,
            view,
            channel,
            profile,
            shown: Cell::new(shown),
            closed: Cell::default(),
            leaving: Cell::default(),
            failed: Cell::default(),
            missed: RefCell::default(),
            blocked: Cell::default(),
            quiet: Cell::default(),
            asked: RefCell::default(),
            loading: Cell::new(true),
            last: RefCell::default(),
            visited: Cell::default(),
            pending: Cell::default(),
            darkened: RefCell::default(),
            saves: RefCell::default(),
            saves_pending: Cell::default(),
            ever: Cell::default(),
            opener: RefCell::default(),
            heir: RefCell::default(),
            done: RefCell::default(),
            popup: Cell::default(),
            popup_empty: Cell::default(),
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
        if now.loading && !before {
            self.quiet.set(false);
            self.asked.take();
        }
        if (moved || before) && !now.loading && self.failed.get().is_none() {
            self.visited.set(true);
        }
        self.arrived();
        self.last.replace(now.url);
    }

    /// Whether this view ever showed a website. The engine reports that a little late, so this looks.
    fn arrived(&self) -> bool {
        let here = || self.view.state().url.as_ref().and_then(shown).is_some();
        self.ever.set(self.ever.get() || here());
        self.ever.get()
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
            self.receive(id, &name, &url, total, None);
        } else {
            let mut saves = self.saves.borrow_mut();
            let Some(save) = saves
                .iter_mut()
                .find(|save| save.item.id == id && save.item.phase.busy())
            else {
                return;
            };
            match state {
                DownloadState::Running { received, total } => {
                    save.item.bytes = received;
                    save.item.total = total.or(save.item.total);
                }
                DownloadState::Finished => match keep(&save.part, &save.item.name) {
                    Ok(name) => {
                        // A small file can finish before the engine ever reports how much is there.
                        if let Ok(file) = fs::metadata(save.part.with_file_name(&name)) {
                            save.item.bytes = file.len();
                        }
                        save.item.path = Some(save.part.with_file_name(&name));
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
                DownloadState::NotMade => {
                    save.item.phase = Phase::Failed;
                    save.item.message = NOT_MADE;
                }
                DownloadState::Named { .. } => {}
            }
            if !save.item.phase.busy() {
                self.done.borrow_mut().extend(save.carrier.take());
            }
        }
        self.listed();
    }

    fn listed(&self) {
        if !self.saves_pending.replace(true) {
            let _ = self.channel.send_event(Action::DownloadChanged(self.id));
        }
    }

    fn receive(&self, id: u64, name: &str, url: &Url, total: Option<u64>, carrier: Option<Rc<Page>>) {
        let page = self.view.state().url.map(String::from).unwrap_or_default();
        let origin = source(url.as_str(), &page);
        if !room(self.saves.borrow().iter().map(|save| &save.item)) {
            return carrier.as_deref().unwrap_or(self).view.save_download(id, None);
        }
        let folder = folder().unwrap_or_default();
        sweep(&folder);
        let part = folder.join(format!("{UNFINISHED}{}-{id}.part", std::process::id()));
        let ready = origin.is_some() && part.is_absolute();
        self.saves.borrow_mut().push(Save {
            item: Item {
                id,
                phase: if ready { Phase::Receiving } else { Phase::Failed },
                origin: origin.unwrap_or_default(),
                name: suggested(name),
                bytes: 0,
                total,
                message: if ready { "" } else { NO_FOLDER },
                path: None,
            },
            part: part.clone(),
            carrier: carrier.clone(),
        });
        carrier
            .as_deref()
            .unwrap_or(self)
            .view
            .save_download(id, ready.then_some(part));
    }

    fn cancel(&self, id: u64) {
        let carrier = self
            .saves
            .borrow()
            .iter()
            .find(|save| save.item.id == id)
            .and_then(|save| save.carrier.clone());
        carrier.as_deref().unwrap_or(self).view.cancel_download(id);
    }

    fn status(&self) -> Status {
        let page = self.view.state();
        Status {
            loading: page.loading,
            back: page.back,
            forward: page.forward,
            failure: self.failed.get(),
            missed: self.missed.borrow().clone(),
            blocked: self.blocked.get(),
            title: page.title.chars().take(200).collect(),
            progress: page.progress,
            playing: page.playing,
            url: page.url.as_ref().and_then(shown),
        }
    }
}

/// How the name of an unfinished file starts. The number of the program follows.
const UNFINISHED: &str = "Unfinished download ";

/// Removes what an earlier Browser left unfinished when it ended too early. There is only one Browser at a time. It
/// happens with the first download, because looking into the folder can make the system ask for permission.
fn sweep(folder: &Path) {
    thread_local!(static DONE: Cell<bool> = const { Cell::new(false) });
    if DONE.replace(true) {
        return;
    }
    let own = std::process::id().to_string();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let numbers = name
            .to_str()
            .and_then(|name| name.strip_prefix(UNFINISHED)?.strip_suffix(".part")?.split_once('-'));
        let plain = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
        if numbers.is_some_and(|(program, id)| plain(program) && plain(id) && program != own) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Windows warns about a program from the internet only when the file carries this mark.
#[cfg(windows)]
fn mark(part: &Path) -> io::Result<()> {
    // Writing the mark would make a file that is gone again, and empty.
    let file = fs::File::open(part)?;
    let mut place = part.as_os_str().to_owned();
    place.push(":Zone.Identifier");
    if fs::read_to_string(&place).is_ok_and(|text| text.contains("ZoneId=")) {
        return Ok(());
    }
    // Some disks can hold no mark. Then the file is kept without one, as other browsers do.
    fs::write(&place, "[ZoneTransfer]\r\nZoneId=3\r\n").or_else(|error| if marks(&file) { Err(error) } else { Ok(()) })
}

/// Whether the disk of this file can keep a mark beside it. FAT32 and exFAT cannot.
#[cfg(windows)]
fn marks(file: &fs::File) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{Foundation::HANDLE, Storage::FileSystem::GetVolumeInformationByHandleW};
    /// `FILE_NAMED_STREAMS` of winnt.h.
    const NAMED_STREAMS: u32 = 0x0004_0000;
    let mut flags = 0;
    // SAFETY: The handle belongs to an open file that outlives the call, and `flags` is a local.
    let asked = unsafe {
        GetVolumeInformationByHandleW(HANDLE(file.as_raw_handle()), None, None, None, Some(&mut flags), None)
    };
    asked.is_err() || flags & NAMED_STREAMS != 0
}

/// Gives a finished file its name. A file that is there already keeps its own, and this one gets a number.
fn keep(part: &Path, name: &str) -> io::Result<String> {
    #[cfg(windows)]
    mark(part)?;
    let (stem, extension) = name.rfind('.').map_or((name, ""), |i| name.split_at(i));
    for n in 1..=1000 {
        let name = if n == 1 {
            name.to_owned()
        } else {
            numbered(stem, n, extension)
        };
        let to = part.with_file_name(&name);
        // A second name for the same file never replaces another file, which renaming could.
        match fs::hard_link(part, &to) {
            Ok(()) => {
                // Another program may still read the first name. `sweep` removes it the next time.
                let _ = fs::remove_file(part);
                return Ok(name);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(_) => {}
        }
        // Some disks know no second names. An empty file then holds the place, and only that one is replaced.
        match fs::File::create_new(&to) {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
        return match fs::rename(part, &to) {
            Ok(()) => Ok(name),
            Err(error) => {
                let _ = fs::remove_file(&to);
                Err(error)
            }
        };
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
    fn arrived(&self) -> bool {
        self.0.arrived()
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
            Movement::ReloadFresh => PageAction::ReloadFresh,
            Movement::Print => PageAction::Print,
            Movement::Stop => PageAction::Stop,
            Movement::Export(what) => PageAction::Export(what),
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
    fn set_darkened(&self, hosts: &[String]) {
        if *self.0.darkened.borrow() != hosts {
            self.0.view.darken(hosts);
            self.0.darkened.replace(hosts.to_vec());
        }
    }
    fn set_muted(&self, muted: bool) {
        self.0.view.mute(muted);
    }
    fn muted(&self) -> bool {
        self.0.view.state().muted
    }
    fn set_writing_enabled(&self, _enabled: bool) {}
    fn untouched(&self) -> bool {
        self.0.view.untouched()
    }
    fn occupied(&self) -> bool {
        // A page that did not open, or that WebKit gave up, still has its message to show.
        self.0.view.occupied() || self.0.failed.get().is_some() || self.0.opener.borrow().strong_count() > 0
    }
    fn place(&self) -> Option<web_engine::Place> {
        self.0.view.place()
    }
    fn source(&self, done: Box<dyn FnOnce(Option<String>)>) {
        self.0.view.source(done);
    }
    fn quiet(&self) {
        self.0.quiet.set(true);
        for question in self.0.asked.take() {
            self.0.view.answer(question, Answer::No);
        }
    }
    fn downloading(&self) -> bool {
        self.0.saves.borrow().iter().any(|save| save.item.phase.busy())
    }
    fn downloads(&self) -> serde_json::Value {
        let saves = self.0.saves.borrow();
        serde_json::json!(saves.iter().map(|save| &save.item).collect::<Vec<_>>())
    }
    fn change_download(&self, id: u64, step: Step) {
        match step {
            Step::Cancel => self.0.cancel(id),
            Step::Dismiss => {
                let mut saves = self.0.saves.borrow_mut();
                saves.retain(|save| save.item.id != id || save.item.phase.busy());
            }
            Step::Show => {
                let mut saves = self.0.saves.borrow_mut();
                if let Some(save) = saves.iter_mut().find(|save| save.item.id == id) {
                    save.item.reveal();
                }
            }
            Step::Open => {
                let mut saves = self.0.saves.borrow_mut();
                if let Some(save) = saves.iter_mut().find(|save| save.item.id == id) {
                    save.item.open();
                }
            }
        }
        self.0.listed();
    }
    fn stop_downloads(&self) {
        let busy = |save: &&mut Save| save.item.phase.busy();
        let mut ids = Vec::new();
        for save in self.0.saves.borrow_mut().iter_mut().filter(busy) {
            ids.push(save.item.id);
            save.item.phase = Phase::Cancelled;
        }
        for id in ids {
            self.0.cancel(id);
        }
        self.0.listed();
    }
    fn acknowledge_download(&self) {
        self.0.saves_pending.set(false);
        self.0.done.take();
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
    fn close(&self) -> Closing {
        if self.0.closed.get() {
            return Closing::Free;
        }
        let closing = self.0.view.ask_to_close();
        self.0.leaving.set(closing == Closing::Asked);
        closing
    }
    fn stay(&self) {
        self.0.closed.set(false);
        self.0.leaving.set(false);
        self.0.view.keep();
    }
    fn answer(&self, question: u64, answer: Answer) {
        self.0.view.answer(question, answer);
    }
    fn read_site_selection(&self, _serial: u64, _proxy: EventLoopProxy<Action>) {}
    fn finish_site_selection(&self, _serial: u64, _replacement: Option<String>, _proxy: EventLoopProxy<Action>) {}
}

impl Drop for Session {
    fn drop(&mut self) {
        let saves = self.0.saves.take();
        for save in saves.iter().filter(|save| save.item.phase.busy()) {
            save.carrier
                .as_deref()
                .unwrap_or(&self.0)
                .view
                .cancel_download(save.item.id);
        }
        // A window that carries a file for its opener stays until the file is there.
        if self.0.heir.borrow().strong_count() == 0 {
            OPEN.with_borrow_mut(|all| all.remove(&self.0.id));
        }
    }
}
